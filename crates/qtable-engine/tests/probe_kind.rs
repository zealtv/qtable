//! The test kind (`DeviceKind::Probe`, behind the `test-kinds` feature) lists two parameters
//! through `ParameterHost` and nothing else in the engine mentions it. These tests show that is
//! enough for the descriptor, a lane that validates and plays, and the scheduler's sends.
use qtable_engine::{
    engine::{Command, Engine},
    model::*,
};
use qtable_test_support::TestReceiver;
use rosc::OscType;
use std::time::Duration;

fn argument(parameter: &str) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(DeviceId(1)),
        parameter: ParameterKey(parameter.into()),
        field: FieldKey("value".into()),
    }
}

fn point(time: u64, value: f64) -> Breakpoint {
    Breakpoint {
        time: BeatTime(time),
        value,
        curve: 0.0,
    }
}

/// One track with a Probe device and a clip with a lane on each of its parameters, sending to
/// one output.
fn project(port: u16) -> Project {
    let mut track = Track::new(TrackId(1), "Track", 1);
    track.route = Route::single(TrackId(2));
    track.devices.push(Device::new(
        DeviceId(1),
        DeviceKind::Probe(ProbeDevice::default()),
    ));
    let mut clip = Clip::new(ClipId(1), "Lanes", BeatTime(960), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = false;
    for (parameter, points) in [
        ("level", vec![point(0, 0.0), point(960, 10.0)]),
        ("mode", vec![point(0, 1.0)]),
    ] {
        clip.lanes.push(Lane::Envelope(AutomationEnvelope {
            region: None,
            target: argument(parameter),
            points,
        }));
    }
    track.slots[0].clip = Some(clip);
    Project {
        tracks: vec![track],
        outputs: vec![Track::new_output(TrackId(2), "Out", "127.0.0.1", port)],
        scenes: vec![Scene {
            id: SceneId(1),
            name: "Scene".into(),
            follow_actions: Default::default(),
            tempo: None,
            time_signature: None,
        }],
        ..Project::default()
    }
}

#[test]
fn a_probe_lists_two_parameters_and_the_descriptor_names_them() {
    let project = project(9000);
    let track = project.track(TrackId(1)).unwrap();
    let keys: Vec<_> = track
        .parameters(&project.definitions)
        .map(|p| p.key.0)
        .collect();
    assert_eq!(keys, [DEVICE_ON, "level", "mode"]);
    let describe = |parameter: &str| {
        let field = argument(parameter).on(TrackId(1));
        describe_control(&project, &ControlRef::Argument(field)).unwrap()
    };
    let level = describe("level");
    assert_eq!(
        (level.label.as_str(), level.path.as_str(), level.kind),
        ("Level", "Track / Probe", ControlKind::Float)
    );
    assert_eq!(level.range, Some([0.0, 10.0]));
    let mode = describe("mode");
    assert_eq!(
        (mode.label.as_str(), mode.kind),
        ("Mode", ControlKind::Enum)
    );
    assert_eq!(mode.choices, ["Off", "Slow", "Fast"]);
    assert_eq!(mode.range, Some([0.0, 2.0]));
}

#[test]
fn a_lane_on_a_probe_parameter_validates_with_the_seams_spec_and_axis() {
    let mut project = project(9000);
    project.validate().unwrap();
    let track = project.track(TrackId(1)).unwrap();
    let mode = argument("mode");
    assert_eq!(
        track.argument_axis(&project.definitions, &mode),
        Some(Axis::Discrete)
    );
    assert_eq!(
        track
            .argument_spec(&project.definitions, &mode)
            .unwrap()
            .max,
        2.0
    );
    assert_eq!(
        track
            .argument_info(&project.definitions, &mode)
            .unwrap()
            .field()
            .value_labels(),
        ["Off", "Slow", "Fast"]
    );
    // The spec the seam gives is what validation holds a point to.
    let Lane::Envelope(envelope) = &mut project.tracks[0].slots[0].clip.as_mut().unwrap().lanes[1]
    else {
        panic!("the mode lane");
    };
    envelope.points = vec![point(0, 3.0)];
    assert!(project.validate().is_err());
}

#[test]
fn the_scheduler_sends_a_probes_parameters_with_the_shared_conversion() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(receiver.addr().port())).unwrap();
    engine
        .execute(Command::LaunchClip {
            track: TrackId(1),
            slot: 0,
        })
        .unwrap();
    let messages = receiver
        .wait_for_messages(10, Duration::from_secs(2))
        .unwrap();
    let on = |address: &str| -> Vec<&OscType> {
        messages
            .iter()
            .filter(|(_, m)| m.addr == address)
            .flat_map(|(_, m)| &m.args)
            .collect()
    };
    // Level is a Float, sent as an f32 and inside its range.
    let level = on("/probe/level");
    assert!(!level.is_empty(), "{messages:?}");
    for value in level {
        let OscType::Float(v) = value else {
            panic!("level is a Float: {value:?}");
        };
        assert!((0.0..=10.0).contains(v), "{v}");
    }
    // Mode is an Enum: its option index becomes the option's value, here "slow" (index 1).
    let mode = on("/probe/mode");
    assert!(!mode.is_empty(), "{messages:?}");
    assert!(mode.iter().all(|v| **v == OscType::String("slow".into())));
}

