//! The Triggers face (the device design of 2026-12-15, section 6, built as the table mockup
//! accepted on 2026-12-16): the device's rows as a table at the Monitor's row height, under a
//! heading. A row's number is its fire button: a press sends the row now, as a clip hit would,
//! and the number lights as it does for a mapped note or key. The button declares the row's
//! event, so Map Mode learns a note or a key for it, and the Note column reads out what is
//! mapped there.
//!
//! Expanded, the cell widens: a Name column joins, the device Path sits in the title strip, and
//! the selected row's name and message are typed in place. The last row takes a new message;
//! Return adds it at the end and leaves the keyboard there, so a list types in line by line.
//! Rows drag to reorder while expanded, with the Surface face's reorder widgets; collapsed,
//! nothing selects or drags.
use super::Action as ChainAction;
use super::monitor_face::{column_text, heading, scrolled_rows};
use super::surface_face::reorder::{self, Landing, SlotDrag};
use crate::app::App;
use crate::block_lines::refuse;
use crate::control::help::Help as _;
use crate::control::path_field::Prefix;
use crate::control::{self, PathField, SizeRole, Text as TextKind, device_layout};
use crate::control_focus::View;
use crate::drafts::{Control, ControlId, DraftKey, TriggersField};
use crate::info::{Id, Subject};
use crate::messages::{EditMessage, Message};
use crate::style::detail;
use iced::widget::{Space, container, mouse_area, row, text};
use iced::{Element, Length, Task};
use qtable_engine::edit::{NewTriggerRow, ProjectEdit, TriggersEdit};
use qtable_engine::engine::Command;
use qtable_engine::model::{
    ControlRef, Device, DeviceId, EntryKey, EventRef, MidiMessage, MidiSource, PathLevel, Project,
    Source, TrackId, TriggerRow, TriggersDevice, fill_messages,
};
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct State {
    /// Each Triggers device's selected row, while it is expanded.
    selected: HashMap<DeviceId, EntryKey>,
    /// Return just added a row: the Enter that follows leaves the keyboard in the new-row field.
    keep_typing: bool,
    /// A row the keyboard or a clip's hit just selected, for the list to scroll into view after
    /// the update (`reveal`).
    reveal: Option<(DeviceId, EntryKey)>,
}

