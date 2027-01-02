//! Property test for the undo history: from a seeded set,
//! apply random valid edits across every `ProjectEdit` variant; undo all and compare with the
//! start, redo all and compare with the end.
//!
//! The generator matches exhaustively on `Kind`, and `kind_of` matches exhaustively on
//! `ProjectEdit`, so a new edit fails to compile here until it has a case.
use qtable_engine::{
    edit::{
        CaptureDestination, Carried, DefinitionEdit, EnvelopeEdit, ImportOutput, ImportReceiver,
        ImportSurface, LaneEdit, MappingEdit, ModulationEdit, NewSurface, NewTrackLoad,
        NewTriggerRow, PastedClip, PickedNumber, PlacedDefinition, Preset, ProjectEdit, RemapEdit,
        SurfaceEdit, TriggersEdit,
    },
    engine::{Command, Engine, EngineError},
    model::*,
};
use std::collections::HashSet;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn flip(&mut self) -> bool {
        self.next() & 1 == 1
    }
    fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        (!items.is_empty()).then(|| &items[self.below(items.len())])
    }
    fn word(&mut self) -> String {
        format!("w{}", self.below(10_000))
    }
    fn unit(&mut self) -> f64 {
        self.below(1001) as f64 / 1000.0
    }
}

macro_rules! kinds {
    ($($kind:ident),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        enum Kind { $($kind),* }
        const ALL: &[Kind] = &[$(Kind::$kind),*];
    };
}
kinds!(
    EditMapping,
    EditEnvelope,
    AddDevice,
    PasteDevices,
    LoadPreset,
    LoadOnNewTrack,
    DuplicateDevices,
    MoveDevice,
    RemoveDevices,
    RenameDevice,
    SetDeviceExpanded,
    SetDevicesActive,
    SetMonitor,
    SetDelivery,
    SetParticles,
    EditSurface,
    EditTriggers,
    EditRemap,
    EditModulation,
    AddModulator,
    EditDefinition,
    ReplaceDefinition,
    PlaceSurfaces,
    ImportReceiver,
    SetParameter,
    SetParameters,
    SetParameterOutput,
    SetTrackPath,
    AddOutput,
    SetDestination,
    SetTrackDelay,
    SetOutputStage,
    SetTrackRoutes,
    ToggleOutputInRoute,
    RouteTrackTo,
    AddTrack,
    RemoveTracks,
    RenameTrack,
    RecolourTrack,
    RecolourTracks,
    MoveTrack,
    PlaceTrack,
    PlaceTracks,
    PasteTracks,
    CreateGroup,
    Ungroup,
    UngroupTracks,
    SetGroupFolded,
    SetTrackWidths,
    SetLaneLabelWidth,
    AddScene,
    AddSceneBelow,
    RemoveScene,
    RemoveScenes,
    RenameScene,
    SetSceneFollowActions,
    SetSceneTempo,
    SetSceneTimeSignature,
    MoveScenes,
    MoveScene,
    CreateClip,
    CreateMessageClip,
    CreateScriptClip,
    CaptureToClip,
    DeleteClip,
    DeleteClips,
    DuplicateClip,
    DuplicateClips,
    PasteClip,
    PasteClips,
    MoveClip,
    MoveClips,
    MoveClipsAcross,
    RecolourClip,
    RecolourClips,
    RenameClip,
    SetClipScript,
    AddControls,
    RenameClips,
    SetClipMarkers,
    SetClipLength,
    ChangeClipSpeed,
    SetClipLooping,
    SetClipLegato,
    SetClipsActive,
    SetClipQuantisation,
    SetClipFollowActions,
    AddEvent,
    RemoveEvent,
    UpdateEvent,
    SetHitsVariable,
    EditLane,
    SetSlotStopButton,
    SetSlotStopButtons,
    SetActive,
    SetOutputSolo,
    SetSolo,
);

fn kind_of(edit: &ProjectEdit) -> Kind {
    match edit {
        ProjectEdit::EditMapping(_) => Kind::EditMapping,
        ProjectEdit::EditEnvelope { .. } => Kind::EditEnvelope,
        ProjectEdit::AddDevice { .. } => Kind::AddDevice,
        ProjectEdit::PasteDevices { .. } => Kind::PasteDevices,
        ProjectEdit::LoadPreset { .. } => Kind::LoadPreset,
        ProjectEdit::LoadOnNewTrack { .. } => Kind::LoadOnNewTrack,
        ProjectEdit::DuplicateDevices { .. } => Kind::DuplicateDevices,
        ProjectEdit::MoveDevice { .. } => Kind::MoveDevice,
        ProjectEdit::RemoveDevices { .. } => Kind::RemoveDevices,
        ProjectEdit::RenameDevice { .. } => Kind::RenameDevice,
        ProjectEdit::SetDeviceExpanded { .. } => Kind::SetDeviceExpanded,
        ProjectEdit::SetDevicesActive { .. } => Kind::SetDevicesActive,
        ProjectEdit::SetMonitor { .. } => Kind::SetMonitor,
        ProjectEdit::SetDelivery { .. } => Kind::SetDelivery,
        ProjectEdit::SetParticles { .. } => Kind::SetParticles,
        ProjectEdit::EditSurface { .. } => Kind::EditSurface,
        ProjectEdit::EditTriggers { .. } => Kind::EditTriggers,
        ProjectEdit::EditRemap { .. } => Kind::EditRemap,
        ProjectEdit::EditModulation { .. } => Kind::EditModulation,
        ProjectEdit::AddModulator { .. } => Kind::AddModulator,
        ProjectEdit::EditDefinition { .. } => Kind::EditDefinition,
        ProjectEdit::ReplaceDefinition { .. } => Kind::ReplaceDefinition,
        ProjectEdit::PlaceSurfaces { .. } => Kind::PlaceSurfaces,
        ProjectEdit::ImportReceiver(_) => Kind::ImportReceiver,
        ProjectEdit::SetParameter { .. } => Kind::SetParameter,
        ProjectEdit::SetParameters(_) => Kind::SetParameters,
        ProjectEdit::SetParameterOutput { .. } => Kind::SetParameterOutput,
        ProjectEdit::SetTrackPath { .. } => Kind::SetTrackPath,
        ProjectEdit::AddOutput { .. } => Kind::AddOutput,
        ProjectEdit::SetDestination { .. } => Kind::SetDestination,
        ProjectEdit::SetTrackDelay { .. } => Kind::SetTrackDelay,
        ProjectEdit::SetOutputStage { .. } => Kind::SetOutputStage,
        ProjectEdit::SetTrackRoutes { .. } => Kind::SetTrackRoutes,
        ProjectEdit::ToggleOutputInRoute { .. } => Kind::ToggleOutputInRoute,
        ProjectEdit::RouteTrackTo { .. } => Kind::RouteTrackTo,
        ProjectEdit::AddTrack { .. } => Kind::AddTrack,
        ProjectEdit::RemoveTracks { .. } => Kind::RemoveTracks,
        ProjectEdit::RenameTrack { .. } => Kind::RenameTrack,
        ProjectEdit::RecolourTrack { .. } => Kind::RecolourTrack,
        ProjectEdit::RecolourTracks { .. } => Kind::RecolourTracks,
        ProjectEdit::MoveTrack { .. } => Kind::MoveTrack,
        ProjectEdit::PlaceTrack { .. } => Kind::PlaceTrack,
        ProjectEdit::PlaceTracks { .. } => Kind::PlaceTracks,
        ProjectEdit::PasteTracks { .. } => Kind::PasteTracks,
        ProjectEdit::CreateGroup { .. } => Kind::CreateGroup,
        ProjectEdit::Ungroup { .. } => Kind::Ungroup,
        ProjectEdit::UngroupTracks { .. } => Kind::UngroupTracks,
        ProjectEdit::SetGroupFolded { .. } => Kind::SetGroupFolded,
        ProjectEdit::SetTrackWidths { .. } => Kind::SetTrackWidths,
        ProjectEdit::SetLaneLabelWidth { .. } => Kind::SetLaneLabelWidth,
        ProjectEdit::AddScene { .. } => Kind::AddScene,
        ProjectEdit::AddSceneBelow { .. } => Kind::AddSceneBelow,
        ProjectEdit::RemoveScene { .. } => Kind::RemoveScene,
        ProjectEdit::RemoveScenes { .. } => Kind::RemoveScenes,
        ProjectEdit::RenameScene { .. } => Kind::RenameScene,
        ProjectEdit::SetSceneFollowActions { .. } => Kind::SetSceneFollowActions,
        ProjectEdit::SetSceneTempo { .. } => Kind::SetSceneTempo,
        ProjectEdit::SetSceneTimeSignature { .. } => Kind::SetSceneTimeSignature,
        ProjectEdit::MoveScenes { .. } => Kind::MoveScenes,
        ProjectEdit::MoveScene { .. } => Kind::MoveScene,
        ProjectEdit::CreateClip { .. } => Kind::CreateClip,
        ProjectEdit::CreateMessageClip { .. } => Kind::CreateMessageClip,
        ProjectEdit::CreateScriptClip { .. } => Kind::CreateScriptClip,
        ProjectEdit::CaptureToClip { .. } => Kind::CaptureToClip,
        ProjectEdit::DeleteClip { .. } => Kind::DeleteClip,
        ProjectEdit::DeleteClips { .. } => Kind::DeleteClips,
        ProjectEdit::DuplicateClip { .. } => Kind::DuplicateClip,
        ProjectEdit::DuplicateClips { .. } => Kind::DuplicateClips,
        ProjectEdit::PasteClip { .. } => Kind::PasteClip,
        ProjectEdit::PasteClips { .. } => Kind::PasteClips,
        ProjectEdit::MoveClip { .. } => Kind::MoveClip,
        ProjectEdit::MoveClips { .. } => Kind::MoveClips,
        ProjectEdit::MoveClipsAcross { .. } => Kind::MoveClipsAcross,
        ProjectEdit::RecolourClip { .. } => Kind::RecolourClip,
        ProjectEdit::RecolourClips { .. } => Kind::RecolourClips,
        ProjectEdit::RenameClip { .. } => Kind::RenameClip,
        ProjectEdit::SetClipScript { .. } => Kind::SetClipScript,
        ProjectEdit::AddControls { .. } => Kind::AddControls,
        ProjectEdit::RenameClips { .. } => Kind::RenameClips,
        ProjectEdit::SetClipMarkers { .. } => Kind::SetClipMarkers,
        ProjectEdit::SetClipLength { .. } => Kind::SetClipLength,
        ProjectEdit::ChangeClipSpeed { .. } => Kind::ChangeClipSpeed,
        ProjectEdit::SetClipLooping { .. } => Kind::SetClipLooping,
        ProjectEdit::SetClipLegato { .. } => Kind::SetClipLegato,
        ProjectEdit::SetClipsActive { .. } => Kind::SetClipsActive,
        ProjectEdit::SetClipQuantisation { .. } => Kind::SetClipQuantisation,
        ProjectEdit::SetClipFollowActions { .. } => Kind::SetClipFollowActions,
        ProjectEdit::AddEvent { .. } => Kind::AddEvent,
        ProjectEdit::RemoveEvent { .. } => Kind::RemoveEvent,
        ProjectEdit::UpdateEvent { .. } => Kind::UpdateEvent,
        ProjectEdit::SetHitsVariable { .. } => Kind::SetHitsVariable,
        ProjectEdit::EditLane { .. } => Kind::EditLane,
        ProjectEdit::SetSlotStopButton { .. } => Kind::SetSlotStopButton,
        ProjectEdit::SetSlotStopButtons { .. } => Kind::SetSlotStopButtons,
        ProjectEdit::SetActive { .. } => Kind::SetActive,
        ProjectEdit::SetOutputSolo { .. } => Kind::SetOutputSolo,
        ProjectEdit::SetSolo { .. } => Kind::SetSolo,
    }
}

