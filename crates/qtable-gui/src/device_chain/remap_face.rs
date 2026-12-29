//! The Remap's face (designed 2026-12-29): a line for each number it remaps, with the number that came in,
//! where that stands in its In range, and the number it left as. Open, a rail holds what it acts on and
//! what becomes of a number outside its range, and a panel the numbers of each row, level with the row's
//! line on the face.
//!
//! **What it shows is what passed.** The engine keeps what reaches the device (`Engine::passing`), and the
//! face works out what left with the arithmetic the scheduler's stage uses (`qtable_engine::remap`), once for
//! each message and each edit (`State`). A lane that moves a bound changes nothing here until the next
//! message, since nothing is sent before.
//!
//! **A hand and a knob move an Out bound within what was typed; typing sets it anew**
//! (`RemapRow::out_span`). A number box commits a drag, an arrow and a double-click as they happen
//! (`Message::CommitNumber`), and typing on Return or when the field is left, which tells them apart
//! (`nudged`, `submit`).
use crate::app::App;
use crate::context_menu::{Entry, MenuTarget};
use crate::control::pick_field::Passing as Offered;
use crate::drafts::{DraftKey, RemapBox, RemapField};
use crate::info::Id;
use crate::messages::Message;
use qtable_engine::edit::{PickedNumber, ProjectEdit, RemapEdit};
use qtable_engine::engine::Command;
use qtable_engine::model::{
    DeviceId, DeviceKind, DeviceRef, FieldKey, FieldRef, ParameterKey, ParameterRef, PathVariable,
    Pick, Project, RangeEnd, RemapDevice, RemapNumber, RemapOutside, RemapRow, RemapType,
    TARGET_PATH, TrackId, VariableValues,
};
use qtable_engine::remap::{Now, Remapper};
use qtable_engine::sent::{OscMessage, OscType, Passing};
use std::collections::HashMap;

mod readout;
mod source;
mod view;
pub(super) use view::{view, width};

#[cfg(test)]
mod tests;

/// The most addresses the Messages field lists.
const OFFERED: usize = 64;

/// What each Remap of the shown track last met.
#[derive(Default)]
pub(crate) struct State {
    feeds: HashMap<DeviceId, Feed>,
}

#[derive(Default)]
struct Feed {
    /// Every address that reached the device, the newest first.
    passing: Vec<Passing>,
    /// The newest of them as the Messages field lists them, while the device is open.
    offered: Vec<Offered>,
    last: Option<Last>,
}

/// The last message the device picked.
#[derive(Clone, Debug, PartialEq)]
struct Last {
    came: Passing,
    /// As it left, all its numbers still in one: the foot says which went to addresses of their own.
    left: OscMessage,
    /// The settings it left by.
    by: RemapDevice,
}

#[derive(Debug, Clone)]
pub(crate) enum Action {
    Draft(DraftKey, String),
    Submit(DraftKey),
    /// An address of the Messages field's list.
    Choose(DeviceId, String),
    Outside(DeviceId, RemapOutside),
    As(DeviceId, u8, RemapType),
    /// A double-click on a number a lane may move.
    Reset(DeviceId, u8, RemapNumber),
    Add(DeviceId),
    /// A right click on a row, known by its argument.
    Menu(DeviceId, u8),
    Remove(DeviceId, u8),
}

pub(super) fn msg(action: Action) -> Message {
    Message::Device(super::Action::Remap(action))
}

/// The device's track and settings, while it is a Remap.
pub(crate) fn remap_of(project: &Project, device: DeviceId) -> Option<(TrackId, &RemapDevice)> {
    let (track, device) = project.device(device)?;
    match &device.kind {
        DeviceKind::Remap(remap) => Some((track.id, remap)),
        _ => None,
    }
}

/// Whether every number passes `row` as it came: nobody has set its range, and no clip has a lane on it.
fn is_open(project: &Project, device: DeviceId, row: &RemapRow) -> bool {
    let held = project.device(device);
    held.is_some_and(|(track, _)| row.is_open(track, device))
}

/// The reference the seam knows a row's number by.
fn reference(track: TrackId, device: DeviceId, row: &RemapRow, number: RemapNumber) -> FieldRef {
    FieldRef {
        parameter: ParameterRef {
            track,
            device: DeviceRef::Chain(device),
            key: row.parameter_key(),
        },
        field: FieldKey(number.key().into()),
    }
}

/// A row's number as it stands: a lane's or a hand's while one has it, else the stored one.
fn shown(app: &App, track: TrackId, device: DeviceId, row: &RemapRow, number: RemapNumber) -> f64 {
    crate::parameter_gesture::shown_value(app, &reference(track, device, row, number))
        .unwrap_or_else(|| row.number(number))
}

