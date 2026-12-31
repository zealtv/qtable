//! The frozen format 26 reader: format 26 shipped in release 4.3.0, and a release carries a
//! public format forward (decided 2026-12-15).
//!
//! # The rule
//!
//! This module reads exactly what format 26 holds, and nothing a later format added. A version-26
//! file that holds a field only a later format knows is refused, as any file with an unknown field
//! is (`deny_unknown_fields`). That only works while the types that read the file are format 26's
//! own, so the rule of `file/v25.rs` holds here too:
//!
//! - **Copy before you change.** Before adding a field to, removing one from or reshaping a live
//!   stored type, copy that type's present shape here, and every type between it and the file's
//!   root that isn't copied yet, then change the live type. The same goes for `file/v24.rs` and
//!   `file/v25.rs`, which copy the shapes they need on their own.
//! - **A copy never changes.** A later change edits neither a copied type's fields nor its serde
//!   attributes. It edits only [`Project26::upgrade`] and the `upgrade` of each type it reshaped,
//!   to carry the old shape into the live model.
//! - **Leaf types stay live until they change.** A type no later format touches (`Slot`, `Clip`,
//!   `Lane`...) is read through the live model. Its first change brings
//!   its copy here, under the rule above.
//!
//! A Control Surface and the definitions are read through format 29's copies
//! (`v29::SurfaceDevice29`, `v29::Definitions29`), since no format from 24 to 29 changed them.
//!
//! Format 27 adds no stored field: it lets an event's unranged Float or Int argument use the
//! Toggle or Enum control, which every format up to 26 refused. That is a rule about values the
//! live types hold, so `file::read` applies it to every frozen reader's result
//! ([`refuse_unranged_choices`]), and a format-26 file keeps the validation release 4.3.0 gave it.
//!
//! The copied chain runs from the file's root to the track, as in `file/v25.rs`, here with format
//! 26's own fields (a track's `width`, the project's `lane_label_width`): `ProjectFile26` >
//! `Project26` > `Track26`, and on to its devices (`Device26`, `DeviceKind26`), since format 28
//! adds a device kind format 26 doesn't hold. The format-26 fixtures in `tests/fixtures/format-26/` came out of the
//! format-26 writer. The policy is also in `docs/file-format.md`.
use crate::model::{self, *};
use serde::Deserialize;

/// What `file::read` hands this module: the whole file as format 26 wrote it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFile26 {
    // The header names the format; `file::load` has read and checked it already.
    #[allow(dead_code)]
    version: u32,
    project: Project26,
}

/// The project as format 26 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Project26 {
    tempo: Tempo,
    time_signature: TimeSignature,
    global_quantisation: GlobalQuantisation,
    follow_actions_enabled: bool,
    random_seed: u64,
    next_colour_index: usize,
    outputs: Vec<Track26>,
    tracks: Vec<Track26>,
    scenes: Vec<Scene>,
    main: Track26,
    mappings: Vec<super::v30::RemoteMapping30>,
    definitions: super::v29::Definitions29,
    lane_label_width: Option<u16>,
}

impl Default for Project26 {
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
            main: Track26::main(),
            mappings: Vec::new(),
            definitions: super::v29::Definitions29::default(),
            lane_label_width: None,
        }
    }
}

impl Project26 {
    /// The project in the current model. Format 26's shapes all hold in format 27.
    fn upgrade(self) -> Project {
        Project {
            tempo: self.tempo,
            time_signature: self.time_signature,
            global_quantisation: self.global_quantisation,
            follow_actions_enabled: self.follow_actions_enabled,
            random_seed: self.random_seed,
            next_colour_index: self.next_colour_index,
            outputs: self.outputs.into_iter().map(Track26::upgrade).collect(),
            tracks: self.tracks.into_iter().map(Track26::upgrade).collect(),
            scenes: self.scenes,
            main: self.main.upgrade(),
            mappings: super::v30::RemoteMapping30::upgrade_all(self.mappings),
            definitions: self.definitions.upgrade(),
            lane_label_width: self.lane_label_width,
            issued_devices: Default::default(),
        }
    }
}

