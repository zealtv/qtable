//! The frozen format 24 reader: the first one kept since format 16, because format 24 shipped in
//! release 4.1.0 and a later release carries a public format forward (decided 2026-12-15).
//!
//! # The rule
//!
//! This module reads exactly what format 24 holds, and nothing a later format added. A version-24
//! file that holds a field only format 25 knows is refused, as any file with an unknown field is
//! (`deny_unknown_fields`). That only works while the types that read the file are format 24's
//! own, so:
//!
//! - **Copy before you change.** Before adding a field to, removing one from or reshaping a live
//!   stored type, copy that type's present shape here, and every type between it and the file's
//!   root that isn't copied yet, then change the live type. A field added to a live type while this
//!   module still reads it through the live type would be accepted from a version-24 file. That
//!   breaks the freeze, and the compiler won't say so.
//! - **A copy never changes.** A later change edits neither a copied type's fields nor its serde
//!   attributes. It edits only [`Project24::upgrade`] and the `upgrade` of each type it reshaped,
//!   to carry the old shape into the live model.
//! - **Leaf types stay live until they change.** A type no later format touches (`BeatTime`,
//!   `Colour`, `Scene`...) is read through the live model, as formats 8 to
//!   14 did. Its first change brings its copy here, under the rule above.
//!
//! A Control Surface and the definitions are read through format 29's copies
//! (`v29::SurfaceDevice29`, `v29::Definitions29`), since no format from 24 to 29 changed them.
//!
//! The copied chain today runs from the file's root to the message lane, which format 25 reshapes:
//! `ProjectFile24` > `Project24` > `Track24` > `Slot24` > `Clip24` > `Lane24` > `MessageLane24`.
//! A track's devices are copied too (`Device24`, `DeviceKind24`), since format 28 adds a device
//! kind format 24 doesn't hold.
//! The format-24 fixtures in `tests/fixtures/format-24/` came out of the format-24 writer; the
//! tests below read them through this module and plant unknown fields in each copied struct.
//! The policy is also in `docs/file-format.md`.
use crate::model::{self, *};
use serde::Deserialize;

/// What `file::read` hands this module: the whole file as format 24 wrote it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFile24 {
    // The header names the format; `file::load` has read and checked it already.
    #[allow(dead_code)]
    version: u32,
    project: Project24,
}

/// The project as format 24 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Project24 {
    tempo: Tempo,
    time_signature: TimeSignature,
    global_quantisation: GlobalQuantisation,
    follow_actions_enabled: bool,
    random_seed: u64,
    next_colour_index: usize,
    outputs: Vec<Track24>,
    tracks: Vec<Track24>,
    scenes: Vec<Scene>,
    main: Track24,
    mappings: Vec<super::v30::RemoteMapping30>,
    definitions: super::v29::Definitions29,
}

impl Default for Project24 {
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
            main: Track24::main(),
            mappings: Vec::new(),
            definitions: super::v29::Definitions29::default(),
        }
    }
}

impl Project24 {
    /// The project in the current model. Format 24's shapes all hold in format 25 so far.
    fn upgrade(self) -> Project {
        Project {
            tempo: self.tempo,
            time_signature: self.time_signature,
            global_quantisation: self.global_quantisation,
            follow_actions_enabled: self.follow_actions_enabled,
            random_seed: self.random_seed,
            next_colour_index: self.next_colour_index,
            outputs: self.outputs.into_iter().map(Track24::upgrade).collect(),
            tracks: self.tracks.into_iter().map(Track24::upgrade).collect(),
            scenes: self.scenes,
            main: self.main.upgrade(),
            mappings: super::v30::RemoteMapping30::upgrade_all(self.mappings),
            definitions: self.definitions.upgrade(),
            lane_label_width: None,
            issued_devices: Default::default(),
        }
    }
}

/// A track, group, output or Main as format 24 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Track24 {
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
    devices: Vec<Device24>,
    #[serde(default)]
    group: Option<TrackId>,
    #[serde(default)]
    path: model::Path,
    #[serde(default)]
    fold_state: bool,
    slots: Vec<Slot24>,
    #[serde(default)]
    output: Option<Output>,
}

impl Track24 {
    /// What `Project24`'s `main` holds when a file leaves it out, as the live default did in
    /// format 24: an empty Main track with id 0.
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
            devices: self.devices.into_iter().map(Device24::upgrade).collect(),
            group: self.group,
            path: self.path,
            fold_state: self.fold_state,
            slots: self.slots.into_iter().map(Slot24::upgrade).collect(),
            output: self.output,
            width: None,
        }
        .into()
    }
}

