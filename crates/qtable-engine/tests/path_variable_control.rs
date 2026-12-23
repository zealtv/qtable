//! Path variables as a control (the second of four builds, 2026-12-09): a Surface's variables
//! answer in the parameter seam as one address-less parameter under the reserved key
//! `target_path`, one argument per variable. A hit that pins no value, and the bang, take the
//! control's value: the stored one, or the one automation gives at the hit's own beat, sampled on
//! the scheduler when the hit is sent. A change of the variable sends nothing; parameters under a
//! variable path follow it too (`path_variable_routing.rs`).
use qtable_engine::edit::{self, EditReport, ProjectEdit, SurfaceEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::file;
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use std::path::PathBuf;
use std::time::Duration;

const CHASE: TrackId = TrackId(1);
const BOXES: TrackId = TrackId(2);

fn relative(path: &str) -> OscAddress {
    OscAddress::Relative(path.into())
}

fn apply(p: &mut Project, edit: ProjectEdit) -> EditReport {
    edit::apply(p, edit).unwrap()
}

fn edit_surface(device: DeviceId, edit: SurfaceEdit) -> ProjectEdit {
    ProjectEdit::EditSurface { device, edit }
}

/// A set with one Output on `port` and one track routed to it, whose slot 0 holds an unlooped
/// clip of `hits` hits of `/debug/id`, `spacing` ticks apart and none pinned, on a Surface whose
/// path is `/{box}`, `box` = `values`. Returns the set and the Surface's device.
fn following_hits(port: u16, hits: u64, spacing: u64, values: &str) -> (Project, DeviceId) {
    let mut p = Project {
        tempo: Tempo::new(120.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
        scenes: vec![Scene {
            id: SceneId(1),
            name: "Scene".into(),
            follow_actions: Default::default(),
            tempo: None,
            time_signature: None,
        }],
        ..Project::default()
    };
    p.outputs
        .push(Track::new_output(BOXES, "Boxes", "127.0.0.1", port));
    let mut track = Track::new(CHASE, "Chase", 1);
    track.route = Route::single(BOXES);
    p.tracks.push(track);
    let length = (hits * spacing).max(960);
    let mut clip = Clip::new(ClipId(1), "Chase", BeatTime(length), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = false;
    let device = p
        .hit(CHASE, BeatTime::ZERO, relative("/debug/id"), vec![])
        .unwrap()
        .definition
        .event()
        .unwrap()
        .device;
    clip.events = (0..hits)
        .map(|i| {
            p.hit(CHASE, BeatTime(i * spacing), relative("/debug/id"), vec![])
                .unwrap()
        })
        .collect();
    p[CHASE].slots[0].clip = Some(clip);
    p.validate().unwrap();
    apply(
        &mut p,
        edit_surface(
            device,
            SurfaceEdit::AddVariable {
                name: "box".into(),
                values: VariableValues::parse(values).unwrap(),
            },
        ),
    );
    (p, device)
}

/// The argument under `target_path` that holds the variable `name` on `device`.
fn variable_argument(device: DeviceId, name: &str) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(device),
        parameter: ParameterKey(TARGET_PATH.into()),
        field: FieldKey(name.into()),
    }
}

/// Put an envelope on the variable `box` in the clip at slot 0, through the clip's edit.
fn automate(p: &mut Project, device: DeviceId, points: &[(u64, f64)]) {
    let target = variable_argument(device, "box");
    let clip = p[CHASE].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        target,
        region: None,
        points: points
            .iter()
            .map(|&(time, value)| Breakpoint {
                time: BeatTime(time),
                value,
                curve: 0.0,
            })
            .collect(),
    }));
    p.validate().unwrap();
}

fn set_control(device: DeviceId, value: f64) -> ProjectEdit {
    ProjectEdit::SetParameter {
        target: ParameterRef {
            track: CHASE,
            device: DeviceRef::Chain(device),
            key: ParameterKey(TARGET_PATH.into()),
        },
        values: vec![(FieldKey("box".into()), value)],
    }
}

fn launch(engine: &mut Engine) {
    engine
        .execute(Command::LaunchClip {
            track: CHASE,
            slot: 0,
        })
        .unwrap();
}

fn addresses(receiver: &TestReceiver, count: usize) -> Vec<String> {
    let messages = receiver
        .wait_for_messages(count, Duration::from_secs(5))
        .unwrap();
    assert!(
        receiver
            .wait_for_messages(1, Duration::from_millis(150))
            .is_err(),
        "more than {count} messages"
    );
    messages.into_iter().map(|(_, m)| m.addr).collect()
}

