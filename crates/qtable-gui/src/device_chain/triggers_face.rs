//! The Triggers face (decided 2026-12-23, in place of the table of 2026-12-16): the device's rows as a
//! list under a heading. Closed it plays: each row is a pad, and a press on it sends the row now, as a
//! clip hit would. It flashes light however it was fired, by hand, a note, a key or a clip. The pad
//! declares the row's event, so Map Mode learns a note or a key for it, and the row reads out what is
//! mapped there.
//!
//! Open it edits: only the number is a pad, a Name column joins, and the selected row's name and message
//! are typed in place. The foot (`foot`) holds the device's Path and takes a new message; Return adds it at
//! the end of the list and leaves the keyboard there, so a list types in line by line. Closed, the foot reads
//! what the row under the pointer, or the one last clicked, sends. Rows drag to reorder with the chain's reorder
//! widgets, as the Surface face's entries do; closed, nothing selects or drags. A right click on a row opens Rename, Delete and Fire on Stop, which marks
//! the row with a small square at its right, open and closed.
use super::Action as ChainAction;
use super::foot_line::{self, Touched};
use super::reorder::{self, Landing};
use crate::app::App;
use crate::context_menu::{self, Entry, MenuTarget};
use crate::drafts::{DraftKey, TriggersField};
use crate::info::Id;
use crate::messages::Message;
use crate::style::detail;
use iced::Task;
use qtable_engine::edit::{ProjectEdit, TriggersEdit};
use qtable_engine::engine::Command;
use qtable_engine::model::{
    Device, DeviceId, EntryKey, EventRef, TrackId, TriggerRow, TriggersDevice,
};
use std::collections::HashMap;

mod foot;
mod mapped;
mod strip;
mod typing;
mod view;

pub(crate) use mapped::sources;
pub(crate) use typing::{keeps_typing, paste_key, submit};
pub(super) use view::view;

#[derive(Default)]
pub(crate) struct State {
    /// Each Triggers device's selected row, while it is expanded.
    selected: HashMap<DeviceId, EntryKey>,
    /// Return just added a row: the Enter that follows leaves the keyboard in the new-row field.
    keep_typing: bool,
    /// A row the keyboard or a clip's hit just selected, for the list to scroll into view after
    /// the update (`reveal`).
    reveal: Option<(DeviceId, EntryKey)>,
    /// The row whose pad has the focus, by its place, which names the pad, and its key: Return fires it
    /// again, but not another row that has come to stand there.
    focused: Option<(DeviceId, usize, EntryKey)>,
}

#[derive(Debug, Clone)]
pub(crate) enum Action {
    /// A press on a row's pad, or Return on it: send the row now.
    Fire(DeviceId, EntryKey),
    /// A right click on a row: its menu.
    Menu(DeviceId, EntryKey),
    /// The menu's rows: open the device with the row's name to type, and delete the row.
    Rename(DeviceId, EntryKey),
    Remove(DeviceId, EntryKey),
    /// The menu's Fire on Stop: whether the row fires when its track stops playing.
    OnStop(DeviceId, EntryKey, bool),
    /// A press on a row's text while expanded: select the row and arm a reorder drag.
    Grab(DeviceId, EntryKey),
    /// A press on the new-row prompt while a row is selected: clear the selection and type a new row.
    New(DeviceId),
    Draft(DraftKey, String),
    /// A line key in the selected row's stack: its whole new text, and the line the keyboard
    /// goes to (`block_lines`).
    Lines(DraftKey, String, usize),
    /// ⌘? in a message's field.
    Ask(crate::browser::reference::Asked),
    Submit(DraftKey),
    /// The clipboard's text, read whole after Cmd+V in the new-row field (`paste_key`).
    Paste(DraftKey, Option<String>),
    /// Where the dragged row would land now.
    ReorderOver(Option<Landing>),
    /// The release: the move, as one edit, if the drag lands anywhere.
    ReorderDrop,
    ReorderCancel,
}

pub(super) fn msg(action: Action) -> Message {
    Message::Device(ChainAction::Triggers(action))
}

/// After the device was opened or closed: an empty list opened waits for its first row, so the new-row
/// field has the keyboard.
pub(super) fn folded(app: &App, id: DeviceId) -> Task<Message> {
    match list(app, id) {
        Some((_, list, true)) if list.entries.is_empty() => typing::focus_new(id),
        _ => Task::none(),
    }
}

pub(crate) fn width(device: &Device) -> f32 {
    let list = if device.expanded {
        detail::TRIGGERS_EXPANDED_WIDTH
    } else {
        detail::TRIGGERS_WIDTH
    };
    list + 2.0 * detail::DEVICE_BODY_INSET
}

