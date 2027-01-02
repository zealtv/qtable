//! The frozen format 28 reader: format 28 shipped in release 4.5.0, and a release carries a
//! public format forward (decided 2026-12-15).
//!
//! # The rule
//!
//! This module reads exactly what format 28 holds, and nothing a later format added. A version-28
//! file that holds a field only a later format knows is refused, as any file with an unknown field
//! is (`deny_unknown_fields`). That only works while the types that read the file are format 28's
//! own, so the rule of `file/v27.rs` holds here too:
//!
//! - **Copy before you change.** Before adding a field to, removing one from or reshaping a live
//!   stored type, copy that type's present shape here, and every type between it and the file's
//!   root that isn't copied yet, then change the live type. The same goes for `file/v24.rs` to
//!   `file/v27.rs`, which copy the shapes they need on their own.
//! - **A copy never changes.** A later change edits neither a copied type's fields nor its serde
//!   attributes. It edits only [`Project28::upgrade`] and the `upgrade` of each type it reshaped,
//!   to carry the old shape into the live model.
//! - **Leaf types stay live until they change.** A type no later format touches (`Slot`, `Clip`,
//!   `Lane`...) is read through the live model. Its first change brings
//!   its copy here, under the rule above.
//!
//! A Control Surface and the definitions are read through format 29's copies
//! (`v29::SurfaceDevice29`, `v29::Definitions29`), since no format from 24 to 29 changed them.
//!
//! Format 28 stores the Triggers device kind and takes a target reference as text inside a stored
//! expression; it holds no field the next format lacks.
//!
//! The copied chain runs from the file's root to the device kind, as in `file/v27.rs`:
//! `ProjectFile28` > `Project28` > `Track28` > `Device28` > `DeviceKind28`, so the next format may
//! add a field to a track or device, or a device kind, without changing what this reader accepts.
//! Format 29 copied the clip's chain too, `Slot28` > `Clip28` > `Lane28` and `Event28`, when it gave
//! a message lane its lines and a hit its chance; `file/v24.rs` to `file/v27.rs` read clips and
//! hits through these copies.
//! Six of the fixtures in `tests/fixtures/format-28/` came out of the format-28 writer;
//! `path-variables.ron`, `unranged-choices.ron` and `widths.ron` are the format-27 fixtures with the
//! header changed, since format 28 changed no shape they hold. The policy is also in
//! `docs/file-format.md`.
use crate::model::{self, *};
use serde::Deserialize;

/// What `file::read` hands this module: the whole file as format 28 wrote it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFile28 {
    // The header names the format; `file::load` has read and checked it already.
    #[allow(dead_code)]
    version: u32,
    project: Project28,
}

/// The project as format 28 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Project28 {
    tempo: Tempo,
    time_signature: TimeSignature,
    global_quantisation: GlobalQuantisation,
    follow_actions_enabled: bool,
    random_seed: u64,
    next_colour_index: usize,
    outputs: Vec<Track28>,
    tracks: Vec<Track28>,
    scenes: Vec<Scene>,
    main: Track28,
    mappings: Vec<super::v30::RemoteMapping30>,
    definitions: super::v29::Definitions29,
    lane_label_width: Option<u16>,
}

impl Default for Project28 {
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
            main: Track28::main(),
            mappings: Vec::new(),
            definitions: super::v29::Definitions29::default(),
            lane_label_width: None,
        }
    }
}

impl Project28 {
    /// The project in the current model. Format 28's shapes all hold in format 29.
    fn upgrade(self) -> Project {
        Project {
            tempo: self.tempo,
            time_signature: self.time_signature,
            global_quantisation: self.global_quantisation,
            follow_actions_enabled: self.follow_actions_enabled,
            random_seed: self.random_seed,
            next_colour_index: self.next_colour_index,
            outputs: self.outputs.into_iter().map(Track28::upgrade).collect(),
            tracks: self.tracks.into_iter().map(Track28::upgrade).collect(),
            scenes: self.scenes,
            main: self.main.upgrade(),
            mappings: super::v30::RemoteMapping30::upgrade_all(self.mappings),
            definitions: self.definitions.upgrade(),
            lane_label_width: self.lane_label_width,
            issued_devices: Default::default(),
        }
    }
}

/// A track, group, output or Main as format 28 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Track28 {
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
    devices: Vec<Device28>,
    #[serde(default)]
    group: Option<TrackId>,
    #[serde(default)]
    path: model::Path,
    #[serde(default)]
    fold_state: bool,
    slots: Vec<Slot28>,
    #[serde(default)]
    output: Option<Output>,
    #[serde(default)]
    width: Option<u16>,
}