fn boxes(values: impl IntoIterator<Item = u32>) -> Vec<String> {
    values
        .into_iter()
        .map(|n| format!("/{n}/debug/id"))
        .collect()
}

#[test]
fn a_following_hit_takes_the_envelope_value_at_its_beat() {
    // Hit i sits on beat i, where the envelope holds i; a moment later it falls back to 0. A
    // hit sampled at its send instant rather than its beat would read 0 under a track delay.
    for delay_ms in [0.0, 80.0] {
        let receiver = TestReceiver::bind().unwrap();
        let (mut p, device) = following_hits(receiver.addr().port(), 4, 960, "0..3");
        let mut points = vec![(0, 0.0)];
        for i in 1..4u64 {
            points.extend([(i * 960, i as f64), (i * 960 + 48, 0.0)]);
        }
        automate(&mut p, device, &points);
        p[CHASE].delay_ms = delay_ms;
        let mut engine = Engine::new(p).unwrap();
        launch(&mut engine);
        assert_eq!(
            addresses(&receiver, 4),
            boxes(0..4),
            "track delay {delay_ms} ms"
        );
    }
}

#[test]
fn a_hand_move_after_planning_reaches_the_next_hits() {
    // An empty track with a delay of -900 ms makes the scheduler plan every track 900 ms
    // ahead, so the next hit, a beat (0.5 s) later, is planned before the control moves; the
    // move is still heard, as following hits resolve when they are sent.
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device) = following_hits(receiver.addr().port(), 4, 960, "0..3");
    let mut early = Track::new(TrackId(3), "Early", 1);
    early.delay_ms = -900.0;
    p.tracks.push(early);
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    let first = receiver
        .wait_for_messages(1, Duration::from_secs(5))
        .unwrap();
    assert_eq!(first[0].1.addr, "/0/debug/id");
    engine
        .execute(Command::Edit(set_control(device, 3.0)))
        .unwrap();
    assert_eq!(addresses(&receiver, 3), boxes([3, 3, 3]));
}

#[test]
fn an_envelope_step_on_a_hit_s_tick_applies_before_the_hit() {
    // Two points share beat 1: the envelope steps from 0 to 2 there, and the hit on that tick
    // goes to the new address.
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device) = following_hits(receiver.addr().port(), 2, 960, "0..3");
    automate(&mut p, device, &[(0, 0.0), (960, 0.0), (960, 2.0)]);
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(addresses(&receiver, 2), boxes([0, 2]));
}

#[test]
fn a_ramp_sends_49_following_hits_to_0_through_48() {
    // The 49-box case: one ramp from 0 to 48 over 49 hits, no value typed.
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device) = following_hits(receiver.addr().port(), 49, 60, "0..48");
    p.tempo = Tempo::new(240.0).unwrap();
    automate(&mut p, device, &[(0, 0.0), (48 * 60, 48.0)]);
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(addresses(&receiver, 49), boxes(0..49));
}

#[test]
fn a_backwards_range_turns_its_control_over() {
    // `48..0` holds the values of `0..48` the other way round, and its control's low end sends
    // 48 (decided 2026-12-16): the same rising ramp that walks 0..48 up walks 48..0 down.
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device) = following_hits(receiver.addr().port(), 49, 60, "48..0");
    p.tempo = Tempo::new(240.0).unwrap();
    automate(&mut p, device, &[(0, 0.0), (48 * 60, 48.0)]);
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(addresses(&receiver, 49), boxes((0..49).rev()));
}

#[test]
fn a_backwards_range_starts_at_its_first_value_and_a_hand_move_reads_turned_over() {
    // No envelope and no hand move: the first value typed. Control number 1 is the second.
    for (control, sent) in [(None, [3, 3]), (Some(1.0), [2, 2]), (Some(3.0), [0, 0])] {
        let receiver = TestReceiver::bind().unwrap();
        let (p, device) = following_hits(receiver.addr().port(), 2, 960, "3..0");
        let mut engine = Engine::new(p).unwrap();
        if let Some(control) = control {
            engine
                .execute(Command::Edit(set_control(device, control)))
                .unwrap();
        }
        launch(&mut engine);
        assert_eq!(addresses(&receiver, 2), boxes(sent), "control {control:?}");
    }
}

