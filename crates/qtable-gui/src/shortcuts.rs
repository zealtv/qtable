//! The window-wide keyboard shortcuts, on one path with Cmd-Z and Cmd-Shift-Z (undo design,
//! section 9 holds the focus table all of them follow):
//!
//! | Shortcut | Behaviour |
//! | --- | --- |
//! | Space | starts or stops the transport; a text field that has the keyboard types the space, and an open pop-up menu swallows it |
//! | Cmd-S | commits unsaved typing, then Save, and the field releases the keyboard; a rejected value shows its error, nothing saves, and the field keeps the keyboard; a text field's draft stays so the next save refuses too until Escape drops it, while a number box gives up the typed text and shows the stored value, so the next save goes ahead |
//! | Cmd-Shift-S | the same, then Save As; after either, a page of text (`control/tall_text.rs`) keeps the keyboard |
//! | Cmd-N, Cmd-O | the same, then New or Open: the Control Bar's file buttons can leave a narrow window (2026-12-17), so each keeps a key, as in Live |
//! | Cmd-, | commits unsaved typing as a click elsewhere does, then opens Settings and releases the field; a rejected value reverts to the set's value, as Escape does |
//! | Cmd-Z, Cmd-Shift-Z | undo and redo (`undo.rs`): they drop the typing instead |
//!
//! Cmd is Ctrl off the Mac (`Modifiers::COMMAND`). `chord` recognises the Cmd chords and runs
//! wherever the focus is: a `TextField` never types a Cmd key, so it reaches here. `transport_key`
//! recognises Space, which only counts once nothing else (a text field, an open route list) has
//! taken it; a chord that goes ahead releases the field so a following Space plays. Each
//! shortcut sends the same message the matching button sends, so a button and its key cannot
//! drift apart.
use crate::app::App;
use crate::messages::{FileMessage, Message};
use iced::advanced::widget::{Id, Operation, operation::Focusable};
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::{Rectangle, Task};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shortcut {
    /// Cmd-Z or Cmd-Shift-Z.
    History(crate::undo::Step),
    Save,
    SaveAs,
    New,
    Open,
    /// Cmd-, (Ctrl-, off the Mac).
    Settings,
}

/// The Cmd chords, whatever has the focus. Space is `transport_key`.
pub(crate) fn chord(key: &Key, modifiers: Modifiers) -> Option<Shortcut> {
    if let Some(step) = crate::undo::key(key, modifiers) {
        return Some(Shortcut::History(step));
    }
    match key.as_ref() {
        Key::Character("s" | "S") if modifiers == Modifiers::COMMAND => Some(Shortcut::Save),
        Key::Character("s" | "S") if modifiers == Modifiers::COMMAND | Modifiers::SHIFT => {
            Some(Shortcut::SaveAs)
        }
        Key::Character("n" | "N") if modifiers == Modifiers::COMMAND => Some(Shortcut::New),
        Key::Character("o" | "O") if modifiers == Modifiers::COMMAND => Some(Shortcut::Open),
        Key::Character(",") if modifiers == Modifiers::COMMAND => Some(Shortcut::Settings),
        _ => None,
    }
}

/// Whether a Command chord is the window's even while a page of text has the keyboard (`control/tall_text.rs`):
/// these, and those that show a part of the window, switch a Map Mode or add to the set from anywhere. The rest
/// belong to what lies behind the text, and the text keeps them from it.
pub(crate) fn runs_over_text(key: &Key, modifiers: Modifiers) -> bool {
    let key_map =
        modifiers == Modifiers::COMMAND && matches!(key.as_ref(), Key::Character("k" | "K"));
    key_map
        || chord(key, modifiers).is_some()
        || crate::map_mode::shortcut(key, modifiers, false)
        || crate::chrome::shortcut(key, modifiers, false).is_some()
        || crate::chrome::insert_output_shortcut(key, modifiers, false)
        || crate::clip_shortcuts::adds(key, modifiers).is_some()
}

/// A bare Space nothing else took: a field that has the keyboard captures it before this
/// runs (`ignored` is false), and so does an open route list, which handles it earlier in the
/// chain. A draft still waiting for its commit keeps the key too, as Space typed into it would,
/// and an open menu or chooser list holds the whole keyboard (`menu_keys.rs`). Settings lets it by.
pub(crate) fn transport_key(
    app: &App,
    key: &Key,
    modifiers: Modifiers,
    repeat: bool,
    ignored: bool,
) -> bool {
    ignored
        && !repeat
        && modifiers == Modifiers::NONE
        && matches!(key.as_ref(), Key::Named(Named::Space) | Key::Character(" "))
        && !crate::typing::unsaved(app)
        && matches!(
            app.overlay,
            None | Some(crate::overlay::Overlay::Settings(_))
        )
}