/// The list and its track, while the device is a Triggers device.
fn list(app: &App, id: DeviceId) -> Option<(TrackId, &TriggersDevice, bool)> {
    let (track, device) = app.project().device(id)?;
    Some((track.id, device.triggers()?, device.expanded))
}

/// The selected row of an expanded device, while the list still holds it.
pub(crate) fn selected(app: &App, id: DeviceId) -> Option<EntryKey> {
    let key = app.device_chain.triggers.selected.get(&id)?;
    let (_, list, expanded) = list(app, id)?;
    (expanded && list.row(key).is_some()).then(|| key.clone())
}

/// The scrollable of a device's rows.
fn scroll_id(id: DeviceId) -> iced::widget::Id {
    iced::widget::Id::from(format!("triggers-rows-{}", id.0))
}

fn key(id: DeviceId, field: TriggersField) -> DraftKey {
    DraftKey::Triggers(id, field)
}

/// Drops the drafts of the selected row's fields, which belong to the row they were typed for.
fn forget_row_fields(app: &mut App, id: DeviceId) {
    for field in [TriggersField::Name, TriggersField::Message] {
        app.drafts.forget(key(id, field));
    }
}

/// Selects `row` (or nothing), and the device as the only selected one.
fn select(app: &mut App, id: DeviceId, row: Option<EntryKey>) {
    let Some((track, _, _)) = list(app, id) else {
        return;
    };
    if app.device_chain.triggers.selected.get(&id) != row.as_ref() {
        forget_row_fields(app, id);
    }
    match row {
        Some(row) => app.device_chain.triggers.selected.insert(id, row),
        None => app.device_chain.triggers.selected.remove(&id),
    };
    app.device_chain.track = Some(track);
    app.selection.devices = vec![id];
    app.selection.device_anchor = Some(id);
    crate::detail_switch::focus(app, crate::detail_switch::View::Devices);
}

/// Selects `row` on the device `id` from elsewhere (a hit of it selected in a clip), leaving
/// the device, the chain and the Detail View as they are. The face shows it while the device is
/// expanded; collapsed, the device keeps no selected row (`reconcile`).
pub(crate) fn show_row(app: &mut App, id: DeviceId, row: EntryKey) {
    if app.device_chain.triggers.selected.get(&id) != Some(&row) {
        forget_row_fields(app, id);
        app.device_chain.triggers.selected.insert(id, row.clone());
        app.device_chain.triggers.reveal = Some((id, row));
    }
}

/// A press on the device's title bar leaves the row, so Delete acts on the device again.
pub(super) fn clear_row(app: &mut App, id: DeviceId) {
    if app.device_chain.triggers.selected.remove(&id).is_some() {
        forget_row_fields(app, id);
    }
}

/// Lets go of a pad whose row has gone from its place: moved, deleted, or put back by an undo.
fn reconcile_focus(app: &mut App) {
    let pad = match app.control_focus.current().and_then(|id| id.of_field()) {
        Some(DraftKey::Triggers(id, TriggersField::Fire(at))) => Some((id, at)),
        _ => None,
    };
    let now = pad.and_then(|(id, at)| {
        let row = list(app, id)?.1.entries.get(at)?;
        Some((id, at, row.key.clone()))
    });
    let before = app.device_chain.triggers.focused.take();
    let other = before.is_some_and(|(id, at, key)| {
        pad == Some((id, at)) && now.as_ref().is_none_or(|(_, _, row)| *row != key)
    });
    if other {
        app.control_focus.clear();
    } else {
        app.device_chain.triggers.focused = now;
    }
}

/// Takes in what became of the rows fired since the last Tick: a clip's hit lights its row, as an accepted
/// press has by now, and a fire that sent nothing marks it until it next sends or is retyped.
pub(crate) fn poll(app: &mut App) {
    for fire in app.engine.row_fires() {
        let event = fire.event;
        let Some((track, list, _)) = list(app, event.device) else {
            continue;
        };
        let Some(block) = list.row(&event.key).map(|row| row.block.clone()) else {
            continue;
        };
        if fire.failed {
            app.event_feedback.sent_nothing(event.clone(), block);
        } else {
            app.event_feedback.sent(&event);
        }
        if let Some(hit) = fire.hit {
            app.event_feedback.fired(track, event, hit);
        }
    }
}

/// Drops the marks of rows that have gone or been retyped.
fn reconcile_failed(app: &mut App) {
    let project = app.engine.project();
    app.event_feedback.keep_failed(|event| {
        let list = project.device(event.device)?.1.triggers()?;
        list.row(&event.key).map(|row| &row.block)
    });
}

