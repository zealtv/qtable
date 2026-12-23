//! Rename and Delete on the face's right-click menu (decided 2026-12-23): all of an entry's cell opens
//! them, its name, pad, key or well, with the editor open or closed. A parameter's control has the rows
//! it had before, for the argument, above them.
use super::{Action, entry, surface, view::msg};
use crate::app::App;
use crate::context_menu::{self, MenuTarget};
use crate::device_chain::entry_menu;
use crate::info::{Id, Subject};
use crate::messages::Message;
use iced::Element;
use qtable_engine::model::{DeviceId, EntryKey};

/// `cell` with the menu of entry `key` wherever nothing in it has a menu of its own.
pub(super) fn cell<'a>(
    app: &App,
    cell: Element<'a, Message>,
    id: DeviceId,
    key: &EntryKey,
) -> Element<'a, Message> {
    entry_menu::on(app, cell, msg(Action::Menu(id, key.clone())))
}

pub(super) fn open(app: &mut App, id: DeviceId, key: EntryKey) {
    entry_menu::open(app, MenuTarget::SurfaceEntry(id, key));
}

/// The two rows for entry `key` of the Surface `id`; none where it is no event or parameter: a variable,
/// or another device's control.
pub(crate) fn rows(app: &App, id: DeviceId, key: &EntryKey) -> Vec<context_menu::Entry> {
    if surface(app, id).is_none_or(|(_, surface)| entry(surface, key).is_none()) {
        return Vec::new();
    }
    let (rename, delete) = (
        Action::Rename(id, key.clone()),
        Action::RemoveEntry(id, key.clone()),
    );
    entry_menu::rows(
        (msg(rename), Id::RenameSurfaceEntry),
        (msg(delete), Id::DeleteSurfaceEntry),
    )
}

/// The same rows under an argument's own, for the menu of a control on the face.
pub(crate) fn rows_of(app: &App, subject: &Subject) -> Vec<context_menu::Entry> {
    let Subject::SurfaceField(entry, _) = subject else {
        return Vec::new();
    };
    let key = EntryKey(entry.key().to_owned());
    let mut rows = (entry.device()).map_or_else(Vec::new, |device| rows(app, device, &key));
    if !rows.is_empty() {
        rows.insert(0, context_menu::Entry::Separator);
    }
    rows
}
