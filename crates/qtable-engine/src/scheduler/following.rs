//! Hits that take a path variable from their Surface, in the address or an argument: the variable
//! is sampled on the scheduler when the hit is sent, never through project edits (decided 2026-10-17 for every playback
//! value, and kept for path variables on 2026-12-09).
//!
//! A hit's packet is built when the planner picks it, from the stored value. A hit that pins
//! every variable it uses keeps that packet. One that follows the Surface is resolved again at
//! dispatch: each variable it doesn't pin at the value automation gives at the hit's own beat
//! (the send instant less the route's delay, the instant a parameter samples), else the value
//! stored then. So a track delay shifts the hit and the variable together, every output sends
//! the hit to the same address, an envelope step on the hit's tick applies before it, and a
//! hand move made after planning is heard by the hits whose beat comes after it, and only by
//! those.
use rosc::OscMessage;

use super::carry::Fixed;
use super::values::{InForce, Values};
use super::*;
use crate::model::{
    DeviceRef, FieldDef, FieldRef, ParameterRef, PathValue, PathValues, SurfaceView, VariableKey,
    VariableValues,
};
use crate::sender::osc_type;
use std::borrow::Cow;

/// A Surface's path variables at one musical instant: the one reading of what
/// [`Values::in_force`] found there, for a hit that follows them and for a message that reads one
/// (`{var.box}`).
pub(super) enum VariablesThen<'a> {
    /// What automation or a hand gives then, one number for each position.
    Indexed(&'a [super::automation::Position], &'a [f64]),
    /// The Surface as it was stored then.
    Stored(SurfaceView<'a>),
    /// Nothing is known of them then: what the plan read stands.
    Planned,
}

impl<'a> VariablesThen<'a> {
    /// From `found`, which `in_force` gave for `parameter`, with the `numbers` it filled in.
    pub fn of(found: InForce<'a>, numbers: &'a [f64], parameter: &ParameterRef) -> Self {
        match found {
            InForce::Indexed(positions) => Self::Indexed(positions, numbers),
            InForce::Stored(project) => {
                let DeviceRef::Chain(device) = parameter.device;
                project
                    .track(parameter.track)
                    .and_then(|track| track.surface_view(&project.definitions, device))
                    .map_or(Self::Planned, Self::Stored)
            }
            InForce::Unknown => Self::Planned,
        }
    }

    /// The value of the variable `key`, whose set is `set`: a number read to its nearest step, or
    /// the stored value. None where the planned value stands, as it does for a stored one that no
    /// longer fits the set.
    pub fn value(&self, key: &VariableKey, set: &VariableValues) -> Option<PathValue> {
        match self {
            Self::Indexed(positions, numbers) => positions
                .iter()
                .position(|p| p.key.field.0 == key.0)
                .map(|i| set.quantise(numbers[i])),
            Self::Stored(surface) => surface
                .variable(key)
                .map(|variable| variable.current())
                .filter(|value| set.contains(value)),
            Self::Planned => None,
        }
    }
}

/// `pins` with each variable of `target` they don't pin at its value at the musical instant
/// `musical`: what automation or a hand gives then, read to the nearest step, else the value
/// stored then. `parameter` is the Surface's `TARGET_PATH` parameter. A variable whose value
/// then no longer fits its set takes the stored value as it stands.
pub(super) fn sampled_pins<'p>(
    (values, fixed): (&Values, Option<Fixed>),
    parameter: &ParameterRef,
    surface: &SurfaceView,
    given: &'p PathValues,
    musical: Instant,
) -> Cow<'p, PathValues> {
    let mut pins = Cow::Borrowed(given);
    let mut unpinned = surface
        .variables()
        .iter()
        .filter(|v| !given.contains_key(&v.key))
        .peekable();
    if unpinned.peek().is_none() {
        return pins;
    }
    let mut numbers = [0.0; FieldDef::MAX_ARGUMENTS];
    let found = values.in_force(parameter, musical, &mut numbers);
    let then = VariablesThen::of(found, &numbers, parameter);
    for variable in unpinned {
        // The one its hit read as the beat ran, where the beat wrote.
        let carried = fixed.and_then(|fixed| {
            let (parameter, field) = (parameter.clone(), variable.field_key());
            fixed.number(0, &FieldRef { parameter, field })
        });
        let value = match carried {
            Some(number) => Some(variable.values.quantise(number)),
            None => then.value(&variable.key, &variable.values),
        };
        if let Some(value) = value {
            pins.to_mut().insert(variable.key.clone(), value);
        }
    }
    pins
}

impl Planner {
    /// The packet a following hit sends instead of `planned`: the address and the arguments its
    /// variables give when it is sent through `output`, with its own arguments beside them. None
    /// when both are the planned ones, or the hit no longer resolves (the planned packet then
    /// stands, as for any hit).
    pub(super) fn following_packet(
        &self,
        from: (&Values, Option<Fixed>),
        event: &DueEvent,
        output: TrackId,
        planned: &OscPacket,
        parameter: &ParameterRef,
    ) -> Option<OscPacket> {
        let OscPacket::Message(message) = planned else {
            return None;
        };
        let voice = self.voices.iter().find(|v| v.id == event.voice)?;
        let track = self.project.track(voice.track)?;
        let clip = track.clip(voice.slot)?;
        let (index, _) = voice
            .timeline(clip)
            .event_at(clip, &voice.order, event.cursor)?;
        let hit = &clip.events[index];
        let reference = hit.definition.event()?;
        let surface = track.surface_view(&self.project.definitions, reference.device)?;
        let musical = delay::shift(event.at, -self.project.send_delay_ms(voice.track, output))?;
        let pins = sampled_pins(from, parameter, &surface, &hit.variables, musical);
        let send = track.event_message(
            &self.project.definitions,
            reference,
            &pins,
            crate::model::Draw::default,
            &crate::model::no_references,
        )?;
        let address = self
            .project
            .resolve_event_address(voice.track, output, &send.piece)?;
        if address == message.addr && send.filled.is_empty() {
            return None;
        }
        // A variable may fill an argument at an address that never changes.
        let mut args = message.args.clone();
        if !send.fill(&mut args, osc_type) && address == message.addr {
            return None;
        }
        Some(OscPacket::Message(OscMessage {
            addr: address,
            args,
        }))
    }
}