#[derive(Debug, Clone)]
pub(crate) enum Action {
    /// A press on a row's number: send the row now.
    Fire(DeviceId, EntryKey),
    /// A press on a row's text while expanded: select the row and arm a reorder drag.
    Grab(DeviceId, EntryKey),
    /// A press on the last row while a row is selected: clear the selection and type a new row.
    New(DeviceId),
    Draft(DraftKey, String),
    /// A line key in the selected row's stack: its whole new text, and the line the keyboard
    /// goes to (`block_lines`).
    Lines(DraftKey, String, usize),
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

pub(crate) fn width(device: &Device) -> f32 {
    cell_width(device) + 2.0 * detail::DEVICE_BODY_INSET
}

fn cell_width(device: &Device) -> f32 {
    if device.expanded {
        detail::TRIGGERS_EXPANDED_WIDTH
    } else {
        detail::TRIGGERS_WIDTH
    }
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

/// Drops selections and drags the model no longer has, after every update.
pub(super) fn reconcile(app: &mut App) {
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
    run(app, id, TriggersEdit::Remove(vec![row]), None, "Delete");
    true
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

/// Where row `index` sits in the list's scrolled content: its top and its height. A row is one
/// label row tall, a row gap apart, and the selected row a line taller for each further line of
/// its stack.
fn row_span(app: &App, id: DeviceId, index: usize) -> (f32, f32) {
    let chosen = selected(app, id);
    let height =
        |row: &TriggerRow| row_height(lines_shown(app, id, row, chosen.as_ref() == Some(&row.key)));
    let Some((_, list, _)) = list(app, id) else {
        return (0.0, detail::DEVICE_LABEL_ROW);
    };
    let top = list
        .entries
        .iter()
        .take(index)
        .map(|row| height(row) + detail::DEVICE_ROW_GAP)
        .sum();
    let own = list
        .entries
        .get(index)
        .map_or(detail::DEVICE_LABEL_ROW, height);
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
        Action::Grab(id, row) => {
            select(app, id, Some(row.clone()));
            app.control_focus.clear();
            app.device_chain.entry_drag = Some(reorder::Drag::armed(id, row, app.cursor));
        }
        Action::New(id) => {
            select(app, id, None);
            return focus_new(id);
        }
        Action::Draft(key, value) => {
            app.drafts.values.insert(key, value);
            app.drafts.errors.remove(&key);
        }
        Action::Lines(key, text, line) => return crate::block_lines::update(app, key, text, line),
        Action::Submit(key) => return submit(app, key),
        Action::Paste(key, Some(text)) => return paste(app, key, &text),
        Action::Paste(_, None) => {}
        Action::ReorderOver(landing) => reorder::over(app, landing),
        Action::ReorderDrop => drop(app),
        Action::ReorderCancel => reorder::cancel(app),
    }
    Task::none()
}

/// The new-row field takes the keyboard, and the list scrolls to it.
fn focus_new(id: DeviceId) -> Task<Message> {
    Task::batch([
        iced::widget::operation::focus(key(id, TriggersField::Message).input_id()),
        iced::widget::operation::snap_to(
            scroll_id(id),
            iced::widget::scrollable::RelativeOffset::END,
        ),
    ])
}

fn fire(app: &mut App, id: DeviceId, row: EntryKey) {
    let Some((track, _, _)) = list(app, id) else {
        return;
    };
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

/// Return in a field, or a click away from it. An unchanged text settles its draft. The Path
/// sets the device's Path; Name renames the selected row; Message retypes it, or with no row
/// selected adds one at the end and keeps the keyboard in the field for the next.
pub(crate) fn submit(app: &mut App, draft: DraftKey) -> Task<Message> {
    let DraftKey::Triggers(id, field) = draft else {
        return Task::none();
    };
    let Some(text) = app.drafts.values.get(&draft).cloned() else {
        return Task::none();
    };
    let Some((_, list, _)) = list(app, id) else {
        app.drafts.forget(draft);
        return Task::none();
    };
    let row = selected(app, id).and_then(|key| list.row(&key).cloned());
    let settle = |app: &mut App| {
        app.drafts.forget(draft);
        Task::none()
    };
    match (field, row) {
        (TriggersField::Path, _) => {
            if text == list.path.as_str() {
                return settle(app);
            }
            run(app, id, TriggersEdit::SetPath(text), Some(draft), "Path");
        }
        (TriggersField::Name, Some(row)) => {
            if text == row.name {
                return settle(app);
            }
            run(
                app,
                id,
                TriggersEdit::Rename {
                    row: row.key,
                    name: text,
                },
                Some(draft),
                "Name",
            );
        }
        (TriggersField::Message, Some(row)) => {
            let kept = crate::block_lines::without_blanks(&text);
            if kept == crate::block_lines::text(&row.block) || kept.is_empty() {
                return settle(app);
            }
            let text = match crate::block_lines::typed(&text, Some(&row.block)) {
                Ok(text) => text,
                Err(error) => {
                    refuse(app, Some(draft), error);
                    return Task::none();
                }
            };
            // A block of several lines retypes the row whole; the engine refuses a fill group
            // in it ("a fill makes rows; type it in the new-row field"). So does the one line
            // left of a block, unchanged: it was a line of the row, so it holds no fill.
            let left = row
                .block
                .lines
                .iter()
                .any(|line| crate::block_lines::line_text(line) == kept);
            if left || crate::block_lines::lines(&kept).len() > 1 {
                run(
                    app,
                    id,
                    TriggersEdit::Change { row: row.key, text },
                    Some(draft),
                    "Message",
                );
                return Task::none();
            }
            // One line may fill: a fill of several goes in the last row, as new rows.
            let text = match fill_messages(&text) {
                Ok(messages) if messages.len() > 1 => {
                    let said = format!(
                        "this makes {} rows; type it in the last row to add them",
                        messages.len()
                    );
                    refuse(app, Some(draft), said);
                    return Task::none();
                }
                Ok(messages) => messages.into_iter().next().unwrap_or(text),
                Err(error) => {
                    refuse(app, Some(draft), error.0);
                    return Task::none();
                }
            };
            run(
                app,
                id,
                TriggersEdit::Change { row: row.key, text },
                Some(draft),
                "Message",
            );
        }
        (TriggersField::Message, None) => {
            if text.trim().is_empty() {
                return settle(app);
            }
            if add(app, id, &text, Some(draft)) {
                app.device_chain.triggers.keep_typing = true;
                return focus_new(id);
            }
        }
        (TriggersField::Name | TriggersField::Fire(_), _) => return settle(app),
    }
    Task::none()
}

/// Add the rows `text` fills (one per line, a brace group making one per value) at the end, as
/// one step. A refusal reads in the status bar, and outlines `draft` when the text is its own.
fn add(app: &mut App, id: DeviceId, text: &str, draft: Option<DraftKey>) -> bool {
    let messages = match fill_messages(text) {
        Ok(messages) => messages,
        Err(error) => {
            refuse(app, draft, error.0);
            return false;
        }
    };
    let rows = messages.into_iter().map(NewTriggerRow::message).collect();
    let edit = TriggersEdit::Add { before: None, rows };
    match draft {
        Some(_) => run(app, id, edit, draft, "Message"),
        None => {
            let command = Command::Edit(ProjectEdit::EditTriggers { device: id, edit });
            crate::edit_actions::run_edit_said(app, command, "Message")
        }
    }
}

/// Cmd+V in the new-row field. The field pastes the clipboard itself, as one line with its
/// line breaks dropped; this reads the clipboard too, so `paste` can fill from its lines. A
/// selected row's field takes a paste of several lines as its own lines (`block_lines::pasted`).
///
/// Only while the field holds the keyboard: a focused field takes the key (`ignored` is false)
/// and its own paste has just made it the pending field. The click outline outlasts the
/// keyboard (Return and Escape leave it), so it doesn't say where the paste went.
pub(crate) fn paste_key(
    app: &App,
    key: &iced::keyboard::Key,
    modifiers: iced::keyboard::Modifiers,
    ignored: bool,
) -> Option<Task<Message>> {
    let paste = modifiers.command()
        && !modifiers.alt()
        && !modifiers.shift()
        && matches!(key.as_ref(), iced::keyboard::Key::Character("v" | "V"));
    let draft = app.pending_field?;
    let DraftKey::Triggers(id, TriggersField::Message) = draft else {
        return None;
    };
    if !paste || ignored || selected(app, id).is_some() {
        return None;
    }
    Some(iced::clipboard::read().map(move |text| msg(Action::Paste(draft, text))))
}

/// A paste of several lines into the new-row field makes a row of each, at the end, as one step,
/// and takes back the one line the field made of them. A paste of one line is the field's own.
fn paste(app: &mut App, draft: DraftKey, text: &str) -> Task<Message> {
    let DraftKey::Triggers(id, TriggersField::Message) = draft else {
        return Task::none();
    };
    if text.lines().filter(|line| !line.trim().is_empty()).count() < 2 {
        return Task::none();
    }
    let joined: String = text.chars().filter(|c| !c.is_control()).collect();
    if let Some(value) = app.drafts.values.get(&draft) {
        match value.replacen(&joined, "", 1) {
            kept if kept.is_empty() => app.drafts.forget(draft),
            kept => {
                app.drafts.values.insert(draft, kept);
            }
        }
    }
    if add(app, id, text, None) {
        return focus_new(id);
    }
    Task::none()
}

/// Whether the Enter that follows a submit leaves the keyboard where it is: once, after Return
/// added a row.
pub(crate) fn keeps_typing(app: &mut App) -> bool {
    std::mem::take(&mut app.device_chain.triggers.keep_typing)
}

/// What fires a row besides its button and the clip: the sources mapped to the row itself, in
/// the mapping list's order, then the note of each range over the list that reaches it now.
pub(crate) fn sources(
    project: &Project,
    track: TrackId,
    row: &EntryKey,
    device: DeviceId,
) -> Vec<Source> {
    let control = ControlRef::Event {
        track,
        event: EventRef {
            device,
            key: row.clone(),
        },
    };
    let at = project
        .track(track)
        .and_then(|owner| owner.device(device))
        .and_then(Device::triggers)
        .and_then(|list| list.position(row));
    let own = project
        .mappings
        .iter()
        .filter(|m| m.control == control)
        .map(|m| m.source.clone());
    // The note `at` rows above the range's own, if the resolver agrees it fires this row.
    let ranged = project.mappings.iter().filter_map(|m| {
        let Source::Midi(MidiSource {
            channel,
            message: MidiMessage::Note(first),
        }) = m.source
        else {
            return None;
        };
        let note = u8::try_from(usize::from(first) + at?).ok()?;
        let played = MidiSource {
            channel,
            message: MidiMessage::Note(note),
        };
        (m.list_row(project, &played).as_ref() == Some(&control)).then_some(Source::Midi(played))
    });
    own.chain(ranged).collect()
}

/// The notes a range over `device` covers now, as the strip and the mapping list write them:
/// `Notes C1–D#6`, `Note C1` for one row, or `Notes from C1` while the list is empty.
pub(crate) fn range_text(project: &Project, track: TrackId, device: DeviceId) -> Option<String> {
    let control = ControlRef::EventList { track, device };
    let mapping = project.mappings.iter().find(|m| m.control == control)?;
    let (first, last) = mapping.list_notes(project)?;
    Some(crate::map_mode::labels::note_range(first, last))
}

/// The Note column: the first note, key or CC mapped to the row (`C1`, `Key b`, `CC5`).
pub(crate) fn readout(source: &Source) -> String {
    match source {
        Source::Midi(midi) if matches!(midi.message, MidiMessage::Note(_)) => {
            crate::map_mode::labels::short(source)
        }
        Source::Key(_) => crate::map_mode::labels::control_cell(source),
        Source::Midi(_) => crate::map_mode::labels::short(source),
    }
}

/// What a row reads where it has one line of room: its name, else its message, a block's
/// first line that isn't a comment and the count of the others (`/cue/go 1  +2`).
pub(crate) fn row_label(row: &TriggerRow) -> String {
    if row.name.is_empty() {
        crate::block_lines::compact_text(&row.block)
    } else {
        row.name.clone()
    }
}

/// The count in the strip.
pub(crate) fn count(rows: usize) -> String {
    match rows {
        1 => "1 trigger".to_owned(),
        n => format!("{n} triggers"),
    }
}

pub(super) fn view<'a>(app: &'a App, device: &'a Device, location: View) -> Element<'a, Message> {
    let (Some(list), Some((track, _))) = (device.triggers(), app.project().device(device.id))
    else {
        return Space::new().into();
    };
    let track = track.id;
    let on = super::shown_on(app, device);
    let strip = strip(app, device, list, track, on, location);
    let body = table(app, device, list, track, on, location);
    container(device_layout::cell_with(
        app.theme,
        strip,
        cell_width(device),
        Length::Fill,
        Some(body),
        false,
    ))
    .padding(detail::DEVICE_BODY_INSET)
    .height(Length::Fill)
    .into()
}

/// The title strip: the count, and while expanded the device Path.
fn strip<'a>(
    app: &'a App,
    device: &'a Device,
    list: &'a TriggersDevice,
    track: TrackId,
    on: bool,
    location: View,
) -> Element<'a, Message> {
    let title = device_layout::title_text(app.theme, count(list.entries.len()), on)
        .wrapping(text::Wrapping::None);
    let title = title.info(Id::TriggersList, Message::Info);
    let mut strip = row![title].spacing(detail::CONTROL_GAP * 2.0);
    if device.expanded {
        let draft = key(device.id, TriggersField::Path);
        let value = app
            .drafts
            .values
            .get(&draft)
            .cloned()
            .unwrap_or_else(|| list.path.as_str().to_owned());
        let path = app.controls().path(
            Control::new(
                ControlId::field(location, draft),
                Id::TriggersPath,
                PathField {
                    placeholder: "",
                    prefix: Prefix::of(app.project(), track, PathLevel::Under, false),
                    absolute: None,
                    subject: Subject::DevicePath(track, device.id),
                },
            )
            .role(SizeRole::Fixed {
                width: detail::TRIGGERS_PATH_WIDTH,
                height: detail::DEVICE_STRIP_CONTROL_HEIGHT,
            })
            .invalid(app.drafts.errors.contains_key(&draft)),
            &value,
            move |v| msg(Action::Draft(draft, v)),
            msg(Action::Submit(draft)),
            Message::Edit(EditMessage::FocusField(draft)),
            None,
        );
        strip = strip.push(
            row![
                device_layout::title_text(app.theme, "Path".into(), on),
                path
            ]
            .spacing(detail::CONTROL_GAP)
            .align_y(iced::Alignment::Center),
        );
    }
    // The notes a range over the list reaches, at the strip's right.
    if let Some(range) = range_text(app.project(), track, device.id) {
        strip = strip
            .push(Space::new().width(Length::Fill))
            .push(device_layout::title_text(app.theme, range, on).wrapping(text::Wrapping::None));
    }
    let strip = container(
        strip
            .align_y(iced::Alignment::Center)
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .padding(iced::Padding::ZERO.right(detail::DEVICE_CELL_PADDING))
    .width(Length::Fill)
    .height(Length::Fill)
    .clip(true);
    // In MIDI Map Mode the strip stands for the list as a whole: click it, press the pad for the
    // first row, and the notes above it fire the rows below. Keys have no range, so Key Map Mode
    // leaves it dark.
    let mut identity = crate::control::help::Identity::new(Id::TriggersList);
    identity.drives =
        (app.map_mode.mode == crate::map_mode::Mode::Midi).then_some(ControlRef::EventList {
            track,
            device: device.id,
        });
    crate::control::help::widget_with(strip, identity, None, Message::Info)
}

/// The heading and the rows, scrolling under it; expanded, the new-row line ends them.
fn table<'a>(
    app: &'a App,
    device: &'a Device,
    list: &'a TriggersDevice,
    track: TrackId,
    on: bool,
    location: View,
) -> Element<'a, Message> {
    let number = Length::Fixed(detail::TRIGGERS_NUMBER_WIDTH);
    let name = Length::Fixed(detail::TRIGGERS_NAME_WIDTH);
    let note = Length::Fixed(detail::TRIGGERS_NOTE_WIDTH);
    let mut heads = vec![("#", number, true)];
    if device.expanded {
        heads.push(("Name", name, false));
    }
    heads.extend([("Message", Length::Fill, false), ("Note", note, true)]);
    let chosen = selected(app, device.id);
    let drag = app
        .device_chain
        .entry_drag
        .as_ref()
        .filter(|drag| drag.device == device.id && drag.moved && device.expanded);
    let mut dragged_title = None;
    let mut lines: Vec<Element<'a, Message>> = list
        .entries
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let line = line(
                app,
                device,
                (track, index, row),
                chosen.as_ref() == Some(&row.key),
                on,
                location,
            );
            if !device.expanded {
                return line;
            }
            let slot = drag.map(|drag| {
                if drag.key == row.key {
                    dragged_title = Some(row_label(row));
                }
                let at = drag.over.as_ref().filter(|l| l.beside == row.key);
                SlotDrag {
                    accepts: drag.key != row.key,
                    dragged: drag.key == row.key,
                    line: at.map(|l| l.after),
                    moves: at.is_some_and(|l| destination(list, &drag.key, l).is_some()),
                    landing: drag.over.is_some(),
                }
            });
            reorder::slot(line, row.key.clone(), slot, app.theme, messages())
        })
        .collect();
    if device.expanded {
        lines.push(new_line(app, device, chosen.is_some(), on, location));
    }
    let body = scrolled_rows(lines, heading(app, heads), Some(scroll_id(device.id)));
    if !device.expanded {
        return body;
    }
    let region = app
        .device_chain
        .entry_drag
        .as_ref()
        .filter(|drag| drag.device == device.id)
        .map(|drag| (dragged_title.filter(|_| drag.moved), drag.over.is_some()));
    reorder::region(body, region, app.theme, messages())
}

