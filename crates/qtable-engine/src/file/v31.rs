//! The frozen format 31 reader: format 31 shipped in release 4.10.0, and a release carries a
//! public format forward (decided 2026-12-15).
//!
//! # The rule
//!
//! This module reads exactly what format 31 holds, and nothing a later format added. A version-31
//! file that holds a field only a later format knows is refused, as any file with an unknown field
//! is (`deny_unknown_fields`). That only works while the types that read the file are format 31's
//! own, so the rule of `file/v30.rs` holds here too:
//!
//! - **Copy before you change.** Before adding a field to, removing one from or reshaping a live
//!   stored type, copy that type's present shape here, and every type between it and the file's
//!   root that isn't copied yet, then change the live type. The same goes for `file/v24.rs` to
//!   `file/v30.rs`, which copy the shapes they need or read them through the copies here.
//! - **A copy never changes.** A later change edits neither a copied type's fields nor its serde
//!   attributes. It edits only [`Project31::upgrade`] and the `upgrade` of each type it reshaped,
//!   to carry the old shape into the live model.
//! - **Leaf types stay live until they change.** A type no later format touches (`Lane`,
//!   `Definitions`, `SurfaceDevice`...) is read through the live model. Its first
//!   change brings its copy here, under the rule above.
//!
//! Format 32 adds two kinds of device, Delivery and Remap, so one chain is copied here, from the
//! file's root to a device's kind: `ProjectFile31` > `Project31` > `Track31` > `Device31` >
//! `DeviceKind31`. A mapping may drive a Delivery's Send All, so what a mapping drives is copied too:
//! `RemoteMapping31` > `ControlRef31`. No kind format 30 holds changed in 31, so format 30's reader reads a track's
//! devices through the copies here too.
//!
//! Format 33 gives a Triggers row a field, so a Triggers device is read through format 32's copy, which
//! is format 31's as well.
//!
//! The fixtures in `tests/fixtures/format-31/` came out of the format-31 writer. The policy is also
//! in `docs/file-format.md`.
use crate::model::{self, *};
use serde::Deserialize;

/// What `file::read` hands this module: the whole file as format 31 wrote it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFile31 {
    // The header names the format; `file::load` has read and checked it already.
    #[allow(dead_code)]
    version: u32,
    project: Project31,
}

/// The project as format 31 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Project31 {
    tempo: Tempo,
    time_signature: TimeSignature,
    global_quantisation: GlobalQuantisation,
    follow_actions_enabled: bool,
    random_seed: u64,
    next_colour_index: usize,
    outputs: Vec<Track31>,
    tracks: Vec<Track31>,
    scenes: Vec<Scene>,
    main: Track31,
    mappings: Vec<RemoteMapping31>,
    definitions: Definitions,
    lane_label_width: Option<u16>,
}

impl Default for Project31 {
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
            main: Track31::main(),
            mappings: Vec::new(),
            definitions: Definitions::default(),
            lane_label_width: None,
        }
    }
}

impl Project31 {
    /// The project in the current model: format 32 only adds kinds, so nothing changes its shape.
    fn upgrade(self) -> Project {
        Project {
            tempo: self.tempo,
            time_signature: self.time_signature,
            global_quantisation: self.global_quantisation,
            follow_actions_enabled: self.follow_actions_enabled,
            random_seed: self.random_seed,
            next_colour_index: self.next_colour_index,
            outputs: self.outputs.into_iter().map(Track31::upgrade).collect(),
            tracks: self.tracks.into_iter().map(Track31::upgrade).collect(),
            scenes: self.scenes,
            main: self.main.upgrade(),
            mappings: RemoteMapping31::upgrade_all(self.mappings),
            definitions: self.definitions,
            lane_label_width: self.lane_label_width,
            issued_devices: Default::default(),
        }
    }
}

/// Read a version-31 file's body into the current model.
pub(super) fn read(source: &str, options: &ron::Options) -> Result<Project, super::FileError> {
    Ok(options
        .from_str::<ProjectFile31>(source)
        .map_err(super::FileError::Ron)?
        .project
        .upgrade())
}

/// A mapping as format 31 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "RemoteMapping", deny_unknown_fields)]
struct RemoteMapping31 {
    id: MappingId,
    source: Source,
    control: ControlRef31,
    min: f64,
    max: f64,
    mode: SourceMode,
    takeover: Takeover,
    #[serde(default = "standard_sensitivity")]
    sensitivity: f64,
}

fn standard_sensitivity() -> f64 {
    DEFAULT_SENSITIVITY
}