fn is_view_state(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::SetGroupFolded
            | Kind::SetDeviceExpanded
            | Kind::SetTrackWidths
            | Kind::SetLaneLabelWidth
    )
}

/// Mapping edits make no step and no undo or redo restores mappings (2026-11-12), but for Min and Max
/// on a path variable whose values the step changed: this walk maps none (`undo_mappings.rs` does).
fn is_mapping(kind: Kind) -> bool {
    kind == Kind::EditMapping
}

/// What the generator reads off the current set.
struct View<'a>(&'a Project);
impl View<'_> {
    fn clip_tracks(&self) -> Vec<TrackId> {
        self.0.clip_tracks().map(|t| t.id).collect()
    }
    fn groups(&self) -> Vec<TrackId> {
        self.0
            .tracks
            .iter()
            .filter(|t| t.is_group())
            .map(|t| t.id)
            .collect()
    }
    fn strips(&self) -> Vec<TrackId> {
        self.0.tracks.iter().map(|t| t.id).collect()
    }
    /// The tracks that hold a Probe: the seed set's, since a track an edit creates holds none.
    fn probed(&self) -> Vec<TrackId> {
        self.0
            .tracks
            .iter()
            .filter(|t| {
                t.devices
                    .iter()
                    .any(|d| matches!(d.kind, DeviceKind::Probe(_)))
            })
            .map(|t| t.id)
            .collect()
    }
    fn outputs(&self) -> Vec<TrackId> {
        self.0.outputs.iter().map(|t| t.id).collect()
    }
    fn scenes(&self) -> Vec<SceneId> {
        self.0.scenes.iter().map(|s| s.id).collect()
    }
    fn devices(&self) -> Vec<(TrackId, DeviceId)> {
        self.0
            .tracks
            .iter()
            .flat_map(|t| t.devices.iter().map(|d| (t.id, d.id)))
            .collect()
    }
    /// The numbers a modulator may move.
    fn moved(&self) -> Vec<FieldRef> {
        let tracks = self.0.tracks.iter();
        let fields = tracks.flat_map(|t| t.fields(&self.0.definitions));
        fields.filter(|f| self.0.is_modulation_target(f)).collect()
    }
    fn clips(&self) -> Vec<(TrackId, usize)> {
        self.0
            .clip_tracks()
            .flat_map(|t| {
                t.slots
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.clip.is_some())
                    .map(|(i, _)| (t.id, i))
            })
            .collect()
    }
    fn empty_slots(&self) -> Vec<(TrackId, usize)> {
        self.0
            .clip_tracks()
            .flat_map(|t| {
                t.slots
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.clip.is_none())
                    .map(|(i, _)| (t.id, i))
            })
            .collect()
    }
    fn slots(&self) -> Vec<(TrackId, usize)> {
        self.0
            .clip_tracks()
            .flat_map(|t| (0..t.slots.len()).map(|i| (t.id, i)))
            .collect()
    }
}

fn level(track: TrackId) -> ArgumentRef {
    ArgumentRef::probe_level(track)
}

