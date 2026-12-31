//! The frozen format 29 reader: format 29 shipped in release 4.6.0, and a release carries a
//! public format forward (decided 2026-12-15).
//!
//! # The rule
//!
//! This module reads exactly what format 29 holds, and nothing a later format added. A version-29
//! file that holds a field only a later format knows is refused, as any file with an unknown field
//! is (`deny_unknown_fields`). That only works while the types that read the file are format 29's
//! own, so the rule of `file/v28.rs` holds here too:
//!
//! - **Copy before you change.** Before adding a field to, removing one from or reshaping a live
//!   stored type, copy that type's present shape here, and every type between it and the file's
//!   root that isn't copied yet, then change the live type. The same goes for `file/v24.rs` to
//!   `file/v28.rs`, which copy the shapes they need or read them through the copies here.
//! - **A copy never changes.** A later change edits neither a copied type's fields nor its serde
//!   attributes. It edits only [`Project29::upgrade`] and the `upgrade` of each type it reshaped,
//!   to carry the old shape into the live model.
//! - **Leaf types stay live until they change.** A type no later format touches (`Event`,
//!   `PathVariable`...) is read through the live model. Its first change brings its copy here,
//!   under the rule above. Format 31 changed a clip's envelopes, which format 30 left as they
//!   were, so a slot is read through format 30's copy (`v30::Slot30`).
//!
//! Format 30 gave an argument its variable and a Control Surface its Send at Play switch, so two
//! chains are copied here. One runs from the file's root to the Control Surface: `ProjectFile29` >
//! `Project29` > `Track29` > `Device29` > `DeviceKind29` > `SurfaceDevice29`. The other runs down a
//! definition: `Definitions29` > `DefinitionData29` > `EventDef29` and `ParameterDef29` >
//! `FieldDef29`. No format from 24 to 29 changed a Control Surface or a definition, so the readers
//! of formats 24 to 28 read both through these copies.
//!
//! The fixtures in `tests/fixtures/format-29/` came out of the format-29 writer. The policy is also
//! in `docs/file-format.md`.
use crate::model::{self, *};
use serde::Deserialize;

/// What `file::read` hands this module: the whole file as format 29 wrote it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFile29 {
    // The header names the format; `file::load` has read and checked it already.
    #[allow(dead_code)]
    version: u32,
    project: Project29,
}

/// The project as format 29 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Project29 {
    tempo: Tempo,
    time_signature: TimeSignature,
    global_quantisation: GlobalQuantisation,
    follow_actions_enabled: bool,
    random_seed: u64,
    next_colour_index: usize,
    outputs: Vec<Track29>,
    tracks: Vec<Track29>,
    scenes: Vec<Scene>,
    main: Track29,
    mappings: Vec<super::v30::RemoteMapping30>,
    definitions: Definitions29,
    lane_label_width: Option<u16>,
}

impl Default for Project29 {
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
            main: Track29::main(),
            mappings: Vec::new(),
            definitions: Definitions29::default(),
            lane_label_width: None,
        }
    }
}

impl Project29 {
    /// The project in the current model. A Surface and an argument take what the next format gave
    /// them as it was before: a value sent at Play, and no variable.
    fn upgrade(self) -> Project {
        Project {
            tempo: self.tempo,
            time_signature: self.time_signature,
            global_quantisation: self.global_quantisation,
            follow_actions_enabled: self.follow_actions_enabled,
            random_seed: self.random_seed,
            next_colour_index: self.next_colour_index,
            outputs: self.outputs.into_iter().map(Track29::upgrade).collect(),
            tracks: self.tracks.into_iter().map(Track29::upgrade).collect(),
            scenes: self.scenes,
            main: self.main.upgrade(),
            mappings: super::v30::RemoteMapping30::upgrade_all(self.mappings),
            definitions: self.definitions.upgrade(),
            lane_label_width: self.lane_label_width,
            issued_devices: Default::default(),
        }
    }
}

/// A track, group, output or Main as format 29 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Track29 {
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
    devices: Vec<Device29>,
    #[serde(default)]
    group: Option<TrackId>,
    #[serde(default)]
    path: model::Path,
    #[serde(default)]
    fold_state: bool,
    slots: Vec<super::v30::Slot30>,
    #[serde(default)]
    output: Option<Output>,
    #[serde(default)]
    width: Option<u16>,
}

impl Track29 {
    /// What `Project29`'s `main` holds when a file leaves it out, as the live default did in
    /// format 29: an empty Main track with id 0.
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
            devices: self.devices.into_iter().map(Device29::upgrade).collect(),
            group: self.group,
            path: self.path,
            fold_state: self.fold_state,
            slots: self
                .slots
                .into_iter()
                .map(super::v30::Slot30::upgrade)
                .collect(),
            output: self.output,
            width: self.width,
        }
        .into()
    }
}

/// A device as format 29 stored it: copied so a later change to a device or its kind leaves what
/// format 29 holds alone.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Device29 {
    id: DeviceId,
    name: String,
    #[serde(default = "yes_by_default")]
    active: bool,
    #[serde(default)]
    expanded: bool,
    kind: DeviceKind29,
}

fn yes_by_default() -> bool {
    true
}

/// The device kinds format 29 holds.
#[derive(Clone, Debug, PartialEq, Deserialize)]
enum DeviceKind29 {
    Surface(SurfaceDevice29),
    Monitor(MonitorDevice),
    Particles(Box<ParticlesDevice>),
    Triggers(super::v32::TriggersDevice32),
    #[cfg(feature = "test-kinds")]
    Probe(ProbeDevice),
    #[cfg(feature = "test-kinds")]
    Pulse(PulseDevice),
}

