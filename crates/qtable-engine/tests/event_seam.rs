//! The event seam: a device kind answers for its events (`DeviceKind::event_host`, `EventHost`,
//! `DeviceHost`), and `Track::event` resolves a ref through it. The test-only Probe, with its
//! `ping` switch set, answers one fixed-message event, Ping, and keeps no Target: these tests
//! show that its event validates in a clip, labels a lane, describes a mapping and passes the
//! engine's fire guard from the seam alone.
use qtable_engine::{
    engine::{Command, Engine, EngineError},
    model::*,
};

const TARGET: DeviceId = DeviceId(1);
const PROBE: DeviceId = DeviceId(2);

fn ping() -> EventRef {
    EventRef {
        device: PROBE,
        key: EntryKey(PROBE_PING.into()),
    }
}

fn probe(ping: bool) -> Device {
    Device::new(
        PROBE,
        DeviceKind::Probe(ProbeDevice {
            ping,
            ..ProbeDevice::default()
        }),
    )
}

fn scene() -> Scene {
    Scene {
        id: SceneId(1),
        name: "Scene".into(),
        follow_actions: Default::default(),
        tempo: None,
        time_signature: None,
    }
}

/// One track ("/t") with a Target ("/tp") holding one event, `name` with a Float argument, then
/// a Probe answering Ping; one output; and an empty clip.
fn project(name: &str) -> (Project, EventRef) {
    let mut definitions = Definitions::default();
    let mut track = Track::new(TrackId(1), "Track", 1);
    track.path = Path::new("/t").unwrap();
    track.route = Route::single(TrackId(2));
    let target = track.add_event(
        &mut definitions,
        EventDef {
            key: EntryKey(String::new()),
            name: name.into(),
            path: OscAddress::Relative("/ping".into()),
            description: String::new(),
            fields: vec![FieldDef::new(
                FieldKey("f1".into()),
                FieldType::Float,
                false,
            )],
            trigger_encoding: TriggerEncoding::Bare,
            source: None,
        },
        || TARGET,
    );
    track
        .target_view_mut(&mut definitions, TARGET)
        .unwrap()
        .instance_mut()
        .path = Path::new("/tp").unwrap();
    track.devices.push(probe(true));
    track.slots[0].clip =
        Some(Clip::new(ClipId(1), "Clip", BeatTime(960), LIVE_CLIP_PALETTE[0]).unwrap());
    let project = Project {
        tracks: vec![track],
        outputs: vec![Track::new_output(TrackId(2), "Out", "127.0.0.1", 9000)],
        scenes: vec![scene()],
        definitions,
        ..Project::default()
    };
    project.validate().unwrap();
    (project, target)
}

fn clip_mut(project: &mut Project) -> &mut Clip {
    project.clip_mut(TrackId(1), 0).unwrap()
}

fn hit(reference: &EventRef, arguments: Vec<OscArgument>) -> Event {
    Event {
        position: BeatTime(0),
        definition: reference.clone().into(),
        arguments,
        variables: Default::default(),
    }
}

#[test]
fn the_probe_answers_for_its_event_through_the_seam_with_no_target() {
    let (project, target) = project("Cue");
    let track = project.track(TrackId(1)).unwrap();
    let defs = &project.definitions;
    let device = track.device(PROBE).unwrap();
    // Nothing here could come from a Target: the Probe has none to reach.
    assert!(device.target_view(defs).is_none());
    assert!(device.kind.capabilities().has_events);
    assert_eq!(track.event_refs(defs).collect::<Vec<_>>(), [target, ping()]);
    let (owner, event) = track.event(defs, &ping()).unwrap();
    assert_eq!(owner.id, PROBE);
    assert_eq!(event.key.0, PROBE_PING);
    assert_eq!(event.display_name(), "Ping");
    assert_eq!(event.path, &OscAddress::Relative("/probe/ping".into()));
    assert!(matches!(
        event.values,
        HitValues::OnEvent([OscArgument::Int(1)])
    ));
    assert_eq!(event.signature_text(), "i");
    let host = DeviceHost::new(device, defs);
    assert_eq!(host.path(), Some(""));
    assert_eq!(
        host.event_piece(&ping().key),
        Some(OscAddress::Relative("/probe/ping".into()))
    );
    assert!(
        track
            .event(
                defs,
                &EventRef {
                    key: EntryKey("missing".into()),
                    ..ping()
                }
            )
            .is_none()
    );
}

#[test]
fn a_target_answers_through_the_same_seam_from_its_definition() {
    let (project, target) = project("Cue");
    let track = project.track(TrackId(1)).unwrap();
    let defs = &project.definitions;
    let (owner, event) = track.event(defs, &target).unwrap();
    assert_eq!(owner.id, TARGET);
    assert_eq!(event.display_name(), "Cue");
    assert!(
        matches!(event.values, HitValues::OnHit([field]) if field.value_type == FieldType::Float)
    );
    assert!(owner.kind.capabilities().has_events);
    let host = DeviceHost::new(owner, defs);
    assert_eq!(host.path(), Some("/tp"));
    // The Target's piece sits under its Target Path, as playback composes it.
    assert_eq!(
        host.event_piece(&target.key),
        Some(OscAddress::Relative("/tp/ping".into()))
    );
}

#[test]
fn a_probe_without_ping_and_kinds_without_events_answer_none() {
    let defs = Definitions::default();
    for device in [
        probe(false),
        NewDevice::Monitor.build(DeviceId(3), &mut Definitions::default()),
        NewDevice::Particles.build(DeviceId(4), &mut Definitions::default()),
    ] {
        assert!(!device.kind.capabilities().has_events, "{}", device.name);
        assert!(device.kind.events(&defs).is_empty());
        let host = DeviceHost::new(&device, &defs);
        assert!(host.events().is_empty());
        assert_eq!(host.path(), None);
    }
}

