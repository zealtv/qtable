use super::*;

// The tests below that predate sensitivity call these two with no remainder to carry, as a
// mapping's first message does. They shadow the glob-imported functions of the same names;
// the sensitivity tests call `super::numeric` and `super::translate` with their own carry.
fn numeric(
    mapping: &RemoteMapping,
    descriptor: &ControlValue,
    gesture: Gesture,
    current: f64,
) -> Option<f64> {
    super::numeric(mapping, descriptor, gesture, current, &mut 0.0)
}

fn translate(
    project: &Project,
    mapping: &RemoteMapping,
    descriptor: &ControlValue,
    gesture: Gesture,
    current: Option<f64>,
    previous: Option<f64>,
) -> Option<Effect> {
    super::translate(
        project,
        mapping,
        descriptor,
        gesture,
        current,
        previous,
        Stepping {
            carry: &mut 0.0,
            scene: None,
        },
    )
}

fn binding(control: ControlRef, min: f64, max: f64) -> RemoteMapping {
    RemoteMapping::new(
        MappingId(1),
        Source::Midi(MidiSource {
            channel: 1,
            message: MidiMessage::Cc(1),
        }),
        control,
        min,
        max,
    )
}

fn level() -> ControlRef {
    ControlRef::Argument(FieldRef::probe_level(TrackId(1)))
}

fn project() -> Project {
    Project {
        tracks: vec![Track::new(TrackId(1), "Test", 1).with_probe()],
        scenes: vec![Scene {
            id: SceneId(5),
            name: String::new(),
            follow_actions: Default::default(),
            tempo: None,
            time_signature: None,
        }],
        ..Project::default()
    }
}

#[test]
fn ranges_invert_hold_and_relative_steps_clamp_before_reversal() {
    let project = project();
    let descriptor = describe_value(&project, &level()).unwrap();
    for (min, max, fraction, expected) in [
        (0.0, 1.0, 0.5, 0.5),
        (1.0, 0.0, 0.25, 0.75),
        (0.4, 0.4, 1.0, 0.4),
    ] {
        let mapping = binding(level(), min, max);
        assert_eq!(
            numeric(&mapping, &descriptor, Gesture::Absolute(fraction), 0.0),
            Some(expected)
        );
    }
    let mapping = binding(level(), 0.0, 1.0);
    let upper = numeric(&mapping, &descriptor, Gesture::Steps(50), 0.95).unwrap();
    assert_eq!(upper, 1.0);
    assert_eq!(
        numeric(&mapping, &descriptor, Gesture::Steps(-50), upper),
        Some(1.0 - 50.0 / 256.0)
    );
    let lower = numeric(&mapping, &descriptor, Gesture::Steps(-50), 0.05).unwrap();
    assert_eq!(lower, 0.0);
    assert_eq!(
        numeric(&mapping, &descriptor, Gesture::Steps(50), lower),
        Some(50.0 / 256.0)
    );
}

#[test]
fn note_toggles_continuous_endpoints_and_cycles_enums() {
    let project = project();
    let mapping = binding(level(), 0.2, 0.8);
    let descriptor = describe_value(&project, &mapping.control).unwrap();
    assert_eq!(
        numeric(&mapping, &descriptor, Gesture::Press, 0.2),
        Some(0.8)
    );
    assert_eq!(
        numeric(&mapping, &descriptor, Gesture::Press, 0.8),
        Some(0.2)
    );
    assert_eq!(numeric(&mapping, &descriptor, Gesture::Release, 0.2), None);
    let mapping = binding(
        ControlRef::Transport(TransportControl::Quantisation),
        0.0,
        13.0,
    );
    let descriptor = describe_value(&project, &mapping.control).unwrap();
    assert_eq!(
        numeric(&mapping, &descriptor, Gesture::Press, 13.0),
        Some(0.0)
    );
    for (fraction, expected) in [(0.0, 0.0), (0.1, 1.0), (0.5, 7.0), (1.0, 13.0)] {
        assert_eq!(
            numeric(&mapping, &descriptor, Gesture::Absolute(fraction), 0.0),
            Some(expected)
        );
    }
}