fn generate(kind: Kind, p: &Project, rng: &mut Rng) -> Option<ProjectEdit> {
    let v = View(p);
    let tracks = v.clip_tracks();
    let strips = v.strips();
    let probed = v.probed();
    let outputs = v.outputs();
    let scenes = v.scenes();
    let clips = v.clips();
    let colour = |rng: &mut Rng| LIVE_CLIP_PALETTE[rng.below(LIVE_CLIP_PALETTE.len())];
    Some(match kind {
        Kind::EditMapping => {
            let existing: Vec<_> = p.mappings.iter().map(|m| m.id).collect();
            let id = rng.pick(&existing).copied();
            ProjectEdit::EditMapping(match (rng.below(5), id) {
                (1, Some(mapping)) => MappingEdit::Remove { mapping },
                (2, Some(mapping)) => MappingEdit::SetRange {
                    mapping,
                    min: 0.1,
                    max: 0.1 + rng.unit() * 0.8,
                },
                (3, Some(mapping)) => MappingEdit::SetMode {
                    mapping,
                    mode: if rng.flip() {
                        SourceMode::Absolute
                    } else {
                        SourceMode::Relative(RelativeEncoding::SignedBit)
                    },
                },
                (4, Some(mapping)) => MappingEdit::SetTakeover {
                    mapping,
                    takeover: if rng.flip() {
                        Takeover::None
                    } else {
                        Takeover::PickUp
                    },
                },
                _ => {
                    let candidates: Vec<_> = tracks
                        .iter()
                        .copied()
                        .filter(|t| probed.contains(t))
                        .collect();
                    let track = *rng.pick(&candidates)?;
                    MappingEdit::Add {
                        source: Source::Key(KeySource {
                            key: KeyName(((b'a' + rng.below(26) as u8) as char).to_string()),
                        }),
                        control: ControlRef::Argument(level(track).on(track)),
                        min: 0.0,
                        max: 1.0,
                    }
                }
            })
        }
        Kind::EditEnvelope => {
            let (track, slot) = *rng.pick(&clips)?;
            let target = level(track);
            let clip = p.clip(track, slot)?;
            let has = clip
                .lanes
                .iter()
                .any(|l| l.envelope().is_some_and(|e| e.target == target));
            let edit = match (has, rng.below(3)) {
                (false, _) => EnvelopeEdit::Add { target },
                (true, 0) => EnvelopeEdit::Remove { target },
                (true, 1) => EnvelopeEdit::Move { target, to: 0 },
                (true, _) => EnvelopeEdit::SetPoints {
                    target,
                    points: vec![
                        Breakpoint::new(BeatTime(0), rng.unit()),
                        Breakpoint::new(BeatTime(480), rng.unit()),
                    ],
                },
            };
            ProjectEdit::EditEnvelope { track, slot, edit }
        }
        Kind::AddDevice => ProjectEdit::AddDevice {
            track: *rng.pick(&tracks)?,
            kind: *rng.pick(NewDevice::ALL)?,
            // Any gap, or none chosen: a gap on another track is refused, and undo must hold.
            at: rng
                .flip()
                .then(|| ChainGap::before(rng.pick(&v.devices()).map(|d| d.1))),
        },
        Kind::PasteDevices => {
            let (_, device) = *rng.pick(&v.devices())?;
            let device = p.device(device)?.1.clone();
            ProjectEdit::PasteDevices {
                track: *rng.pick(&tracks)?,
                definitions: p.definitions.used_by([&device]),
                devices: vec![device],
                at: None,
            }
        }
        Kind::LoadPreset => {
            // A device of the set as its preset, its first Output, where it names one, gone from
            // the set half the time, so a load both reuses an Output and adds one.
            let (_, device) = *rng.pick(&v.devices())?;
            let mut preset = Preset::of(p, device).ok()?;
            if let Some(output) = preset.outputs.first_mut().filter(|_| rng.flip()) {
                output.name = rng.word();
                output.output.destination.port = 9400 + rng.below(100) as u16;
            }
            let preset = Box::new(preset);
            ProjectEdit::LoadPreset {
                track: *rng.pick(&tracks)?,
                preset,
                at: None,
            }
        }
        Kind::LoadOnNewTrack => {
            // What each load would put on a track that is there, on one of its own.
            let kinds = [Kind::AddDevice, Kind::LoadPreset, Kind::ImportReceiver];
            let load = match generate(*rng.pick(&kinds)?, p, rng)? {
                ProjectEdit::AddDevice { kind, .. } => NewTrackLoad::Device(kind),
                ProjectEdit::LoadPreset { preset, .. } => NewTrackLoad::Preset(preset),
                ProjectEdit::ImportReceiver(import) => NewTrackLoad::Import(import),
                _ => unreachable!("one of the three"),
            };
            let name = rng.word();
            ProjectEdit::LoadOnNewTrack { name, load }
        }
        Kind::DuplicateDevices => ProjectEdit::DuplicateDevices {
            devices: vec![rng.pick(&v.devices())?.1],
        },
        Kind::PlaceSurfaces => {
            // One new definition on two tracks, each with its own Target Path, and one more
            // Surface on a definition already in the set where there is one.
            let mut definition = DefinitionData::new(DefinitionId(0), rng.word());
            let path = OscAddress::Relative(format!("/{}", rng.word()));
            definition.events.push(EventDef {
                key: definition.fresh_key(&path),
                path,
                name: String::new(),
                fields: vec![],
                description: String::new(),
                source: None,
                trigger_encoding: Default::default(),
            });
            let mut surfaces = vec![];
            for _ in 0..2 {
                surfaces.push(NewSurface {
                    track: *rng.pick(&tracks)?,
                    definition: PlacedDefinition::New(0),
                    path: Path::new(format!("/{}", rng.word())).ok()?,
                    at: None,
                });
            }
            let existing: Vec<_> = p.definitions.iter().map(|d| d.id).collect();
            if let Some(id) = rng.pick(&existing) {
                surfaces.push(NewSurface {
                    track: *rng.pick(&tracks)?,
                    definition: PlacedDefinition::Existing(*id),
                    path: Path::default(),
                    at: None,
                });
            }
            ProjectEdit::PlaceSurfaces {
                definitions: vec![definition],
                surfaces,
            }
        }
        Kind::ImportReceiver => {
            // A receiver's definition (one entry, with its snapshot) on one or two tracks, as a
            // template under `/mnt` half the time, with a new Output, an existing one or none.
            let template = rng.flip();
            let mut definition = DefinitionData::new(DefinitionId(0), rng.word());
            let address = if template {
                format!("/mnt/{}", rng.word())
            } else {
                format!("/{}", rng.word())
            };
            let path = OscAddress::Absolute(address);
            definition.events.push(EventDef {
                key: definition.fresh_key(&path),
                path,
                name: String::new(),
                fields: vec![],
                description: String::new(),
                source: None,
                trigger_encoding: Default::default(),
            });
            definition.source = Some(DefinitionSource {
                snapshot: Some(std::sync::Arc::new(SourceSnapshot {
                    url: "http://127.0.0.1:1/".into(),
                    pick: String::new(),
                    tree: rng.word(),
                    host_info: None,
                    fetched_at: Some(rng.next() >> 40),
                })),
                ..DefinitionSource::default()
            });
            let mut surfaces = vec![ImportSurface {
                track: *rng.pick(&tracks)?,
                path: Path::default(),
                variables: Vec::new(),
                at: None,
                values: Vec::new(),
            }];
            // Some with a path variable in braces, resting past its first value.
            if rng.flip() {
                let mut variable =
                    PathVariable::new(VariableKey("v".into()), "v", VariableValues::range(0, 3));
                variable.set_current(PathValue::Int(2));
                surfaces[0].path = ron::from_str(r#""/{v}""#).unwrap();
                surfaces[0].variables.push(variable);
            }
            if rng.flip() {
                surfaces.push(ImportSurface {
                    track: *rng.pick(&tracks)?,
                    path: Path::new(format!("/{}", rng.word())).ok()?,
                    variables: Vec::new(),
                    at: None,
                    values: Vec::new(),
                });
            }
            let destination = Destination {
                host: "127.0.0.1".into(),
                port: 9300 + rng.below(100) as u16,
                mode: UdpMode::Unicast,
            };
            let output = match rng.below(3) {
                0 => ImportOutput::New {
                    name: rng.word(),
                    destination,
                },
                1 => ImportOutput::Existing(*rng.pick(&outputs)?),
                _ => ImportOutput::None,
            };
            ProjectEdit::ImportReceiver(Box::new(ImportReceiver {
                output,
                definition,
                surfaces,
                template: template.then(|| Path::new("/mnt").unwrap()),
            }))
        }
        Kind::MoveDevice => ProjectEdit::MoveDevice {
            device: rng.pick(&v.devices())?.1,
            before: rng.pick(&v.devices()).map(|d| d.1),
        },
        Kind::RemoveDevices => ProjectEdit::RemoveDevices {
            devices: vec![rng.pick(&v.devices())?.1],
        },
        Kind::RenameDevice => ProjectEdit::RenameDevice {
            device: rng.pick(&v.devices())?.1,
            name: rng.word(),
        },
        Kind::SetDeviceExpanded => ProjectEdit::SetDeviceExpanded {
            device: rng.pick(&v.devices())?.1,
            expanded: rng.flip(),
        },
        Kind::SetDevicesActive => ProjectEdit::SetDevicesActive {
            devices: vec![rng.pick(&v.devices())?.1],
            active: rng.flip(),
        },
        Kind::SetMonitor => {
            let monitors: Vec<_> = v
                .devices()
                .into_iter()
                .filter(|(_, device)| {
                    p.device(*device)
                        .is_some_and(|(_, d)| matches!(d.kind, DeviceKind::Monitor(_)))
                })
                .collect();
            ProjectEdit::SetMonitor {
                device: rng.pick(&monitors)?.1,
                settings: MonitorDevice {
                    view: if rng.flip() {
                        MonitorView::Log
                    } else {
                        MonitorView::Table
                    },
                    filter: rng.word(),
                    paused: rng.flip(),
                },
            }
        }
        Kind::EditTriggers => {
            let lists: Vec<_> = v
                .devices()
                .into_iter()
                .filter(|(_, device)| {
                    p.device(*device)
                        .is_some_and(|(_, d)| d.triggers().is_some())
                })
                .collect();
            let device = rng.pick(&lists)?.1;
            let rows: Vec<EntryKey> = p
                .device(device)?
                .1
                .triggers()?
                .entries
                .iter()
                .map(|row| row.key.clone())
                .collect();
            let message = |rng: &mut Rng| format!("/{} {}", rng.word(), rng.below(100));
            let edit = match rng.below(6) {
                0 => TriggersEdit::Add {
                    before: rng.pick(&rows).cloned().filter(|_| rng.flip()),
                    rows: (0..1 + rng.below(3))
                        .map(|_| NewTriggerRow::message(message(rng)))
                        .collect(),
                },
                1 => TriggersEdit::Change {
                    row: rng.pick(&rows)?.clone(),
                    text: message(rng),
                },
                2 => TriggersEdit::Rename {
                    row: rng.pick(&rows)?.clone(),
                    name: rng.word(),
                },
                3 => TriggersEdit::Move {
                    row: rng.pick(&rows)?.clone(),
                    before: rng.pick(&rows).cloned().filter(|_| rng.flip()),
                },
                4 => TriggersEdit::Remove(vec![rng.pick(&rows)?.clone()]),
                _ => TriggersEdit::SetPath(format!("/{}", rng.word())),
            };
            ProjectEdit::EditTriggers { device, edit }
        }
        Kind::EditRemap => {
            let remaps: Vec<_> = v
                .devices()
                .into_iter()
                .filter(|(_, device)| {
                    p.device(*device)
                        .is_some_and(|(_, d)| matches!(d.kind, DeviceKind::Remap(_)))
                })
                .collect();
            let device = rng.pick(&remaps)?.1;
            let DeviceKind::Remap(remap) = &p.device(device)?.1.kind else {
                return None;
            };
            let argument = 1 + rng.below(4) as u8;
            let edit = match rng.below(8) {
                0 => RemapEdit::SetMessages(format!("/{}", rng.word())),
                1 => RemapEdit::Pick {
                    messages: format!("/{}", rng.word()),
                    numbers: (1..=argument)
                        .map(|argument| PickedNumber {
                            argument,
                            name: rng.word(),
                            range: rng.flip().then_some([0.0, 127.0]),
                            came: rng.flip().then_some(440.0),
                        })
                        .collect(),
                },
                2 => RemapEdit::SetOutside(*rng.pick(&RemapOutside::ALL)?),
                3 => RemapEdit::AddRow(PickedNumber {
                    argument: remap.next_argument()?,
                    name: String::new(),
                    range: None,
                    came: Some(-2.0),
                }),
                4 => {
                    let mut row = rng.pick(&remap.rows)?.clone();
                    let held = row.argument;
                    row.argument = argument;
                    row.type_output([rng.below(2000) as f64, rng.unit()]);
                    row.address = (*rng.pick(&["", "/x"])?).into();
                    RemapEdit::SetRow {
                        argument: held,
                        row,
                    }
                }
                5 => {
                    let texts = ["", "/", "/3", "/{t}", "/{u}/x"];
                    RemapEdit::SetSendAs((*rng.pick(&texts)?).into())
                }
                6 => {
                    remap.variable.as_ref()?;
                    let last = rng.below(4) as u32;
                    RemapEdit::SetVariableValues(VariableValues::range(0, last))
                }
                _ => RemapEdit::RemoveRow {
                    argument: rng.pick(&remap.rows)?.argument,
                },
            };
            ProjectEdit::EditRemap { device, edit }
        }
        Kind::AddModulator => ProjectEdit::AddModulator {
            target: rng.pick(&v.moved())?.clone(),
            kind: NewDevice::Lfo,
        },
        Kind::EditModulation => {
            let lfos: Vec<_> = p.modulators().map(|(_, device)| device).collect();
            let lfo = rng.pick(&lfos)?;
            let row = rng.pick(lfo.kind.modulation()).map(|row| row.id);
            let edit = match rng.below(4) {
                0 => ModulationEdit::AddRow(rng.pick(&v.moved())?.clone()),
                1 => ModulationEdit::SetRow {
                    row: row?,
                    polarity: *rng.pick(&[Polarity::Around, Polarity::OneWay])?,
                    curve: rng.unit(),
                    on: rng.flip(),
                },
                2 => ModulationEdit::RemoveRow(row?),
                _ => ModulationEdit::SetSync(*rng.pick(&LfoSync::ALL)?),
            };
            ProjectEdit::EditModulation {
                device: lfo.id,
                edit,
            }
        }
        Kind::SetDelivery => {
            let deliveries: Vec<_> = v
                .devices()
                .into_iter()
                .filter(|(_, device)| {
                    p.device(*device)
                        .is_some_and(|(_, d)| matches!(d.kind, DeviceKind::Delivery(_)))
                })
                .collect();
            ProjectEdit::SetDelivery {
                device: rng.pick(&deliveries)?.1,
                settings: DeliverySettings {
                    // Now and then no path, or too many arguments, which the edit refuses.
                    messages: if rng.below(4) > 0 {
                        format!("/{}", rng.word())
                    } else {
                        rng.word()
                    },
                    hits: *rng.pick(&DeliveryHits::ALL)?,
                    key_arguments: rng.below(6) as u8,
                },
            }
        }
        Kind::SetParticles => {
            let particles: Vec<_> = v
                .devices()
                .into_iter()
                .filter(|(_, device)| {
                    p.device(*device)
                        .is_some_and(|(_, d)| matches!(d.kind, DeviceKind::Particles(_)))
                })
                .collect();
            let settings = ParticlesSettings {
                seed: *rng.pick(&[1u64, 2, 99])?,
                id_offset: *rng.pick(&[0, 10, 1000])?,
                form: if rng.flip() {
                    ParticleForm::Frame
                } else {
                    ParticleForm::PerPoint
                },
                ..ParticlesSettings::default()
            };
            ProjectEdit::SetParticles {
                device: rng.pick(&particles)?.1,
                settings,
            }
        }
        Kind::EditSurface | Kind::EditDefinition | Kind::ReplaceDefinition => {
            let targets: Vec<_> = v
                .devices()
                .into_iter()
                .filter(|(_, device)| {
                    p.device(*device)
                        .is_some_and(|(_, d)| d.surface().is_some())
                })
                .collect();
            let (_, device) = *rng.pick(&targets)?;
            let id = p.device(device)?.1.definition_id()?;
            let target = p.definition_of(device)?;
            let entries: Vec<EntryKey> = target
                .events
                .iter()
                .map(|e| e.key.clone())
                .chain(target.parameters.iter().map(|e| e.key.clone()))
                .collect();
            let path = OscAddress::Relative(format!("/{}", rng.word()));
            match kind {
                Kind::EditSurface => {
                    let others: Vec<_> = p
                        .definitions
                        .iter()
                        .map(|d| d.id)
                        .filter(|other| *other != id)
                        .collect();
                    let shared = p.users_of(id).len() > 1;
                    let variable = p
                        .surface_view(device)
                        .and_then(|t| t.variables().first().cloned());
                    // A Surface that declares a variable mostly gets a variable edit.
                    let edit = match (variable, rng.below(4)) {
                        (Some(v), 0) => SurfaceEdit::RemoveVariable(v.key),
                        (Some(v), 1) => SurfaceEdit::RenameVariable {
                            variable: v.key,
                            name: rng.word(),
                        },
                        (Some(v), 2) => SurfaceEdit::SetVariableValues {
                            variable: v.key,
                            values: VariableValues::range(0, rng.below(4) as u32),
                        },
                        _ => match (rng.below(5), rng.pick(&others)) {
                            (1, Some(other)) => SurfaceEdit::UseDefinition(*other),
                            (2, _) if shared => SurfaceEdit::MakeUnique,
                            (3, _) => SurfaceEdit::AddVariable {
                                name: rng.word(),
                                values: VariableValues::range(0, 1 + rng.below(4) as u32),
                            },
                            (4, _) => SurfaceEdit::SetSendAtPlay(rng.below(2) == 0),
                            _ => SurfaceEdit::SetPath(rng.word()),
                        },
                    };
                    ProjectEdit::EditSurface { device, edit }
                }
                Kind::EditDefinition => {
                    let edit = match (rng.below(5), rng.pick(&entries)) {
                        (1, _) => DefinitionEdit::AddParameter {
                            path,
                            name: rng.word(),
                        },
                        (2, _) => DefinitionEdit::Rename(rng.word()),
                        (3, Some(key)) => DefinitionEdit::SetName {
                            key: key.clone(),
                            name: rng.word(),
                        },
                        (4, Some(key)) => DefinitionEdit::RemoveEntries {
                            keys: vec![key.clone()],
                        },
                        _ => DefinitionEdit::AddEvent {
                            path,
                            name: rng.word(),
                        },
                    };
                    ProjectEdit::EditDefinition {
                        definition: id,
                        edit,
                    }
                }
                _ => {
                    // A refresh: one entry goes, and one new event comes.
                    let mut with = DefinitionData::clone(target);
                    if let Some(key) = rng.pick(&entries) {
                        with.events.retain(|e| e.key != *key);
                        with.parameters.retain(|e| e.key != *key);
                    }
                    with.events.push(EventDef {
                        key: with.fresh_key(&path),
                        path,
                        name: rng.word(),
                        fields: vec![],
                        description: String::new(),
                        source: None,
                        trigger_encoding: Default::default(),
                    });
                    ProjectEdit::ReplaceDefinition {
                        definition: id,
                        with,
                    }
                }
            }
        }
        Kind::SetParameter => {
            let track = *rng.pick(&probed)?;
            ProjectEdit::SetParameter {
                target: ParameterRef::probe_level(track),
                values: vec![(FieldKey("value".into()), rng.unit())],
            }
        }
        Kind::SetParameters => {
            let first = *rng.pick(&probed)?;
            let second = *rng.pick(&probed)?;
            if first == second {
                return None;
            }
            ProjectEdit::SetParameters(
                [first, second]
                    .into_iter()
                    .map(|t| {
                        (
                            ParameterRef::probe_level(t),
                            vec![(FieldKey("value".into()), rng.unit())],
                        )
                    })
                    .collect(),
            )
        }
        Kind::SetParameterOutput => {
            let track = *rng.pick(&probed)?;
            let target = ParameterRef::probe_level(track);
            let mut output = p.parameter(&target)?.output.into_owned();
            output.enabled = rng.flip();
            output.address = format!("/{}", rng.word());
            ProjectEdit::SetParameterOutput { target, output }
        }
        Kind::SetTrackPath => ProjectEdit::SetTrackPath {
            track: *rng.pick(&strips)?,
            path: format!("/{}", rng.word()),
        },
        Kind::AddOutput => ProjectEdit::AddOutput {
            name: rng.word(),
            host: "127.0.0.1".into(),
            port: 9100 + rng.below(100) as u16,
        },
        Kind::SetDestination => {
            let output = *rng.pick(&outputs)?;
            let mut destination = p.track(output)?.output.clone()?;
            destination.destination.port = 9200 + rng.below(100) as u16;
            ProjectEdit::SetDestination {
                output,
                destination: Some(destination),
            }
        }
        Kind::SetTrackDelay => ProjectEdit::SetTrackDelay {
            track: *rng.pick(&strips)?,
            delay_ms: rng.below(50) as f64,
        },
        Kind::SetOutputStage => {
            let output = *rng.pick(&outputs)?;
            let mut stage = p.track(output)?.output.clone()?.stage;
            stage.bundle = !stage.bundle;
            ProjectEdit::SetOutputStage { output, stage }
        }
        Kind::SetTrackRoutes => ProjectEdit::SetTrackRoutes {
            routes: vec![(*rng.pick(&strips)?, Route::single(*rng.pick(&outputs)?))],
        },
        Kind::ToggleOutputInRoute => ProjectEdit::ToggleOutputInRoute {
            tracks: vec![*rng.pick(&strips)?],
            output: *rng.pick(&outputs)?,
        },
        // To an Output of the set half the time, so it both reuses one and adds one.
        Kind::RouteTrackTo => ProjectEdit::RouteTrackTo {
            track: *rng.pick(&strips)?,
            name: rng.word(),
            destination: match rng.pick(&p.outputs).and_then(|output| output.destination()) {
                Some(there) if rng.flip() => there.clone(),
                _ => Destination {
                    host: "127.0.0.1".into(),
                    port: 9500 + rng.below(100) as u16,
                    mode: UdpMode::Unicast,
                },
            },
        },
        Kind::AddTrack => ProjectEdit::AddTrack { name: rng.word() },
        Kind::RemoveTracks => ProjectEdit::RemoveTracks {
            tracks: vec![*rng.pick(&strips)?],
        },
        Kind::RenameTrack => ProjectEdit::RenameTrack {
            track: *rng.pick(&strips)?,
            name: rng.word(),
        },
        Kind::RecolourTrack => ProjectEdit::RecolourTrack {
            track: *rng.pick(&strips)?,
            colour: colour(rng),
        },
        Kind::RecolourTracks => {
            let mut picked = Vec::new();
            for _ in 0..=rng.below(3) {
                let track = *rng.pick(&strips)?;
                if !picked.contains(&track) {
                    picked.push(track);
                }
            }
            ProjectEdit::RecolourTracks {
                tracks: picked,
                colour: colour(rng),
            }
        }
        Kind::MoveTrack => ProjectEdit::MoveTrack {
            from: rng.below(p.tracks.len()),
            to: rng.below(p.tracks.len()),
        },
        Kind::PlaceTrack => ProjectEdit::PlaceTrack {
            track: *rng.pick(&strips)?,
            before: rng.pick(&strips).copied(),
            group: rng.pick(&v.groups()).copied().filter(|_| rng.flip()),
        },
        Kind::PlaceTracks => ProjectEdit::PlaceTracks {
            tracks: vec![*rng.pick(&strips)?],
            before: rng.pick(&strips).copied().filter(|_| rng.flip()),
            group: rng.pick(&v.groups()).copied().filter(|_| rng.flip()),
        },
        Kind::PasteTracks => {
            let track = p.track(*rng.pick(&tracks)?)?.clone();
            ProjectEdit::PasteTracks {
                definitions: p.definitions.used_by(&track.devices),
                tracks: vec![track],
                before: None,
                group: None,
            }
        }
        Kind::CreateGroup => ProjectEdit::CreateGroup {
            tracks: tracks
                .iter()
                .copied()
                .filter(|_| rng.flip())
                .take(2)
                .collect(),
        },
        Kind::Ungroup => ProjectEdit::Ungroup {
            group: *rng.pick(&v.groups())?,
        },
        Kind::UngroupTracks => ProjectEdit::UngroupTracks {
            groups: vec![*rng.pick(&v.groups())?],
        },
        Kind::SetGroupFolded => ProjectEdit::SetGroupFolded {
            group: *rng.pick(&v.groups())?,
            folded: rng.flip(),
        },
        Kind::SetTrackWidths => ProjectEdit::SetTrackWidths {
            tracks: vec![*rng.pick(&v.clip_tracks())?],
            width: rng.flip().then(|| [24, 64, 208, 292][rng.below(4)]),
        },
        Kind::SetLaneLabelWidth => ProjectEdit::SetLaneLabelWidth {
            width: rng.flip().then(|| [64, 200, 420][rng.below(3)]),
        },
        Kind::AddScene => ProjectEdit::AddScene {
            at: rng.below(scenes.len() + 1),
            name: rng.word(),
        },
        Kind::AddSceneBelow => ProjectEdit::AddSceneBelow {
            below: *rng.pick(&scenes)?,
            name: rng.word(),
        },
        Kind::RemoveScene => ProjectEdit::RemoveScene {
            scene: *rng.pick(&scenes)?,
        },
        Kind::RemoveScenes => ProjectEdit::RemoveScenes {
            scenes: vec![*rng.pick(&scenes)?],
        },
        Kind::RenameScene => ProjectEdit::RenameScene {
            scene: *rng.pick(&scenes)?,
            name: rng.word(),
        },
        Kind::SetSceneFollowActions => ProjectEdit::SetSceneFollowActions {
            scene: *rng.pick(&scenes)?,
            follow_actions: SceneFollowActions {
                time: BeatTime(960 * (1 + rng.below(8) as u64)),
                ..Default::default()
            },
        },
        Kind::SetSceneTempo => ProjectEdit::SetSceneTempo {
            scene: *rng.pick(&scenes)?,
            tempo: rng
                .flip()
                .then(|| Tempo::new(20.0 + rng.below(980) as f64).unwrap()),
        },
        Kind::SetSceneTimeSignature => ProjectEdit::SetSceneTimeSignature {
            scene: *rng.pick(&scenes)?,
            time_signature: rng.flip().then(|| {
                TimeSignature::new(
                    1 + rng.below(99) as u16,
                    *rng.pick(&[1, 2, 4, 8, 16]).unwrap(),
                )
                .unwrap()
            }),
        },
        Kind::MoveScenes => ProjectEdit::MoveScenes {
            scenes: vec![*rng.pick(&scenes)?],
            boundary: rng.below(scenes.len() + 1),
        },
        Kind::MoveScene => ProjectEdit::MoveScene {
            from: rng.below(scenes.len()),
            to: rng.below(scenes.len()),
        },
        Kind::CreateClip => {
            let (track, slot) = *rng.pick(&v.empty_slots())?;
            ProjectEdit::CreateClip {
                track,
                slot,
                length: BeatTime(960 * (1 + rng.below(8) as u64)),
            }
        }
        Kind::CreateMessageClip => {
            let (track, slot) = *rng.pick(&v.empty_slots())?;
            ProjectEdit::CreateMessageClip {
                track,
                slot,
                text: format!("/{} {}", rng.word(), rng.below(100)),
            }
        }
        Kind::CreateScriptClip => {
            let (track, slot) = *rng.pick(&v.empty_slots())?;
            ProjectEdit::CreateScriptClip {
                track,
                slot,
                name: rng.word(),
                script: format!("x... /{} {}", rng.word(), rng.below(100)),
            }
        }
        Kind::CaptureToClip => {
            let track = *rng.pick(&probed)?;
            let slots = p.track(track)?.slots.len();
            let destination = if rng.flip() {
                CaptureDestination::NewClip {
                    from: rng.flip().then(|| rng.below(slots)),
                }
            } else {
                let (_, slot) = *rng.pick(
                    &clips
                        .iter()
                        .filter(|c| c.0 == track)
                        .copied()
                        .collect::<Vec<_>>(),
                )?;
                CaptureDestination::Clip { slot }
            };
            ProjectEdit::CaptureToClip {
                track,
                values: vec![(level(track), rng.unit())],
                destination,
            }
        }
        Kind::DeleteClip => {
            let (track, slot) = *rng.pick(&clips)?;
            ProjectEdit::DeleteClip { track, slot }
        }
        Kind::DeleteClips => {
            // One to three clips, in any tracks.
            let mut picked = Vec::new();
            for _ in 0..=rng.below(3) {
                let at = *rng.pick(&clips)?;
                if !picked.contains(&at) {
                    picked.push(at);
                }
            }
            ProjectEdit::DeleteClips {
                clips: picked,
                cut: rng.flip(),
            }
        }
        Kind::DuplicateClip => {
            let (track, slot) = *rng.pick(&clips)?;
            ProjectEdit::DuplicateClip { track, slot }
        }
        Kind::DuplicateClips => {
            // One to three clips from anywhere, a few scenes down: some copies run past the last
            // scene and add scenes, some land on clips and replace them.
            let mut picked = Vec::new();
            for _ in 0..=rng.below(3) {
                let at = *rng.pick(&clips)?;
                if !picked.contains(&at) {
                    picked.push(at);
                }
            }
            ProjectEdit::DuplicateClips {
                clips: picked,
                rows: 1 + rng.below(3),
            }
        }
        Kind::PasteClip => {
            let (from, at) = (*rng.pick(&clips)?, *rng.pick(&v.slots())?);
            let clip = p.clip(from.0, from.1)?.clone();
            ProjectEdit::PasteClip {
                track: at.0,
                slot: at.1,
                carried: Carried::from_clip(&p.definitions, p.track(from.0)?, &clip),
                clip: Box::new(clip),
            }
        }
        Kind::PasteClips => {
            // One to three clips from anywhere, each into a different slot of any clip track, one
            // of them up to two scenes past the last so the paste adds scenes.
            let mut pasted: Vec<PastedClip> = Vec::new();
            for _ in 0..=rng.below(3) {
                let from = *rng.pick(&clips)?;
                let (track, mut slot) = *rng.pick(&v.slots())?;
                if rng.below(4) == 0 {
                    slot = p.scenes.len() + rng.below(2);
                }
                if pasted.iter().any(|c| (c.track, c.slot) == (track, slot)) {
                    continue;
                }
                let clip = p.clip(from.0, from.1)?.clone();
                pasted.push(PastedClip {
                    track,
                    slot,
                    carried: Carried::from_clip(&p.definitions, p.track(from.0)?, &clip),
                    clip,
                });
            }
            ProjectEdit::PasteClips { clips: pasted }
        }
        Kind::MoveClip => ProjectEdit::MoveClip {
            from: *rng.pick(&clips)?,
            to: *rng.pick(&v.slots())?,
        },
        Kind::MoveClips => {
            // Every clip of one track, moved by an offset that keeps them all on the grid.
            let track = rng.pick(&clips)?.0;
            let slots: Vec<usize> = clips
                .iter()
                .filter(|(t, _)| *t == track)
                .map(|(_, s)| *s)
                .collect();
            let len = p.track(track)?.slots.len() as isize;
            let (low, high) = (*slots.iter().min()? as isize, *slots.iter().max()? as isize);
            let offset = -low + rng.below((len - (high - low)) as usize) as isize;
            ProjectEdit::MoveClips {
                track,
                slots,
                offset,
                copy: rng.flip(),
            }
        }
        Kind::MoveClipsAcross => {
            let mut moves = Vec::new();
            for _ in 0..=rng.below(3) {
                let from = *rng.pick(&clips)?;
                let to = *rng.pick(&v.slots())?;
                if !moves.iter().any(|(f, t)| *f == from || *t == to) {
                    moves.push((from, to));
                }
            }
            ProjectEdit::MoveClipsAcross {
                moves,
                copy: rng.flip(),
            }
        }
        Kind::RecolourClip => {
            let (track, slot) = *rng.pick(&clips)?;
            ProjectEdit::RecolourClip {
                track,
                slot,
                colour: colour(rng),
            }
        }
        Kind::RecolourClips => {
            let mut picked = Vec::new();
            for _ in 0..=rng.below(3) {
                let at = *rng.pick(&clips)?;
                if !picked.contains(&at) {
                    picked.push(at);
                }
            }
            ProjectEdit::RecolourClips {
                clips: picked,
                colour: colour(rng),
            }
        }
        Kind::RenameClip => {
            let (track, slot) = *rng.pick(&clips)?;
            ProjectEdit::RenameClip {
                track,
                slot,
                name: rng.word(),
            }
        }
        Kind::SetClipScript => {
            let (track, slot) = *rng.pick(&clips)?;
            ProjectEdit::SetClipScript {
                track,
                slot,
                script: format!("{}\n{}", rng.word(), rng.word()),
            }
        }
        Kind::AddControls => {
            let text = [
                "control busy 70 0..100\ncontrol pos 0.5 0.5",
                "control shape saw, sine\ncontrol double off",
                "control cutoff 0.5\ncontrol busy 0.5",
            ];
            let read = qtable_engine::script::read(rng.pick(&text)?);
            ProjectEdit::AddControls {
                track: rng.pick(&clips)?.0,
                controls: read.ok()?.controls().to_vec(),
            }
        }
        Kind::RenameClips => {
            let mut picked = Vec::new();
            for _ in 0..=rng.below(3) {
                let at = *rng.pick(&clips)?;
                if !picked.contains(&at) {
                    picked.push(at);
                }
            }
            ProjectEdit::RenameClips {
                clips: picked,
                name: rng.word(),
            }
        }
        Kind::SetClipMarkers => {
            let (track, slot) = *rng.pick(&clips)?;
            let mut markers = p.clip(track, slot)?.region();
            markers.looping = !markers.looping;
            ProjectEdit::SetClipMarkers {
                track,
                slot,
                markers,
            }
        }
        Kind::SetClipLength => {
            let (track, slot) = *rng.pick(&clips)?;
            ProjectEdit::SetClipLength {
                track,
                slot,
                length: BeatTime(960 * (1 + rng.below(8) as u64)),
            }
        }
        Kind::ChangeClipSpeed => {
            let (track, slot) = *rng.pick(&clips)?;
            ProjectEdit::ChangeClipSpeed {
                track,
                slot,
                change: if rng.flip() {
                    SpeedChange::Half
                } else {
                    SpeedChange::Double
                },
            }
        }
        Kind::SetClipLooping => {
            let (track, slot) = *rng.pick(&clips)?;
            ProjectEdit::SetClipLooping {
                track,
                slot,
                looping: rng.flip(),
            }
        }
        Kind::SetClipLegato => {
            let (track, slot) = *rng.pick(&clips)?;
            ProjectEdit::SetClipLegato {
                track,
                slot,
                legato: rng.flip(),
            }
        }
        Kind::SetClipsActive => {
            let mut picked = Vec::new();
            for _ in 0..=rng.below(3) {
                let at = *rng.pick(&clips)?;
                if !picked.contains(&at) {
                    picked.push(at);
                }
            }
            ProjectEdit::SetClipsActive {
                clips: picked,
                active: rng.flip(),
            }
        }
        Kind::SetClipQuantisation => {
            let (track, slot) = *rng.pick(&clips)?;
            ProjectEdit::SetClipQuantisation {
                track,
                slot,
                quantisation: if rng.flip() {
                    LaunchQuantisation::None
                } else {
                    LaunchQuantisation::Global
                },
            }
        }
        Kind::SetClipFollowActions => {
            let (track, slot) = *rng.pick(&clips)?;
            ProjectEdit::SetClipFollowActions {
                track,
                slot,
                follow_actions: ClipFollowActions {
                    time: BeatTime(960 * (1 + rng.below(8) as u64)),
                    ..Default::default()
                },
            }
        }
        Kind::AddEvent | Kind::UpdateEvent | Kind::RemoveEvent => {
            let (track, slot) = *rng.pick(&clips)?;
            let clip = p.clip(track, slot)?;
            // Hits of any clip on this track play definitions it owns.
            // A message hit names its lane by its own clip's key, so it carries that lane.
            let known: Vec<(Event, Option<Carried>)> = p
                .track(track)?
                .slots
                .iter()
                .filter_map(|s| s.clip.as_ref())
                .flat_map(|c| {
                    c.events.iter().map(|e| {
                        let lane = match &e.definition {
                            HitRef::Message(key) => c
                                .lanes
                                .iter()
                                .filter_map(Lane::message)
                                .find(|l| l.key == *key)
                                .cloned()
                                .map(Carried::Message),
                            HitRef::Event(_) => None,
                        };
                        (e.clone(), lane)
                    })
                })
                .collect();
            let (mut event, carried) = rng.pick(&known)?.clone();
            event.position = BeatTime(rng.below(clip.end.0.max(1) as usize) as u64);
            match kind {
                Kind::AddEvent => ProjectEdit::AddEvent {
                    track,
                    slot,
                    event,
                    carried: carried.map(Box::new),
                },
                Kind::UpdateEvent => ProjectEdit::UpdateEvent {
                    track,
                    slot,
                    event: rng.below(clip.events.len()),
                    value: event,
                },
                _ => ProjectEdit::RemoveEvent {
                    track,
                    slot,
                    event: rng.below(clip.events.len()),
                },
            }
        }
        Kind::SetHitsVariable => {
            // A hit whose Surface declares a path variable, in any clip: pin one of its values,
            // or clear it.
            let pinnable: Vec<(TrackId, usize, usize, PathVariable)> = clips
                .iter()
                .filter_map(|&(track, slot)| Some((track, slot, p.clip(track, slot)?)))
                .flat_map(|(track, slot, clip)| {
                    clip.events.iter().enumerate().filter_map(move |(i, hit)| {
                        let target = p.surface_view(hit.definition.event()?.device)?;
                        Some((track, slot, i, target.variables().first()?.clone()))
                    })
                })
                .collect();
            let (track, slot, event, variable) = rng.pick(&pinnable)?.clone();
            let [ValuePart::Range(_, last)] = variable.values.parts() else {
                return None;
            };
            let last = *last;
            ProjectEdit::SetHitsVariable {
                track,
                slot,
                events: vec![event],
                variable: variable.key,
                value: rng
                    .flip()
                    .then(|| PathValue::Int(rng.below(last as usize + 1) as u32)),
            }
        }
        Kind::EditLane => {
            let (track, slot) = *rng.pick(&clips)?;
            let clip = p.clip(track, slot)?;
            let lanes = clip.lanes.len();
            let messages: Vec<_> = clip
                .lanes
                .iter()
                .filter_map(Lane::message)
                .map(|l| l.key.clone())
                .collect();
            let edit = match (rng.below(5), lanes) {
                (3, _) => LaneEdit::AddMessage(format!("/{} {}", rng.word(), rng.unit())),
                (4, _) if !messages.is_empty() => LaneEdit::SetMessage {
                    lane: rng.pick(&messages)?.clone(),
                    text: format!("abs /{} {}", rng.word(), rng.flip()),
                },
                (1, 1..) => LaneEdit::RemoveMany {
                    lanes: vec![rng.below(lanes)],
                },
                (2, 2..) => LaneEdit::Move {
                    from: 0..1,
                    to: lanes - 1,
                },
                // A lane for an event the track's devices answer for, which may already have
                // one (then the edit is refused, and that is exercised too).
                _ => {
                    let events: Vec<_> = p.track(track)?.event_refs(&p.definitions).collect();
                    LaneEdit::AddEvent(rng.pick(&events)?.clone())
                }
            };
            ProjectEdit::EditLane { track, slot, edit }
        }
        Kind::SetSlotStopButton => {
            let (track, slot) = *rng.pick(&v.slots())?;
            ProjectEdit::SetSlotStopButton {
                track,
                slot,
                enabled: rng.flip(),
            }
        }
        Kind::SetSlotStopButtons => {
            let slots = v.slots();
            let mut picked = Vec::new();
            for _ in 0..=rng.below(3) {
                let at = *rng.pick(&slots)?;
                if !picked.contains(&at) {
                    picked.push(at);
                }
            }
            ProjectEdit::SetSlotStopButtons {
                slots: picked,
                enabled: rng.flip(),
            }
        }
        Kind::SetActive => ProjectEdit::SetActive {
            strips: vec![*rng.pick(&strips)?],
            active: rng.flip(),
        },
        Kind::SetOutputSolo => ProjectEdit::SetOutputSolo {
            output: *rng.pick(&outputs)?,
            solo: rng.flip(),
            exclusive: rng.flip(),
        },
        Kind::SetSolo => ProjectEdit::SetSolo {
            strips: vec![*rng.pick(&strips)?],
            solo: rng.flip(),
            exclusive: rng.flip(),
        },
    })
}

/// What an undo or redo should leave: `snapshot` with the current fold of every group and the
/// current expanded flag of every device that exists on both sides (the design's carry-over).
fn carried(current: &Project, snapshot: &Project) -> Project {
    let mut result = snapshot.clone();
    // Mappings stay outside the history: the current ones stay, less those whose control the
    // snapshot lacks (as when an edit deletes the control). A row of the snapshot whose control
    // the current set lacks went with that control when the step's change was made, so it
    // comes back with the control, unless the control already has a binding of its source kind
    // (the current mapping wins) or another current mapping holds its id.
    result.mappings = current
        .mappings
        .iter()
        .filter(|row| {
            describe_control(snapshot, &row.control).is_some()
                || describe_control(current, &row.control).is_none()
        })
        .cloned()
        .collect();
    let mut returned = false;
    for row in &snapshot.mappings {
        let went_with_its_control = describe_control(snapshot, &row.control).is_some()
            && describe_control(current, &row.control).is_none();
        let held = result.mappings.iter().any(|m| {
            m.control == row.control
                && std::mem::discriminant(&m.source) == std::mem::discriminant(&row.source)
        });
        if !went_with_its_control || held {
            continue;
        }
        if result.mappings.iter().any(|m| m.id == row.id) {
            continue;
        }
        result.mappings.push(row.clone());
        returned = true;
    }
    if returned {
        result.mappings.sort_by_key(|m| m.id.0);
    }
    result.lane_label_width = current.lane_label_width;
    let strips = result
        .tracks
        .iter_mut()
        .chain(result.outputs.iter_mut())
        .chain(std::iter::once(&mut result.main));
    for strip in strips {
        if strip.is_group()
            && let Some(now) = current.track(strip.id).filter(|t| t.is_group())
        {
            strip.fold_state = now.fold_state;
        }
        if let Some(now) = current.track(strip.id) {
            strip.width = now.width;
        }
        for device in &mut strip.devices {
            if let Some((_, now)) = current.device(device.id) {
                device.expanded = now.expanded;
            }
        }
    }
    result
}

fn seed_set() -> Project {
    let mut p = qtable_engine::file::load(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/v10-groups-mappings.ron"
    ))
    .unwrap();
    // A Probe on every track, output and Main stands in for what each strip's Volume once was.
    for track in p
        .tracks
        .iter_mut()
        .chain(&mut p.outputs)
        .chain([&mut p.main])
    {
        *track = track.clone().with_probe();
        track.set_probe_on(true);
    }
    // A Triggers list on the first clip track, with rows to change, move and remove, and a hit
    // of one of them in each clip there, so removing a row takes a lane and hits with it.
    let first = p
        .tracks
        .iter()
        .find(|t| t.kind == TrackKind::Track)
        .map(|t| t.id)
        .unwrap();
    let list = p.next_device_id();
    let mut triggers = TriggersDevice::default();
    for text in ["/a 1", "/b", "abs /c 2.0 x"] {
        triggers
            .entries
            .push(TriggerRow::parse(triggers.fresh_key(), "", text).unwrap());
    }
    let row = EventRef {
        device: list,
        key: triggers.entries[0].key.clone(),
    };
    let track = p.track_mut(first).unwrap();
    let at = track.default_index(DeviceRole::Source);
    track
        .devices
        .insert(at, Device::new(list, DeviceKind::Triggers(triggers)));
    for clip in track.slots.iter_mut().filter_map(|s| s.clip.as_mut()) {
        clip.events.push(Event {
            position: BeatTime(0),
            definition: row.clone().into(),
            arguments: vec![],
            variables: Default::default(),
            chance: Default::default(),
        });
    }
    // A Remap with a row to change and remove.
    let remap = p.next_device_id();
    let mut settings = RemapDevice::default();
    settings.rows.push(RemapRow::new(1));
    let track = p.track_mut(first).unwrap();
    let at = track.default_index(DeviceRole::Processor);
    track
        .devices
        .insert(at, Device::new(remap, DeviceKind::Remap(settings)));
    let device = p.next_device_id();
    let delivery = DeviceKind::Delivery(DeliveryDevice::default());
    let track = p.track_mut(first).unwrap();
    track.devices.push(Device::new(device, delivery));
    p.validate().unwrap();
    // Every Surface places a path variable, and the first hit of each clip pins it, so the
    // variable edits find something to remove, rename, retype and unpin.
    let targets: Vec<DeviceId> = p
        .tracks
        .iter()
        .flat_map(|t| t.devices.iter().filter(|d| d.is_surface()).map(|d| d.id))
        .collect();
    for device in targets {
        let edit = SurfaceEdit::AddVariable {
            name: "box".into(),
            values: VariableValues::range(0, 3),
        };
        qtable_engine::edit::apply(&mut p, ProjectEdit::EditSurface { device, edit }).unwrap();
    }
    let clips: Vec<(TrackId, usize)> = p
        .tracks
        .iter()
        .flat_map(|t| {
            t.slots
                .iter()
                .enumerate()
                .filter(|(_, s)| s.clip.as_ref().is_some_and(|c| !c.events.is_empty()))
                .map(move |(slot, _)| (t.id, slot))
        })
        .collect();
    for (track, slot) in clips {
        let edit = ProjectEdit::SetHitsVariable {
            track,
            slot,
            events: vec![0],
            variable: VariableKey("box".into()),
            value: Some(PathValue::Int(1)),
        };
        qtable_engine::edit::apply(&mut p, edit).unwrap();
    }
    p
}

