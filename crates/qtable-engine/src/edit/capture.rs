//! Capture to Clip: write arguments' values into a clip as one-point envelopes, so launching the
//! clip brings them back (designed and accepted 2026-12-15). One point reads as
//! its value across the whole clip, and a launch sends every enveloped argument with an address
//! on its launch beat, changed or not, so the clip recalls the values whatever played before.
//! The engine resolves each value (`Command::CaptureToClip`, the value in force); this edit only
//! writes what it is given.
use super::{EditReport, clips, scenes};
use crate::model::*;

/// Where a capture goes on its track.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureDestination {
    /// A new clip: in slot `from` if it is empty, else in the first empty slot below it; with
    /// no `from`, in the track's first empty slot; and in a new scene at the bottom when there
    /// is no such slot. One bar, Loop off, named after the device, or after the track when the
    /// capture spans several devices.
    NewClip { from: Option<usize> },
    /// The clip in this slot: each argument's envelope is replaced by the captured point (and
    /// set to follow the clip), or appended when the clip has none; everything else stays.
    Clip { slot: usize },
}

fn err(message: &str) -> ModelError {
    ModelError(message.into())
}

/// The slot a new clip takes under `CaptureDestination::NewClip`, or None when every candidate
/// is taken and a scene must be added at the bottom.
pub fn new_clip_slot(track: &Track, from: Option<usize>) -> Option<usize> {
    let start = from.unwrap_or(0);
    (start..track.slots.len()).find(|&slot| track.slots[slot].clip.is_none())
}

/// Every argument of `device` on `track`, in display order: Device On, its parameters' arguments
/// and, on a Surface, its path variables. What a capture of the whole device passes. Empty when
/// the track doesn't hold the device.
pub fn device_arguments(project: &Project, track: TrackId, device: DeviceId) -> Vec<ArgumentRef> {
    let Some(found) = project.track(track) else {
        return Vec::new();
    };
    found
        .fields(&project.definitions)
        .filter(|field| field.parameter.device == DeviceRef::Chain(device))
        .map(|field| ArgumentRef {
            device: field.parameter.device,
            parameter: field.parameter.key,
            field: field.field,
        })
        .collect()
}

pub(super) fn apply(
    project: &mut Project,
    track: TrackId,
    values: Vec<(ArgumentRef, f64)>,
    destination: CaptureDestination,
) -> Result<EditReport, ModelError> {
    let found = project
        .clip_tracks()
        .find(|t| t.id == track)
        .ok_or_else(|| err("this track holds no clips"))?;
    if values.is_empty() {
        return Err(err("nothing to capture"));
    }
    for (i, (argument, _)) in values.iter().enumerate() {
        if found
            .argument_info(&project.definitions, argument)
            .is_none()
        {
            return Err(err("argument not found"));
        }
        if values[..i].iter().any(|(earlier, _)| earlier == argument) {
            return Err(err("an argument is captured once"));
        }
    }
    let mut report = EditReport::default();
    let slot = match destination {
        CaptureDestination::NewClip { from } => {
            if let Some(from) = from
                && from >= found.slots.len()
            {
                return Err(err("slot index out of range"));
            }
            let name = clip_name(found, &values);
            let slot = match new_clip_slot(found, from) {
                Some(slot) => slot,
                None => {
                    let at = project.scenes.len();
                    scenes::add(project, at, format!("Scene {}", at + 1))?;
                    at
                }
            };
            let length = project.time_signature.bar_length();
            let clip = clips::new_clip(project, track, &name, length)?;
            project
                .clip_slot_mut(track, slot)
                .ok_or_else(|| err("slot index out of range"))?
                .clip = Some(clip);
            slot
        }
        CaptureDestination::Clip { slot } => slot,
    };
    let clip = project
        .clip_mut(track, slot)
        .ok_or_else(|| err("clip not found"))?;
    for (target, value) in values {
        let points = vec![Breakpoint {
            time: BeatTime::ZERO,
            value,
            curve: 0.0,
        }];
        let existing = clip.lanes.iter_mut().find_map(|lane| match lane {
            Lane::Envelope(envelope) if envelope.target == target => Some(envelope),
            _ => None,
        });
        match existing {
            Some(envelope) => {
                envelope.points = points;
                envelope.region = None;
                report.replaced_envelopes += 1;
            }
            None => clip.lanes.push(Lane::Envelope(AutomationEnvelope {
                target,
                points,
                region: None,
            })),
        }
    }
    report.captured_slot = Some(slot);
    Ok(report)
}

/// The device's name when every argument is on one device, else the track's.
fn clip_name(track: &Track, values: &[(ArgumentRef, f64)]) -> String {
    let first = values[0].0.device;
    if values.iter().all(|(argument, _)| argument.device == first) {
        let DeviceRef::Chain(id) = first;
        if let Some(device) = track.device(id) {
            return device.name.clone();
        }
    }
    track.name.clone()
}
