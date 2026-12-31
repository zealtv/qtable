//! The frozen format 25 reader: format 25 shipped in release 4.2.0, and a release carries a
//! public format forward (decided 2026-12-15).
//!
//! # The rule
//!
//! This module reads exactly what format 25 holds, and nothing a later format added. A version-25
//! file that holds a field only format 26 knows is refused, as any file with an unknown field is
//! (`deny_unknown_fields`). That only works while the types that read the file are format 25's
//! own, so:
//!
//! - **Copy before you change.** Before adding a field to, removing one from or reshaping a live
//!   stored type, copy that type's present shape here, and every type between it and the file's
//!   root that isn't copied yet, then change the live type. A field added to a live type while this
//!   module still reads it through the live type would be accepted from a version-25 file. That
//!   breaks the freeze, and the compiler won't say so. The same goes for `file/v24.rs`, which
//!   copies the shapes it needs on its own.
//! - **A copy never changes.** A later change edits neither a copied type's fields nor its serde
//!   attributes. It edits only [`Project25::upgrade`] and the `upgrade` of each type it reshaped,
//!   to carry the old shape into the live model.
//! - **Leaf types stay live until they change.** A type no later format touches (`Slot`, `Clip`,
//!   `Lane`, `BeatTime`, `Colour`...) is read through the live model, as
//!   formats 8 to 14 did. Its first change brings its copy here, under the rule above. That
//!   includes the expression text a message lane holds: it is read as the live model reads it, so
//!   this reader takes whatever expression text the live reader takes.
//!
//! A Control Surface and the definitions are read through format 29's copies
//! (`v29::SurfaceDevice29`, `v29::Definitions29`), since no format from 24 to 29 changed them.
//!
//! The copied chain today runs from the file's root to the track, which the widths saved with
//! the set reshape in format 26: `ProjectFile25` > `Project25` > `Track25`,
//! and on to its devices (`Device25`, `DeviceKind25`), since format 28 adds a device kind format
//! 25 doesn't hold. The format-25
//! fixtures in `tests/fixtures/format-25/` came out of the format-25 writer; the tests below read
//! them through this module and plant unknown fields in each copied struct. The policy is also in
//! `docs/file-format.md`.
use crate::model::{self, *};
use serde::Deserialize;

/// What `file::read` hands this module: the whole file as format 25 wrote it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFile25 {
    // The header names the format; `file::load` has read and checked it already.
    #[allow(dead_code)]
    version: u32,
    project: Project25,
}

/// The project as format 25 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Project25 {
    tempo: Tempo,
    time_signature: TimeSignature,
    global_quantisation: GlobalQuantisation,
    follow_actions_enabled: bool,
    random_seed: u64,
    next_colour_index: usize,
    outputs: Vec<Track25>,
    tracks: Vec<Track25>,
    scenes: Vec<Scene>,
    main: Track25,
    mappings: Vec<super::v30::RemoteMapping30>,
    definitions: super::v29::Definitions29,
}

impl Default for Project25 {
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
            main: Track25::main(),
            mappings: Vec::new(),
            definitions: super::v29::Definitions29::default(),
        }
    }
}

impl Project25 {
    /// The project in the current model. Format 25's shapes all hold in format 26 so far.
    fn upgrade(self) -> Project {
        Project {
            tempo: self.tempo,
            time_signature: self.time_signature,
            global_quantisation: self.global_quantisation,
            follow_actions_enabled: self.follow_actions_enabled,
            random_seed: self.random_seed,
            next_colour_index: self.next_colour_index,
            outputs: self.outputs.into_iter().map(Track25::upgrade).collect(),
            tracks: self.tracks.into_iter().map(Track25::upgrade).collect(),
            scenes: self.scenes,
            main: self.main.upgrade(),
            mappings: super::v30::RemoteMapping30::upgrade_all(self.mappings),
            definitions: self.definitions.upgrade(),
            lane_label_width: None,
            issued_devices: Default::default(),
        }
    }
}

/// A track, group, output or Main as format 25 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Track25 {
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
    devices: Vec<Device25>,
    #[serde(default)]
    group: Option<TrackId>,
    #[serde(default)]
    path: model::Path,
    #[serde(default)]
    fold_state: bool,
    slots: Vec<super::v28::Slot28>,
    #[serde(default)]
    output: Option<Output>,
}

impl Track25 {
    /// What `Project25`'s `main` holds when a file leaves it out, as the live default did in
    /// format 25: an empty Main track with id 0.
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
            devices: self.devices.into_iter().map(Device25::upgrade).collect(),
            group: self.group,
            path: self.path,
            fold_state: self.fold_state,
            slots: self
                .slots
                .into_iter()
                .map(super::v28::Slot28::upgrade)
                .collect(),
            output: self.output,
            width: None,
        }
        .into()
    }
}

/// A device as format 25 stored it: copied when the Triggers device became a new kind, which
/// format 25 doesn't hold.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Device25 {
    id: DeviceId,
    name: String,
    #[serde(default = "yes_by_default")]
    active: bool,
    #[serde(default)]
    expanded: bool,
    kind: DeviceKind25,
}

fn yes_by_default() -> bool {
    true
}

/// The device kinds format 25 holds.
#[derive(Clone, Debug, PartialEq, Deserialize)]
enum DeviceKind25 {
    Target(super::v29::SurfaceDevice29),
    Monitor(MonitorDevice),
    Particles(Box<ParticlesDevice>),
    #[cfg(feature = "test-kinds")]
    Probe(ProbeDevice),
    #[cfg(feature = "test-kinds")]
    Pulse(PulseDevice),
}

impl Device25 {
    fn upgrade(self) -> Device {
        Device {
            id: self.id,
            name: self.name,
            active: self.active,
            expanded: self.expanded,
            kind: match self.kind {
                DeviceKind25::Target(target) => DeviceKind::Surface(target.upgrade()),
                DeviceKind25::Monitor(monitor) => DeviceKind::Monitor(monitor),
                DeviceKind25::Particles(particles) => DeviceKind::Particles(particles),
                #[cfg(feature = "test-kinds")]
                DeviceKind25::Probe(probe) => DeviceKind::Probe(probe),
                #[cfg(feature = "test-kinds")]
                DeviceKind25::Pulse(pulse) => DeviceKind::Pulse(pulse),
            },
        }
    }
}

/// Read a version-25 file's body into the current model.
pub(super) fn read(source: &str, options: &ron::Options) -> Result<Project, super::FileError> {
    Ok(options
        .from_str::<ProjectFile25>(source)
        .map_err(super::FileError::Ron)?
        .project
        .upgrade())
}

#[cfg(test)]
mod tests;