/// Drops selections and drags the model no longer has, after every update.
pub(super) fn reconcile(app: &mut App) {
    reconcile_focus(app);
    reconcile_failed(app);
    let ids: Vec<_> = app.device_chain.triggers.selected.keys().copied().collect();
    for id in ids {
        if selected(app, id).is_none() {
            app.device_chain.triggers.selected.remove(&id);
            forget_row_fields(app, id);
        }
    }
    let Some(drag) = &app.device_chain.entry_drag else {
        return;
    };
    let ours = app
        .project()
        .device(drag.device)
        .is_some_and(|(_, d)| d.triggers().is_some());
    let live = list(app, drag.device)
        .is_some_and(|(_, list, expanded)| expanded && list.row(&drag.key).is_some());
    if ours && !live {
        app.device_chain.entry_drag = None;
    }
}

/// Delete with a row selected removes the row, its lanes, hits and mappings, as one step.
pub(super) fn remove_selected(app: &mut App) -> bool {
    let Some(id) = app.selection.devices.first().copied() else {
        return false;
    };
    let Some(row) = selected(app, id) else {
        return false;
    };
    remove(app, id, row);
    true
}

fn remove(app: &mut App, id: DeviceId, row: EntryKey) {
    run(app, id, TriggersEdit::Remove(vec![row]), None, "Delete");
}

/// Rename, Delete and Fire on Stop for the row `key`; none once it has gone.
pub(crate) fn menu_rows(app: &App, id: DeviceId, key: &EntryKey) -> Vec<Entry> {
    let Some(row) = list(app, id).and_then(|(_, list, _)| list.row(key)) else {
        return Vec::new();
    };
    let mut rows = super::entry_menu::rows(
        (msg(Action::Rename(id, key.clone())), Id::RenameTriggerRow),
        (msg(Action::Remove(id, key.clone())), Id::DeleteTriggerRow),
    );
    let turn = msg(Action::OnStop(id, key.clone(), !row.on_stop));
    let on_stop = context_menu::command("Fire on Stop", "", turn, Id::TriggerRowOnStop, true);
    rows.push(on_stop.ticked(row.on_stop));
    rows
}

/// The menu's Rename: opens the device, selects the row and takes its Name field, all of it selected.
fn rename(app: &mut App, id: DeviceId, row: EntryKey) -> Task<Message> {
    let Some((_, _, expanded)) = list(app, id) else {
        return Task::none();
    };
    let opened = if expanded {
        Task::none()
    } else {
        super::update(app, super::Action::Fold(id))
    };
    select(app, id, Some(row.clone()));
    app.control_focus.clear();
    app.device_chain.triggers.reveal = Some((id, row));
    let field = key(id, TriggersField::Name).input_id();
    let focus = iced::widget::operation::focus(field.clone());
    Task::batch([
        opened,
        focus.chain(iced::widget::operation::select_all(field)),
    ])
}

/// Up and Down move the selection along the list.
pub(super) fn move_selection(app: &mut App, delta: isize) -> bool {
    let Some(id) = app.selection.devices.first().copied() else {
        return false;
    };
    let Some(row) = selected(app, id) else {
        return false;
    };
    let Some((_, list, _)) = list(app, id) else {
        return false;
    };
    let Some(at) = list.position(&row) else {
        return false;
    };
    let next = at.saturating_add_signed(delta).min(list.entries.len() - 1);
    let key = list.entries[next].key.clone();
    select(app, id, Some(key.clone()));
    app.device_chain.triggers.reveal = Some((id, key));
    app.control_focus.clear();
    true
}

/// Where row `index` sits in the open device's scrolled list: its top and its height. The
/// selected row is a line taller for each further line of its stack.
fn row_span(app: &App, id: DeviceId, index: usize) -> (f32, f32) {
    let chosen = selected(app, id);
    let height = |row: &TriggerRow| {
        view::row_height(view::lines_shown(
            app,
            id,
            row,
            chosen.as_ref() == Some(&row.key),
        ))
    };
    let Some((_, list, _)) = list(app, id) else {
        return (0.0, detail::TRIGGERS_ROW_HEIGHT);
    };
    let top = list
        .entries
        .iter()
        .take(index)
        .map(|row| height(row) + detail::TRIGGERS_ROW_GAP)
        .sum();
    let own = list
        .entries
        .get(index)
        .map_or(detail::TRIGGERS_ROW_HEIGHT, height);
    (top, own)
}

/// After an update: scroll the list a row was just selected in (by an arrow key or a clip's
/// hit) so the row shows, moving it no more than that. A list not on screen is left as it is.
pub(crate) fn reveal(app: &mut App) -> Task<Message> {
    revealing(app).map_or_else(Task::none, iced::advanced::widget::operate)
}

