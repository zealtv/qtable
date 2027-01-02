//! The frozen format 33 reader: format 33 shipped in release 4.14.0, and a release carries a
//! public format forward (decided 2026-12-15).
//!
//! # The rule
//!
//! This module reads exactly what format 33 holds, and nothing a later format added. A version-33
//! file that holds a field or a kind only a later format knows is refused, as any file with an unknown
//! field is (`deny_unknown_fields`). That only works while the types that read the file are format 33's
//! own, so the rule of `file/v32.rs` holds here too:
//!
//! - **Copy before you change.** Before adding a field to, removing one from or reshaping a live
//!   stored type, copy that type's present shape here, and every type between it and the file's
//!   root that isn't copied yet, then change the live type. The same goes for `file/v24.rs` to
//!   `file/v32.rs`, which copy the shapes they need or read them through the copies here.
//! - **A copy never changes.** A later change edits neither a copied type's fields nor its serde
//!   attributes. It edits only [`Project33::upgrade`] and the `upgrade` of each type it reshaped,
//!   to carry the old shape into the live model.
//! - **Leaf types stay live until they change.** A type no later format touches (`Lane`,
//!   `Definitions`, `TriggersDevice`...) is read through the live model. Its first change brings its
//!   copy here, under the rule above.
//!
//! Format 34 adds a kind of device, the LFO, so one chain is copied here, from the file's root to the
//! kinds: `ProjectFile33` > `Project33` > `Track33` > `Device33` > `DeviceKind33`.
//!
//! The fixtures in `tests/fixtures/format-33/` came out of the format-33 writer. The policy is also
//! in `docs/file-format.md`.
use crate::model::{self, *};
use serde::Deserialize;

/// What `file::read` hands this module: the whole file as format 33 wrote it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFile33 {
    // The header names the format; `file::load` has read and checked it already.
    #[allow(dead_code)]
    version: u32,
    project: Project33,
}

/// The project as format 33 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Project33 {
    tempo: Tempo,
    time_signature: TimeSignature,
    global_quantisation: GlobalQuantisation,
    follow_actions_enabled: bool,
    random_seed: u64,
    next_colour_index: usize,
    outputs: Vec<Track33>,
    tracks: Vec<Track33>,
    scenes: Vec<Scene>,
    main: Track33,
    mappings: Vec<RemoteMapping>,
    definitions: Definitions,
    lane_label_width: Option<u16>,
}

impl Default for Project33 {
    fn default() -> Self {
        Self {
            tempo: Tempo::default(),
            time_signature: TimeSignature::default(),
            global_quantisation: GlobalQuantisation::default(),
            follow_actions_enabled: true,
            random_seed: 0,
            next_colour_index: 0,
            outputs: Vec::new(),
            tracks: Vec::new(),
            scenes: Vec::new(),
            main: Track33::main(),
            mappings: Vec::new(),
            definitions: Definitions::default(),
            lane_label_width: None,
        }
    }
}

impl Project33 {
    /// The project in the current model: format 34 only adds a kind, so nothing changes its shape.
    fn upgrade(self) -> Project {
        Project {
            tempo: self.tempo,
            time_signature: self.time_signature,
            global_quantisation: self.global_quantisation,
            follow_actions_enabled: self.follow_actions_enabled,
            random_seed: self.random_seed,
            next_colour_index: self.next_colour_index,
            outputs: self.outputs.into_iter().map(Track33::upgrade).collect(),
            tracks: self.tracks.into_iter().map(Track33::upgrade).collect(),
            scenes: self.scenes,
            main: self.main.upgrade(),
            mappings: self.mappings,
            definitions: self.definitions,
            lane_label_width: self.lane_label_width,
            issued_devices: Default::default(),
        }
    }
}

/// Read a version-33 file's body into the current model.
pub(super) fn read(source: &str, options: &ron::Options) -> Result<Project, super::FileError> {
    Ok(options
        .from_str::<ProjectFile33>(source)
        .map_err(super::FileError::Ron)?
        .project
        .upgrade())
}

