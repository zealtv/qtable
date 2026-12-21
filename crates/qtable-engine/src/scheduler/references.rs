//! Hits whose message reads a Target value (`{target.opacity}`, decided 2026-12-20): the value
//! is read on the scheduler when the hit is sent, as a following hit's path variable is
//! (`following.rs`), never through project edits.
//!
//! The planner builds the hit's packet from the stored value and notes, for each reference, the
//! argument it fills, the Target argument it reads and how that argument converts. At dispatch
//! each is read again at the hit's own beat (the send instant less the route's delay): what a
//! hand, an envelope or the held value gives then, else the value stored then, converted as the
//! Target converts it. So a track delay shifts the hit and the value together, every output
//! sends the same value, an envelope step on the hit's tick applies first, and a hand move made
//! after planning is heard by the hits whose beat comes after it, and only by those. A message
//! lane never follows a path variable (its address is its own), so the two rebuilds never meet.
//!
//! A reference that names nothing on the track sends nothing: the hit is consumed on time. Its
//! planned send carries a report, built when planned, which dispatch hands to the event queue
//! once per launch of the clip (decided 2026-12-20: the user sees the skip), so the send itself
//! formats nothing.
use std::sync::Arc;

use rosc::{OscMessage, OscPacket};

use super::values::{InForce, Values};
use super::*;
use crate::model::{
    ArgumentWire, Clip, ClipId, DeviceRef, EntryKey, FieldDef, FieldRef, MessageArgument,
    MessageKey, ReferenceError, Track,
};
use crate::sender::osc_type;

/// What a planned send of a message that reads Target values does when it goes out.
#[derive(Clone, Debug)]
pub enum Refers {
    /// Each reference, read again at the hit's beat.
    Read(Arc<[ReferenceRead]>),
    /// A reference names nothing on the track: the hit sends nothing, and says so once per launch.
    Dangling(Arc<SkippedSend>),
}

/// One reference of a planned send: the argument it fills and the Target argument it reads.
#[derive(Clone, Debug)]
pub struct ReferenceRead {
    /// Its place among the packet's arguments.
    argument: usize,
    field: FieldRef,
    /// The parameter's key as the Target's stored values name it.
    entry: EntryKey,
    wire: ArgumentWire,
}

/// A hit skipped because its message reads a Target value its track doesn't have: what a client
/// tells the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedSend {
    pub track: TrackId,
    pub clip: ClipId,
    /// The clip's name, or its message when it has none.
    pub clip_name: String,
    pub lane: MessageKey,
    /// The address the hit would have gone to, before track and output resolution.
    pub address: String,
    /// The reference as typed (`target.opacity`).
    pub reference: String,
    /// Why it names nothing on the track.
    pub why: ReferenceError,
}

impl SkippedSend {
    /// "Clip 'Fade' skipped /event: no target.opacity on this track", or, when the parameter is
    /// there but the reference still names nothing, the resolver's reason: "…: two Targets on
    /// this track have a parameter 'opacity'".
    pub fn text(&self) -> String {
        let why = match &self.why {
            ReferenceError::NoParameter { .. } => format!("no {} on this track", self.reference),
            other => other.to_string(),
        };
        format!("Clip '{}' skipped {}: {why}", self.clip_name, self.address)
    }
}

/// What a referring planned send needs: None for a message that reads no Target value. It
/// resolves each reference itself rather than through `Track::lane_dangles`, since a lane that
/// resolves keeps what each resolution gives.
pub(super) fn refers(
    project: &Project,
    track: &Track,
    clip: &Clip,
    lane: &MessageKey,
    arguments: &[MessageArgument],
) -> Option<Refers> {
    let mut reads = Vec::new();
    for (argument, reference) in arguments
        .iter()
        .enumerate()
        .filter_map(|(i, a)| Some((i, a.reference()?)))
    {
        match track.resolve_reference(&project.definitions, reference) {
            Ok(resolved) => reads.push(ReferenceRead {
                argument,
                field: FieldRef {
                    parameter: resolved.parameter_ref(track.id),
                    field: resolved.field.key.clone(),
                },
                entry: resolved.parameter.key.clone(),
                wire: resolved.wire(),
            }),
            Err(why) => {
                let message = clip
                    .lanes
                    .iter()
                    .filter_map(crate::model::Lane::message)
                    .find(|l| l.key == *lane);
                let address = message.map_or_else(String::new, |m| m.path.address().text().into());
                let clip_name = if clip.name.is_empty() {
                    message.map_or_else(String::new, |m| m.text())
                } else {
                    clip.name.clone()
                };
                return Some(Refers::Dangling(Arc::new(SkippedSend {
                    track: track.id,
                    clip: clip.id,
                    clip_name,
                    lane: lane.clone(),
                    address,
                    reference: reference.text(),
                    why,
                })));
            }
        }
    }
    (!reads.is_empty()).then(|| Refers::Read(reads.into()))
}

/// What one reference reads at the musical instant `musical`.
enum Read {
    Value(crate::model::OscArgument),
    /// It selects nothing then, or its Target is gone: the hit sends nothing.
    Nothing,
    /// Nothing says otherwise: the planned value stands.
    Planned,
}

fn read_at(values: &Values, read: &ReferenceRead, musical: Instant) -> Read {
    let mut numbers = [0.0; FieldDef::MAX_ARGUMENTS];
    let value = match values.in_force(&read.field.parameter, musical, &mut numbers) {
        InForce::Indexed(positions) => {
            match positions
                .iter()
                .position(|p| p.key.field == read.field.field)
            {
                Some(i) => numbers[i],
                None => return Read::Planned,
            }
        }
        InForce::Stored(project) => {
            let DeviceRef::Chain(device) = read.field.parameter.device;
            match project
                .track(read.field.parameter.track)
                .and_then(|t| t.target_view(&project.definitions, device))
                .and_then(|target| target.value(&read.entry, &read.field.field))
            {
                Some(value) => value,
                None => return Read::Nothing,
            }
        }
        InForce::Unknown => return Read::Planned,
    };
    match read.wire.argument(value) {
        Some(argument) => Read::Value(argument),
        None => Read::Nothing,
    }
}

impl Planner {
    /// The packet a referring hit sends through `output` instead of `planned`: each reference
    /// read at the hit's beat. None when one reads nothing then, so the hit sends nothing.
    pub(super) fn referring_packet(
        &self,
        values: &Values,
        event: &DueEvent,
        output: TrackId,
        planned: &OscPacket,
        reads: &[ReferenceRead],
    ) -> Option<OscPacket> {
        let OscPacket::Message(message) = planned else {
            return Some(planned.clone());
        };
        let Some(first) = reads.first() else {
            return Some(planned.clone());
        };
        let track = first.field.parameter.track;
        let Some(musical) = delay::shift(event.at, -self.project.send_delay_ms(track, output))
        else {
            return Some(planned.clone());
        };
        let mut args = message.args.clone();
        for read in reads {
            match read_at(values, read, musical) {
                Read::Value(argument) => {
                    if let Some(slot) = args.get_mut(read.argument) {
                        *slot = osc_type(&argument);
                    }
                }
                Read::Nothing => return None,
                Read::Planned => {}
            }
        }
        Some(OscPacket::Message(OscMessage {
            addr: message.addr.clone(),
            args,
        }))
    }
}
