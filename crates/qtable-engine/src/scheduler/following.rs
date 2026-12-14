//! Hits that take a path variable from their Target: the variable is sampled on the scheduler
//! when the hit is sent, never through project edits (decided 2026-10-17 for every playback
//! value, and kept for path variables on 2026-12-09).
//!
//! A hit's packet is built when the planner picks it, from the stored value. A hit that pins
//! every variable it uses keeps that packet. One that follows the Target is resolved again at
//! dispatch: each variable it doesn't pin at the value automation gives at the hit's own beat
//! (the send instant less the route's delay, the instant a parameter samples), else the value
//! stored then. So a track delay shifts the hit and the variable together, every output sends
//! the hit to the same address, an envelope step on the hit's tick applies before it, and a
//! hand move made after planning is heard by the hits whose beat comes after it, and only by
//! those.
use rosc::OscMessage;

use super::values::{InForce, Values};
use super::*;
use crate::model::{
    DeviceRef, FieldDef, ParameterKey, ParameterRef, PathValues, TARGET_PATH, TargetView,
};
use std::borrow::Cow;

/// The parameter under `TARGET_PATH` that holds the path variables of the Target `device` on
/// `track`. The planner builds it once per following hit, so dispatch builds no key.
pub(super) fn variables_parameter(track: TrackId, device: crate::model::DeviceId) -> ParameterRef {
    ParameterRef {
        track,
        device: DeviceRef::Chain(device),
        key: ParameterKey(TARGET_PATH.into()),
    }
}

/// `pins` with each variable of `target` they don't pin at its value at the musical instant
/// `musical`: what automation or a hand gives then, read to the nearest step, else the value
/// stored then. `parameter` is the Target's `TARGET_PATH` parameter. A variable whose value
/// then no longer fits its set takes the stored value as it stands.
pub(super) fn sampled_pins<'p>(
    values: &Values,
    parameter: &ParameterRef,
    target: &TargetView,
    given: &'p PathValues,
    musical: Instant,
) -> Cow<'p, PathValues> {
    let mut pins = Cow::Borrowed(given);
    let mut unpinned = target
        .variables()
        .iter()
        .filter(|v| !given.contains_key(&v.key))
        .peekable();
    if unpinned.peek().is_none() {
        return pins;
    }
    let mut numbers = [0.0; FieldDef::MAX_ARGUMENTS];
    match values.in_force(parameter, musical, &mut numbers) {
        InForce::Indexed(positions) => {
            for variable in unpinned {
                if let Some(i) = positions
                    .iter()
                    .position(|p| p.key.field.0 == variable.key.0)
                {
                    pins.to_mut()
                        .insert(variable.key.clone(), variable.values.quantise(numbers[i]));
                }
            }
        }
        InForce::Stored(project) => {
            let DeviceRef::Chain(device) = parameter.device;
            let Some(then) = project
                .track(parameter.track)
                .and_then(|t| t.target_view(&project.definitions, device))
            else {
                return pins;
            };
            for variable in unpinned {
                let value = then
                    .variables()
                    .iter()
                    .find(|v| v.key == variable.key)
                    .map(|v| v.current())
                    .filter(|value| variable.values.contains(value));
                if let Some(value) = value {
                    pins.to_mut().insert(variable.key.clone(), value);
                }
            }
        }
        InForce::Unknown => {}
    }
    pins
}

impl Planner {
    /// The packet a following hit sends instead of `planned`: the same arguments at the address
    /// its variables give when it is sent through `output`. None when that address is the
    /// planned one, or the hit no longer resolves (the planned packet then stands, as for any
    /// hit).
    pub(super) fn following_packet(
        &self,
        values: &Values,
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
        let target = track.target_view(&self.project.definitions, reference.device)?;
        let musical = delay::shift(event.at, -self.project.send_delay_ms(voice.track, output))?;
        let pins = sampled_pins(values, parameter, &target, &hit.variables, musical);
        let (piece, _) = self
            .project
            .event_send_pinned(voice.track, reference, &pins)?;
        let address = self
            .project
            .resolve_event_address(voice.track, output, &piece)?;
        (address != message.addr).then(|| {
            OscPacket::Message(OscMessage {
                addr: address,
                args: message.args.clone(),
            })
        })
    }
}
