//! The frozen format 34 reader: format 34 shipped in release 4.15.0, and a release carries a
//! public format forward (decided 2026-12-15).
//!
//! # The rule
//!
//! This module reads exactly what format 34 holds, and nothing a later format added. A version-34
//! file that holds a field or a value only a later format knows is refused, as any file with an unknown
//! field is (`deny_unknown_fields`). That only works while the types that read the file are format 34's
//! own, so the rule of `file/v33.rs` holds here too:
//!
//! - **Copy before you change.** Before adding a field to, removing one from or reshaping a live
//!   stored type, copy that type's present shape here, and every type between it and the file's
//!   root that isn't copied yet, then change the live type. The same goes for `file/v24.rs` to
//!   `file/v33.rs`, which copy the shapes they need or read them through the copies here.
//! - **A copy never changes.** A later change edits neither a copied type's fields nor its serde
//!   attributes. It edits only [`Project34::upgrade`] and the `upgrade` of each type it reshaped,
//!   to carry the old shape into the live model.
//! - **Leaf types stay live until they change.** A type no later format touches (`Lane`, `Event`,
//!   `Device`, `Definitions`...) is read through the live model. Its first change brings its
//!   copy here, under the rule above.
//!
//! Format 35 adds to a clip, so one chain is copied here, from the file's root to the clip:
//! `ProjectFile34` > `Project34` > `Track34` > `Slot34` > `Clip34`. It also adds a Send Mode, Off: a
//! new value of a leaf, which [`refuse_send_mode_off`] refuses under every older header.
//!
//! The fixtures in `tests/fixtures/format-34/` came out of the format-34 writer. The policy is also
//! in `docs/file-format.md`.
use crate::model::{self, *};
use serde::Deserialize;

/// What `file::read` hands this module: the whole file as format 34 wrote it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFile34 {
    // The header names the format; `file::load` has read and checked it already.
    #[allow(dead_code)]
    version: u32,
    project: Project34,
}

/// The project as format 34 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Project34 {
    tempo: Tempo,
    time_signature: TimeSignature,
    global_quantisation: GlobalQuantisation,
    follow_actions_enabled: bool,
    random_seed: u64,
    next_colour_index: usize,
    outputs: Vec<Track34>,
    tracks: Vec<Track34>,
    scenes: Vec<Scene>,
    main: Track34,
    mappings: Vec<RemoteMapping>,
    definitions: Definitions,
    lane_label_width: Option<u16>,
}

impl Default for Project34 {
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
            main: Track34::main(),
            mappings: Vec::new(),
            definitions: Definitions::default(),
            lane_label_width: None,
        }
    }
}

impl Project34 {
    /// The project in the current model: format 35 only adds, so nothing changes its shape.
    fn upgrade(self) -> Project {
        Project {
            tempo: self.tempo,
            time_signature: self.time_signature,
            global_quantisation: self.global_quantisation,
            follow_actions_enabled: self.follow_actions_enabled,
            random_seed: self.random_seed,
            next_colour_index: self.next_colour_index,
            outputs: self.outputs.into_iter().map(Track34::upgrade).collect(),
            tracks: self.tracks.into_iter().map(Track34::upgrade).collect(),
            scenes: self.scenes,
            main: self.main.upgrade(),
            mappings: self.mappings,
            definitions: self.definitions,
            lane_label_width: self.lane_label_width,
            issued_devices: Default::default(),
        }
    }
}

/// Read a version-34 file's body into the current model.
pub(super) fn read(source: &str, options: &ron::Options) -> Result<Project, super::FileError> {
    Ok(options
        .from_str::<ProjectFile34>(source)
        .map_err(super::FileError::Ron)?
        .project
        .upgrade())
}

/// A track, group, output or Main as format 34 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "Track", deny_unknown_fields)]
struct Track34 {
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
    devices: Vec<Device>,
    #[serde(default)]
    group: Option<TrackId>,
    #[serde(default)]
    path: model::Path,
    #[serde(default)]
    fold_state: bool,
    slots: Vec<Slot34>,
    #[serde(default)]
    output: Option<Output>,
    #[serde(default)]
    width: Option<u16>,
}

impl Track34 {
    /// What `Project34`'s `main` holds when a file leaves it out, as the live default did in
    /// format 34: an empty Main track with id 0.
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
            devices: self.devices,
            group: self.group,
            path: self.path,
            fold_state: self.fold_state,
            slots: self.slots.into_iter().map(Slot34::upgrade).collect(),
            output: self.output,
            width: self.width,
        }
        .into()
    }
}

/// A slot as formats 31 to 34 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "Slot", default, deny_unknown_fields)]
pub(super) struct Slot34 {
    clip: Option<Clip34>,
    #[serde(alias = "stop_button")]
    has_stop_button: bool,
}

impl Default for Slot34 {
    fn default() -> Self {
        Self {
            clip: None,
            has_stop_button: true,
        }
    }
}

impl Slot34 {
    pub(super) fn upgrade(self) -> Slot {
        Slot {
            clip: self.clip.map(Clip34::upgrade),
            has_stop_button: self.has_stop_button,
        }
    }
}

/// A clip as formats 31 to 34 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "Clip", deny_unknown_fields)]
struct Clip34 {
    id: ClipId,
    name: String,
    #[serde(default = "unset_colour")]
    colour: Colour,
    start: BeatTime,
    end: BeatTime,
    loop_start: BeatTime,
    loop_end: BeatTime,
    #[serde(default = "yes_by_default")]
    looping: bool,
    #[serde(default)]
    quantisation: LaunchQuantisation,
    #[serde(default)]
    launch_mode: LaunchMode,
    #[serde(default)]
    legato: bool,
    #[serde(default = "yes_by_default")]
    active: bool,
    #[serde(default)]
    follow_actions: ClipFollowActions,
    #[serde(default)]
    lanes: Vec<Lane>,
    #[serde(default)]
    events: Vec<Event>,
}

fn yes_by_default() -> bool {
    true
}

impl Clip34 {
    fn upgrade(self) -> Clip {
        Clip {
            id: self.id,
            name: self.name,
            colour: self.colour,
            start: self.start,
            end: self.end,
            loop_start: self.loop_start,
            loop_end: self.loop_end,
            looping: self.looping,
            quantisation: self.quantisation,
            launch_mode: self.launch_mode,
            legato: self.legato,
            active: self.active,
            follow_actions: self.follow_actions,
            lanes: self.lanes,
            events: self.events,
            // Format 35 added scripts.
            script: String::new(),
        }
    }
}

/// Refuse what format 35 first allowed, for a set read under an older header: a parameter whose Send
/// Mode is Off. The type that holds it is a leaf every reader reads through the live model.
pub(super) fn refuse_send_mode_off(project: &Project) -> Result<(), super::FileError> {
    for definition in project.definitions.iter() {
        let mut parameters = definition.parameters.iter();
        if let Some(off) = parameters.find(|p| p.send_mode == SendMode::Off) {
            return Err(super::FileError::Model(ModelError(format!(
                "definition {:?} entry {:?}: Send Mode Off needs format 35",
                definition.name, off.key.0
            ))));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