#[test]
fn a_choice_envelope_sends_hits_to_names() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device) = following_hits(receiver.addr().port(), 3, 960, "strings, brass, all");
    automate(&mut p, device, &[(0, 2.0), (960, 0.0), (1920, 1.0)]);
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(
        addresses(&receiver, 3),
        ["/all/debug/id", "/strings/debug/id", "/brass/debug/id"]
    );
}

#[test]
fn a_pinned_hit_keeps_its_value_under_the_envelope() {
    // The path is /{box}/{row}: the second hit pins box and follows row, so it is sampled when
    // sent, and its pin still beats the envelope on box.
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device) = following_hits(receiver.addr().port(), 2, 960, "0..3");
    apply(
        &mut p,
        edit_surface(
            device,
            SurfaceEdit::AddVariable {
                name: "row".into(),
                values: VariableValues::parse("0..3").unwrap(),
            },
        ),
    );
    automate(&mut p, device, &[(0, 3.0)]);
    apply(
        &mut p,
        ProjectEdit::SetHitsVariable {
            track: CHASE,
            slot: 0,
            events: vec![1],
            variable: VariableKey("box".into()),
            value: Some(PathValue::Int(1)),
        },
    );
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(addresses(&receiver, 2), ["/3/0/debug/id", "/1/0/debug/id"]);
}

#[test]
fn the_bang_takes_the_stored_value_or_the_envelope_s() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device) = following_hits(receiver.addr().port(), 0, 960, "0..3");
    let event = EventRef {
        device,
        key: p.surface_view(device).unwrap().events()[0].key.clone(),
    };
    let fire = |engine: &mut Engine| {
        engine
            .execute(Command::FireEvent {
                track: CHASE,
                event: event.clone(),
            })
            .unwrap();
    };
    apply(&mut p, set_control(device, 2.0));
    automate(&mut p, device, &[(0, 3.0)]);
    let mut engine = Engine::new(p).unwrap();
    fire(&mut engine);
    assert_eq!(addresses(&receiver, 1), boxes([2]));
    // With the clip playing, its envelope holds the variable at 3.
    launch(&mut engine);
    std::thread::sleep(Duration::from_millis(100));
    fire(&mut engine);
    assert_eq!(addresses(&receiver, 1), boxes([3]));
}

#[test]
fn a_change_of_the_variable_sends_nothing() {
    // A parameter under the variable path, the control moved by hand and an envelope stepping
    // the variable through a clip with no hits: none of it sends a message. The parameter's
    // next change goes where the variable then points.
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device) = following_hits(receiver.addr().port(), 0, 960, "0..3");
    let definition = p.surface_view(device).unwrap().instance.definition;
    apply(
        &mut p,
        ProjectEdit::EditDefinition {
            definition,
            edit: edit::DefinitionEdit::AddParameter {
                path: relative("/gain"),
                name: "gain".into(),
            },
        },
    );
    automate(
        &mut p,
        device,
        &[(0, 0.0), (240, 1.0), (480, 2.0), (720, 3.0)],
    );
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    // Transport start sends the parameter's value once, where the envelope holds the variable.
    assert_eq!(addresses(&receiver, 1), ["/0/gain"]);
    engine
        .execute(Command::Edit(set_control(device, 2.0)))
        .unwrap();
    assert!(
        receiver
            .wait_for_messages(1, Duration::from_millis(700))
            .is_err(),
        "a variable change sent a message"
    );
    let gain = ParameterRef {
        track: CHASE,
        device: DeviceRef::Chain(device),
        key: ParameterKey("gain".into()),
    };
    let field = engine.project().parameter(&gain).unwrap().fields[0]
        .key
        .clone()
        .into_owned();
    engine
        .execute(Command::Edit(ProjectEdit::SetParameter {
            target: gain,
            values: vec![(field, 0.5)],
        }))
        .unwrap();
    assert_eq!(addresses(&receiver, 1), ["/2/gain"]);
}

#[test]
fn a_parameter_s_first_send_goes_where_the_stored_value_points() {
    // The control stored at 2 before the transport starts: the parameter's first send goes to
    // box 2, not to the variable's first value.
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device) = following_hits(receiver.addr().port(), 0, 960, "0..3");
    let definition = p.surface_view(device).unwrap().instance.definition;
    apply(
        &mut p,
        ProjectEdit::EditDefinition {
            definition,
            edit: edit::DefinitionEdit::AddParameter {
                path: relative("/gain"),
                name: "gain".into(),
            },
        },
    );
    apply(&mut p, set_control(device, 2.0));
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(addresses(&receiver, 1), ["/2/gain"]);
}