/// A track, group, output or Main as format 33 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "Track", deny_unknown_fields)]
struct Track33 {
    id: TrackId,
    #[serde(default)]
    kind: TrackKind,
    name: String,
    #[serde(default)]
    route: Route,
    #[serde(default = "unset_colour")]
    colour: Colour,
    #[serde(default)]
    delay_ms: f64,
    #[serde(default)]
    mixer: MixerState,
    #[serde(default)]
    devices: Vec<Device33>,
    #[serde(default)]
    group: Option<TrackId>,
    #[serde(default)]
    path: model::Path,
    #[serde(default)]
    fold_state: bool,
    slots: Vec<super::v34::Slot34>,
    #[serde(default)]
    output: Option<Output>,
    #[serde(default)]
    width: Option<u16>,
}

impl Track33 {
    /// What `Project33`'s `main` holds when a file leaves it out, as the live default did in
    /// format 33: an empty Main track with id 0.
    fn main() -> Self {
        let main = Track::new_main(TrackId(0));
        Self {
            id: main.id,
            kind: main.kind,
            name: main.name.clone(),
            route: main.route.clone(),
            colour: main.colour,
            delay_ms: main.delay_ms,
            mixer: main.mixer,
            // Main is made with an empty chain.
            devices: Vec::new(),
            group: main.group,
            path: main.path.clone(),
            fold_state: main.fold_state,
            slots: Vec::new(),
            output: main.output.clone(),
            width: main.width,
        }
    }

    fn upgrade(self) -> Track {
        TrackData {
            id: self.id,
            kind: self.kind,
            name: self.name,
            route: self.route,
            colour: self.colour,
            delay_ms: self.delay_ms,
            mixer: self.mixer,
            devices: Device33::upgrade_all(self.devices),
            group: self.group,
            path: self.path,
            fold_state: self.fold_state,
            slots: (self.slots.into_iter())
                .map(super::v34::Slot34::upgrade)
                .collect(),
            output: self.output,
            width: self.width,
        }
        .into()
    }
}

/// A device as format 33 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "Device", deny_unknown_fields)]
struct Device33 {
    id: DeviceId,
    name: String,
    #[serde(default = "yes_by_default")]
    active: bool,
    #[serde(default)]
    expanded: bool,
    kind: DeviceKind33,
}

fn yes_by_default() -> bool {
    true
}

/// The device kinds format 33 holds.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "DeviceKind")]
enum DeviceKind33 {
    Surface(SurfaceDevice),
    Monitor(MonitorDevice),
    Particles(Box<ParticlesDevice>),
    Triggers(TriggersDevice),
    Delivery(DeliveryDevice),
    Remap(RemapDevice),
    #[cfg(feature = "test-kinds")]
    Probe(ProbeDevice),
    #[cfg(feature = "test-kinds")]
    Pulse(PulseDevice),
}

impl Device33 {
    fn upgrade(self) -> Device {
        Device {
            id: self.id,
            name: self.name,
            active: self.active,
            expanded: self.expanded,
            kind: match self.kind {
                DeviceKind33::Surface(surface) => DeviceKind::Surface(surface),
                DeviceKind33::Monitor(monitor) => DeviceKind::Monitor(monitor),
                DeviceKind33::Particles(particles) => DeviceKind::Particles(particles),
                DeviceKind33::Triggers(triggers) => DeviceKind::Triggers(triggers),
                DeviceKind33::Delivery(delivery) => DeviceKind::Delivery(delivery),
                DeviceKind33::Remap(remap) => DeviceKind::Remap(remap),
                #[cfg(feature = "test-kinds")]
                DeviceKind33::Probe(probe) => DeviceKind::Probe(probe),
                #[cfg(feature = "test-kinds")]
                DeviceKind33::Pulse(pulse) => DeviceKind::Pulse(pulse),
            },
        }
    }

    fn upgrade_all(devices: Vec<Self>) -> Vec<Device> {
        devices.into_iter().map(Self::upgrade).collect()
    }
}

#[cfg(test)]
mod tests;