/// The settings as a message that passes now finds them.
struct Shown<'a> {
    app: &'a App,
    track: TrackId,
    device: DeviceId,
}

impl Now for Shown<'_> {
    fn row(&mut self, row: &RemapRow) -> Option<[f64; 3]> {
        let numbers = |number| shown(self.app, self.track, self.device, row, number);
        (!is_open(self.app.project(), self.device, row)).then(|| RemapNumber::ALL.map(numbers))
    }

    fn step(&mut self, variable: &PathVariable) -> u32 {
        let field = FieldRef {
            parameter: ParameterRef {
                track: self.track,
                device: DeviceRef::Chain(self.device),
                key: ParameterKey(TARGET_PATH.into()),
            },
            field: variable.field_key(),
        };
        let value = crate::parameter_gesture::shown_value(self.app, &field);
        let value = value.unwrap_or_else(|| variable.control_number());
        variable.values.quantised_step(value)
    }
}

// ---- what passes ----

/// On the GUI's tick: read what reached each Remap of the shown track, while it is on. One that is off
/// keeps its last view, dimmed.
pub(crate) fn poll(app: &mut App) {
    let shown = super::shown_track(app).and_then(|id| app.project().track(id));
    let remaps: Vec<_> = shown.map_or_else(Vec::new, |track| {
        let devices = track.devices.iter();
        let on = devices.filter(|d| matches!(d.kind, DeviceKind::Remap(_)));
        on.filter(|device| super::shown_on(app, device))
            .map(|device| (device.id, device.expanded))
            .collect()
    });
    for (device, open) in remaps {
        let passing = app.engine.passing(device);
        take(app, device, passing, open);
    }
}

/// Test only: have `passing` reach `device`.
#[cfg(test)]
pub(crate) fn pass(app: &mut App, device: DeviceId, passing: Vec<Passing>) {
    take(app, device, passing, true);
}

/// Take in what has passed `device`.
fn take(app: &mut App, device: DeviceId, passing: Vec<Passing>, open: bool) {
    let Some((track, remap)) = remap_of(app.project(), device) else {
        return;
    };
    let before = app.device_chain.remap.feeds.get(&device);
    let last = Remapper::of(remap).and_then(|remapper| {
        let came = passing.iter().find(|p| remapper.picks(&p.address))?;
        // One message leaves once: a bound that a lane moves since then doesn't change what was sent.
        let known = before.and_then(|feed| feed.last.as_ref());
        if let Some(known) = known.filter(|last| last.came == *came && last.by == *remap) {
            return Some(known.clone());
        }
        let mut left = OscMessage {
            addr: came.address.clone(),
            args: came.args.clone(),
        };
        remapper.change(&mut left, &mut Shown { app, track, device });
        Some(Last {
            came: came.clone(),
            left,
            by: remap.clone(),
        })
    });
    let offered = passing.iter().take(if open { OFFERED } else { 0 });
    let offered = offered.map(|p| Offered {
        address: p.address.clone(),
        arguments: super::monitor_face::args_text(&p.args),
    });
    let feed = Feed {
        offered: offered.collect(),
        last,
        passing,
    };
    app.device_chain.remap.feeds.insert(device, feed);
}

impl State {
    fn last(&self, device: DeviceId) -> Option<&Last> {
        self.feeds.get(&device)?.last.as_ref()
    }

    /// The newest message that passed of those `path` picks.
    fn newest(&self, device: DeviceId, path: &str) -> Option<&Passing> {
        let pick = Pick::parse(path).ok()?;
        let mut passing = self.feeds.get(&device)?.passing.iter();
        passing.find(|p| pick.picks(&p.address))
    }

    fn offered(&self, device: DeviceId) -> &[Offered] {
        self.feeds.get(&device).map_or(&[], |feed| &feed.offered)
    }

    /// How many of the addresses that passed `path` picks; None while it is no path.
    fn picked(&self, device: DeviceId, path: &str) -> Option<usize> {
        let pick = Pick::parse(&Pick::tidy(path)).ok()?;
        let feed = self.feeds.get(&device);
        let passing = feed.map_or(&[][..], |feed| &feed.passing);
        Some(passing.iter().filter(|p| pick.picks(&p.address)).count())
    }
}

// ---- edits ----

fn edit(edit: RemapEdit, device: DeviceId) -> Command {
    Command::Edit(ProjectEdit::EditRemap { device, edit })
}