impl Track28 {
    /// What `Project28`'s `main` holds when a file leaves it out, as the live default did in
    /// format 28: an empty Main track with id 0.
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
            devices: self.devices.into_iter().map(Device28::upgrade).collect(),
            group: self.group,
            path: self.path,
            fold_state: self.fold_state,
            slots: self.slots.into_iter().map(Slot28::upgrade).collect(),
            output: self.output,
            width: self.width,
        }
        .into()
    }
}

/// A device as format 28 stored it: copied so a later change to a device or its kind leaves what
/// format 28 holds alone.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Device28 {
    id: DeviceId,
    name: String,
    #[serde(default = "yes_by_default")]
    active: bool,
    #[serde(default)]
    expanded: bool,
    kind: DeviceKind28,
}

fn yes_by_default() -> bool {
    true
}

/// The device kinds format 28 holds.
#[derive(Clone, Debug, PartialEq, Deserialize)]
enum DeviceKind28 {
    Target(super::v29::SurfaceDevice29),
    Monitor(MonitorDevice),
    Particles(Box<ParticlesDevice>),
    Triggers(TriggersDevice28),
    #[cfg(feature = "test-kinds")]
    Probe(ProbeDevice),
    #[cfg(feature = "test-kinds")]
    Pulse(PulseDevice),
}

impl Device28 {
    fn upgrade(self) -> Device {
        Device {
            id: self.id,
            name: self.name,
            active: self.active,
            expanded: self.expanded,
            kind: match self.kind {
                DeviceKind28::Target(target) => DeviceKind::Surface(target.upgrade()),
                DeviceKind28::Monitor(monitor) => DeviceKind::Monitor(monitor),
                DeviceKind28::Particles(particles) => DeviceKind::Particles(particles),
                DeviceKind28::Triggers(triggers) => DeviceKind::Triggers(triggers.upgrade()),
                #[cfg(feature = "test-kinds")]
                DeviceKind28::Probe(probe) => DeviceKind::Probe(probe),
                #[cfg(feature = "test-kinds")]
                DeviceKind28::Pulse(pulse) => DeviceKind::Pulse(pulse),
            },
        }
    }
}

/// Read a version-28 file's body into the current model.
pub(super) fn read(source: &str, options: &ron::Options) -> Result<Project, super::FileError> {
    Ok(options
        .from_str::<ProjectFile28>(source)
        .map_err(super::FileError::Ron)?
        .project
        .upgrade())
}