impl RemoteMapping31 {
    fn upgrade_all(mappings: Vec<Self>) -> Vec<RemoteMapping> {
        let upgrade = |mapping: Self| RemoteMapping {
            id: mapping.id,
            source: mapping.source,
            control: mapping.control.upgrade(),
            min: mapping.min,
            max: mapping.max,
            mode: mapping.mode,
            takeover: mapping.takeover,
            sensitivity: mapping.sensitivity,
        };
        mappings.into_iter().map(upgrade).collect()
    }
}

/// What a mapping drove in format 31: no Send All among it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "ControlRef", deny_unknown_fields)]
enum ControlRef31 {
    Argument(FieldRef),
    Handle {
        control: FieldRef,
        handle: Handle,
    },
    Event {
        track: TrackId,
        event: EventRef,
    },
    EventList {
        track: TrackId,
        device: DeviceId,
    },
    EventArgument {
        track: TrackId,
        event: EventRef,
        field: FieldKey,
    },
    ClipSlot {
        track: TrackId,
        scene: SceneId,
    },
    Scene(SceneId),
    TrackSelect(TrackId),
    SceneNavigation(SceneNavigation),
    TrackStop(TrackId),
    TrackActivator(TrackId),
    TrackSolo(TrackId),
    Transport(TransportControl),
}

impl ControlRef31 {
    fn upgrade(self) -> ControlRef {
        match self {
            Self::Argument(field) => ControlRef::Argument(field),
            Self::Handle { control, handle } => ControlRef::Handle { control, handle },
            Self::Event { track, event } => ControlRef::Event { track, event },
            Self::EventList { track, device } => ControlRef::EventList { track, device },
            Self::EventArgument {
                track,
                event,
                field,
            } => ControlRef::EventArgument {
                track,
                event,
                field,
            },
            Self::ClipSlot { track, scene } => ControlRef::ClipSlot { track, scene },
            Self::Scene(scene) => ControlRef::Scene(scene),
            Self::TrackSelect(track) => ControlRef::TrackSelect(track),
            Self::SceneNavigation(control) => ControlRef::SceneNavigation(control),
            Self::TrackStop(track) => ControlRef::TrackStop(track),
            Self::TrackActivator(track) => ControlRef::TrackActivator(track),
            Self::TrackSolo(track) => ControlRef::TrackSolo(track),
            Self::Transport(control) => ControlRef::Transport(control),
        }
    }
}

/// A track, group, output or Main as format 31 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "Track", deny_unknown_fields)]
struct Track31 {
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
    devices: Vec<Device31>,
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

impl Track31 {
    /// What `Project31`'s `main` holds when a file leaves it out, as the live default did in
    /// format 31: an empty Main track with id 0.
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
            devices: Device31::upgrade_all(self.devices),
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

/// A device as formats 30 and 31 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "Device", deny_unknown_fields)]
pub(super) struct Device31 {
    id: DeviceId,
    name: String,
    #[serde(default = "yes_by_default")]
    active: bool,
    #[serde(default)]
    expanded: bool,
    kind: DeviceKind31,
}

fn yes_by_default() -> bool {
    true
}

/// The device kinds formats 30 and 31 hold: no Delivery and no Remap among them.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "DeviceKind")]
enum DeviceKind31 {
    Surface(SurfaceDevice),
    Monitor(MonitorDevice),
    Particles(Box<ParticlesDevice>),
    Triggers(super::v32::TriggersDevice32),
    #[cfg(feature = "test-kinds")]
    Probe(ProbeDevice),
    #[cfg(feature = "test-kinds")]
    Pulse(PulseDevice),
}

impl Device31 {
    fn upgrade(self) -> Device {
        Device {
            id: self.id,
            name: self.name,
            active: self.active,
            expanded: self.expanded,
            kind: match self.kind {
                DeviceKind31::Surface(surface) => DeviceKind::Surface(surface),
                DeviceKind31::Monitor(monitor) => DeviceKind::Monitor(monitor),
                DeviceKind31::Particles(particles) => DeviceKind::Particles(particles),
                DeviceKind31::Triggers(triggers) => DeviceKind::Triggers(triggers.upgrade()),
                #[cfg(feature = "test-kinds")]
                DeviceKind31::Probe(probe) => DeviceKind::Probe(probe),
                #[cfg(feature = "test-kinds")]
                DeviceKind31::Pulse(pulse) => DeviceKind::Pulse(pulse),
            },
        }
    }

    pub(super) fn upgrade_all(devices: Vec<Self>) -> Vec<Device> {
        devices.into_iter().map(Self::upgrade).collect()
    }
}

#[cfg(test)]
mod tests;