#[test]
fn the_variables_answer_in_the_parameter_seam_with_no_address() {
    let (mut p, device) = following_hits(9000, 1, 960, "0..48");
    apply(
        &mut p,
        edit_surface(
            device,
            SurfaceEdit::AddVariable {
                name: "group".into(),
                values: VariableValues::parse("strings, brass").unwrap(),
            },
        ),
    );
    let target = ParameterRef {
        track: CHASE,
        device: DeviceRef::Chain(device),
        key: ParameterKey(TARGET_PATH.into()),
    };
    let parameter = p.parameter(&target).unwrap();
    assert_eq!(parameter.name, "Path");
    let [range, names] = &parameter.fields[..] else {
        panic!("two arguments")
    };
    assert_eq!(
        (range.key.0.as_str(), names.key.0.as_str()),
        ("box", "group")
    );
    assert_eq!(
        (range.control, range.axis, range.spec.min, range.spec.max),
        (Control::NumberBox, Axis::Stepped, 0.0, 48.0)
    );
    assert!(range.options.is_empty(), "a range is never enumerated");
    assert_eq!((names.control, names.axis), (Control::Enum, Axis::Discrete));
    assert_eq!(names.value_labels(), ["strings", "brass"]);
    assert!(
        p[CHASE]
            .parameters(&p.definitions)
            .any(|parameter| parameter == target),
        "lanes, the chooser and Map Mode list it"
    );
    assert!(
        !p[CHASE].argument_has_address(&p.definitions, &variable_argument(device, "box")),
        "it sends nothing itself"
    );
    // One variable names its lane itself.
    apply(
        &mut p,
        edit_surface(
            device,
            SurfaceEdit::RemoveVariable(VariableKey("group".into())),
        ),
    );
    assert_eq!(p.parameter(&target).unwrap().name, "box");
    // With no variable, no parameter.
    apply(
        &mut p,
        edit_surface(
            device,
            SurfaceEdit::RemoveVariable(VariableKey("box".into())),
        ),
    );
    assert!(p.parameter(&target).is_none());
}

#[test]
fn the_control_value_is_stored_none_at_the_first_value() {
    let (mut p, device) = following_hits(9000, 1, 960, "2..9");
    let stored = |p: &Project| p.surface_view(device).unwrap().variables()[0].value.clone();
    apply(&mut p, set_control(device, 7.0));
    assert_eq!(stored(&p), Some(PathValue::Int(7)));
    apply(&mut p, set_control(device, 2.0));
    assert_eq!(stored(&p), None, "the first value has one form");
    assert!(edit::apply(&mut p.clone(), set_control(device, 10.0)).is_err());
    let hit = p[CHASE].slots[0].clip.as_ref().unwrap().events[0].clone();
    apply(&mut p, set_control(device, 5.0));
    assert_eq!(p.hit_send(CHASE, &hit).unwrap().0, relative("/5/debug/id"));
    // Names store the name.
    apply(
        &mut p,
        edit_surface(
            device,
            SurfaceEdit::SetVariableValues {
                variable: VariableKey("box".into()),
                values: VariableValues::parse("a, b, c").unwrap(),
            },
        ),
    );
    apply(&mut p, set_control(device, 2.0));
    assert_eq!(stored(&p), Some(PathValue::String("c".into())));
    assert_eq!(p.hit_send(CHASE, &hit).unwrap().0, relative("/c/debug/id"));
}