fn messages() -> reorder::Messages {
    reorder::Messages {
        over: |landing| msg(Action::ReorderOver(landing)),
        drop: msg(Action::ReorderDrop),
        cancel: msg(Action::ReorderCancel),
        gap: detail::DEVICE_ROW_GAP,
    }
}

/// One row: its number (the fire button), its name and message (typed in place when it is the
/// selected row), and the note or key mapped to it.
fn line<'a>(
    app: &'a App,
    device: &'a Device,
    (track, index, row): (TrackId, usize, &'a TriggerRow),
    chosen: bool,
    on: bool,
    location: View,
) -> Element<'a, Message> {
    let id = device.id;
    let event = EventRef {
        device: id,
        key: row.key.clone(),
    };
    let ink = if on {
        app.theme.control_foreground
    } else {
        app.theme.text_disabled
    };
    let subject = Subject::Trigger(track, event.clone());
    let fire = crate::control::widgets::Controls::new(app.theme, &app.control_focus)
        .about(&subject)
        .canvas(
            Control::new(
                ControlId::field_action(location, key(id, TriggersField::Fire(index)), "fire"),
                Id::TriggersFire,
                control::Bang {
                    active: on,
                    label: Some((index + 1).to_string()),
                },
            )
            .drives(ControlRef::Event {
                track,
                event: event.clone(),
            })
            .lit(
                app.event_feedback
                    .lit(track, &event, std::time::Instant::now()),
            )
            .role(SizeRole::Fixed {
                width: detail::TRIGGERS_NUMBER_WIDTH,
                height: detail::DEVICE_LABEL_ROW,
            }),
            Some(msg(Action::Fire(id, row.key.clone()))),
        );
    let note = sources(app.project(), track, &row.key, id)
        .first()
        .map(readout)
        .unwrap_or_default();
    let note = column_text(note, ink, Length::Fixed(detail::TRIGGERS_NOTE_WIDTH), true);
    let middle: Element<'a, Message> = if chosen {
        row![
            field(app, id, TriggersField::Name, &row.name, location, &subject)
                .width(detail::TRIGGERS_NAME_WIDTH),
            container(message_stack(app, id, row, location, &subject)).width(Length::Fill),
        ]
        .spacing(detail::CONTROL_GAP)
        .into()
    } else {
        let selected_ink = crate::control::theme::ink(app.theme.selection_background);
        let text_ink = if chosen { selected_ink } else { ink };
        let words: Element<'a, Message> = if device.expanded {
            row![
                column_text(
                    row.name.clone(),
                    text_ink,
                    Length::Fixed(detail::TRIGGERS_NAME_WIDTH),
                    false
                ),
                column_text(
                    crate::block_lines::compact_text(&row.block),
                    text_ink,
                    Length::Fill,
                    false,
                ),
            ]
            .spacing(detail::CONTROL_GAP)
            .into()
        } else {
            column_text(row_label(row), text_ink, Length::Fill, false)
        };
        let words = words.info_about(Id::TriggersRow, subject.clone(), Message::Info);
        if device.expanded {
            mouse_area(words)
                .on_press(msg(Action::Grab(id, row.key.clone())))
                .into()
        } else {
            words
        }
    };
    // The selected row grows a line for each further line of its block; the number and the
    // note stay by its first.
    row![fire, container(middle).width(Length::Fill), note]
        .spacing(detail::CONTROL_GAP)
        .align_y(iced::Alignment::Start)
        .height(row_height(lines_shown(app, id, row, chosen)))
        .into()
}

