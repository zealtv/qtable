//! The Reference asked for from a message as it is typed: the Message field, or a row of a Triggers device. What is
//! typed there waits while the list has the keys, uncommitted, and takes what Return types.
use super::Entry;
use crate::app::App;
use crate::control_focus::ControlId;
use crate::detail_switch::{self, View};
use crate::drafts::{DraftKey, TriggersField};
use crate::focus::Focus;
use crate::messages::Message;
use crate::status::Severity;
use iced::Task;
use iced::widget::{operation, text_input::Value};
use qtable_engine::script::reference::{at_cursor_in_message, put_in_message};

/// ⌘? in a field of message text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    pub(crate) key: DraftKey,
    /// All the field holds, a line for each of its block.
    pub(crate) text: String,
    /// The line with the cursor, and the byte of it that the cursor stands before.
    pub(crate) line: usize,
    pub(crate) caret: usize,
    /// Whether it holds one line and no more, as the field for a new Triggers row does.
    pub(crate) single: bool,
}

impl Asked {
    fn typed(&self) -> &str {
        self.text.split('\n').nth(self.line).unwrap_or_default()
    }
}

/// The field that waits for the list, and what gives it the keys back as they were.
pub(super) struct Waiting {
    asked: Asked,
    control: Option<ControlId<DraftKey>>,
}

/// Shows the word at the cursor of the field, and has the field wait.
pub(crate) fn ask(app: &mut App, asked: Asked) -> Task<Message> {
    let entry = at_cursor_in_message(asked.typed(), asked.caret).map(|found| found.entry);
    let control = app.control_focus.current();
    // No key or click in the list commits it, as one anywhere else would.
    app.pending_field = None;
    let shown = super::show(app, entry);
    app.browser.reference.waiting = Some(Waiting { asked, control });
    shown
}

/// After every message: no field waits once the keys have gone elsewhere than the list.
pub(crate) fn follow(app: &mut App) {
    if app.focus != Focus::Browser {
        leave(app);
    }
}

/// Before anything is done but in the list: the field that waits is as one being left, so what is typed in it is
/// committed first, as by a click away from it.
pub(crate) fn leave(app: &mut App) {
    if let Some(Waiting { asked, .. }) = app.browser.reference.waiting.take()
        && app.pending_field.is_none()
        && app.drafts.values.contains_key(&asked.key)
    {
        app.pending_field = Some(asked.key);
    }
}

pub(crate) fn waits(app: &App) -> bool {
    app.browser.reference.waiting.is_some()
}

/// Gives the field its keys back, with what is in it selected, or the cursor where `selected` is empty.
fn give_back(
    app: &mut App,
    Waiting { asked, control }: Waiting,
    selected: std::ops::Range<usize>,
) -> Task<Message> {
    if app.drafts.values.contains_key(&asked.key) {
        app.pending_field = Some(asked.key);
    }
    let view = match asked.key {
        DraftKey::Triggers(_, TriggersField::Message) => View::Devices,
        _ => View::Clip,
    };
    detail_switch::focus(app, view);
    if let Some(control) = control {
        app.control_focus.claim(control);
    }
    let id = crate::block_lines::input_id(asked.key, asked.line);
    // An input counts letters as they are drawn.
    let [start, end] = [selected.start, selected.end].map(|byte| {
        asked
            .typed()
            .get(..byte)
            .map_or(0, |text| Value::new(text).len())
    });
    let focused = operation::focus(id.clone());
    match start == end {
        true => focused.chain(operation::move_cursor_to(id, end)),
        false => focused.chain(operation::select_range(id, start, end)),
    }
}

/// Escape: back to the field, with nothing typed. None where no field waits.
pub(crate) fn back(app: &mut App) -> Option<Task<Message>> {
    let waiting = app.browser.reference.waiting.take()?;
    let caret = waiting.asked.caret;
    Some(give_back(app, waiting, caret..caret))
}

/// Types `entry` into the field that waits. Where it can't go in, the status bar says why and the field waits on.
pub(crate) fn insert(app: &mut App, entry: &Entry) -> Task<Message> {
    let Some(mut waiting) = app.browser.reference.waiting.take() else {
        return Task::none();
    };
    match put(&mut waiting.asked, entry) {
        Ok(selected) => {
            let Asked { key, text, .. } = &waiting.asked;
            app.drafts.values.insert(*key, text.clone());
            app.drafts.errors.remove(key);
            give_back(app, waiting, selected)
        }
        Err(said) => {
            app.browser.reference.waiting = Some(waiting);
            app.status.show(said, Severity::Notice);
            Task::none()
        }
    }
}

/// Puts `entry` in the text, and says what of the line is then selected.
fn put(asked: &mut Asked, entry: &Entry) -> Result<std::ops::Range<usize>, String> {
    let form = entry.form;
    let Some(example) = entry.in_message() else {
        return Err(match entry.places.script {
            true => format!("{form} goes in a clip's script, and not in a message"),
            false => format!("{form} does nothing yet"),
        });
    };
    let mut lines: Vec<_> = asked.text.split('\n').map(str::to_owned).collect();
    let Some(own) = lines.get_mut(asked.line) else {
        return Err(format!("{form} has no line to go in"));
    };
    if let Some(name) = entry.inserts {
        let caret = own.floor_char_boundary(asked.caret);
        let Some(put) = put_in_message(own, caret, name) else {
            return Err(format!(
                "{form} goes in a message, inside braces: {example}"
            ));
        };
        own.replace_range(put.at.clone(), &put.text);
        asked.caret = put.at.start + put.text.len();
        asked.text = lines.join("\n");
        return Ok(asked.caret..asked.caret);
    }
    let blank = own.trim().is_empty();
    if asked.single && !blank {
        return Err(format!(
            "{form} goes on a line of its own, and this field has one"
        ));
    }
    let mut new: Vec<_> = example.split('\n').map(str::to_owned).collect();
    if asked.single {
        new.truncate(1);
    }
    let count = new.len();
    let first = asked.line + usize::from(!blank);
    lines.splice(first..first + usize::from(blank), new);
    let most = qtable_engine::model::MAX_MESSAGE_LINES;
    if lines.len() > most {
        return Err(format!(
            "A message takes at most {most} lines: nothing typed"
        ));
    }
    asked.line = first + count - 1;
    asked.text = lines.join("\n");
    asked.caret = asked.typed().len();
    Ok(0..asked.caret)
}