#[test]
fn a_lane_on_the_variable_follows_its_set_of_values() {
    let (mut p, device) = following_hits(9000, 1, 960, "0..3");
    automate(&mut p, device, &[(0, 0.0), (480, 3.0)]);
    let points = |p: &Project| -> Vec<f64> {
        p[CHASE].slots[0]
            .clip
            .as_ref()
            .unwrap()
            .lanes
            .iter()
            .filter_map(Lane::envelope)
            .flat_map(|e| e.points.iter().map(|p| p.value))
            .collect()
    };
    let report = apply(
        &mut p,
        edit_surface(
            device,
            SurfaceEdit::SetVariableValues {
                variable: VariableKey("box".into()),
                values: VariableValues::range(0, 1),
            },
        ),
    );
    assert_eq!(
        points(&p),
        [0.0, 1.0],
        "read to the nearest step of the new set"
    );
    assert_eq!(report.converted_points, 1);
    apply(
        &mut p,
        edit_surface(
            device,
            SurfaceEdit::SetVariableValues {
                variable: VariableKey("box".into()),
                values: VariableValues::range(1, 5),
            },
        ),
    );
    assert_eq!(
        points(&p),
        [1.0, 1.0],
        "a value the new set holds keeps its value"
    );
    // Names keep their name where the new list holds it: a, b, c becoming c, a turns a into 1
    // and c into 0; b, gone, takes the nearest index.
    let names = |values: &str| SurfaceEdit::SetVariableValues {
        variable: VariableKey("box".into()),
        values: VariableValues::parse(values).unwrap(),
    };
    apply(&mut p, edit_surface(device, names("a, b, c")));
    if let Some(Lane::Envelope(envelope)) =
        p[CHASE].slots[0].clip.as_mut().unwrap().lanes.last_mut()
    {
        envelope.points = [(0, 0.0), (240, 1.0), (480, 2.0)]
            .map(|(time, value)| Breakpoint {
                time: BeatTime(time),
                value,
                curve: 0.0,
            })
            .to_vec();
    }
    p.validate().unwrap();
    apply(&mut p, edit_surface(device, names("c, a")));
    assert_eq!(points(&p), [1.0, 1.0, 0.0]);
    let report = apply(
        &mut p,
        edit_surface(
            device,
            SurfaceEdit::RemoveVariable(VariableKey("box".into())),
        ),
    );
    assert!(points(&p).is_empty(), "the lane goes with its variable");
    assert_eq!(report.removed_in_clips, 1);
}

#[test]
fn target_path_is_reserved_and_no_entry_takes_it() {
    let error = EntryKey(TARGET_PATH.into()).validate().unwrap_err().0;
    assert!(error.contains("target_path"), "{error}");
    let (mut p, device) = following_hits(9000, 0, 960, "0..3");
    let definition = p.surface_view(device).unwrap().instance.definition;
    apply(
        &mut p,
        ProjectEdit::EditDefinition {
            definition,
            edit: edit::DefinitionEdit::AddParameter {
                path: relative("/target_path"),
                name: String::new(),
            },
        },
    );
    let keys: Vec<_> = p
        .surface_view(device)
        .unwrap()
        .parameters()
        .iter()
        .map(|parameter| parameter.key.0.clone())
        .collect();
    assert_eq!(keys, ["target_path-2"]);
}

#[test]
fn the_example_set_s_stepped_clip_sends_four_following_hits_to_four_addresses() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/path-variable.qtable");
    let mut p = file::load(&path).unwrap();
    let receiver = TestReceiver::bind().unwrap();
    for output in &mut p.outputs {
        output.destination_mut().unwrap().port = receiver.addr().port();
    }
    let clip = p[CHASE].slots[1].clip.as_ref().unwrap();
    assert!(
        clip.events.iter().all(|hit| hit.variables.is_empty()),
        "none pinned"
    );
    let mut engine = Engine::new(p).unwrap();
    engine
        .execute(Command::LaunchClip {
            track: CHASE,
            slot: 1,
        })
        .unwrap();
    assert_eq!(addresses(&receiver, 4), boxes(0..4));
}

#[test]
fn a_surface_takes_at_most_16_path_variables() {
    let (mut p, device) = following_hits(9000, 1, 960, "0..3");
    let add = |p: &mut Project, i: usize| {
        edit::apply(
            p,
            edit_surface(
                device,
                SurfaceEdit::AddVariable {
                    name: format!("v{i}"),
                    values: VariableValues::range(0, 1),
                },
            ),
        )
    };
    for i in 1..16 {
        add(&mut p, i).unwrap();
    }
    assert_eq!(p.surface_view(device).unwrap().variables().len(), 16);
    let error = add(&mut p, 16).unwrap_err();
    assert!(error.to_string().contains("at most 16"), "{error}");
}

