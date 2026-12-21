//! The grid shortcuts (2026-10-11): clipboard, rename and structure keys belong to the grid.
//! ⌘R renames whatever is selected there, not only a clip. ⌘T, ⌘I, ⇧⌘M, ⌘G, ⇧⌘G and ⌘E
//! follow Live's Create menu and replace the Detail View's old button row. `/` on a selected
//! empty slot opens the cell's field to type a message (design of 2026-12-13). `0` turns the
//! selected clips' Clip Activator off or on, as in Live. ⌘A with a slot selected selects every
//! slot of the visible clip tracks (Live's "Select All Clips/Slots").
use crate::messages::{EditMessage, OutputMessage};
use crate::{app::App, clip_actions, focus::Focus, messages::Message};
use iced::Task;
use iced::keyboard::{Key, Modifiers, key::Named};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shortcut {
    Copy,
    Cut,
    Paste,
    Duplicate,
    Rename,
    Delete,
    NewTrack,
    InsertScene,
    InsertClip,
    GroupTracks,
    Ungroup,
    ToggleStop,
    /// `/`: type a message into the selected empty slot.
    TypeMessage,
    /// `0`: turn the selected clips' Clip Activator off or on, as Live's `0` does.
    ToggleActive,
    /// ⌘A with a slot selected: every slot of the visible clip tracks, as Live's Select All.
    SelectAll,
}

pub(crate) fn key(
    key: &Key,
    modifiers: Modifiers,
    repeat: bool,
    ignored: bool,
) -> Option<Shortcut> {
    if repeat || !ignored {
        return None;
    }
    match (key.as_ref(), modifiers) {
        (Key::Character("c" | "C"), Modifiers::COMMAND) => Some(Shortcut::Copy),
        (Key::Character("x" | "X"), Modifiers::COMMAND) => Some(Shortcut::Cut),
        (Key::Character("v" | "V"), Modifiers::COMMAND) => Some(Shortcut::Paste),
        (Key::Character("d" | "D"), Modifiers::COMMAND) => Some(Shortcut::Duplicate),
        (Key::Character("r" | "R"), Modifiers::COMMAND) => Some(Shortcut::Rename),
        (Key::Character("t" | "T"), Modifiers::COMMAND) => Some(Shortcut::NewTrack),
        (Key::Character("i" | "I"), Modifiers::COMMAND) => Some(Shortcut::InsertScene),
        (Key::Character("m" | "M"), m) if m == Modifiers::COMMAND | Modifiers::SHIFT => {
            Some(Shortcut::InsertClip)
        }
        (Key::Character("g" | "G"), Modifiers::COMMAND) => Some(Shortcut::GroupTracks),
        (Key::Character("g" | "G"), m) if m == Modifiers::COMMAND | Modifiers::SHIFT => {
            Some(Shortcut::Ungroup)
        }
        (Key::Character("e" | "E"), Modifiers::COMMAND) => Some(Shortcut::ToggleStop),
        (Key::Character("a" | "A"), Modifiers::COMMAND) => Some(Shortcut::SelectAll),
        (Key::Named(Named::Delete | Named::Backspace), Modifiers::NONE) => Some(Shortcut::Delete),
        (Key::Character("0"), Modifiers::NONE) => Some(Shortcut::ToggleActive),
        _ => None,
    }
}

/// `/` as typed, whatever key makes it on the layout (Shift-7 on a German one), so it is read
/// from the Shift-applied key. Unclaimed by a field or a Key Map mapping (the window's key gate
/// takes a mapped `/` first), and never with ⌘, ⌥ or ⌃, which stay shortcuts.
pub(crate) fn typed(
    modified_key: &Key,
    modifiers: Modifiers,
    repeat: bool,
    ignored: bool,
) -> Option<Shortcut> {
    (ignored
        && !repeat
        && !crate::map_mode::keys::reserved(modifiers)
        && matches!(modified_key.as_ref(), Key::Character("/")))
    .then_some(Shortcut::TypeMessage)
}

pub(crate) fn update(app: &mut App, shortcut: Shortcut) -> Task<Message> {
    if app.pending_field.is_some()
        || app.clip_actions.renaming.is_some()
        || app.header_actions.renaming.is_some()
        || app.device_chain.renaming.is_some()
    {
        return Task::none();
    }
    if app.focus != Focus::Grid {
        if app.focus == Focus::Detail {
            if crate::device_chain::shown(app) {
                return crate::device_chain::shortcut(app, shortcut);
            }
            crate::inspector::event_editor::shortcut(app, shortcut);
        }
        return Task::none();
    }

    app.close_overlay();
    match shortcut {
        Shortcut::Copy => clip_actions::copy(app),
        Shortcut::Cut => clip_actions::cut(app),
        Shortcut::Paste => clip_actions::paste(app),
        Shortcut::Duplicate => clip_actions::duplicate(app),
        Shortcut::Delete => {
            if app.selection.clip.is_some() || app.selection.group_slots(app.project()).is_some() {
                clip_actions::delete(app);
            } else if let Some(scene) = app.selection.scene {
                return dispatch(app, Message::Edit(EditMessage::DeleteScenes(scene)));
            } else if !app.selection.cell.is_some_and(|cell| cell.active) {
                crate::header_actions::delete_selected(app);
            }
        }
        Shortcut::NewTrack => return dispatch(app, Message::Edit(EditMessage::AddTrack)),
        Shortcut::InsertScene => return dispatch(app, Message::Edit(EditMessage::AddScene)),
        Shortcut::InsertClip => {
            return dispatch(app, Message::Edit(EditMessage::CreateSelectedClip));
        }
        Shortcut::ToggleStop => {
            return dispatch(app, Message::Edit(EditMessage::ToggleSelectedStop));
        }
        Shortcut::GroupTracks => {
            return dispatch(
                app,
                Message::Outputs(OutputMessage::CreateGroupAroundSelected),
            );
        }
        Shortcut::Ungroup => {
            // Only a selected group header names a group; anything else has nothing to ungroup.
            return match crate::header_actions::selected_group(app) {
                Some(group) => dispatch(app, Message::Outputs(OutputMessage::Ungroup(group))),
                None => Task::none(),
            };
        }
        Shortcut::Rename => return crate::header_actions::begin_rename_selected(app),
        Shortcut::TypeMessage => return clip_actions::begin_message(app),
        Shortcut::ToggleActive => clip_actions::toggle_selected_active(app),
        Shortcut::SelectAll => clip_actions::select_all(app),
    }
    crate::inspector::event_editor::reconcile(app);
    Task::none()
}

/// Runs a button-equivalent message, then hands focus back: the keys act on the grid and
/// leave it where it was, unlike a click in the Detail View.
fn dispatch(app: &mut App, message: Message) -> Task<Message> {
    let task = crate::update::update(app, message);
    app.focus = Focus::Grid;
    task
}

#[cfg(test)]
mod tests;
