//! The frozen format 30 reader: format 30 shipped in release 4.7.0, and a release carries a
//! public format forward (decided 2026-12-15).
//!
//! # The rule
//!
//! This module reads exactly what format 30 holds, and nothing a later format added. A version-30
//! file that holds a field only a later format knows is refused, as any file with an unknown field
//! is (`deny_unknown_fields`). That only works while the types that read the file are format 30's
//! own, so the rule of `file/v29.rs` holds here too:
//!
//! - **Copy before you change.** Before adding a field to, removing one from or reshaping a live
//!   stored type, copy that type's present shape here, and every type between it and the file's
//!   root that isn't copied yet, then change the live type. The same goes for `file/v24.rs` to
//!   `file/v29.rs`, which copy the shapes they need or read them through the copies here.
//! - **A copy never changes.** A later change edits neither a copied type's fields nor its serde
//!   attributes. It edits only [`Project30::upgrade`] and the `upgrade` of each type it reshaped,
//!   to carry the old shape into the live model.
//! - **Leaf types stay live until they change.** A type no later format touches (`Event`, `EventLane`,
//!   `MessageLane`...) is read through the live model. Its first change brings its
//!   copy here, under the rule above.
//!
//! Format 31 lets an argument hold a control that takes its neighbours too, and an envelope's point
//! hold a number for each of them, and a mapping target a handle of such a control, so three chains are
//! copied here. One runs from the file's root
//! down a definition: `ProjectFile30` > `Project30` > `Definitions30` > `DefinitionData30` >
//! `EventDef30` and `ParameterDef30` > `FieldDef30`. The other runs to an envelope's points:
//! `Project30` > `Track30` > `Slot30` > `Clip30` > `Lane30` > `AutomationEnvelope30` >
//! `Breakpoint30`. The third is `Project30` > `RemoteMapping30` > `ControlRef30`. No format from 24 to
//! 30 changed an envelope or a mapping, so the readers of formats 24 to 28 read both through the
//! copies here, and format 29's reads a whole slot and its mappings through them.
//!
//! Format 32 adds kinds of device, so a track's devices are read through format 31's copy of a device and
//! its kind, which are format 30's as well.
//!
//! Format 31's colours are new values of types that are leaves here (`FieldType`, `Control`,
//! `OscArgument`, `MessageArgument`), so [`refuse_colours`] looks for them in every set read under an
//! older header.
//!
//! The fixtures in `tests/fixtures/format-30/` came out of the format-30 writer. The policy is also
//! in `docs/file-format.md`.
use crate::model::{self, *};
use serde::Deserialize;

/// What `file::read` hands this module: the whole file as format 30 wrote it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFile30 {
    // The header names the format; `file::load` has read and checked it already.
    #[allow(dead_code)]
    version: u32,
    project: Project30,
}

/// The project as format 30 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Project30 {
    tempo: Tempo,
    time_signature: TimeSignature,
    global_quantisation: GlobalQuantisation,
    follow_actions_enabled: bool,
    random_seed: u64,
    next_colour_index: usize,
    outputs: Vec<Track30>,
    tracks: Vec<Track30>,
    scenes: Vec<Scene>,
    main: Track30,
    mappings: Vec<RemoteMapping30>,
    definitions: Definitions30,
    lane_label_width: Option<u16>,
}

impl Default for Project30 {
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
            main: Track30::main(),
            mappings: Vec::new(),
            definitions: Definitions30::default(),
            lane_label_width: None,
        }
    }
}

impl Project30 {
    /// The project in the current model. An argument takes what the next format gave it as it was
    /// before: no control but its own. A point holds the one number it did.
    fn upgrade(self) -> Project {
        Project {
            tempo: self.tempo,
            time_signature: self.time_signature,
            global_quantisation: self.global_quantisation,
            follow_actions_enabled: self.follow_actions_enabled,
            random_seed: self.random_seed,
            next_colour_index: self.next_colour_index,
            outputs: self.outputs.into_iter().map(Track30::upgrade).collect(),
            tracks: self.tracks.into_iter().map(Track30::upgrade).collect(),
            scenes: self.scenes,
            main: self.main.upgrade(),
            mappings: RemoteMapping30::upgrade_all(self.mappings),
            definitions: self.definitions.upgrade(),
            lane_label_width: self.lane_label_width,
            issued_devices: Default::default(),
        }
    }
}

/// Read a version-30 file's body into the current model.
pub(super) fn read(source: &str, options: &ron::Options) -> Result<Project, super::FileError> {
    Ok(options
        .from_str::<ProjectFile30>(source)
        .map_err(super::FileError::Ron)?
        .project
        .upgrade())
}