/// A grid slot as format 24 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Slot24 {
    clip: Option<Clip24>,
    #[serde(alias = "stop_button")]
    has_stop_button: bool,
}

impl Default for Slot24 {
    fn default() -> Self {
        Self {
            clip: None,
            has_stop_button: true,
        }
    }
}

impl Slot24 {
    fn upgrade(self) -> Slot {
        Slot {
            clip: self.clip.map(Clip24::upgrade),
            has_stop_button: self.has_stop_button,
        }
    }
}

fn looping() -> bool {
    true
}

/// A clip as format 24 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Clip24 {
    id: ClipId,
    name: String,
    #[serde(default = "unset_colour")]
    colour: Colour,
    start: BeatTime,
    end: BeatTime,
    loop_start: BeatTime,
    loop_end: BeatTime,
    #[serde(default = "looping")]
    looping: bool,
    #[serde(default)]
    quantisation: LaunchQuantisation,
    #[serde(default)]
    launch_mode: LaunchMode,
    #[serde(default)]
    legato: bool,
    #[serde(default)]
    follow_actions: ClipFollowActions,
    #[serde(default)]
    lanes: Vec<Lane24>,
    #[serde(default)]
    events: Vec<super::v28::Event28>,
}

impl Clip24 {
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
            // Format 24 had no Clip Activator: every clip was active.
            active: true,
            follow_actions: self.follow_actions,
            lanes: self.lanes.into_iter().map(Lane24::upgrade).collect(),
            events: self
                .events
                .into_iter()
                .map(super::v28::Event28::upgrade)
                .collect(),
            // Format 35 added scripts.
            script: String::new(),
        }
    }
}

/// A clip's lane as format 24 stored it: events of a Target, a message, or an envelope.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
enum Lane24 {
    Events(EventLane),
    Message(MessageLane24),
    Envelope(super::v30::AutomationEnvelope30),
}

impl Lane24 {
    fn upgrade(self) -> Lane {
        match self {
            Self::Events(lane) => Lane::Events(lane),
            Self::Message(lane) => Lane::Message(lane.upgrade()),
            Self::Envelope(envelope) => Lane::Envelope(envelope.upgrade()),
        }
    }
}

/// A clip-owned message as format 24 stored it: a key, an address and typed values.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct MessageLane24 {
    key: MessageKey,
    path: OscAddress,
    arguments: Vec<OscArgument>,
}

impl MessageLane24 {
    fn upgrade(self) -> MessageLane {
        MessageLane {
            key: self.key,
            // Read as literal text: format 24 holds no expression, so a brace in a version-24
            // path stays text, which validation refuses.
            block: MessageBlock::single(
                MessagePath::literal(self.path),
                self.arguments
                    .into_iter()
                    .map(MessageArgument::from)
                    .collect(),
            ),
        }
    }
}

/// A device as format 24 stored it: copied when the Triggers device became a new kind, which
/// format 24 doesn't hold.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Device24 {
    id: DeviceId,
    name: String,
    #[serde(default = "yes_by_default")]
    active: bool,
    #[serde(default)]
    expanded: bool,
    kind: DeviceKind24,
}

fn yes_by_default() -> bool {
    true
}

/// The device kinds format 24 holds.
#[derive(Clone, Debug, PartialEq, Deserialize)]
enum DeviceKind24 {
    Target(super::v29::SurfaceDevice29),
    Monitor(MonitorDevice),
    Particles(Box<ParticlesDevice>),
    #[cfg(feature = "test-kinds")]
    Probe(ProbeDevice),
    #[cfg(feature = "test-kinds")]
    Pulse(PulseDevice),
}

impl Device24 {
    fn upgrade(self) -> Device {
        Device {
            id: self.id,
            name: self.name,
            active: self.active,
            expanded: self.expanded,
            kind: match self.kind {
                DeviceKind24::Target(target) => DeviceKind::Surface(target.upgrade()),
                DeviceKind24::Monitor(monitor) => DeviceKind::Monitor(monitor),
                DeviceKind24::Particles(particles) => DeviceKind::Particles(particles),
                #[cfg(feature = "test-kinds")]
                DeviceKind24::Probe(probe) => DeviceKind::Probe(probe),
                #[cfg(feature = "test-kinds")]
                DeviceKind24::Pulse(pulse) => DeviceKind::Pulse(pulse),
            },
        }
    }
}

/// Read a version-24 file's body into the current model.
pub(super) fn read(source: &str, options: &ron::Options) -> Result<Project, super::FileError> {
    Ok(options
        .from_str::<ProjectFile24>(source)
        .map_err(super::FileError::Ron)?
        .project
        .upgrade())
}

#[cfg(test)]
mod tests;