/// How many lines row `row` shows: the selected row its stack's, every other row one.
fn lines_shown(app: &App, id: DeviceId, row: &TriggerRow, chosen: bool) -> usize {
    if !chosen {
        return 1;
    }
    crate::block_lines::lines(&stack_text(app, id, row)).len()
}

/// A row's height for `lines` lines.
fn row_height(lines: usize) -> f32 {
    let lines = lines.max(1) as f32;
    lines * detail::DEVICE_LABEL_ROW + (lines - 1.0) * detail::BLOCK_LINE_GAP
}

/// The selected row's message stack text: its draft, else its block's lines.
fn stack_text(app: &App, id: DeviceId, row: &TriggerRow) -> String {
    app.drafts
        .values
        .get(&key(id, TriggersField::Message))
        .cloned()
        .unwrap_or_else(|| crate::block_lines::text(&row.block))
}

/// The selected row's message, typed in place as a stack of line fields (`block_lines`): one
/// field for one line, a line each for a block, the field one control round them all.
fn message_stack<'a>(
    app: &'a App,
    id: DeviceId,
    row: &TriggerRow,
    location: View,
    subject: &Subject,
) -> Element<'a, Message> {
    let draft = key(id, TriggersField::Message);
    let value = stack_text(app, id, row);
    let error = app.drafts.errors.get(&draft).map(String::as_str);
    let controls = crate::control::widgets::Controls::new(app.theme, &app.control_focus);
    let lines = crate::block_lines::lines(&value);
    let stacked = lines.len() > 1;
    let control_id = ControlId::field(location, draft);
    let faces = lines
        .iter()
        .enumerate()
        .map(|(at, line)| {
            let whole = value.clone();
            let line_subject = if stacked {
                Subject::BlockLine(Box::new(subject.clone()), at)
            } else {
                subject.clone()
            };
            controls.about(&line_subject).text_line(
                Control::new(
                    control_id,
                    Id::TriggersMessage,
                    TextKind {
                        placeholder: if at == 0 { "/path" } else { "" }.into(),
                    },
                )
                .role(SizeRole::Row {
                    height: detail::DEVICE_LABEL_ROW,
                })
                .input_id(Some(crate::block_lines::input_id(draft, at)))
                .invalid(crate::block_lines::refuses(error, at)),
                line,
                move |typed| {
                    msg(Action::Draft(
                        draft,
                        crate::block_lines::replaced(&whole, at, &typed),
                    ))
                },
                msg(Action::Submit(draft)),
                crate::block_lines::keys(&value, at, move |text, line| {
                    msg(Action::Lines(draft, text, line))
                }),
            )
        })
        .collect();
    controls.stack(control_id, true, error.is_some(), faces)
}