/// Refuse what format 31 first allowed, for a set read under an older header: an argument of type
/// Colour, one that holds a colour as text, and a colour in a hit, a message or a template. The types
/// that hold them are leaves every reader reads through the live model.
pub(super) fn refuse_colours(project: &Project) -> Result<(), super::FileError> {
    let refuse = |place: String| {
        Err(super::FileError::Model(ModelError(format!(
            "{place} holds a colour, which needs format 31"
        ))))
    };
    let colour = |argument: &OscArgument| matches!(argument, OscArgument::Colour(_));
    for definition in project.definitions.iter() {
        for (entry, fields) in definition.entries() {
            if let Some(field) = fields.iter().find(|field| {
                field.value_type == FieldType::Colour
                    || field.control == Control::Colour
                    || colour(&field.default)
                    || field.options.iter().any(|option| colour(&option.value))
            }) {
                return refuse(format!(
                    "definition {:?} entry {:?} argument {:?}",
                    definition.name, entry.0, field.key.0
                ));
            }
        }
    }
    let message = |block: &MessageBlock| {
        block.lines.iter().any(|line| match line {
            MessageLine::Message(message) => {
                let mut arguments = message.arguments.iter();
                arguments.any(|argument| matches!(argument, MessageArgument::Colour(_)))
            }
            _ => false,
        })
    };
    let outputs = project.outputs.iter().chain([&project.main]);
    for track in project.tracks.iter().chain(outputs) {
        for device in &track.devices {
            let holds = match &device.kind {
                DeviceKind::Triggers(triggers) => {
                    triggers.entries.iter().any(|row| message(&row.block))
                }
                DeviceKind::Particles(particles) => {
                    let ends = particles
                        .settings
                        .start
                        .iter()
                        .chain(&particles.settings.end);
                    ends.chain([&particles.settings.update])
                        .flat_map(|template| &template.arguments)
                        .any(|argument| argument.value_type() == FieldType::Colour)
                }
                _ => false,
            };
            if holds {
                return refuse(format!(
                    "device {:?} on track {:?}",
                    device.name, track.name
                ));
            }
        }
        for clip in track.slots.iter().filter_map(|slot| slot.clip.as_ref()) {
            let hit = clip
                .events
                .iter()
                .any(|hit| hit.arguments.iter().any(colour));
            let lane = |lane: &Lane| lane.message().is_some_and(|lane| message(&lane.block));
            if hit || clip.lanes.iter().any(lane) {
                return refuse(format!("clip {:?} on track {:?}", clip.name, track.name));
            }
        }
    }
    Ok(())
}

/// A mapping as formats 24 to 30 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "RemoteMapping", deny_unknown_fields)]
pub(super) struct RemoteMapping30 {
    id: MappingId,
    source: Source,
    control: ControlRef30,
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

impl RemoteMapping30 {
    fn upgrade(self) -> RemoteMapping {
        RemoteMapping {
            id: self.id,
            source: self.source,
            control: self.control.upgrade(),
            min: self.min,
            max: self.max,
            mode: self.mode,
            takeover: self.takeover,
            sensitivity: self.sensitivity,
        }
    }