/// The transport-bar commands: the other changes that make steps, and the ones the engine and
/// the scheduler each keep a copy of.
fn transport_command(rng: &mut Rng) -> (&'static str, Command) {
    match rng.below(3) {
        0 => ("tempo", Command::SetTempo(60.0 + rng.below(120) as f64)),
        1 => (
            "quantisation",
            Command::SetGlobalQuantisation(if rng.flip() {
                GlobalQuantisation::None
            } else {
                GlobalQuantisation::Value(QuantisationValue::Bars([1, 2, 4, 8][rng.below(4)]))
            }),
        ),
        _ => ("follow", Command::SetFollowActionsEnabled(rng.flip())),
    }
}

/// One random walk of valid edits; returns which edit kinds and transport-bar commands applied.
fn walk(seed: u64, steps: usize, with_view_state: bool) -> (HashSet<Kind>, HashSet<&'static str>) {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut engine = Engine::new(seed_set()).unwrap();
    // The set and its identity just before every change that made a step, oldest first. A fold
    // or expand between two steps belongs to the later step's snapshot.
    let mut states: Vec<(Project, u64)> = Vec::new();
    let mut applied = HashSet::new();
    let mut transport = HashSet::new();
    let mut attempts = 0;
    while states.len() < steps && attempts < steps * 40 {
        attempts += 1;
        let before = engine.project().clone();
        let before_id = engine.content_id();
        let (undo_label, redo_label) = (engine.undo_label(), engine.redo_label());
        let (kind, result) = if rng.below(8) == 0 {
            let (name, command) = transport_command(&mut rng);
            transport.insert(name);
            (None, engine.execute(command))
        } else {
            let kind = ALL[rng.below(ALL.len())];
            if is_view_state(kind) && !with_view_state {
                continue;
            }
            let Some(edit) = generate(kind, engine.project(), &mut rng) else {
                continue;
            };
            assert_eq!(kind_of(&edit), kind);
            (Some(kind), engine.execute(Command::Edit(edit)))
        };
        match result {
            Ok(_) => {}
            // Only a refused edit is a rejection; any other error is the engine or scheduler failing.
            Err(EngineError::Project(_)) => {
                assert_eq!(engine.project(), &before, "a rejected edit changed the set");
                continue;
            }
            Err(error) => panic!("seed {seed}: {error}"),
        }
        if let Some(kind) = kind {
            applied.insert(kind);
        }
        if kind.is_some_and(is_mapping) {
            assert_eq!(
                (engine.undo_label(), engine.redo_label()),
                (undo_label, redo_label),
                "a mapping edit made or changed a step"
            );
        } else if !kind.is_some_and(is_view_state) && engine.project() != &before {
            states.push((before, before_id));
        }
    }
    let steps_made = states.len();
    println!("seed {seed}: {steps_made} steps, {} kinds", applied.len());
    // Each undo and redo must land exactly on the snapshot with the current fold, widths and expand
    // carried over, and on its recorded identity unless the carry changed the snapshot.
    let check = |engine: &Engine, current: &Project, snapshot: &(Project, u64), what: &str| {
        let expected = carried(current, &snapshot.0);
        assert_eq!(
            engine.project(),
            &expected,
            "{what} landed on the wrong set"
        );
        if expected == snapshot.0 {
            assert_eq!(
                engine.content_id(),
                snapshot.1,
                "{what} restores the identity"
            );
        } else {
            assert_ne!(
                engine.content_id(),
                snapshot.1,
                "{what} after a carry is new content"
            );
        }
    };
    let mut taken_back = Vec::new();
    for earlier in states.iter().rev() {
        let current = (engine.project().clone(), engine.content_id());
        engine.execute(Command::Undo).unwrap();
        check(&engine, &current.0, earlier, "undo");
        taken_back.push(current);
    }
    assert!(
        !engine.can_undo(),
        "{steps_made} steps undone, none left over"
    );
    while let Some(later) = taken_back.pop() {
        let current = engine.project().clone();
        engine.execute(Command::Redo).unwrap();
        check(&engine, &current, &later, "redo");
    }
    assert!(!engine.can_redo());
    // A value-only edit after all of it: a scheduler that drifted from the engine's set
    // (a stale tempo, say) stops on the first one.
    let set_level = |engine: &mut Engine, value: f64| {
        let main = engine.project().main.id;
        engine
            .execute(Command::Edit(ProjectEdit::SetParameter {
                target: ParameterRef::probe_level(main),
                values: vec![(FieldKey("value".into()), value)],
            }))
            .unwrap();
    };
    set_level(&mut engine, 0.25);
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(
        engine.snapshot().status.scheduler_failure,
        None,
        "seed {seed}"
    );
    set_level(&mut engine, 0.75);
    (applied, transport)
}

#[test]
fn undo_all_restores_the_start_and_redo_all_the_end_across_every_edit_kind() {
    let mut applied = HashSet::new();
    let mut transport = HashSet::new();
    for seed in 1..=28 {
        let (kinds, commands) = walk(seed, 150, seed % 2 == 0);
        applied.extend(kinds);
        transport.extend(commands);
    }
    assert_eq!(transport.len(), 3, "{transport:?}");
    let missing: Vec<_> = ALL.iter().filter(|k| !applied.contains(k)).collect();
    assert!(
        missing.is_empty(),
        "no valid edit was generated for {missing:?}; teach `generate` a case"
    );
}
