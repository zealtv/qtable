//! The frozen format 32 reader: format 32 shipped in release 4.12.0, and a release carries a
//! public format forward (decided 2026-12-15).
//!
//! # The rule
//!
//! This module reads exactly what format 32 holds, and nothing a later format added. A version-32
//! file that holds a field only a later format knows is refused, as any file with an unknown field
//! is (`deny_unknown_fields`). That only works while the types that read the file are format 32's
//! own, so the rule of `file/v31.rs` holds here too:
//!
//! - **Copy before you change.** Before adding a field to, removing one from or reshaping a live
//!   stored type, copy that type's present shape here, and every type between it and the file's
//!   root that isn't copied yet, then change the live type. The same goes for `file/v24.rs` to
//!   `file/v31.rs`, which copy the shapes they need or read them through the copies here.
//! - **A copy never changes.** A later change edits neither a copied type's fields nor its serde
//!   attributes. It edits only [`Project32::upgrade`] and the `upgrade` of each type it reshaped,
//!   to carry the old shape into the live model.
//! - **Leaf types stay live until they change.** A type no later format touches (`Lane`,
//!   `Definitions`, `RemoteMapping`, `MessageLine`...) is read through the live model. Its first
//!   change brings its copy here, under the rule above.
//!
//! Format 33 lets a Triggers row fire on a stop, so one chain is copied here, from the file's root to
//! a row: `ProjectFile32` > `Project32` > `Track32` > `Device32` > `DeviceKind32` >
//! `TriggersDevice32` > `TriggerRow32`. A row has had this shape since format 29, so the readers of
//! formats 29 to 31 read a Triggers device through the copy here too.
//!
//! The fixtures in `tests/fixtures/format-32/` came out of the format-32 writer. The policy is also
//! in `docs/file-format.md`.
use crate::model::{self, *};
use serde::{Deserialize, Deserializer};

/// What `file::read` hands this module: the whole file as format 32 wrote it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFile32 {
    // The header names the format; `file::load` has read and checked it already.
    #[allow(dead_code)]
    version: u32,
    project: Project32,
}

/// The project as format 32 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Project32 {
    tempo: Tempo,
    time_signature: TimeSignature,
    global_quantisation: GlobalQuantisation,
    follow_actions_enabled: bool,
    random_seed: u64,
    next_colour_index: usize,
    outputs: Vec<Track32>,
    tracks: Vec<Track32>,
    scenes: Vec<Scene>,
    main: Track32,
    mappings: Vec<RemoteMapping>,
    definitions: Definitions,
    lane_label_width: Option<u16>,
}

impl Default for Project32 {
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
            main: Track32::main(),
            mappings: Vec::new(),
            definitions: Definitions::default(),
            lane_label_width: None,
        }
    }
}

impl Project32 {
    /// The project in the current model: format 33 only gives a Triggers row a field, off in every
    /// older set.
    fn upgrade(self) -> Project {
        Project {
            tempo: self.tempo,
            time_signature: self.time_signature,
            global_quantisation: self.global_quantisation,
            follow_actions_enabled: self.follow_actions_enabled,
            random_seed: self.random_seed,
            next_colour_index: self.next_colour_index,
            outputs: self.outputs.into_iter().map(Track32::upgrade).collect(),
            tracks: self.tracks.into_iter().map(Track32::upgrade).collect(),
            scenes: self.scenes,
            main: self.main.upgrade(),
            mappings: self.mappings,
            definitions: self.definitions,
            lane_label_width: self.lane_label_width,
            issued_devices: Default::default(),
        }
    }
}

/// Read a version-32 file's body into the current model.
pub(super) fn read(source: &str, options: &ron::Options) -> Result<Project, super::FileError> {
    Ok(options
        .from_str::<ProjectFile32>(source)
        .map_err(super::FileError::Ron)?
        .project
        .upgrade())
}