// Shapes frozen before format 29 introduced ordered message lines.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Slot28 {
    clip: Option<Clip28>,
    #[serde(default = "yes_by_default", alias = "stop_button")]
    has_stop_button: bool,
}
impl Default for Slot28 {
    fn default() -> Self {
        Self {
            clip: None,
            has_stop_button: true,
        }
    }
}
impl Slot28 {
    pub(super) fn upgrade(self) -> Slot {
        Slot {
            clip: self.clip.map(Clip28::upgrade),
            has_stop_button: self.has_stop_button,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Clip28 {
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
    lanes: Vec<Lane28>,
    #[serde(default)]
    events: Vec<Event28>,
}
impl Clip28 {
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
            lanes: self.lanes.into_iter().map(Lane28::upgrade).collect(),
            events: self.events.into_iter().map(Event28::upgrade).collect(),
            // Format 35 added scripts.
            script: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
enum Lane28 {
    Events(EventLane),
    Message(MessageLane28),
    Envelope(super::v30::AutomationEnvelope30),
}
impl Lane28 {
    fn upgrade(self) -> Lane {
        match self {
            Self::Events(l) => Lane::Events(l),
            Self::Envelope(l) => Lane::Envelope(l.upgrade()),
            Self::Message(l) => Lane::Message(MessageLane {
                key: l.key,
                block: MessageBlock::single(l.path, l.arguments),
            }),
        }
    }
}
/// A message lane as formats 24 to 28 stored it, read under the grammar those formats typed
/// their expressions in (`StoredMessageLane28`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "StoredMessageLane28")]
struct MessageLane28 {
    key: MessageKey,
    path: MessagePath,
    arguments: Vec<MessageArgument>,
}

#[derive(Deserialize)]
#[serde(rename = "MessageLane28", deny_unknown_fields)]
struct StoredMessageLane28 {
    key: MessageKey,
    path: OscAddress,
    arguments: Vec<StoredArgument28>,
}

impl TryFrom<StoredMessageLane28> for MessageLane28 {
    type Error = ModelError;
    fn try_from(lane: StoredMessageLane28) -> Result<Self, ModelError> {
        let (path, arguments) = older_message(lane.path, lane.arguments)?;
        Ok(Self {
            key: lane.key,
            path,
            arguments,
        })
    }
}

/// A message argument as formats 25 to 28 stored it: an expression as the text it was typed as.
#[derive(Deserialize)]
#[serde(rename = "MessageArgument")]
enum StoredArgument28 {
    Int(i32),
    Float(f32),
    String(String),
    Bool(bool),
    Expr(String),
}

/// A message stored by formats 24 to 28, in the live model. Those formats typed an expression
/// as one call, where a bare set item made only of numbers and operators (`pick(1/4, 1/8)`) or
/// starting with a scope word and a dot (`pick(hit.wav, a)`) was a name; the grammar that
/// replaced it (decided 2026-12-21) reads such items otherwise, so they are quoted as the set
/// opens and send the text they sent. Their draws move once, since a draw is keyed on its
/// spelling.
fn older_message(
    path: OscAddress,
    arguments: Vec<StoredArgument28>,
) -> Result<(MessagePath, Vec<MessageArgument>), ModelError> {
    let path = match model::quote_older_address(path.text()) {
        Some(text) => match path {
            OscAddress::Relative(_) => OscAddress::Relative(text),
            OscAddress::Absolute(_) => OscAddress::Absolute(text),
        },
        None => path,
    };
    let path = MessagePath::parse(path)?;
    let arguments = arguments
        .into_iter()
        .map(|argument| {
            Ok(match argument {
                StoredArgument28::Int(value) => MessageArgument::Int(value),
                StoredArgument28::Float(value) => MessageArgument::Float(value),
                StoredArgument28::String(value) => MessageArgument::String(value),
                StoredArgument28::Bool(value) => MessageArgument::Bool(value),
                StoredArgument28::Expr(text) => {
                    let text = model::quote_older(&text).unwrap_or(text);
                    MessageArgument::Expr(Expression::parse(&text, Place::Argument)?)
                }
            })
        })
        .collect::<Result<_, ModelError>>()?;
    Ok((path, arguments))
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct TriggersDevice28 {
    path: model::Path,
    entries: Vec<TriggerRow28>,
}
impl TriggersDevice28 {
    fn upgrade(self) -> TriggersDevice {
        TriggersDevice {
            path: self.path,
            entries: self
                .entries
                .into_iter()
                .map(|r| TriggerRow {
                    key: r.key,
                    name: r.name,
                    block: MessageBlock::single(r.path, r.arguments),
                    on_stop: false,
                })
                .collect(),
        }
    }
}
/// A Triggers row as format 28 stored it, its message read as `MessageLane28`'s is.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "StoredTriggerRow28")]
struct TriggerRow28 {
    key: EntryKey,
    name: String,
    path: MessagePath,
    arguments: Vec<MessageArgument>,
}

#[derive(Deserialize)]
#[serde(rename = "TriggerRow28", deny_unknown_fields)]
struct StoredTriggerRow28 {
    key: EntryKey,
    #[serde(default)]
    name: String,
    path: OscAddress,
    #[serde(default)]
    arguments: Vec<StoredArgument28>,
}

impl TryFrom<StoredTriggerRow28> for TriggerRow28 {
    type Error = ModelError;
    fn try_from(row: StoredTriggerRow28) -> Result<Self, ModelError> {
        let (path, arguments) = older_message(row.path, row.arguments)?;
        Ok(Self {
            key: row.key,
            name: row.name,
            path,
            arguments,
        })
    }
}

#[cfg(test)]
mod tests;

/// A hit as format 28 stored it, which had no chance: copied before format 29 gave a hit one.
/// It keeps the live hit's check that a hit names exactly one event or message lane.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "StoredEvent28")]
pub(super) struct Event28(Event);

#[derive(Deserialize)]
#[serde(rename = "Event", deny_unknown_fields)]
struct StoredEvent28 {
    position: BeatTime,
    #[serde(default)]
    definition: Option<EventRef>,
    #[serde(default)]
    message: Option<MessageKey>,
    #[serde(default)]
    arguments: Vec<OscArgument>,
    #[serde(default)]
    variables: PathValues,
}

impl TryFrom<StoredEvent28> for Event28 {
    type Error = ModelError;
    fn try_from(event: StoredEvent28) -> Result<Self, ModelError> {
        let definition = match (event.definition, event.message) {
            (Some(reference), None) => HitRef::Event(reference),
            (None, Some(key)) => HitRef::Message(key),
            _ => {
                return Err(ModelError(
                    "a hit must name exactly one event or message lane".into(),
                ));
            }
        };
        Ok(Self(Event {
            position: event.position,
            definition,
            arguments: event.arguments,
            variables: event.variables,
            // Format 28 had no chance: every hit fired every time.
            chance: Chance::ALWAYS,
        }))
    }
}

impl Event28 {
    pub(super) fn upgrade(self) -> Event {
        self.0
    }
}