pub(crate) fn update(app: &mut App, action: Action) {
    match action {
        Action::Draft(key, text) => {
            app.drafts.values.insert(key, text);
            app.drafts.errors.remove(&key);
        }
        Action::Submit(key) => submit(app, key),
        Action::Choose(device, address) => {
            choose(app, device);
            let messages = DraftKey::Remap(device, RemapField::Messages);
            app.drafts.forget(messages);
            let only_address = remap_of(app.project(), device)
                .is_some_and(|(_, remap)| remap.rows.is_empty() && !remap.send_as.is_empty());
            if only_address {
                let set = edit(RemapEdit::SetMessages(address), device);
                crate::edit_actions::run_edit_report(app, set, Some(messages));
            } else {
                pick(app, device, address, messages);
            }
        }
        Action::Outside(device, outside) => {
            choose(app, device);
            crate::edit_actions::run_edit(app, edit(RemapEdit::SetOutside(outside), device));
        }
        Action::As(device, argument, as_type) => {
            choose(app, device);
            change_row(app, device, argument, None, |row| row.as_type = as_type);
        }
        Action::Reset(device, argument, number) => {
            choose(app, device);
            let row = remap_of(app.project(), device).and_then(|(_, remap)| remap.row(argument));
            if let Some(default) = row.map(|row| row.spec(number).default) {
                app.drafts.forget(moved(device, argument, number));
                set(app, device, argument, number, default);
            }
        }
        Action::Add(device) => {
            choose(app, device);
            let next = remap_of(app.project(), device).and_then(|(_, r)| r.next_argument());
            let Some(argument) = next else { return };
            // Unnamed, so that it can be given another argument.
            let number = PickedNumber {
                name: String::new(),
                ..came_for(app, device, argument)
            };
            crate::edit_actions::run_edit(app, edit(RemapEdit::AddRow(number), device));
        }
        Action::Menu(device, argument) => {
            choose(app, device);
            super::entry_menu::open(app, MenuTarget::RemapRow(device, argument));
        }
        Action::Remove(device, argument) => {
            app.close_overlay();
            crate::edit_actions::run_edit(app, edit(RemapEdit::RemoveRow { argument }, device));
        }
    }
}

/// The device is the one selected, as a click on its face makes it.
pub(crate) fn choose(app: &mut App, device: DeviceId) {
    app.selection.devices = vec![device];
    app.selection.device_anchor = Some(device);
    crate::detail_switch::focus(app, crate::detail_switch::View::Devices);
}

/// Delete for the row that takes `argument`; none once it has gone.
pub(crate) fn menu_rows(app: &App, device: DeviceId, argument: u8) -> Vec<Entry> {
    let row = remap_of(app.project(), device).and_then(|(_, remap)| remap.row(argument));
    let delete = || {
        let remove = msg(Action::Remove(device, argument));
        crate::context_menu::command("Delete", "", remove, Id::DeleteRemapRow, true)
    };
    row.map(|_| delete()).into_iter().collect()
}

/// Act on the messages to `path`, with a row for each number of the newest that it picks. Where none has
/// passed, one row for the first argument.
fn pick(app: &mut App, device: DeviceId, path: String, draft: DraftKey) {
    let numbers = match app.device_chain.remap.newest(device, &path) {
        Some(newest) => source::numbers(app.project(), newest),
        None => vec![source::unknown(1)],
    };
    let messages = path;
    let pick = edit(RemapEdit::Pick { messages, numbers }, device);
    crate::edit_actions::run_edit_report(app, pick, Some(draft));
}

/// What the newest message it picks says of `argument`.
fn came_for(app: &App, device: DeviceId, argument: u8) -> PickedNumber {
    let project = app.project();
    let messages = remap_of(project, device).map(|(_, remap)| &*remap.messages);
    let newest = messages.and_then(|path| app.device_chain.remap.newest(device, path));
    let numbers = newest.map_or_else(Vec::new, |newest| source::numbers(project, newest));
    let mut numbers = numbers.into_iter();
    let found = numbers.find(|number| number.argument == argument);
    found.unwrap_or_else(|| source::unknown(argument))
}

fn change_row(
    app: &mut App,
    device: DeviceId,
    argument: u8,
    draft: Option<DraftKey>,
    change: impl FnOnce(&mut RemapRow),
) -> bool {
    let row = remap_of(app.project(), device).and_then(|(_, remap)| remap.row(argument));
    let Some(mut row) = row.cloned() else {
        return false;
    };
    change(&mut row);
    let set = edit(RemapEdit::SetRow { argument, row }, device);
    crate::edit_actions::run_edit_report(app, set, draft).is_some()
}