/// A track, group, output or Main as format 32 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "Track", deny_unknown_fields)]
struct Track32 {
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
    devices: Vec<Device32>,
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

impl Track32 {
    /// What `Project32`'s `main` holds when a file leaves it out, as the live default did in
    /// format 32: an empty Main track with id 0.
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
            devices: Device32::upgrade_all(self.devices),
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

/// A device as format 32 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "Device", deny_unknown_fields)]
struct Device32 {
    id: DeviceId,
    name: String,
    #[serde(default = "yes_by_default")]
    active: bool,
    #[serde(default)]
    expanded: bool,
    kind: DeviceKind32,
}

fn yes_by_default() -> bool {
    true
}

/// The device kinds format 32 holds.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "DeviceKind")]
enum DeviceKind32 {
    Surface(SurfaceDevice),
    Monitor(MonitorDevice),
    Particles(Box<ParticlesDevice>),
    Triggers(TriggersDevice32),
    Delivery(DeliveryDevice),
    Remap(RemapDevice),
    #[cfg(feature = "test-kinds")]
    Probe(ProbeDevice),
    #[cfg(feature = "test-kinds")]
    Pulse(PulseDevice),
}

impl Device32 {
    fn upgrade(self) -> Device {
        Device {
            id: self.id,
            name: self.name,
            active: self.active,
            expanded: self.expanded,
            kind: match self.kind {
                DeviceKind32::Surface(surface) => DeviceKind::Surface(surface),
                DeviceKind32::Monitor(monitor) => DeviceKind::Monitor(monitor),
                DeviceKind32::Particles(particles) => DeviceKind::Particles(particles),
                DeviceKind32::Triggers(triggers) => DeviceKind::Triggers(triggers.upgrade()),
                DeviceKind32::Delivery(delivery) => DeviceKind::Delivery(delivery),
                DeviceKind32::Remap(remap) => DeviceKind::Remap(remap),
                #[cfg(feature = "test-kinds")]
                DeviceKind32::Probe(probe) => DeviceKind::Probe(probe),
                #[cfg(feature = "test-kinds")]
                DeviceKind32::Pulse(pulse) => DeviceKind::Pulse(pulse),
            },
        }
    }

    fn upgrade_all(devices: Vec<Self>) -> Vec<Device> {
        devices.into_iter().map(Self::upgrade).collect()
    }
}

/// A Triggers device as formats 29 to 32 stored it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename = "TriggersDevice", default, deny_unknown_fields)]
pub(super) struct TriggersDevice32 {
    path: model::Path,
    entries: Vec<TriggerRow32>,
}

impl TriggersDevice32 {
    pub(super) fn upgrade(self) -> TriggersDevice {
        TriggersDevice {
            path: self.path,
            entries: self
                .entries
                .into_iter()
                .map(TriggerRow32::upgrade)
                .collect(),
        }
    }
}

/// A Triggers row as formats 29 to 32 stored it: one message as `path` and `arguments`, any other
/// block as `lines`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "StoredTriggerRow32")]
struct TriggerRow32 {
    key: EntryKey,
    name: String,
    block: MessageBlock,
}

#[derive(Deserialize)]
#[serde(rename = "TriggerRow", deny_unknown_fields)]
struct StoredTriggerRow32 {
    key: EntryKey,
    #[serde(default)]
    name: String,
    #[serde(default, deserialize_with = "present")]
    path: Option<MessagePath>,
    #[serde(default, deserialize_with = "present")]
    arguments: Option<Vec<MessageArgument>>,
    #[serde(default, deserialize_with = "present")]
    lines: Option<Vec<MessageLine>>,
}

/// A field that is there, as its value: RON would otherwise want `Some(...)` around it.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

impl TryFrom<StoredTriggerRow32> for TriggerRow32 {
    type Error = ModelError;
    fn try_from(row: StoredTriggerRow32) -> Result<Self, ModelError> {
        let block = match (row.path, row.arguments, row.lines) {
            (Some(path), arguments, None) => {
                MessageBlock::single(path, arguments.unwrap_or_default())
            }
            (None, None, Some(lines)) => MessageBlock { lines },
            _ => {
                return Err(ModelError(
                    "store either path and arguments or lines, never both".into(),
                ));
            }
        };
        Ok(Self {
            key: row.key,
            name: row.name,
            block,
        })
    }
}

impl TriggerRow32 {
    fn upgrade(self) -> TriggerRow {
        TriggerRow {
            key: self.key,
            name: self.name,
            block: self.block,
            // Up to format 32 no row fired on a stop.
            on_stop: false,
        }
    }
}

#[cfg(test)]
mod tests;
