//! Edits to a Remap: what it picks, what becomes of a number outside its range, and its rows. A row is
//! known by the argument it takes, so its lanes and mappings follow it when that changes, and go with it
//! when it is removed. Typing an Out bound sets how far automation moves it (`RemapRow::reach`), and
//! brings the points of its envelopes inside that; a knob or a drag moves it with `SetParameter`.
use super::{EditReport, devices};
use crate::model::*;

#[derive(Clone, Debug, PartialEq)]
pub enum RemapEdit {
    /// The path of the messages it acts on, as a Messages field stores it; empty is all of them.
    SetMessages(String),
    /// A choice from what is passing: its path, and a row for each number it holds. A row that takes one of
    /// these already keeps its As, its Address, its lanes and its mappings, and where it sends the number (Out
    /// Start, Out End, Curve) if a hand or a lane has a part in that; else it begins anew (`RemapRow::begin`).
    Pick {
        messages: String,
        numbers: Vec<PickedNumber>,
    },
    SetOutside(RemapOutside),
    /// What takes the place of the picked part of the address, as typed. The variable its braces name is the
    /// one it has, renamed, or a new one; without braces it goes, with its lanes and mappings.
    SetSendAs(String),
    /// Give Send As's variable another set of values. A value outside it goes back to the first, and the points
    /// of its lanes to the nearest.
    SetVariableValues(VariableValues),
    /// A row for this number, which none takes yet, as a choice makes one.
    AddRow(PickedNumber),
    /// Replace the row that takes `argument`. The new one may take another.
    SetRow {
        argument: u8,
        row: RemapRow,
    },
    RemoveRow {
        argument: u8,
    },
}

/// A number of a message chosen for a Remap, as far as its source describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct PickedNumber {
    /// Which argument it is, counted from 1.
    pub argument: u8,
    /// Empty where the source has no name for it.
    pub name: String,
    /// The range the source declares; None where it declares none.
    pub range: Option<[f64; 2]>,
    /// The number that came; None where none has.
    pub came: Option<f64>,
}

impl PickedNumber {
    /// The row it gets, from `held`, the one that takes its argument already. `laned` is whether a clip has a
    /// lane on that one.
    fn row(self, held: Option<RemapRow>, laned: bool) -> RemapRow {
        let mut row = held.unwrap_or_else(|| RemapRow::new(self.argument));
        row.name = self.name;
        if row.untouched() && !laned {
            row.begin(self.range, self.came);
        } else if let Some([start, end]) = self.range.filter(|range| *range != row.input) {
            row.type_input(RangeEnd::Min, start);
            row.type_input(RangeEnd::Max, end);
        }
        row
    }
}

fn err(message: &str) -> ModelError {
    ModelError(message.into())
}

pub(super) fn apply(
    project: &mut Project,
    device: DeviceId,
    edit: RemapEdit,
) -> Result<EditReport, ModelError> {
    let laned: Vec<u8> = match (&edit, project.device(device)) {
        (RemapEdit::Pick { numbers, .. }, Some((track, _))) => {
            let arguments = numbers.iter().map(|picked| picked.argument);
            let laned =
                |argument: &u8| track.has_lane(device, &RemapRow::new(*argument).parameter_key());
            arguments.filter(laned).collect()
        }
        _ => Vec::new(),
    };
    let remap = remap_mut(project, device)?;
    let mut moved = None;
    match edit {
        RemapEdit::SetMessages(messages) => remap.messages = messages,
        RemapEdit::Pick { messages, numbers } => {
            remap.messages = messages;
            remap.rows = numbers
                .into_iter()
                .take(RemapDevice::MAX_ROWS)
                .map(|picked| {
                    let held = remap.row(picked.argument).cloned();
                    let laned = laned.contains(&picked.argument);
                    picked.row(held, laned)
                })
                .collect();
        }
        RemapEdit::SetOutside(outside) => remap.outside = outside,
        RemapEdit::SetSendAs(typed) => remap.set_send_as(&typed)?,
        RemapEdit::SetVariableValues(values) => {
            let variable = remap.variable.as_mut();
            let variable = variable.ok_or_else(|| err("the Remap has no variable"))?;
            if variable.value.as_ref().is_some_and(|v| !values.contains(v)) {
                variable.value = None;
            }
            // A value that is now the first is stored as the first is.
            let value = variable.value.take();
            variable.values = values;
            if let Some(value) = value {
                variable.set_current(value);
            }
        }
        RemapEdit::AddRow(number) => {
            if remap.rows.len() >= RemapDevice::MAX_ROWS {
                return Err(err("Remap takes at most 16 rows"));
            }
            if remap.row(number.argument).is_some() {
                return Err(err("two rows of a Remap take the same argument"));
            }
            remap.rows.push(number.row(None, false));
        }
        RemapEdit::SetRow { argument, row } => {
            let (from, to) = (argument, row.argument);
            if from != to && remap.row(to).is_some() {
                return Err(err("two rows of a Remap take the same argument"));
            }
            let held = row_mut(remap, from)?;
            let keys = (held.parameter_key(), row.parameter_key());
            *held = row;
            moved = (from != to).then_some(keys);
        }
        RemapEdit::RemoveRow { argument } => {
            row_mut(remap, argument)?;
            remap.rows.retain(|row| row.argument != argument);
        }
    }
    if let Some((from, to)) = moved {
        follow(project, device, &from, &to);
    }
    let mut report = EditReport::default();
    devices::conform_points(project, device, &mut report);
    Ok(report)
}

/// The lanes, mappings and modulators' rows of the parameter `from` of `device`, on `to` from now on.
fn follow(project: &mut Project, device: DeviceId, from: &ParameterKey, to: &ParameterKey) {
    super::modulation::follow(project, device, from, to);
    let device = DeviceRef::Chain(device);
    // Read before writing: only a track with such a lane changes.
    let holds = |lane: &Lane| {
        lane.envelope()
            .is_some_and(|e| e.target.device == device && e.target.parameter == *from)
    };
    let clips = |track: &Track| {
        let mut clips = track.slots.iter().filter_map(|slot| slot.clip.as_ref());
        clips.any(|clip| clip.lanes.iter().any(holds))
    };
    for track in project.tracks.iter_mut().filter(|track| clips(track)) {
        for clip in track.slots.iter_mut().filter_map(|slot| slot.clip.as_mut()) {
            for lane in clip.lanes.iter_mut().filter(|lane| holds(lane)) {
                if let Lane::Envelope(envelope) = lane {
                    envelope.target.parameter = to.clone();
                }
            }
        }
    }
    for mapping in &mut project.mappings {
        if let ControlRef::Argument(field) = &mut mapping.control
            && field.parameter.device == device
            && field.parameter.key == *from
        {
            field.parameter.key = to.clone();
        }
    }
}

fn row_mut(remap: &mut RemapDevice, argument: u8) -> Result<&mut RemapRow, ModelError> {
    let mut rows = remap.rows.iter_mut();
    rows.find(|row| row.argument == argument)
        .ok_or_else(|| err("the Remap has no such row"))
}

/// The device's settings, for writing: mutable access to its track only.
fn remap_mut(project: &mut Project, device: DeviceId) -> Result<&mut RemapDevice, ModelError> {
    let (_, found) = project
        .device(device)
        .ok_or_else(|| err("unknown device"))?;
    if !matches!(found.kind, DeviceKind::Remap(_)) {
        return Err(err("not a Remap"));
    }
    match &mut project.device_mut(device).expect("found above").kind {
        DeviceKind::Remap(remap) => Ok(remap),
        _ => unreachable!("matched above"),
    }
}
