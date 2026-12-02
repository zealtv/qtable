//! Frozen format 14 project container, and the shapes formats 9 to 14 share. Format 15 removes
//! the Mixer device: Mixer Volume, its stored output, its envelope lanes and its remote
//! mappings. These types keep every stored type that could name it (`Track`, `Slot`, `Clip`,
//! `Lane`, `AutomationEnvelope`, `ArgumentRef`, `RemoteMapping`, `ControlRef`, `FieldRef`,
//! `ParameterRef`) as format 14 wrote it, so an older set still reads. The step to the current
//! model drops the Volume parts and keeps everything else as it was.
use crate::model::{self, *};
use serde::Deserialize;
use serde::de::IgnoredAny;

fn yes() -> bool {
    true
}

/// Which device a stored reference names. Format 15 has only the chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum DeviceRef {
    Mixer,
    Chain(DeviceId),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArgumentRef {
    pub device: DeviceRef,
    pub parameter: ParameterKey,
    pub field: FieldKey,
}
impl ArgumentRef {
    /// The same argument in the current model; None for Mixer Volume's.
    fn current(self) -> Option<model::ArgumentRef> {
        match self.device {
            DeviceRef::Mixer => None,
            DeviceRef::Chain(id) => Some(model::ArgumentRef {
                device: model::DeviceRef::Chain(id),
                parameter: self.parameter,
                field: self.field,
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParameterRef {
    pub track: TrackId,
    pub device: DeviceRef,
    pub key: ParameterKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldRef {
    pub parameter: ParameterRef,
    pub field: FieldKey,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutomationEnvelope {
    pub target: ArgumentRef,
    pub points: Vec<Breakpoint>,
    #[serde(default)]
    pub region: Option<model::region::Region>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Lane {
    Events(EventLane),
    Envelope(AutomationEnvelope),
}
impl Lane {
    /// The lane in the current model; None for an envelope on Mixer Volume.
    pub(super) fn current(self) -> Option<model::Lane> {
        match self {
            Self::Events(lane) => Some(model::Lane::Events(lane)),
            Self::Envelope(envelope) => Some(model::Lane::Envelope(model::AutomationEnvelope {
                target: envelope.target.current()?,
                points: envelope.points,
                region: envelope.region,
            })),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub id: ClipId,
    pub name: String,
    #[serde(default = "unset_colour")]
    pub colour: Colour,
    pub start: BeatTime,
    pub end: BeatTime,
    pub loop_start: BeatTime,
    pub loop_end: BeatTime,
    #[serde(default = "yes")]
    pub looping: bool,
    #[serde(default)]
    pub quantisation: LaunchQuantisation,
    #[serde(default)]
    pub launch_mode: LaunchMode,
    #[serde(default)]
    pub legato: bool,
    #[serde(default)]
    pub follow_actions: ClipFollowActions,
    #[serde(default)]
    pub lanes: Vec<Lane>,
    #[serde(default)]
    pub events: Vec<Event>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Slot {
    pub clip: Option<Clip>,
    #[serde(alias = "stop_button")]
    pub has_stop_button: bool,
}
impl Default for Slot {
    fn default() -> Self {
        Self {
            clip: None,
            has_stop_button: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub id: TrackId,
    #[serde(default)]
    pub kind: TrackKind,
    pub name: String,
    #[serde(default)]
    pub route: Route,
    #[serde(default = "unset_colour")]
    pub colour: Colour,
    #[serde(default)]
    pub delay_ms: f64,
    #[serde(default)]
    pub mixer: MixerState,
    /// Read and dropped: the Mixer device held only Volume.
    #[serde(default)]
    pub mixer_device: IgnoredAny,
    #[serde(default)]
    pub devices: Vec<Device>,
    #[serde(default)]
    pub group: Option<TrackId>,
    #[serde(default)]
    pub path: model::Path,
    #[serde(default)]
    pub fold_state: bool,
    pub slots: Vec<Slot>,
    #[serde(default)]
    pub output: Option<Output>,
}
impl Track {
    /// A clip-less model track (a default) in the wire shape.
    pub fn shell(track: model::Track) -> Self {
        debug_assert!(track.slots.iter().all(|s| s.clip.is_none()));
        Self {
            id: track.id,
            kind: track.kind,
            name: track.name,
            route: track.route,
            colour: track.colour,
            delay_ms: track.delay_ms,
            mixer: track.mixer,
            mixer_device: IgnoredAny,
            devices: track.devices,
            group: track.group,
            path: track.path,
            fold_state: track.fold_state,
            slots: track
                .slots
                .into_iter()
                .map(|s| Slot {
                    clip: None,
                    has_stop_button: s.has_stop_button,
                })
                .collect(),
            output: track.output,
        }
    }

    /// The track in the current model, without Mixer Volume's envelopes.
    pub(super) fn current(self) -> model::Track {
        model::Track {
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
            output: self.output,
            slots: self
                .slots
                .into_iter()
                .map(|slot| model::Slot {
                    has_stop_button: slot.has_stop_button,
                    clip: slot.clip.map(|clip| model::Clip {
                        id: clip.id,
                        name: clip.name,
                        colour: clip.colour,
                        start: clip.start,
                        end: clip.end,
                        loop_start: clip.loop_start,
                        loop_end: clip.loop_end,
                        looping: clip.looping,
                        quantisation: clip.quantisation,
                        launch_mode: clip.launch_mode,
                        legato: clip.legato,
                        follow_actions: clip.follow_actions,
                        lanes: clip.lanes.into_iter().filter_map(Lane::current).collect(),
                        events: clip.events,
                    }),
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum ControlRef {
    Argument(FieldRef),
    Event {
        track: TrackId,
        event: EventRef,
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
impl ControlRef {
    /// The control in the current model; None for Mixer Volume's.
    fn current(self) -> Option<model::ControlRef> {
        use model::ControlRef as Now;
        Some(match self {
            Self::Argument(field) => match field.parameter.device {
                DeviceRef::Mixer => return None,
                DeviceRef::Chain(id) => Now::Argument(model::FieldRef {
                    parameter: model::ParameterRef {
                        track: field.parameter.track,
                        device: model::DeviceRef::Chain(id),
                        key: field.parameter.key,
                    },
                    field: field.field,
                }),
            },
            Self::Event { track, event } => Now::Event { track, event },
            Self::EventArgument {
                track,
                event,
                field,
            } => Now::EventArgument {
                track,
                event,
                field,
            },
            Self::ClipSlot { track, scene } => Now::ClipSlot { track, scene },
            Self::Scene(scene) => Now::Scene(scene),
            Self::TrackSelect(track) => Now::TrackSelect(track),
            Self::SceneNavigation(control) => Now::SceneNavigation(control),
            Self::TrackStop(track) => Now::TrackStop(track),
            Self::TrackActivator(track) => Now::TrackActivator(track),
            Self::TrackSolo(track) => Now::TrackSolo(track),
            Self::Transport(control) => Now::Transport(control),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteMapping {
    pub id: MappingId,
    pub source: Source,
    pub control: ControlRef,
    pub min: f64,
    pub max: f64,
    pub mode: SourceMode,
    pub takeover: Takeover,
    #[serde(default = "default_sensitivity")]
    pub sensitivity: f64,
}
fn default_sensitivity() -> f64 {
    DEFAULT_SENSITIVITY
}
impl RemoteMapping {
    /// The mapping in the current model; None for one that drove Mixer Volume.
    fn current(self) -> Option<model::RemoteMapping> {
        Some(model::RemoteMapping {
            id: self.id,
            source: self.source,
            control: self.control.current()?,
            min: self.min,
            max: self.max,
            mode: self.mode,
            takeover: self.takeover,
            sensitivity: self.sensitivity,
        })
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Project {
    pub tempo: model::Tempo,
    pub time_signature: model::TimeSignature,
    pub global_quantisation: model::GlobalQuantisation,
    pub follow_actions_enabled: bool,
    pub random_seed: u64,
    pub next_colour_index: usize,
    pub outputs: Vec<Track>,
    pub tracks: Vec<Track>,
    pub scenes: Vec<model::Scene>,
    pub main: Track,
    pub mappings: Vec<RemoteMapping>,
}

impl Default for Project {
    fn default() -> Self {
        let new = model::Project::default();
        Self {
            tempo: new.tempo,
            time_signature: new.time_signature,
            global_quantisation: new.global_quantisation,
            follow_actions_enabled: new.follow_actions_enabled,
            random_seed: new.random_seed,
            next_colour_index: new.next_colour_index,
            outputs: Vec::new(),
            tracks: Vec::new(),
            scenes: new.scenes,
            main: Track::shell(new.main),
            mappings: Vec::new(),
        }
    }
}

/// The one place a format-14 set meets the current model. Mixer Volume, the envelopes that
/// automated it and the remote mappings that drove it are dropped; nothing else changes.
pub(super) fn migrate(old: Project) -> model::Project {
    model::Project {
        tempo: old.tempo,
        time_signature: old.time_signature,
        global_quantisation: old.global_quantisation,
        follow_actions_enabled: old.follow_actions_enabled,
        random_seed: old.random_seed,
        next_colour_index: old.next_colour_index,
        outputs: old.outputs.into_iter().map(Track::current).collect(),
        tracks: old.tracks.into_iter().map(Track::current).collect(),
        scenes: old.scenes,
        main: old.main.current(),
        mappings: old
            .mappings
            .into_iter()
            .filter_map(RemoteMapping::current)
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format14_keeps_its_wire_shape() {
        assert!(ron::from_str::<Project>("()").is_ok());
        assert!(ron::from_str::<Project>("(mappings:[])").is_ok());
        assert!(ron::from_str::<Project>("(future:true)").is_err());
    }

    #[test]
    fn format14_reads_a_mixer_target_and_drops_it() {
        let source = "(target:(device:Mixer,parameter:\"volume\",field:(\"value\")),points:[])";
        let envelope: AutomationEnvelope = ron::from_str(source).unwrap();
        assert!(Lane::Envelope(envelope).current().is_none());
        let kept = "(target:(device:Chain((4)),parameter:\"x\",field:(\"value\")),points:[])";
        let envelope: AutomationEnvelope = ron::from_str(kept).unwrap();
        assert!(Lane::Envelope(envelope).current().is_some());
    }
}