/// A track, group, output or Main as format 26 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Track26 {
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
    devices: Vec<Device26>,
    #[serde(default)]
    group: Option<TrackId>,
    #[serde(default)]
    path: model::Path,
    #[serde(default)]
    fold_state: bool,
    slots: Vec<super::v28::Slot28>,
    #[serde(default)]
    output: Option<Output>,
    #[serde(default)]
    width: Option<u16>,
}

impl Track26 {
    /// What `Project26`'s `main` holds when a file leaves it out, as the live default did in
    /// format 26: an empty Main track with id 0.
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
            devices: self.devices.into_iter().map(Device26::upgrade).collect(),
            group: self.group,
            path: self.path,
            fold_state: self.fold_state,
            slots: self
                .slots
                .into_iter()
                .map(super::v28::Slot28::upgrade)
                .collect(),
            output: self.output,
            width: self.width,
        }
        .into()
    }
}

/// A device as format 26 stored it: copied when the Triggers device became a new kind, which
/// format 26 doesn't hold.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Device26 {
    id: DeviceId,
    name: String,
    #[serde(default = "yes_by_default")]
    active: bool,
    #[serde(default)]
    expanded: bool,
    kind: DeviceKind26,
}

fn yes_by_default() -> bool {
    true
}

/// The device kinds format 26 holds.
#[derive(Clone, Debug, PartialEq, Deserialize)]
enum DeviceKind26 {
    Target(super::v29::SurfaceDevice29),
    Monitor(MonitorDevice),
    Particles(Box<ParticlesDevice>),
    #[cfg(feature = "test-kinds")]
    Probe(ProbeDevice),
    #[cfg(feature = "test-kinds")]
    Pulse(PulseDevice),
}

impl Device26 {
    fn upgrade(self) -> Device {
        Device {
            id: self.id,
            name: self.name,
            active: self.active,
            expanded: self.expanded,
            kind: match self.kind {
                DeviceKind26::Target(target) => DeviceKind::Surface(target.upgrade()),
                DeviceKind26::Monitor(monitor) => DeviceKind::Monitor(monitor),
                DeviceKind26::Particles(particles) => DeviceKind::Particles(particles),
                #[cfg(feature = "test-kinds")]
                DeviceKind26::Probe(probe) => DeviceKind::Probe(probe),
                #[cfg(feature = "test-kinds")]
                DeviceKind26::Pulse(pulse) => DeviceKind::Pulse(pulse),
            },
        }
    }
}

/// Read a version-26 file's body into the current model.
pub(super) fn read(source: &str, options: &ron::Options) -> Result<Project, super::FileError> {
    Ok(options
        .from_str::<ProjectFile26>(source)
        .map_err(super::FileError::Ron)?
        .project
        .upgrade())
}

/// Refuse what format 27 first allowed, for a set read under an older header: a Float or Int
/// argument with no range on the Toggle or Enum control. Formats 24 to 26 refused it, as releases
/// 4.1.0 to 4.3.0 did, with the same words. Numeric parameter arguments always have a range, so
/// only an event's can hold it.
pub(super) fn refuse_unranged_choices(project: &Project) -> Result<(), super::FileError> {
    for definition in project.definitions.iter() {
        for (entry, fields) in definition.entries() {
            if let Some(field) = fields.iter().find(|f| {
                matches!(f.value_type, FieldType::Float | FieldType::Int)
                    && f.range.is_none()
                    && matches!(f.control, Control::Toggle | Control::Enum)
            }) {
                return Err(super::FileError::Model(ModelError(format!(
                    "definition {:?} entry {:?} argument {:?}: control is not allowed for this \
                     argument type and range (an unranged Toggle or Enum on a number needs \
                     format 27)",
                    definition.name, entry.0, field.key.0
                ))));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