#[test]
fn a_probe_event_validates_in_a_clip_and_its_hits_hold_nothing() {
    let (mut project, _) = project("Cue");
    let clip = clip_mut(&mut project);
    clip.lanes
        .push(Lane::Events(EventLane { definition: ping() }));
    clip.events.push(hit(&ping(), vec![]));
    project.validate().unwrap();

    // The Probe holds the message, so a hit that carries a value is refused.
    let mut holding = project.clone();
    clip_mut(&mut holding).events[0].arguments = vec![OscArgument::Int(1)];
    assert_eq!(
        holding.validate().unwrap_err().0,
        "a hit of an event that holds its own message carries no arguments"
    );

    // Path variables are a Target's alone: a pin on a Probe hit is refused.
    let mut pinned = project.clone();
    clip_mut(&mut pinned).events[0]
        .variables
        .insert(VariableKey("v".into()), PathValue::Int(1));
    assert!(pinned.validate().is_err());

    // Without `ping` the Probe has no event, so the lane and the hit play nothing.
    let mut silent = project.clone();
    silent.tracks[0].devices[1] = probe(false);
    assert_eq!(
        silent.validate().unwrap_err().0,
        "a lane plays an event that isn't on its track"
    );
    clip_mut(&mut silent).lanes.clear();
    assert_eq!(
        silent.validate().unwrap_err().0,
        "a hit plays an event that isn't on its track"
    );
}

#[test]
fn a_target_hit_still_matches_its_signature() {
    let (mut project, target) = project("Cue");
    clip_mut(&mut project)
        .events
        .push(hit(&target, vec![OscArgument::Float(0.5)]));
    project.validate().unwrap();
    clip_mut(&mut project).events[0].arguments = vec![];
    assert_eq!(
        project.validate().unwrap_err().0,
        "a hit's arguments must match its event's signature"
    );
}

#[test]
fn a_probe_event_labels_its_lane_and_labels_tell_events_apart_across_kinds() {
    let (project, target) = project("Cue");
    let track = project.track(TrackId(1)).unwrap();
    let defs = &project.definitions;
    assert_eq!(track.event_label(defs, &ping()), "Ping");
    assert_eq!(track.event_label(defs, &target), "Cue");

    // A Target event that reads the same as the Probe's: each gets its signature.
    let (project, target) = self::project("Ping");
    let track = project.track(TrackId(1)).unwrap();
    let defs = &project.definitions;
    assert_eq!(track.event_label(defs, &ping()), "Ping (i)");
    assert_eq!(track.event_label(defs, &target), "Ping (f)");
}

#[test]
fn two_targets_sharing_a_definition_on_one_track_keep_plain_labels() {
    let (mut project, target) = project("Cue");
    let definition = project.tracks[0]
        .device(TARGET)
        .unwrap()
        .definition_id()
        .unwrap();
    project.tracks[0].devices.insert(
        1,
        Device::new_target(DeviceId(5), "Twin", TargetDevice::new(definition)),
    );
    project.seed_values();
    project.validate().unwrap();
    let track = project.track(TrackId(1)).unwrap();
    let twin = EventRef {
        device: DeviceId(5),
        ..target.clone()
    };
    // One entry, reached through two Targets: not two events to tell apart.
    assert_eq!(track.event_label(&project.definitions, &target), "Cue");
    assert_eq!(track.event_label(&project.definitions, &twin), "Cue");
}

#[test]
fn a_mapping_to_a_probe_event_describes_its_bang() {
    let (project, _) = project("Cue");
    let control = ControlRef::Event {
        track: TrackId(1),
        event: ping(),
    };
    let described = describe_control(&project, &control).unwrap();
    assert_eq!(
        (
            described.label.as_str(),
            described.path.as_str(),
            described.kind
        ),
        ("Ping", "Track / Probe", ControlKind::Bang)
    );
    assert_eq!(
        describe_value(&project, &control).unwrap().kind,
        ControlKind::Bang
    );
    let gone = ControlRef::Event {
        track: TrackId(1),
        event: EventRef {
            key: EntryKey("missing".into()),
            ..ping()
        },
    };
    assert!(describe_control(&project, &gone).is_none());
    assert!(describe_value(&project, &gone).is_none());
}

#[test]
fn the_device_path_level_asks_the_device_for_its_path() {
    let (mut project, _) = project("Cue");
    // The Probe keeps no Path: its events sit under the track's.
    assert_eq!(
        project.inherited_path(TrackId(1), TrackId(2), PathLevel::Device(PROBE)),
        Some("/t".into())
    );
    assert_eq!(
        project.inherited_path(TrackId(1), TrackId(2), PathLevel::Device(TARGET)),
        Some("/t/tp".into())
    );
    project.tracks[0].devices[1] = probe(false);
    assert_eq!(
        project.inherited_path(TrackId(1), TrackId(2), PathLevel::Device(PROBE)),
        None
    );
}

#[test]
fn the_engine_accepts_a_fire_of_any_event_its_track_answers_for() {
    let (project, _) = project("Cue");
    let mut engine = Engine::new(project).unwrap();
    engine
        .execute(Command::FireEvent {
            track: TrackId(1),
            event: ping(),
        })
        .unwrap();
    assert!(matches!(
        engine.execute(Command::FireEvent {
            track: TrackId(1),
            event: EventRef {
                key: EntryKey("missing".into()),
                ..ping()
            },
        }),
        Err(EngineError::UnknownEvent { .. })
    ));
    assert_eq!(engine.project_revision(), 0);
}