#[test]
fn a_lane_can_be_added_to_each_probe_parameter_and_to_nothing_else_on_it() {
    use qtable_engine::edit::{self, EnvelopeEdit, ProjectEdit};
    let mut project = project(9000);
    project.tracks[0].slots[0]
        .clip
        .as_mut()
        .unwrap()
        .lanes
        .clear();
    let edit_lane = |project: &mut Project, edit: EnvelopeEdit| {
        edit::apply(
            project,
            ProjectEdit::EditEnvelope {
                track: TrackId(1),
                slot: 0,
                edit,
            },
        )
    };
    for parameter in ["level", "mode"] {
        edit_lane(
            &mut project,
            EnvelopeEdit::Add {
                target: argument(parameter),
            },
        )
        .unwrap();
    }
    edit_lane(
        &mut project,
        EnvelopeEdit::SetPoints {
            target: argument("level"),
            points: vec![point(0, 2.5), point(960, 7.5)],
        },
    )
    .unwrap();
    // A value outside the spec the seam gives is refused; a parameter the Probe lacks has no lane.
    assert!(
        edit_lane(
            &mut project,
            EnvelopeEdit::SetPoints {
                target: argument("level"),
                points: vec![point(0, 11.0)],
            },
        )
        .is_err()
    );
    assert!(
        edit_lane(
            &mut project,
            EnvelopeEdit::Add {
                target: argument("missing"),
            },
        )
        .is_err()
    );
    let clip = project.clip(TrackId(1), 0).unwrap();
    assert_eq!(clip.lanes.len(), 2);
}

#[test]
fn a_clip_with_a_probe_lane_moves_pastes_and_takes_a_hit() {
    use qtable_engine::edit::{self, Carried, ProjectEdit};
    let mut project = project(9000);
    // A second slot, and a Surface (ahead of the Probe in the chain) that defines an event.
    project.scenes.push(Scene {
        id: SceneId(2),
        name: "Two".into(),
        follow_actions: Default::default(),
        tempo: None,
        time_signature: None,
    });
    let definition = project
        .definitions
        .add(DefinitionData::new(DefinitionId(0), "Target"));
    let track = &mut project.tracks[0];
    track.slots.push(Slot::default());
    let surface = Device::new(
        DeviceId(2),
        DeviceKind::Surface(SurfaceDevice::new(definition)),
    );
    track.devices.insert(0, surface);
    project
        .definition_of_mut(DeviceId(2))
        .unwrap()
        .events
        .push(EventDef {
            key: EntryKey("cue".into()),
            name: String::new(),
            path: OscAddress::Relative("/cue".into()),
            fields: vec![],
            description: String::new(),
            source: None,
            trigger_encoding: Default::default(),
        });
    project.validate().unwrap();
    let apply = |project: &mut Project, edit: ProjectEdit| edit::apply(project, edit).unwrap();

    // A hit on the clip: the Probe lane is kept, with no definition to carry.
    let hit = Event {
        position: BeatTime::ZERO,
        definition: EventRef {
            device: DeviceId(2),
            key: EntryKey("cue".into()),
        }
        .into(),
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    };
    apply(
        &mut project,
        ProjectEdit::AddEvent {
            track: TrackId(1),
            slot: 0,
            event: hit,
            carried: None,
        },
    );
    // Both Probe lanes and the one hit.
    let shape = |project: &Project, slot: usize| {
        let clip = project.clip(TrackId(1), slot).unwrap();
        (clip.lanes.len(), clip.events.len())
    };
    assert_eq!(shape(&project, 0), (2, 1));

    // Paste a copy into the second slot, then move it back over the first.
    let copy = Box::new(project.clip(TrackId(1), 0).unwrap().clone());
    let carried = Carried::from_clip(
        &project.definitions,
        project.track(TrackId(1)).unwrap(),
        &copy,
    );
    apply(
        &mut project,
        ProjectEdit::PasteClip {
            track: TrackId(1),
            slot: 1,
            clip: copy,
            carried,
        },
    );
    assert_eq!(shape(&project, 1), (2, 1));
    apply(
        &mut project,
        ProjectEdit::MoveClip {
            from: (TrackId(1), 1),
            to: (TrackId(1), 0),
        },
    );
    assert!(project.clip(TrackId(1), 1).is_none());
    assert_eq!(shape(&project, 0), (2, 1));
    project.validate().unwrap();

    // Onto a track without the Probe, the lanes find nothing to adopt and the edit is refused.
    project.tracks.push(Track::new(TrackId(3), "Other", 2));
    project.tracks[1].route = Route::single(TrackId(2));
    let before = project.clone();
    assert!(
        edit::apply(
            &mut project,
            ProjectEdit::MoveClip {
                from: (TrackId(1), 0),
                to: (TrackId(3), 0),
            },
        )
        .is_err()
    );
    assert_eq!(project, before);
}

#[test]
fn device_on_gates_a_probes_parameters_like_any_chain_device() {
    let receiver = TestReceiver::bind().unwrap();
    let mut project = project(receiver.addr().port());
    let level = ParameterRef {
        track: TrackId(1),
        device: DeviceRef::Chain(DeviceId(1)),
        key: ParameterKey("level".into()),
    };
    assert!(project.parameter(&level).unwrap().enabled);
    assert_eq!(project.parameter_recipients(&level).len(), 1);
    // Device On doesn't disable the parameter in the model: playback samples it at each send.
    project.tracks[0].devices[0].active = false;
    assert!(project.parameter(&level).unwrap().enabled);
    assert_eq!(project.parameter_recipients(&level).len(), 1);
    // Playing the clip sends nothing from an inactive device.
    let mut engine = Engine::new(project).unwrap();
    engine
        .execute(Command::LaunchClip {
            track: TrackId(1),
            slot: 0,
        })
        .unwrap();
    assert!(
        receiver
            .wait_for_messages(1, Duration::from_millis(400))
            .is_err()
    );
}
