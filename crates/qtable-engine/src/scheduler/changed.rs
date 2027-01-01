//! What an edit left as it was, so that what was built from it can stay.
//!
//! Told by handle first: a project's tracks and definitions are shared until something writes to them,
//! so the same handle is the same content. A track that something did write to is told device by device,
//! by their values, since most edits of a track (its name, its mixer, a clip) reach none of them.
//! Nothing here asks which edit it was.
use std::collections::HashSet;

use crate::model::{Device, DeviceId, DeviceRef, ParameterRef, Project, Track, TrackId};

/// Where one project differs from another in what a parameter is read from: its device, and the
/// definition that device uses.
#[derive(Debug, Default)]
pub(super) struct Changed {
    /// Tracks, Outputs and Main, where any of what the track itself stores may differ.
    tracks: HashSet<TrackId>,
    /// Devices that differ, whose definition differs, or that only one of the two holds there.
    devices: HashSet<(TrackId, DeviceId)>,
}

/// Take everything as changed on this thread, so that a test can compare what is kept with what is built.
#[cfg(test)]
pub(super) fn take_all_as_changed(all: bool) {
    ALL.set(all);
}
#[cfg(test)]
thread_local! {
    static ALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
#[cfg(test)]
fn all() -> bool {
    ALL.get()
}
#[cfg(not(test))]
const fn all() -> bool {
    false
}

fn strips(project: &Project) -> Vec<&Track> {
    let tracks = project.tracks.iter().chain(&project.outputs);
    tracks.chain([&project.main]).collect()
}

/// The strip of `strips` with the id of the one at `place` elsewhere: nearly always in the same place.
fn same_strip<'a>(strips: &[&'a Track], place: usize, id: TrackId) -> Option<&'a Track> {
    let there = strips.get(place).filter(|track| track.id == id);
    there
        .or_else(|| strips.iter().find(|track| track.id == id))
        .copied()
}

impl Changed {
    pub fn between(before: &Project, after: &Project) -> Self {
        let mut changed = Self::default();
        let (old, new) = (strips(before), strips(after));
        let same_definition = |device: &Device| {
            let of = |project: &'_ Project| {
                let definition = project.definitions.get(device.definition_id()?)?;
                Some(definition.clone())
            };
            match (of(before), of(after)) {
                (Some(before), Some(after)) => before.ptr_eq(&after),
                (None, None) => true,
                _ => false,
            }
        };
        for (place, track) in new.iter().enumerate() {
            let was = same_strip(&old, place, track.id);
            let same = was.is_some_and(|was| was.ptr_eq(track));
            if !same {
                changed.tracks.insert(track.id);
            }
            let held = |id: DeviceId| was?.devices.iter().find(|device| device.id == id);
            for device in &track.devices {
                let kept = same || held(device.id).is_some_and(|was| was == device);
                if !kept || !same_definition(device) {
                    changed.devices.insert((track.id, device.id));
                }
            }
        }
        for (place, was) in old.iter().enumerate() {
            let track = same_strip(&new, place, was.id);
            if track.is_some_and(|track| track.ptr_eq(was)) {
                continue;
            }
            changed.tracks.insert(was.id);
            let holds = |id| track.is_some_and(|track| track.devices.iter().any(|d| d.id == id));
            let gone = was.devices.iter().filter(|device| !holds(device.id));
            changed
                .devices
                .extend(gone.map(|device| (was.id, device.id)));
        }
        changed
    }

    /// Whether anything the track itself stores may differ, its clips among it.
    pub fn track(&self, track: TrackId) -> bool {
        all() || self.tracks.contains(&track)
    }

    /// Whether the track, one of its devices or a definition they use may differ.
    pub fn strip(&self, track: TrackId) -> bool {
        self.track(track) || self.devices.iter().any(|&(on, _)| on == track)
    }

    /// Whether a device differs, and with it what its parameters are.
    pub fn device(&self, track: TrackId, device: DeviceRef) -> bool {
        let DeviceRef::Chain(device) = device;
        all() || self.devices.contains(&(track, device))
    }

    pub fn parameter(&self, parameter: &ParameterRef) -> bool {
        self.device(parameter.track, parameter.device)
    }

    /// Whether every device is as it was.
    pub fn no_device(&self) -> bool {
        !all() && self.devices.is_empty()
    }
}