#[test]
fn triggers_use_edges_release_does_nothing_and_slots_use_scene_identity() {
    let project = project();
    let mapping = binding(
        ControlRef::ClipSlot {
            track: TrackId(1),
            scene: SceneId(5),
        },
        0.0,
        1.0,
    );
    let descriptor = describe_value(&project, &mapping.control).unwrap();
    assert!(matches!(
        translate(&project, &mapping, &descriptor, Gesture::Press, None, None),
        Some(Effect::Command(Command::LaunchClip { slot: 0, .. }, None))
    ));
    assert!(
        translate(
            &project,
            &mapping,
            &descriptor,
            Gesture::Release,
            None,
            None
        )
        .is_none()
    );
    assert!(
        translate(
            &project,
            &mapping,
            &descriptor,
            Gesture::Absolute(1.0),
            None,
            Some(1.0)
        )
        .is_none()
    );
    assert!(
        translate(
            &project,
            &mapping,
            &descriptor,
            Gesture::Absolute(1.0),
            None,
            Some(0.0)
        )
        .is_some()
    );
    let mut moved = project.clone();
    moved.scenes.insert(
        0,
        Scene {
            id: SceneId(4),
            ..moved.scenes[0].clone()
        },
    );
    assert!(matches!(
        translate(&moved, &mapping, &descriptor, Gesture::Press, None, None),
        Some(Effect::Command(Command::LaunchClip { slot: 1, .. }, None))
    ));
}

#[test]
fn a_press_of_a_mapped_send_all_sends_and_its_release_does_nothing() {
    let mut project = project();
    let delivery = NewDevice::Delivery.build(DeviceId(9), &mut project.definitions);
    project.tracks[0].devices.push(delivery);
    let (track, device) = (TrackId(1), DeviceId(9));
    let mapping = binding(ControlRef::SendAll { track, device }, 0.0, 1.0);
    let descriptor = describe_value(&project, &mapping.control).unwrap();
    let effect = |gesture| translate(&project, &mapping, &descriptor, gesture, None, None);
    assert!(matches!(
        effect(Gesture::Press),
        Some(Effect::Command(
            Command::SendAll {
                device: DeviceId(9)
            },
            None
        ))
    ));
    assert!(effect(Gesture::Release).is_none());
}

#[test]
fn switches_are_set_by_direction_and_activator_uses_window() {
    let project = project();
    let mapping = binding(ControlRef::TrackActivator(TrackId(1)), 64.0 / 127.0, 1.0);
    let descriptor = describe_value(&project, &mapping.control).unwrap();
    for (gesture, expected) in [
        (Gesture::Press, 0.0),
        (Gesture::Steps(-1), 0.0),
        (Gesture::Steps(1), 1.0),
        (Gesture::Absolute(0.0), 0.0),
        (Gesture::Absolute(1.0), 1.0),
    ] {
        assert_eq!(numeric(&mapping, &descriptor, gesture, 1.0), Some(expected));
    }
}

#[test]
fn view_triggers_translate_notes_keys_and_cc_crossings_without_engine_selection() {
    let project = project();
    for (control, action) in [
        (
            ControlRef::TrackSelect(TrackId(1)),
            ViewAction::SelectTrack(TrackId(1)),
        ),
        (
            ControlRef::SceneNavigation(SceneNavigation::Launch),
            ViewAction::LaunchScene,
        ),
        (
            ControlRef::SceneNavigation(SceneNavigation::Up),
            ViewAction::MoveScene(-1),
        ),
        (
            ControlRef::SceneNavigation(SceneNavigation::Down),
            ViewAction::MoveScene(1),
        ),
    ] {
        let mapping = binding(control, 0.0, 1.0);
        let descriptor = describe_value(&project, &mapping.control).unwrap();
        for gesture in [Gesture::Press, Gesture::Steps(1), Gesture::Absolute(1.0)] {
            assert!(
                matches!(translate(&project, &mapping, &descriptor, gesture, None, None),
                Some(Effect::View(actual)) if actual == action)
            );
        }
        for (gesture, previous) in [
            (Gesture::Release, None),
            (Gesture::Steps(-1), None),
            (Gesture::Absolute(0.1), None),
            (Gesture::Absolute(1.0), Some(1.0)),
        ] {
            assert!(translate(&project, &mapping, &descriptor, gesture, None, previous).is_none());
        }
    }
    let mapping = binding(
        ControlRef::SceneNavigation(SceneNavigation::CancelLaunch),
        0.0,
        1.0,
    );
    let descriptor = describe_value(&project, &mapping.control).unwrap();
    assert!(matches!(
        translate(&project, &mapping, &descriptor, Gesture::Press, None, None),
        Some(Effect::Command(Command::CancelSceneLaunch, None))
    ));
}