#[test]
fn a_lane_on_a_variable_goes_when_its_clip_moves_to_another_track() {
    // The variable belongs to the Surface instance, which no definition carries: on another
    // track the lane has nothing to automate and goes, counted, as a pin does.
    let (mut p, device) = following_hits(9000, 2, 960, "0..3");
    automate(&mut p, device, &[(0, 0.0), (960, 3.0)]);
    let mut other = Track::new(TrackId(3), "Other", 1);
    other.route = Route::single(BOXES);
    p.tracks.push(other);
    p.validate().unwrap();
    let report = apply(
        &mut p,
        ProjectEdit::MoveClip {
            from: (CHASE, 0),
            to: (TrackId(3), 0),
        },
    );
    assert_eq!(report.removed_lanes, 1);
    let clip = p[TrackId(3)].slots[0].clip.as_ref().unwrap();
    assert!(clip.lanes.iter().all(|l| l.envelope().is_none()));
    assert_eq!(clip.events.len(), 2, "the hits came with it");
}

#[test]
fn a_lane_on_a_variable_pasted_on_its_own_track_fits_the_set_there() {
    // Copied while box was 0..48, pasted over itself after box became 0..3: the lane stays and
    // its points read to the nearest step of the set as it stands.
    let (mut p, device) = following_hits(9000, 2, 960, "0..48");
    automate(&mut p, device, &[(0, 2.0), (960, 40.0)]);
    let clip = p[CHASE].slots[0].clip.clone().unwrap();
    let carried = edit::Carried::from_clip(&p.definitions, &p[CHASE], &clip);
    apply(
        &mut p,
        edit_surface(
            device,
            SurfaceEdit::SetVariableValues {
                variable: VariableKey("box".into()),
                values: VariableValues::range(0, 3),
            },
        ),
    );
    let report = apply(
        &mut p,
        ProjectEdit::PasteClip {
            track: CHASE,
            slot: 0,
            clip: Box::new(clip),
            carried,
        },
    );
    assert_eq!(report.removed_lanes, 0);
    assert_eq!(report.converted_points, 1);
    let pasted = p[CHASE].slots[0].clip.as_ref().unwrap();
    let points: Vec<f64> = pasted
        .lanes
        .iter()
        .filter_map(Lane::envelope)
        .flat_map(|e| e.points.iter().map(|p| p.value))
        .collect();
    assert_eq!(points, [2.0, 3.0]);
}

#[test]
fn a_hand_move_reaches_no_hit_whose_beat_came_before_it() {
    // Rule 1 under a 400 ms track delay: hit 1's beat comes 500 ms after hit 0's and it is sent
    // 400 ms later. The control moves about 150 ms after that beat, before the send: hit 1 keeps
    // the value stored at its beat, and the hits whose beats follow the move take the new one.
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device) = following_hits(receiver.addr().port(), 4, 960, "0..3");
    p[CHASE].delay_ms = 400.0;
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    let first = receiver
        .wait_for_messages(1, Duration::from_secs(5))
        .unwrap();
    assert_eq!(first[0].1.addr, "/0/debug/id");
    // Hit 0 was sent 400 ms after its beat; hit 1's beat is 100 ms from now.
    std::thread::sleep(Duration::from_millis(250));
    engine
        .execute(Command::Edit(set_control(device, 3.0)))
        .unwrap();
    assert_eq!(addresses(&receiver, 3), boxes([0, 3, 3]));
}

#[test]
fn a_variable_s_argument_reads_alike_alone_and_with_its_parameter() {
    // A value update reads one argument at a time; for target_path that builds only the
    // variable named, and must answer as the whole parameter does.
    let (mut p, device) = following_hits(9000, 1, 960, "0..3");
    apply(
        &mut p,
        edit_surface(
            device,
            SurfaceEdit::AddVariable {
                name: "group".into(),
                values: VariableValues::parse("strings, brass, all").unwrap(),
            },
        ),
    );
    apply(&mut p, set_control(device, 2.0));
    let parameter = ParameterRef {
        track: CHASE,
        device: DeviceRef::Chain(device),
        key: ParameterKey(TARGET_PATH.into()),
    };
    let whole = p.parameter(&parameter).unwrap();
    for name in ["box", "group"] {
        let field = FieldKey(name.into());
        let alone = p
            .field(&FieldRef {
                parameter: parameter.clone(),
                field: field.clone(),
            })
            .unwrap();
        let within = whole.fields.iter().find(|f| *f.key == field).unwrap();
        assert_eq!(*alone.key, *within.key);
        assert_eq!(alone.value, within.value);
        assert_eq!(alone.spec, within.spec);
        assert_eq!(alone.options, within.options);
    }
    assert!(
        p.field(&FieldRef {
            parameter,
            field: FieldKey("nothing".into()),
        })
        .is_none()
    );
}
