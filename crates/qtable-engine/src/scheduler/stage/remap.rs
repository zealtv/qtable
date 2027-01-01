//! A Remap's place in the stage: the message's numbers changed and sent where they go (`crate::remap`), with each row's Out Start,
//! Out End and Curve as they stood at the message's own beat, where a source's values are read too.
//!
//! Send As's variable is read there too, so its step on a message's own tick is in that message's address, and
//! moving it sends nothing.
//!
//! Whether a row is open is read at the beat as well, since a knob sets it by moving a number, and that leaves
//! the chains as they are (`Step`). Whether a clip has a lane on it is the chain's. A modulator on one of its
//! numbers sets the row as a lane does, and that is read at the beat.
//!
//! Its other settings are the chain's: an edit to one takes effect with the next message that leaves.
use std::time::Instant;

use rosc::OscMessage;

use super::super::values::{InForce, Values};
use crate::model::{
    Device, DeviceId, DeviceKind, DeviceRef, FieldDef, ParameterKey, ParameterRef, PathVariable,
    Project, RemapDevice, RemapNumber, RemapRow, TARGET_PATH, Track,
};
use crate::remap::{Now, Remapper, stored};

/// A Remap as the stage reads it, worked out when the project changes.
#[derive(Debug, PartialEq)]
pub struct Settings {
    remapper: Remapper,
    /// The argument each row takes, in the order of `parameters`.
    arguments: Vec<u8>,
    /// The arguments of the rows a clip has a lane on, which are never open. Worked out only for the open.
    laned: Vec<u8>,
    /// Whether Send As holds a variable, whose parameter then follows the rows'.
    variable: bool,
}

impl Settings {
    /// Those of `remap`, which `device` of `track` holds.
    pub fn of(remap: &RemapDevice, track: &Track, device: DeviceId) -> Option<Self> {
        let laned = remap.rows.iter();
        let laned = laned.filter(|row| row.open && !row.is_open(track, device));
        Some(Self {
            remapper: Remapper::of(remap)?,
            arguments: remap.rows.iter().map(|row| row.argument).collect(),
            laned: laned.map(|row| row.argument).collect(),
            variable: remap.variable.is_some(),
        })
    }

    /// The parameters that hold its rows' numbers, one for each, then its variable's.
    pub fn parameters(&self) -> impl Iterator<Item = ParameterKey> + '_ {
        let rows = self.arguments.iter();
        let variable = self.variable.then(|| ParameterKey(TARGET_PATH.into()));
        rows.map(|argument| RemapRow::new(*argument).parameter_key())
            .chain(variable)
    }

    pub fn picks(&self, address: &str) -> bool {
        self.remapper.picks(address)
    }

    /// The variable Send As holds, if it holds one.
    pub fn variable(&self) -> Option<&PathVariable> {
        self.remapper.variable()
    }

    /// The step of Send As's variable for a message of the beat `beat`; None where it holds none.
    pub fn step(&self, parameters: &[ParameterRef], beat: Instant, values: &Values) -> Option<u32> {
        let variable = self.variable()?;
        let parameter = parameters.get(self.arguments.len());
        let now = parameter.and_then(|parameter| step(variable, parameter, beat, values));
        Some(now.unwrap_or_else(|| variable.values.quantised_step(variable.control_number())))
    }

    /// Adds what `message`, of the beat `beat`, leaves as to `out`, with Send As's variable at `step`
    /// (`Settings::step`). `parameters` names each of
    /// `Settings::parameters` in the set. Allocates only the addresses it makes, and the messages it splits off.
    pub fn pass(
        &self,
        message: OscMessage,
        parameters: &[ParameterRef],
        step: Option<u32>,
        beat: Instant,
        values: &Values,
        out: &mut Vec<OscMessage>,
    ) {
        let mut now = AtBeat {
            arguments: &self.arguments,
            laned: &self.laned,
            parameters,
            step,
            beat,
            values,
        };
        self.remapper.pass(message, &mut now, out);
    }
}

/// What a message of the beat `beat` finds.
struct AtBeat<'a> {
    arguments: &'a [u8],
    laned: &'a [u8],
    parameters: &'a [ParameterRef],
    step: Option<u32>,
    beat: Instant,
    values: &'a Values,
}

impl Now for AtBeat<'_> {
    fn row(&mut self, row: &RemapRow) -> Option<[f64; 3]> {
        let mut rows = self.arguments.iter().zip(self.parameters);
        let (numbers, open) = match rows.find(|(argument, _)| **argument == row.argument) {
            Some((_, parameter)) => numbers(row, parameter, self.beat, self.values),
            None => (stored(row), row.open),
        };
        (!open || self.laned.contains(&row.argument)).then_some(numbers)
    }

    fn step(&mut self, variable: &PathVariable) -> u32 {
        self.step
            .unwrap_or_else(|| variable.values.quantised_step(variable.control_number()))
    }
}

/// The device that holds `parameter`, as `project` has it.
fn device<'a>(project: &'a Project, parameter: &ParameterRef) -> Option<&'a Device> {
    let DeviceRef::Chain(device) = parameter.device;
    project.track(parameter.track)?.device(device)
}

/// The step of `variable`, which `parameter` holds, in force at `beat`; None where nothing says, or where
/// its values then don't hold it now.
fn step(
    variable: &PathVariable,
    parameter: &ParameterRef,
    beat: Instant,
    values: &Values,
) -> Option<u32> {
    let mut found = [0.0; FieldDef::MAX_ARGUMENTS];
    match values.in_force(parameter, beat, &mut found) {
        InForce::Indexed(_) => Some(variable.values.quantised_step(found[0])),
        InForce::Stored(project) => {
            let then = device(project, parameter)?.path_variable(&variable.key)?;
            then.current_step_in(&variable.values)
        }
        InForce::Unknown => None,
    }
}

/// The row of `parameter`, for `argument`, as `project` has it.
fn row_in<'a>(
    project: &'a Project,
    parameter: &ParameterRef,
    argument: u8,
) -> Option<&'a RemapRow> {
    match &device(project, parameter)?.kind {
        DeviceKind::Remap(remap) => remap.row(argument),
        _ => None,
    }
}

/// The numbers of `row`, which `parameter` holds, in force at `beat`, and whether it is open then: stored as
/// open, with no modulator on it.
fn numbers(
    row: &RemapRow,
    parameter: &ParameterRef,
    beat: Instant,
    values: &Values,
) -> ([f64; 3], bool) {
    let (mut now, mut open) = (stored(row), row.open);
    let mut found = [0.0; FieldDef::MAX_ARGUMENTS];
    match values.in_force(parameter, beat, &mut found) {
        InForce::Indexed(positions) => {
            for (position, value) in positions.iter().zip(found) {
                let number = RemapNumber::from_key(&position.key.field.0);
                let mut all = RemapNumber::ALL.into_iter();
                if let Some(at) = all.position(|one| Some(one) == number) {
                    now[at] = value;
                }
            }
            let then = values.project_at(beat);
            if let Some(then) = then.and_then(|project| row_in(project, parameter, row.argument)) {
                open = then.open;
            }
            open &= !positions.iter().any(|position| position.moved);
        }
        InForce::Stored(project) => {
            if let Some(then) = row_in(project, parameter, row.argument) {
                (now, open) = (stored(then), then.open);
            }
        }
        InForce::Unknown => {}
    }
    (now, open)
}