/// The key of the box of a number that a lane may move.
fn moved(device: DeviceId, argument: u8, number: RemapNumber) -> DraftKey {
    DraftKey::Remap(
        device,
        RemapField::Number(argument, RemapBox::Moved(number)),
    )
}

/// Move a row's number as a hand on any automated control does: within its range, and taking it from a
/// lane that plays.
fn set(app: &mut App, device: DeviceId, argument: u8, number: RemapNumber, value: f64) {
    let Some((track, remap)) = remap_of(app.project(), device) else {
        return;
    };
    let Some(row) = remap.row(argument) else {
        return;
    };
    let field = reference(track, device, row, number);
    if crate::parameter_gesture::release(app, &field, value).is_some() {
        let values = vec![(field.field, value)];
        let target = field.parameter;
        let set = ProjectEdit::SetParameter { target, values };
        crate::edit_actions::run_edit(app, Command::Edit(set));
    }
}

/// One step of a drag, an arrow or a reset on a number box, if the box it is on holds a number that a lane
/// may move. Its text is then no typing, and is not left for `submit`.
pub(crate) fn nudged(app: &mut App) -> bool {
    let Some(key @ DraftKey::Remap(device, RemapField::Number(argument, RemapBox::Moved(number)))) =
        app.pending_field
    else {
        return false;
    };
    let row = remap_of(app.project(), device).and_then(|(_, remap)| remap.row(argument));
    let text = app.drafts.values.get(&key);
    let value = row
        .zip(text)
        .map(|(row, text)| row.spec(number).parse_to_nearest(text));
    let Some(Ok(value)) = value else {
        return false;
    };
    app.pending_field = None;
    app.drafts.forget(key);
    set(app, device, argument, number, value);
    true
}

/// What the status bar calls a number box whose refused text is given up.
pub(crate) fn number_box_name(field: RemapField) -> Option<String> {
    let RemapField::Number(_, field) = field else {
        return None;
    };
    Some(box_name(field).to_owned())
}

fn box_name(field: RemapBox) -> &'static str {
    match field {
        RemapBox::Argument => "Number",
        RemapBox::InStart => "In Start",
        RemapBox::InEnd => "In End",
        RemapBox::Moved(number) => number.label(),
    }
}

/// A bound as it is typed: past the farthest it may go, it goes that far.
fn bound(text: &str) -> Result<f64, String> {
    let number = text.trim().parse::<f64>().ok().filter(|n| n.is_finite());
    let number = number.ok_or("Enter a number")?;
    Ok(number.clamp(-RemapRow::MAX_BOUND, RemapRow::MAX_BOUND))
}

/// Lands a field's text as one edit. A refused one stays for correction.
pub(crate) fn submit(app: &mut App, key: DraftKey) {
    let DraftKey::Remap(device, field) = key else {
        return;
    };
    let Some(text) = app.drafts.values.get(&key).cloned() else {
        return;
    };
    let (argument, number) = match field {
        RemapField::Messages => return submit_messages(app, device, key, &text),
        RemapField::SendAs => {
            let send_as = edit(RemapEdit::SetSendAs(text), device);
            crate::edit_actions::run_edit_report(app, send_as, Some(key));
            return;
        }
        RemapField::Values => {
            match VariableValues::parse(&text) {
                Ok(values) => {
                    let values = edit(RemapEdit::SetVariableValues(values), device);
                    crate::edit_actions::run_edit_report(app, values, Some(key));
                }
                Err(error) => {
                    app.status.show_error(error.0.clone());
                    app.drafts.errors.insert(key, error.0);
                }
            }
            return;
        }
        RemapField::Address(argument) => {
            let address = RemapRow::tidy_address(&text);
            change_row(app, device, argument, Some(key), |row| {
                row.address = address
            });
            return;
        }
        RemapField::Number(argument, number) => (argument, number),
    };
    if text.trim().is_empty() {
        // An empty number box puts the stored value back, with no error.
        app.drafts.forget(key);
        return;
    }
    if let Err(error) = submit_number(app, (device, argument, number), key, &text) {
        app.status.show_error(error.clone());
        app.drafts.errors.insert(key, error);
    }
}

fn submit_messages(app: &mut App, device: DeviceId, key: DraftKey, text: &str) {
    let path = Pick::tidy(text);
    let Some((_, remap)) = remap_of(app.project(), device) else {
        return;
    };
    // The first pick makes the rows, as a choice from the list does. Later ones keep them. A Remap that
    // only sends to another address needs none.
    if remap.rows.is_empty() && remap.send_as.is_empty() && !path.is_empty() {
        return pick(app, device, path, key);
    }
    let set = edit(RemapEdit::SetMessages(path), device);
    crate::edit_actions::run_edit_report(app, set, Some(key));
}