/// Starts the transport when it stops, stops it when it runs: the Play and Stop buttons' messages.
pub(crate) fn toggle_transport(app: &mut App) -> Task<Message> {
    let message = if app.snapshot.playing {
        Message::Stop
    } else {
        Message::Play
    };
    crate::update::update(app, message)
}

pub(crate) fn update(app: &mut App, shortcut: Shortcut) -> Task<Message> {
    match shortcut {
        Shortcut::History(step) => crate::undo::update(app, step),
        Shortcut::Save => save(app, FileMessage::Save),
        Shortcut::SaveAs => save(app, FileMessage::SaveAs),
        Shortcut::New => save(app, FileMessage::New),
        Shortcut::Open => save(app, FileMessage::Open),
        Shortcut::Settings => settings(app),
    }
}

/// Lets go of the keyboard a text field holds, so the next Space reaches the transport (tour,
/// 2026-11-15: "we want the field to release after Command S or command comma"). Enter in a field
/// releases it too, once the value is accepted (2026-11-15, `Message::FieldEntered`).
pub(crate) fn release_field() -> Task<Message> {
    iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::unfocus())
}

/// Takes the keyboard from every field, but for one that says it keeps it after a save (`KeepsKeys`).
#[derive(Default)]
pub(crate) struct ReleaseSaved {
    keeps: bool,
}
impl<T> Operation<T> for ReleaseSaved {
    fn custom(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn std::any::Any) {
        self.keeps = state.is::<crate::control::tall_text::KeepsKeys>();
    }
    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        if !std::mem::take(&mut self.keeps) {
            state.unfocus();
        }
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }
}

/// Save and Save As write the file, so they never write over a value the engine rejected; New
/// and Open, which leave the set, take the same path. A rejected value leaves the field focused
/// and its error showing, so it can be put right. After a file action that went ahead, the field
/// releases the keyboard.
fn save(app: &mut App, message: FileMessage) -> Task<Message> {
    if !commit_typing(app) {
        return Task::none();
    }
    let stays = matches!(message, FileMessage::Save | FileMessage::SaveAs);
    let saved = crate::update::update(app, Message::Files(message));
    let release = if stays {
        iced::advanced::widget::operate(ReleaseSaved::default())
    } else {
        release_field()
    };
    Task::batch([saved, release])
}

/// Cmd-, commits typing as a click elsewhere would. A rejected value is not kept: the field
/// reverts to what the set holds (2026-11-15, awaiting Live-style input filtering: "I would
/// expect the field to revert and the settings panel to open"), as Escape reverts it, which also
/// clears its error from the status bar. Either way Settings opens and the field releases the
/// keyboard.
fn settings(app: &mut App) -> Task<Message> {
    if !commit_typing(app) {
        let _ = crate::update::update(app, Message::CancelField);
    }
    Task::batch([open_settings(app), release_field()])
}

/// The Settings button's message, but it never closes the pane: the shortcut opens.
fn open_settings(app: &mut App) -> Task<Message> {
    if matches!(app.overlay, Some(crate::overlay::Overlay::Settings(_))) {
        return Task::none();
    }
    crate::update::update(app, Message::Settings(crate::settings_pane::Action::Toggle))
}

/// Commits what a click elsewhere would commit (`typing::commit_all`): the pending field, a
/// rename in the grid or the Detail View and a value typed on a Surface face. Returns false if
/// the engine rejected one. A rejected field is put back as the pending field, as Enter does. A
/// text field keeps its draft, so it still shows what the next save would commit and the next
/// save refuses again until Escape drops it; a number box has given up the typed text
/// (`typing::commit`) and shows the stored value, so the next save goes ahead. (Renames close
/// their editor on rejection and keep no draft.)
fn commit_typing(app: &mut App) -> bool {
    let outcome = crate::typing::commit_all(app);
    if let Some(key) = outcome.rejected_field() {
        app.pending_field = Some(key);
    }
    outcome.all_committed()
}

#[cfg(test)]
mod tests;
