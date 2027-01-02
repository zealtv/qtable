//! The grid shortcuts (2026-10-11): clipboard, rename and structure keys belong to the grid, but for ⌘T and
//! ⌘I, which add a track and a scene wherever the keys go.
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
    if repeat {
        return None;
    }
    // A field types nothing for these, so they are the window's even while one is typed in.
    if let Some(shortcut) = adds(key, modifiers) {
        return Some(shortcut);
    }
    if !ignored {
        return None;
    }
    match (key.as_ref(), modifiers) {
        (Key::Character("c" | "C"), Modifiers::COMMAND) => Some(Shortcut::Copy),
        (Key::Character("x" | "X"), Modifiers::COMMAND) => Some(Shortcut::Cut),
        (Key::Character("v" | "V"), Modifiers::COMMAND) => Some(Shortcut::Paste),
        (Key::Character("d" | "D"), Modifiers::COMMAND) => Some(Shortcut::Duplicate),
        (Key::Character("r" | "R"), Modifiers::COMMAND) => Some(Shortcut::Rename),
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

/// ⌘T and ⌘I, which add to the set from anywhere.
pub(crate) fn adds(key: &Key, modifiers: Modifiers) -> Option<Shortcut> {
    match (key.as_ref(), modifiers) {
        (Key::Character("t" | "T"), Modifiers::COMMAND) => Some(Shortcut::NewTrack),
        (Key::Character("i" | "I"), Modifiers::COMMAND) => Some(Shortcut::InsertScene),
        _ => None,
    }
}

/// Adds what `edit` does wherever the keys go, the grid, the Detail View, the Browser or a field: what is typed is
/// entered first, as by a click elsewhere. If that is refused the status bar says why, and nothing is added.
fn add(app: &mut App, edit: EditMessage) -> Task<Message> {
    if !crate::typing::commit_all(app).all_committed() {
        return Task::none();
    }
    app.close_overlay();
    let added = crate::update::update(app, Message::Edit(edit));
    crate::inspector::event_editor::reconcile(app);
    Task::batch([crate::shortcuts::release_field(), added])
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
    match shortcut {
        Shortcut::NewTrack => return add(app, EditMessage::AddTrack),
        Shortcut::InsertScene => return add(app, EditMessage::AddScene),
        _ => {}
    }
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
        if app.focus == Focus::Browser && matches!(shortcut, Shortcut::Copy) {
            return crate::browser::reference::copy_chosen(app);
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
                return crate::update::update(app, Message::Edit(EditMessage::DeleteScenes(scene)));
            } else if !app.selection.cell.is_some_and(|cell| cell.active) {
                crate::header_actions::delete_selected(app);
            }
        }
        // Theirs is the whole window, above.
        Shortcut::NewTrack | Shortcut::InsertScene => {}
        Shortcut::InsertClip => {
            return crate::update::update(app, Message::Edit(EditMessage::CreateSelectedClip));
        }
        Shortcut::ToggleStop => {
            return crate::update::update(app, Message::Edit(EditMessage::ToggleSelectedStop));
        }
        Shortcut::GroupTracks => {
            return crate::update::update(
                app,
                Message::Outputs(OutputMessage::CreateGroupAroundSelected),
            );
        }
        Shortcut::Ungroup => {
            // Only a selected group header names a group; anything else has nothing to ungroup.
            return match crate::header_actions::selected_group(app) {
                Some(group) => {
                    crate::update::update(app, Message::Outputs(OutputMessage::Ungroup(group)))
                }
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

#[cfg(test)]
mod tests;