#[test]
fn scene_selector_spans_every_scene_whatever_range_is_stored() {
    let mut project = project();
    project.scenes.extend((6..=12).map(|id| Scene {
        id: SceneId(id),
        name: String::new(),
        follow_actions: Default::default(),
        tempo: None,
        time_signature: None,
    }));
    let descriptor = describe_value(
        &project,
        &ControlRef::SceneNavigation(SceneNavigation::Select),
    )
    .unwrap();
    assert_eq!(descriptor.range, None);
    // Stored Min and Max (a leftover from format 10 files) change nothing.
    for (min, max) in [(0.0, 1.0), (1.0, 3.0), (8.0, 1.0)] {
        for (gesture, expected) in [
            // 8 scenes: equal bands across 0–127, the top endpoint selecting the last.
            (Gesture::Absolute(0.0), ViewAction::SelectScene(0)),
            (Gesture::Absolute(15.0 / 127.0), ViewAction::SelectScene(0)),
            (Gesture::Absolute(16.0 / 127.0), ViewAction::SelectScene(1)),
            (Gesture::Absolute(64.0 / 127.0), ViewAction::SelectScene(4)),
            (Gesture::Absolute(1.0), ViewAction::SelectScene(7)),
            (Gesture::Steps(-3), ViewAction::MoveScene(-3)),
            (Gesture::Steps(5), ViewAction::MoveScene(5)),
            (Gesture::Press, ViewAction::NextScene),
        ] {
            let mapping = binding(
                ControlRef::SceneNavigation(SceneNavigation::Select),
                min,
                max,
            );
            assert!(
                matches!(translate(&project, &mapping, &descriptor, gesture, None, None),
                Some(Effect::View(actual)) if actual == expected),
                "{gesture:?} with {min}..{max}"
            );
        }
    }
    // Deleting scenes needs no edit: the same input now spans fewer.
    project.scenes.truncate(4);
    let mapping = binding(
        ControlRef::SceneNavigation(SceneNavigation::Select),
        0.0,
        1.0,
    );
    assert!(matches!(
        translate(
            &project,
            &mapping,
            &descriptor,
            Gesture::Absolute(1.0),
            None,
            None
        ),
        Some(Effect::View(ViewAction::SelectScene(3)))
    ));
}

#[test]
fn nested_group_stop_and_slot_mappings_keep_their_stable_group_scope_when_folded() {
    let mut p = project();
    p.tracks[0].group = Some(TrackId(3));
    let mut inner = Track::new_group(TrackId(3), "Inner", 1);
    inner.group = Some(TrackId(2));
    p.tracks.insert(0, inner);
    p.tracks.insert(0, Track::new_group(TrackId(2), "Outer", 1));
    for folded in [false, true] {
        p.tracks[0].fold_state = folded;
        p.tracks[1].fold_state = folded;
        p.validate().unwrap();
        for group in [TrackId(2), TrackId(3)] {
            let control = ControlRef::TrackStop(group);
            let descriptor = describe_value(&p, &control).unwrap();
            assert!(
                matches!(translate(&p, &binding(control, 0.0, 1.0), &descriptor, Gesture::Press, None, None),
                Some(Effect::Command(Command::StopGroup {group: id}, None)) if id == group)
            );
            let control = ControlRef::ClipSlot {
                track: group,
                scene: SceneId(5),
            };
            let descriptor = describe_value(&p, &control).unwrap();
            assert!(
                matches!(translate(&p, &binding(control, 0.0, 1.0), &descriptor, Gesture::Press, None, None),
                Some(Effect::Command(Command::LaunchGroupSlot {group: id, slot:0}, None)) if id == group)
            );
        }
    }
}

#[test]
fn gate_levels_read_the_ends_and_a_trigger_ignores_a_stored_gate() {
    let project = project();
    let descriptor = describe_value(&project, &level()).unwrap();
    let mut mapping = binding(level(), 0.2, 0.8);
    mapping.mode = SourceMode::Gate;
    assert_eq!(
        numeric(&mapping, &descriptor, Gesture::Press, 0.5),
        Some(0.8)
    );
    assert_eq!(
        numeric(&mapping, &descriptor, Gesture::Release, 0.5),
        Some(0.2)
    );
    mapping.min = 0.8;
    mapping.max = 0.2;
    assert_eq!(
        numeric(&mapping, &descriptor, Gesture::Press, 0.5),
        Some(0.2)
    );
    assert_eq!(
        numeric(&mapping, &descriptor, Gesture::Release, 0.5),
        Some(0.8)
    );

    // Validation rejects Gate on a trigger, but a stored one must act as Latch: a note-on
    // fires and a note-off does not.
    let slot = ControlRef::Scene(SceneId(5));
    let descriptor = describe_value(&project, &slot).unwrap();
    let mut mapping = binding(slot, 0.0, 1.0);
    mapping.mode = SourceMode::Gate;
    let fire = |gesture| translate(&project, &mapping, &descriptor, gesture, None, None);
    assert!(matches!(
        fire(Gesture::Press),
        Some(Effect::Command(Command::LaunchScene { .. }, None))
    ));
    assert!(fire(Gesture::Release).is_none());
}