fn submit_number(
    app: &mut App,
    (device, argument, field): (DeviceId, u8, RemapBox),
    key: DraftKey,
    text: &str,
) -> Result<(), String> {
    let draft = Some(key);
    match field {
        RemapBox::Argument => {
            let number = text.trim().parse::<u8>().ok().filter(|n| *n > 0);
            let number = number.ok_or("Enter a whole number from 1 to 255")?;
            let came = came_for(app, device, number);
            let held = app.project().device(device);
            let laned = held.is_some_and(|(track, _)| {
                track.has_lane(device, &RemapRow::new(argument).parameter_key())
            });
            change_row(app, device, argument, draft, |row| {
                row.argument = number;
                // A range that was filled in for one number says nothing of another.
                if row.untouched() && !laned {
                    row.begin(came.range, came.came);
                }
            });
        }
        RemapBox::InStart | RemapBox::InEnd => {
            let value = bound(text)?;
            let end = match field {
                RemapBox::InEnd => RangeEnd::Max,
                _ => RangeEnd::Min,
            };
            change_row(app, device, argument, draft, |row| {
                row.type_input(end, value)
            });
        }
        RemapBox::Moved(number) => {
            let end = match number {
                RemapNumber::OutStart => RangeEnd::Min,
                RemapNumber::OutEnd => RangeEnd::Max,
                RemapNumber::Curve => {
                    let row = remap_of(app.project(), device).and_then(|(_, r)| r.row(argument));
                    let Some(row) = row else { return Ok(()) };
                    let value = row.spec(number).parse_to_nearest(text)?;
                    if row.open {
                        change_row(app, device, argument, draft, |row| row.type_curve(value));
                    }
                    app.drafts.forget(key);
                    set(app, device, argument, number, value);
                    return Ok(());
                }
            };
            let value = bound(text)?;
            let typed = |row: &mut RemapRow| row.type_bound(end, value);
            if change_row(app, device, argument, draft, typed) {
                // Typed while a lane plays, it takes the number from the lane, as a hand does.
                set(app, device, argument, number, value);
            }
        }
    }
    Ok(())
}

/// Drops what was typed in a field that has gone, and what a device that has gone last met.
pub(crate) fn reconcile(app: &mut App) {
    let project = app.engine.project();
    let feeds = &mut app.device_chain.remap.feeds;
    feeds.retain(|device, _| remap_of(project, *device).is_some());
    let held = |key: &DraftKey| match key {
        DraftKey::Remap(device, field) => {
            remap_of(project, *device).is_some_and(|(_, remap)| match field {
                RemapField::Messages | RemapField::SendAs => true,
                RemapField::Values => remap.variable.is_some(),
                RemapField::Address(argument) | RemapField::Number(argument, _) => {
                    remap.row(*argument).is_some()
                }
            })
        }
        _ => true,
    };
    app.drafts.values.retain(|key, _| held(key));
    app.drafts.errors.retain(|key, _| held(key));
}

/// What the Info View adds for an Out bound: how far a knob or a lane moves it.
pub(crate) fn span_line(project: &Project, field: &FieldRef) -> Option<String> {
    let DeviceRef::Chain(device) = field.parameter.device;
    let (_, remap) = remap_of(project, device)?;
    let row = remap.row_of(&field.parameter.key)?;
    match RemapNumber::from_key(&field.field.0)? {
        RemapNumber::OutStart | RemapNumber::OutEnd => {
            let [low, high] = row.out_span().map(|end| readout::stored(end, row.as_type));
            let moves = format!("A knob or a lane moves it from {low} to {high}.");
            Some(if is_open(project, device, row) {
                format!("{OPEN} {moves}")
            } else {
                moves
            })
        }
        RemapNumber::Curve => is_open(project, device, row).then(|| OPEN.to_owned()),
    }
}

/// What the Info View says of a number of an open row.
const OPEN: &str = "Not set yet: numbers pass as they came.";

/// Whether what the device is for is said in place of its rows: nothing in it has been chosen yet.
fn unset(remap: &RemapDevice) -> bool {
    remap.rows.is_empty() && remap.send_as.is_empty() && remap.messages.is_empty()
}

/// The number an argument holds, as the face reads it.
fn number_of(argument: Option<&OscType>) -> Option<f64> {
    argument.and_then(qtable_engine::remap::number)
}
