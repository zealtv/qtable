//! What each key asks of a page of text that has the keyboard.
//!
//! Every press the page takes, it also keeps from the app (`picker::keep_key`), in `tall_text`: the app hears of
//! every press, taken or not, and acts on Escape, Tab, Option-1 and the Command chords whoever had them.
use super::held::Held;
use super::steps::Kind;
use iced::advanced::text::editor::Motion;
use iced::advanced::{Clipboard, clipboard};
use iced::keyboard::{Event, Key, Modifiers, key::Named};

/// Spaces that Tab puts in, and that Shift-Tab takes out of the line's start.
const TAB: &str = "  ";
const MAC: bool = cfg!(target_os = "macos");

/// A press as the one who lends the text is asked about it first.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Press<'a> {
    pub(crate) key: &'a Key,
    /// The Latin letter on that key, whatever alphabet the keyboard types.
    pub(crate) latin: Option<char>,
    /// The letter it types with Shift as held, whatever the keyboard: `?` is Shift-/ on one and Shift-ß on another.
    pub(crate) types: Option<char>,
    pub(crate) modifiers: Modifiers,
    /// The system repeats it, as it is held.
    pub(crate) repeat: bool,
}

/// What a press asks for.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Ask {
    Type(String),
    Return,
    Indent,
    Outdent,
    Go(Motion, bool),
    /// Takes out the selection, or what the motion passes over; a letter back, with none.
    Delete(Option<Motion>),
    SelectAll,
    Copy,
    Cut,
    Paste,
    Undo,
    Redo,
    /// Gives the keyboard back.
    LetGo,
    /// Nothing: a Command chord that isn't the page's, and mustn't reach what lies behind it.
    Nothing,
}

/// The press in `event`, and the letters the system says it types.
pub(super) fn press(event: &Event) -> Option<(Press<'_>, &str)> {
    let Event::KeyPressed {
        key,
        modified_key,
        physical_key,
        modifiers,
        text,
        repeat,
        ..
    } = event
    else {
        return None;
    };
    let press = Press {
        key,
        latin: key
            .to_latin(*physical_key)
            .map(|letter| letter.to_ascii_lowercase()),
        types: match modified_key {
            Key::Character(typed) => {
                let mut letters = typed.chars();
                letters.next().filter(|_| letters.next().is_none())
            }
            _ => None,
        },
        modifiers: *modifiers,
        repeat: *repeat,
    };
    Some((press, text.as_deref().unwrap_or("")))
}

/// Whether `event` is a key that a page of text with the keyboard keeps from the window, had it no step to undo or redo.
pub(crate) fn takes(event: &Event) -> bool {
    let asked = press(event).and_then(|(press, text)| ask(press, text));
    asked.is_some_and(|ask| !matches!(ask, Ask::Undo | Ask::Redo))
}

/// Whether the text has what it is asked for. Without a step of its own left, undo is the app's.
pub(super) fn can(ask: &Ask, held: &Held) -> bool {
    match ask {
        Ask::Undo => held.steps.can_undo(),
        Ask::Redo => held.steps.can_redo(),
        _ => true,
    }
}

/// What `press` asks for, where `text` is what it would type; None leaves it to the app.
pub(super) fn ask(press: Press<'_>, text: &str) -> Option<Ask> {
    let modifiers = press.modifiers;
    if let Key::Named(key) = press.key
        && let Some(ask) = named(*key, modifiers)
    {
        return Some(ask);
    }
    if MAC
        && modifiers == Modifiers::CTRL
        && let Some(ask) = press.latin.and_then(emacs)
    {
        return Some(ask);
    }
    // Windows gives AltGr as Ctrl and Alt together, and it types.
    let alt_gr = !MAC && modifiers.control() && modifiers.alt();
    if modifiers.command() && !alt_gr {
        return match press.latin {
            Some('a') if modifiers == Modifiers::COMMAND => Some(Ask::SelectAll),
            Some('c') if modifiers == Modifiers::COMMAND => Some(Ask::Copy),
            Some('x') if modifiers == Modifiers::COMMAND => Some(Ask::Cut),
            Some('v') if modifiers == Modifiers::COMMAND => Some(Ask::Paste),
            Some('z') if modifiers == Modifiers::COMMAND => Some(Ask::Undo),
            Some('z') if modifiers == Modifiers::COMMAND | Modifiers::SHIFT => Some(Ask::Redo),
            Some('y') if !MAC && modifiers == Modifiers::COMMAND => Some(Ask::Redo),
            _ if crate::shortcuts::runs_over_text(press.key, modifiers) => None,
            _ => Some(Ask::Nothing),
        };
    }
    // Option types letters of its own on a Mac; Alt and the Mac's Control type none.
    if (MAC && modifiers.control()) || (!MAC && modifiers.alt() && !alt_gr) {
        return None;
    }
    let typed: String = text.chars().filter(|letter| !letter.is_control()).collect();
    (!typed.is_empty()).then_some(Ask::Type(typed))
}