    pub(super) fn upgrade_all(mappings: Vec<Self>) -> Vec<RemoteMapping> {
        mappings.into_iter().map(Self::upgrade).collect()
    }
}

/// What a mapping drove in formats 24 to 30: no handle of a control among it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "ControlRef", deny_unknown_fields)]
enum ControlRef30 {
    Argument(FieldRef),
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

impl ControlRef30 {
    fn upgrade(self) -> ControlRef {
        match self {
            Self::Argument(field) => ControlRef::Argument(field),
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

/// A track, group, output or Main as format 30 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "Track", deny_unknown_fields)]
struct Track30 {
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
    devices: Vec<super::v31::Device31>,
    #[serde(default)]
    group: Option<TrackId>,
    #[serde(default)]
    path: model::Path,
    #[serde(default)]
    fold_state: bool,
    slots: Vec<Slot30>,
    #[serde(default)]
    output: Option<Output>,
    #[serde(default)]
    width: Option<u16>,
}

impl Track30 {
    /// What `Project30`'s `main` holds when a file leaves it out, as the live default did in
    /// format 30: an empty Main track with id 0.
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
            devices: super::v31::Device31::upgrade_all(self.devices),
            group: self.group,
            path: self.path,
            fold_state: self.fold_state,
            slots: self.slots.into_iter().map(Slot30::upgrade).collect(),
            output: self.output,
            width: self.width,
        }
        .into()
    }
}

/// A clip slot as formats 29 and 30 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "Slot", default, deny_unknown_fields)]
pub(super) struct Slot30 {
    clip: Option<Clip30>,
    #[serde(default = "yes_by_default", alias = "stop_button")]
    has_stop_button: bool,
}

impl Default for Slot30 {
    fn default() -> Self {
        Self {
            clip: None,
            has_stop_button: true,
        }
    }
}

impl Slot30 {
    pub(super) fn upgrade(self) -> Slot {
        Slot {
            clip: self.clip.map(Clip30::upgrade),
            has_stop_button: self.has_stop_button,
        }
    }
}

fn yes_by_default() -> bool {
    true
}

/// A clip as formats 29 and 30 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "Clip", deny_unknown_fields)]
struct Clip30 {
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
    lanes: Vec<Lane30>,
    #[serde(default)]
    events: Vec<Event>,
}

impl Clip30 {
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
            lanes: self.lanes.into_iter().map(Lane30::upgrade).collect(),
            events: self.events,
            // Format 35 added scripts.
            script: String::new(),
        }
    }
}

/// A clip's lane as formats 29 and 30 stored it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "Lane", deny_unknown_fields)]
enum Lane30 {
    Events(EventLane),
    Message(MessageLane),
    Envelope(AutomationEnvelope30),
}

impl Lane30 {
    fn upgrade(self) -> Lane {
        match self {
            Self::Events(lane) => Lane::Events(lane),
            Self::Message(lane) => Lane::Message(lane),
            Self::Envelope(envelope) => Lane::Envelope(envelope.upgrade()),
        }
    }
}

/// An envelope as formats 24 to 30 stored it: the lane of one argument.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "AutomationEnvelope", deny_unknown_fields)]
pub(super) struct AutomationEnvelope30 {
    target: ArgumentRef,
    points: Vec<Breakpoint30>,
    #[serde(default)]
    region: Option<region::Region>,
}

impl AutomationEnvelope30 {
    pub(super) fn upgrade(self) -> AutomationEnvelope {
        AutomationEnvelope {
            target: self.target,
            points: self.points.into_iter().map(Breakpoint30::upgrade).collect(),
            region: self.region,
        }
    }
}

/// An envelope's point as formats 24 to 30 stored it: a time and one number.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "Breakpoint", deny_unknown_fields)]
struct Breakpoint30 {
    time: BeatTime,
    value: f64,
    #[serde(default)]
    curve: f32,
}

impl Breakpoint30 {
    fn upgrade(self) -> Breakpoint {
        Breakpoint::new(self.time, self.value).curved(self.curve)
    }
}

/// The set's definitions as format 30 stored them.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(transparent)]
struct Definitions30(Vec<DefinitionData30>);

impl Definitions30 {
    fn upgrade(self) -> Definitions {
        Definitions::kept(self.0.into_iter().map(DefinitionData30::upgrade))
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "Definition", deny_unknown_fields)]
struct DefinitionData30 {
    id: DefinitionId,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    source: Option<DefinitionSource>,
    #[serde(default)]
    events: Vec<EventDef30>,
    #[serde(default)]
    parameters: Vec<ParameterDef30>,
}

impl DefinitionData30 {
    fn upgrade(self) -> DefinitionData {
        DefinitionData {
            id: self.id,
            name: self.name,
            description: self.description,
            source: self.source,
            events: self.events.into_iter().map(EventDef30::upgrade).collect(),
            parameters: self
                .parameters
                .into_iter()
                .map(ParameterDef30::upgrade)
                .collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "EventDef", deny_unknown_fields)]
struct EventDef30 {
    key: EntryKey,
    #[serde(default)]
    name: String,
    path: OscAddress,
    #[serde(default)]
    description: String,
    #[serde(default)]
    fields: Vec<FieldDef30>,
    #[serde(default)]
    trigger_encoding: TriggerEncoding,
    #[serde(default)]
    source: Option<EntrySource>,
}

impl EventDef30 {
    fn upgrade(self) -> EventDef {
        EventDef {
            key: self.key,
            name: self.name,
            path: self.path,
            description: self.description,
            fields: self.fields.into_iter().map(FieldDef30::upgrade).collect(),
            trigger_encoding: self.trigger_encoding,
            source: self.source,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "ParameterDef", deny_unknown_fields)]
struct ParameterDef30 {
    key: EntryKey,
    #[serde(default)]
    name: String,
    path: OscAddress,
    #[serde(default)]
    description: String,
    fields: Vec<FieldDef30>,
    #[serde(default)]
    send_mode: SendMode,
    #[serde(default)]
    source: Option<EntrySource>,
}

impl ParameterDef30 {
    fn upgrade(self) -> ParameterDef {
        ParameterDef {
            key: self.key,
            name: self.name,
            path: self.path,
            description: self.description,
            fields: self.fields.into_iter().map(FieldDef30::upgrade).collect(),
            send_mode: self.send_mode,
            source: self.source,
        }
    }
}

/// An argument as format 30 stored it, with no control but its own.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename = "FieldDef", deny_unknown_fields)]
struct FieldDef30 {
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
    variable: Option<String>,
    #[serde(default)]
    source: Option<FieldSource>,
}

impl FieldDef30 {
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
            variable: self.variable,
            joint: None,
            source: self.source,
            set_aside: SetAside::default(),
        }
    }
}

#[cfg(test)]
mod tests;