/// `reveal`'s scroll, taking the request: none when nothing asked, or the row has gone.
fn revealing(app: &mut App) -> Option<impl iced::advanced::widget::Operation<Message> + use<>> {
    let (id, key) = app.device_chain.triggers.reveal.take()?;
    let index = list(app, id).and_then(|(_, list, _)| list.position(&key))?;
    let (top, height) = row_span(app, id, index);
    Some(crate::control::viewport::reveal_vertical(
        scroll_id(id),
        top,
        height,
    ))
}

fn run(
    app: &mut App,
    id: DeviceId,
    edit: TriggersEdit,
    draft: Option<DraftKey>,
    what: &str,
) -> bool {
    let command = Command::Edit(ProjectEdit::EditTriggers { device: id, edit });
    match draft {
        Some(draft) => {
            crate::edit_actions::run_edit_report_said(app, command, draft, what).is_some()
        }
        None => crate::edit_actions::run_edit(app, command),
    }
}

pub(crate) fn update(app: &mut App, action: Action) -> Task<Message> {
    match action {
        Action::Fire(id, row) => fire(app, id, row),
        Action::Menu(id, row) => {
            super::entry_menu::open(app, MenuTarget::TriggerRow(id, row));
        }
        Action::Rename(id, row) => return rename(app, id, row),
        Action::Remove(id, row) => remove(app, id, row),
        Action::OnStop(id, row, on) => {
            app.close_overlay();
            run(
                app,
                id,
                TriggersEdit::SetOnStop { row, on },
                None,
                "Fire on Stop",
            );
        }
        Action::Grab(id, row) => {
            select(app, id, Some(row.clone()));
            app.control_focus.clear();
            app.device_chain.entry_drag = Some(reorder::Drag::armed(id, row, app.cursor));
        }
        Action::New(id) => {
            select(app, id, None);
            // The prompt claims no focus itself, and Return is the field's now, not the last pad's.
            app.control_focus.clear();
            return typing::focus_new(id);
        }
        Action::Draft(key, value) => {
            app.drafts.values.insert(key, value);
            app.drafts.errors.remove(&key);
        }
        Action::Lines(key, text, line) => return crate::block_lines::update(app, key, text, line),
        Action::Ask(asked) => return crate::browser::reference::ask(app, asked),
        Action::Submit(key) => return typing::submit(app, key),
        Action::Paste(key, Some(text)) => return typing::paste(app, key, &text),
        Action::Paste(_, None) => {}
        Action::ReorderOver(landing) => reorder::over(app, landing),
        Action::ReorderDrop => drop(app),
        Action::ReorderCancel => reorder::cancel(app),
    }
    Task::none()
}

fn fire(app: &mut App, id: DeviceId, row: EntryKey) {
    // The second press of a double click on a menu that closed at the first.
    if app.press_doubles_one_on_a_menu() {
        return;
    }
    let Some((track, _, _)) = list(app, id) else {
        return;
    };
    foot_line::touch(app, id, Touched::Entry(row.clone()));
    crate::edit_actions::execute(
        app,
        Command::FireEvent {
            track,
            event: EventRef {
                device: id,
                key: row,
            },
        },
    );
}

/// The release of a row drag: one Move, when it moved and lands somewhere that moves the row.
fn drop(app: &mut App) {
    let Some(drag) = app.device_chain.entry_drag.take() else {
        return;
    };
    let Some(landing) = drag.over.filter(|_| drag.moved) else {
        return;
    };
    let Some((_, list, _)) = list(app, drag.device) else {
        return;
    };
    let Some(before) = destination(list, &drag.key, &landing) else {
        return;
    };
    run(
        app,
        drag.device,
        TriggersEdit::Move {
            row: drag.key,
            before,
        },
        None,
        "Move",
    );
}

/// The row a landing puts the dragged row before (None: the end), or nothing when the landing
/// leaves it where it is.
fn destination(
    list: &TriggersDevice,
    dragged: &EntryKey,
    landing: &Landing,
) -> Option<Option<EntryKey>> {
    let from = list.position(dragged)?;
    let beside = list.position(&landing.beside)?;
    let at = beside + usize::from(landing.after);
    if at == from || at == from + 1 {
        return None;
    }
    Some(list.entries.get(at).map(|row| row.key.clone()))
}

#[cfg(test)]
mod foot_tests;
#[cfg(test)]
mod pad_tests;
#[cfg(test)]
mod strip_tests;
#[cfg(test)]
mod tests;