/// The test kind (`qtable-engine`'s `test-kinds`) lists its parameters through `ParameterHost`
/// alone, so Map Mode can map both and the translation sets them like any argument.
#[test]
fn a_test_kinds_parameters_map_and_translate_through_the_seam_alone() {
    use qtable_engine::model::{
        Device, DeviceId, DeviceKind, DeviceRef, FieldKey, ParameterKey, ParameterRef, ProbeDevice,
    };
    let mut project = project();
    project.tracks[0].devices.push(Device::new(
        DeviceId(1),
        DeviceKind::Probe(ProbeDevice::default()),
    ));
    let field = |key: &str| FieldRef {
        parameter: ParameterRef {
            track: TrackId(1),
            device: DeviceRef::Chain(DeviceId(1)),
            key: ParameterKey(key.into()),
        },
        field: FieldKey("value".into()),
    };
    for (key, max, fraction, expected) in [("level", 10.0, 0.25, 2.5), ("mode", 2.0, 1.0, 2.0)] {
        let control = ControlRef::Argument(field(key));
        let descriptor = describe_value(&project, &control).unwrap();
        assert_eq!(descriptor.range, Some([0.0, max]), "{key}");
        let mapping = binding(control, 0.0, max);
        let effect = translate(
            &project,
            &mapping,
            &descriptor,
            Gesture::Absolute(fraction),
            Some(0.0),
            None,
        );
        let Some(Effect::Parameter(applied, value)) = effect else {
            panic!("{key}: translated to something else");
        };
        assert_eq!((&applied, value), (&field(key), expected), "{key}");
        // The effect lands in the Probe's own storage, through its `ParameterHost`.
        qtable_engine::edit::apply(
            &mut project,
            qtable_engine::edit::ProjectEdit::SetParameter {
                target: applied.parameter.clone(),
                values: vec![(applied.field.clone(), value)],
            },
        )
        .unwrap();
        assert_eq!(project.field(&applied).unwrap().value, expected, "{key}");
    }
}

/// Device On is every Surface's first parameter (decided 2026-12-10): Map Mode maps it as a
/// toggle, a note flips it and a CC sets it by its half, and the effect switches the device.
#[test]
fn a_mapping_toggles_a_surfaces_device_on() {
    toggles_device_on(NewDevice::Surface);
}

/// A generator's Device On is a parameter too (decided 2026-12-11): a mapping toggles a
/// Particles device through the parameter seam, with no remote code of its own.
#[test]
fn a_mapping_toggles_a_generators_device_on() {
    toggles_device_on(NewDevice::Particles);
}

/// Add a device of `kind` to track 1 and map its Device On: a note flips it and a CC sets it by
/// its half.
fn toggles_device_on(kind: NewDevice) {
    use qtable_engine::edit::apply;
    let mut project = project();
    let device = project.next_device_id();
    apply(
        &mut project,
        ProjectEdit::AddDevice {
            track: TrackId(1),
            kind,
            at: None,
        },
    )
    .unwrap();
    let field = FieldRef {
        parameter: ParameterRef {
            track: TrackId(1),
            device: DeviceRef::Chain(device),
            key: ParameterKey(DEVICE_ON.into()),
        },
        field: FieldKey(DEVICE_ON_FIELD.into()),
    };
    let control = ControlRef::Argument(field.clone());
    let descriptor = describe_value(&project, &control).unwrap();
    assert_eq!(descriptor.kind, ControlKind::Toggle);
    let mapping = binding(control, 0.0, 1.0);
    let active = |project: &Project| {
        project.tracks[0]
            .devices
            .iter()
            .find(|d| d.id == device)
            .unwrap()
            .active
    };
    let press = |project: &mut Project, gesture: Gesture| {
        let current = project.field(&field).unwrap().value;
        let Some(Effect::Parameter(applied, value)) =
            translate(project, &mapping, &descriptor, gesture, Some(current), None)
        else {
            panic!("translated to something else");
        };
        assert_eq!(applied, field);
        apply(
            project,
            ProjectEdit::SetParameter {
                target: applied.parameter.clone(),
                values: vec![(applied.field.clone(), value)],
            },
        )
        .unwrap();
    };
    assert!(active(&project));
    press(&mut project, Gesture::Press);
    assert!(!active(&project), "a note turns it off");
    press(&mut project, Gesture::Press);
    assert!(active(&project), "and on again");
    press(&mut project, Gesture::Absolute(0.2));
    assert!(!active(&project), "a CC's lower half is off");
}