fn named(key: Named, modifiers: Modifiers) -> Option<Ask> {
    // The key that goes by words, and on a Mac the one that goes to the ends.
    let (word, end) = (modifiers.jump(), modifiers.macos_command());
    let motion = match key {
        Named::Enter if !modifiers.command() => return Some(Ask::Return),
        Named::Tab if !modifiers.command() && !modifiers.alt() && !modifiers.control() => {
            return Some(if modifiers.shift() {
                Ask::Outdent
            } else {
                Ask::Indent
            });
        }
        Named::Escape => return Some(Ask::LetGo),
        Named::Backspace if end => return Some(Ask::Delete(Some(Motion::Home))),
        Named::Backspace if word => return Some(Ask::Delete(Some(Motion::WordLeft))),
        Named::Backspace => return Some(Ask::Delete(None)),
        Named::Delete if end => return Some(Ask::Delete(Some(Motion::End))),
        Named::Delete if word => return Some(Ask::Delete(Some(Motion::WordRight))),
        Named::Delete => return Some(Ask::Delete(Some(Motion::Right))),
        Named::ArrowLeft if end => Motion::Home,
        Named::ArrowRight if end => Motion::End,
        Named::ArrowUp if end => Motion::DocumentStart,
        Named::ArrowDown if end => Motion::DocumentEnd,
        Named::ArrowLeft if word => Motion::WordLeft,
        Named::ArrowRight if word => Motion::WordRight,
        Named::ArrowLeft => Motion::Left,
        Named::ArrowRight => Motion::Right,
        Named::ArrowUp => Motion::Up,
        Named::ArrowDown => Motion::Down,
        Named::Home if modifiers.command() => Motion::DocumentStart,
        Named::End if modifiers.command() => Motion::DocumentEnd,
        Named::Home => Motion::Home,
        Named::End => Motion::End,
        Named::PageUp => Motion::PageUp,
        Named::PageDown => Motion::PageDown,
        _ => return None,
    };
    Some(Ask::Go(motion, modifiers.shift()))
}

/// The Control keys every Mac text takes.
fn emacs(letter: char) -> Option<Ask> {
    Some(match letter {
        'a' => Ask::Go(Motion::Home, false),
        'e' => Ask::Go(Motion::End, false),
        'b' => Ask::Go(Motion::Left, false),
        'f' => Ask::Go(Motion::Right, false),
        'h' => Ask::Delete(None),
        'd' => Ask::Delete(Some(Motion::Right)),
        _ => return None,
    })
}

/// Does to the text what was asked of it.
pub(super) fn perform(ask: Ask, held: &mut Held, clipboard: &mut dyn Clipboard) {
    let standard = clipboard::Kind::Standard;
    let kind = match ask {
        Ask::Undo => {
            held.undo();
            return;
        }
        Ask::Redo => {
            held.redo();
            return;
        }
        Ask::Type(_) => Kind::Typing,
        Ask::Delete(_) => Kind::Deleting,
        _ => Kind::Whole,
    };
    held.edit(kind, |held| match ask {
        Ask::Type(text) => held.insert(&text),
        Ask::Return => held.split_line(),
        Ask::Indent if held.selects_lines() => held.indent(TAB),
        Ask::Indent => held.insert(TAB),
        Ask::Outdent => held.outdent(TAB.len()),
        Ask::Go(motion, selecting) => held.go(motion, selecting),
        Ask::Delete(motion) => held.delete(motion),
        Ask::SelectAll => held.select_all(),
        Ask::Copy | Ask::Cut => {
            if let Some(text) = held.selected() {
                clipboard.write(standard, text);
                if ask == Ask::Cut {
                    held.delete(None);
                }
            }
        }
        Ask::Paste => {
            if let Some(text) = clipboard.read(standard) {
                held.insert(&text);
            }
        }
        Ask::Undo | Ask::Redo | Ask::LetGo | Ask::Nothing => {}
    });
}