/// A field typed in place: its draft, else `stored`.
fn field<'a>(
    app: &'a App,
    id: DeviceId,
    field: TriggersField,
    stored: &str,
    location: View,
    subject: &Subject,
) -> container::Container<'a, Message> {
    let draft = key(id, field);
    let value = app
        .drafts
        .values
        .get(&draft)
        .cloned()
        .unwrap_or_else(|| stored.to_owned());
    let (help, placeholder) = match field {
        TriggersField::Name => (Id::TriggersName, "Name"),
        _ => (Id::TriggersMessage, "/path"),
    };
    let input = crate::control::widgets::Controls::new(app.theme, &app.control_focus)
        .about(subject)
        .text(
            Control::new(
                ControlId::field(location, draft),
                help,
                TextKind {
                    placeholder: placeholder.into(),
                },
            )
            .role(SizeRole::Row {
                height: detail::DEVICE_LABEL_ROW,
            })
            .invalid(app.drafts.errors.contains_key(&draft)),
            &value,
            move |v| msg(Action::Draft(draft, v)),
            msg(Action::Submit(draft)),
        );
    container(input)
}

/// The last line while expanded: with no row selected, the field a new message is typed in;
/// with one selected, a dim prompt that a press turns into that field.
fn new_line<'a>(
    app: &'a App,
    device: &'a Device,
    chosen: bool,
    on: bool,
    location: View,
) -> Element<'a, Message> {
    let id = device.id;
    let gap = Space::new()
        .width(detail::TRIGGERS_NUMBER_WIDTH + detail::CONTROL_GAP + detail::TRIGGERS_NAME_WIDTH);
    let middle: Element<'a, Message> = if chosen {
        let prompt = column_text(
            "Type a message, Return".into(),
            app.theme.text_disabled,
            Length::Fill,
            false,
        );
        mouse_area(prompt.info(Id::TriggersNew, Message::Info))
            .on_press(msg(Action::New(id)))
            .into()
    } else {
        let draft = key(id, TriggersField::Message);
        let value = app.drafts.values.get(&draft).cloned().unwrap_or_default();
        app.controls().text(
            Control::new(
                ControlId::field(location, draft),
                Id::TriggersNew,
                TextKind {
                    placeholder: "Type a message, Return".into(),
                },
            )
            .role(SizeRole::Row {
                height: detail::DEVICE_LABEL_ROW,
            })
            .enabled(true)
            .inactive(!on)
            .invalid(app.drafts.errors.contains_key(&draft)),
            &value,
            move |v| msg(Action::Draft(draft, v)),
            msg(Action::Submit(draft)),
        )
    };
    row![
        gap,
        container(middle).width(Length::Fill),
        Space::new().width(detail::TRIGGERS_NOTE_WIDTH)
    ]
    .spacing(detail::CONTROL_GAP)
    .align_y(iced::Alignment::Center)
    .height(detail::DEVICE_LABEL_ROW)
    .into()
}

#[cfg(test)]
mod tests;