impl Device29 {
    fn upgrade(self) -> Device {
        Device {
            id: self.id,
            name: self.name,
            active: self.active,
            expanded: self.expanded,
            kind: match self.kind {
                DeviceKind29::Surface(surface) => DeviceKind::Surface(surface.upgrade()),
                DeviceKind29::Monitor(monitor) => DeviceKind::Monitor(monitor),
                DeviceKind29::Particles(particles) => DeviceKind::Particles(particles),
                DeviceKind29::Triggers(triggers) => DeviceKind::Triggers(triggers.upgrade()),
                #[cfg(feature = "test-kinds")]
                DeviceKind29::Probe(probe) => DeviceKind::Probe(probe),
                #[cfg(feature = "test-kinds")]
                DeviceKind29::Pulse(pulse) => DeviceKind::Pulse(pulse),
            },
        }
    }
}

/// Read a version-29 file's body into the current model.
pub(super) fn read(source: &str, options: &ron::Options) -> Result<Project, super::FileError> {
    Ok(options
        .from_str::<ProjectFile29>(source)
        .map_err(super::FileError::Ron)?
        .project
        .upgrade())
}

/// A Control Surface as formats 24 to 29 stored it (`Target`, up to 28).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "SurfaceDevice", deny_unknown_fields)]
pub(super) struct SurfaceDevice29 {
    definition: DefinitionId,
    #[serde(default)]
    path: model::Path,
    #[serde(default)]
    variables: Vec<PathVariable>,
    #[serde(default)]
    values: SurfaceValues,
}

impl SurfaceDevice29 {
    pub(super) fn upgrade(self) -> SurfaceDevice {
        SurfaceDevice {
            definition: self.definition,
            path: self.path,
            // Up to format 29 every Surface sent its values at Play.
            send_at_play: true,
            variables: self.variables,
            values: self.values,
        }
    }
}

/// The set's definitions as formats 24 to 29 stored them.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(transparent)]
pub(super) struct Definitions29(Vec<DefinitionData29>);

impl Definitions29 {
    pub(super) fn upgrade(self) -> Definitions {
        Definitions::kept(self.0.into_iter().map(DefinitionData29::upgrade))
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "Definition", deny_unknown_fields)]
struct DefinitionData29 {
    id: DefinitionId,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    source: Option<DefinitionSource>,
    #[serde(default)]
    events: Vec<EventDef29>,
    #[serde(default)]
    parameters: Vec<ParameterDef29>,
}

impl DefinitionData29 {
    fn upgrade(self) -> DefinitionData {
        DefinitionData {
            id: self.id,
            name: self.name,
            description: self.description,
            source: self.source,
            events: self.events.into_iter().map(EventDef29::upgrade).collect(),
            parameters: self
                .parameters
                .into_iter()
                .map(ParameterDef29::upgrade)
                .collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "EventDef", deny_unknown_fields)]
struct EventDef29 {
    key: EntryKey,
    #[serde(default)]
    name: String,
    path: OscAddress,
    #[serde(default)]
    description: String,
    #[serde(default)]
    fields: Vec<FieldDef29>,
    #[serde(default)]
    trigger_encoding: TriggerEncoding,
    #[serde(default)]
    source: Option<EntrySource>,
}

impl EventDef29 {
    fn upgrade(self) -> EventDef {
        EventDef {
            key: self.key,
            name: self.name,
            path: self.path,
            description: self.description,
            fields: self.fields.into_iter().map(FieldDef29::upgrade).collect(),
            trigger_encoding: self.trigger_encoding,
            source: self.source,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "ParameterDef", deny_unknown_fields)]
struct ParameterDef29 {
    key: EntryKey,
    #[serde(default)]
    name: String,
    path: OscAddress,
    #[serde(default)]
    description: String,
    fields: Vec<FieldDef29>,
    #[serde(default)]
    send_mode: SendMode,
    #[serde(default)]
    source: Option<EntrySource>,
}

impl ParameterDef29 {
    fn upgrade(self) -> ParameterDef {
        ParameterDef {
            key: self.key,
            name: self.name,
            path: self.path,
            description: self.description,
            fields: self.fields.into_iter().map(FieldDef29::upgrade).collect(),
            send_mode: self.send_mode,
            source: self.source,
        }
    }
}

/// An argument as formats 24 to 29 stored it, which always had a control of its own.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "FieldDef", deny_unknown_fields)]
struct FieldDef29 {
    key: FieldKey,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    value_type: FieldType,
    control: Control,
    #[serde(default)]
    range: Option<[f64; 2]>,
    #[serde(default)]
    options: Vec<EnumOption>,
    default: OscArgument,
    #[serde(default)]
    threshold: f64,
    #[serde(default)]
    source: Option<FieldSource>,
}

impl FieldDef29 {
    fn upgrade(self) -> FieldDef {
        FieldDef {
            key: self.key,
            name: self.name,
            description: self.description,
            value_type: self.value_type,
            control: self.control,
            range: self.range,
            options: self.options,
            default: self.default,
            threshold: self.threshold,
            variable: None,
            joint: None,
            source: self.source,
            set_aside: SetAside::default(),
        }
    }
}

#[cfg(test)]
mod tests;
