//! Parameters follow the path variable (the fourth of four builds, 2026-12-09): a parameter
//! under a variable path (`/{box}/gain`) resolves its address at each send, at that send's own
//! beat (the send instant less the route's delay), so a track delay shifts the parameter and the
//! variable together. A change of the variable sends nothing: it routes the next change of each
//! parameter. Envelope jumps go to the address the variable gives at the jump.
use qtable_engine::edit::{self, EditReport, ProjectEdit, SurfaceEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use std::time::Duration;

const CHASE: TrackId = TrackId(1);
const BOXES: TrackId = TrackId(2);

fn relative(path: &str) -> OscAddress {
    OscAddress::Relative(path.into())
}

fn apply(p: &mut Project, edit: ProjectEdit) -> EditReport {
    edit::apply(p, edit).unwrap()
}

/// A set with one Output on `port` and one track routed to it, whose Surface has the path
/// `/{box}`, `box` = `values`, one event `/debug/id` and one parameter `/gain`, over two scenes.
/// Slot 0 holds an unlooped, empty clip of four beats. Returns the set, the Surface's device and the parameter.
fn routed(port: u16, values: &str) -> (Project, DeviceId, ParameterRef) {
    let mut p = Project {
        tempo: Tempo::new(120.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
        scenes: (1..=2)
            .map(|id| Scene {
                id: SceneId(id),
                name: format!("Scene {id}"),
                follow_actions: Default::default(),
                tempo: None,
                time_signature: None,
            })
            .collect(),
        ..Project::default()
    };
    p.outputs
        .push(Track::new_output(BOXES, "Boxes", "127.0.0.1", port));
    let mut track = Track::new(CHASE, "Chase", 2);
    track.route = Route::single(BOXES);
    p.tracks.push(track);
    let mut clip = Clip::new(ClipId(1), "Chase", BeatTime(4 * 960), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = false;
    let device = p
        .hit(CHASE, BeatTime::ZERO, relative("/debug/id"), vec![])
        .unwrap()
        .definition
        .event()
        .unwrap()
        .device;
    p[CHASE].slots[0].clip = Some(clip);
    p.validate().unwrap();
    apply(
        &mut p,
        ProjectEdit::EditSurface {
            device,
            edit: SurfaceEdit::AddVariable {
                name: "box".into(),
                values: VariableValues::parse(values).unwrap(),
            },
        },
    );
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
    let gain = ParameterRef {
        track: CHASE,
        device: DeviceRef::Chain(device),
        key: ParameterKey(
            p.surface_view(device).unwrap().parameters()[0]
                .key
                .0
                .clone(),
        ),
    };
    (p, device, gain)
}

fn gain_field(p: &Project, gain: &ParameterRef) -> FieldKey {
    p.parameter(gain).unwrap().fields[0]
        .key
        .clone()
        .into_owned()
}

fn variables(device: DeviceId) -> ParameterRef {
    ParameterRef {
        track: CHASE,
        device: DeviceRef::Chain(device),
        key: ParameterKey(TARGET_PATH.into()),
    }
}

fn set_control(device: DeviceId, value: f64) -> ProjectEdit {
    ProjectEdit::SetParameter {
        target: variables(device),
        values: vec![(FieldKey("box".into()), value)],
    }
}

fn set_gain(p: &Project, gain: &ParameterRef, value: f64) -> ProjectEdit {
    ProjectEdit::SetParameter {
        target: gain.clone(),
        values: vec![(gain_field(p, gain), value)],
    }
}

/// Put an envelope on `argument` in the clip at slot 0.
fn automate(p: &mut Project, argument: ArgumentRef, points: &[(u64, f64)]) {
    let clip = p[CHASE].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        target: argument,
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

fn box_argument(device: DeviceId) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(device),
        parameter: ParameterKey(TARGET_PATH.into()),
        field: FieldKey("box".into()),
    }
}

fn gain_argument(p: &Project, gain: &ParameterRef) -> ArgumentRef {
    ArgumentRef {
        device: gain.device,
        parameter: gain.key.clone(),
        field: gain_field(p, gain),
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

/// The next `count` messages, as address and first argument, and then a quiet 150 ms.
fn messages(receiver: &TestReceiver, count: usize) -> Vec<(String, f32)> {
    let messages = receiver
        .wait_for_messages(count, Duration::from_secs(5))
        .unwrap();
    assert!(
        receiver
            .wait_for_messages(1, Duration::from_millis(150))
            .is_err(),
        "more than {count} messages"
    );
    messages
        .into_iter()
        .map(|(_, m)| {
            let value = match m.args.first() {
                Some(rosc::OscType::Float(v)) => *v,
                other => panic!("{} sent {other:?}", m.addr),
            };
            (m.addr, value)
        })
        .collect()
}

fn quiet_for(receiver: &TestReceiver, ms: u64, what: &str) {
    if let Ok(sent) = receiver.wait_for_messages(1, Duration::from_millis(ms)) {
        panic!("{what}: {:?}", sent[0].1);
    }
}

#[test]
fn a_variable_change_sends_nothing_and_routes_the_next_change() {
    // Rule 4: the control moved by hand, and then held, sends nothing; the parameter's next
    // change goes to the address the variable now gives.
    let receiver = TestReceiver::bind().unwrap();
    let (p, device, gain) = routed(receiver.addr().port(), "0..3");
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    // Transport start sends the parameter's value once, where the variable stands.
    assert_eq!(messages(&receiver, 1), [("/0/gain".to_owned(), 0.0)]);
    engine
        .execute(Command::Edit(set_control(device, 2.0)))
        .unwrap();
    quiet_for(&receiver, 500, "a variable change sent a message");
    // A structural edit rebuilds the track's controls with the variable at 2: still nothing,
    // since the address the slot compares holds the braces.
    engine
        .execute(Command::Edit(ProjectEdit::RenameTrack {
            track: CHASE,
            name: "Renamed".into(),
        }))
        .unwrap();
    quiet_for(&receiver, 300, "rebuilding the controls sent a message");
    let edit = set_gain(engine.project(), &gain, 0.5);
    engine.execute(Command::Edit(edit)).unwrap();
    assert_eq!(messages(&receiver, 1), [("/2/gain".to_owned(), 0.5)]);
}

fn to(address: &str, value: f32) -> (String, f32) {
    (address.to_owned(), value)
}

/// The set of the rule-1 tests: the parameter steps to i/10 on beat i, where the variable holds
/// i for 96 ticks (50 ms) before falling back to 0.
fn stepping_under_a_brief_variable(port: u16) -> Project {
    let (mut p, device, gain) = routed(port, "0..3");
    let mut boxes = vec![(0, 0.0)];
    let mut gains = vec![(0, 0.0)];
    for i in 1..4u64 {
        boxes.extend([(i * 960, i as f64), (i * 960 + 96, 0.0)]);
        gains.extend([(i * 960, (i - 1) as f64 / 10.0), (i * 960, i as f64 / 10.0)]);
    }
    automate(&mut p, box_argument(device), &boxes);
    let argument = gain_argument(&p, &gain);
    automate(&mut p, argument, &gains);
    p
}

fn stepped() -> [(String, f32); 4] {
    [
        to("/0/gain", 0.0),
        to("/1/gain", 0.1),
        to("/2/gain", 0.2),
        to("/3/gain", 0.3),
    ]
}

#[test]
fn a_parameter_send_takes_the_variable_at_its_beat() {
    // Rule 1. Each send goes at its beat shifted by the track delay plus the output latency; one
    // that read the variable at its send instant would read 0 under a delay of 50 ms or more,
    // and look-ahead (a negative delay) must read ahead to the same beat.
    for (delay_ms, latency_ms) in [
        (0.0, 0.0),
        (200.0, 0.0),
        (-100.0, 0.0),
        (-250.0, 0.0),
        (0.0, 120.0),
        (-100.0, 300.0),
        (150.0, -60.0),
    ] {
        let receiver = TestReceiver::bind().unwrap();
        let mut p = stepping_under_a_brief_variable(receiver.addr().port());
        p[CHASE].delay_ms = delay_ms;
        p.outputs[0].delay_ms = latency_ms;
        p.validate().unwrap();
        let mut engine = Engine::new(p).unwrap();
        launch(&mut engine);
        assert_eq!(
            messages(&receiver, 4),
            stepped(),
            "track delay {delay_ms} ms, output latency {latency_ms} ms"
        );
    }
}

#[test]
fn two_outputs_send_each_value_to_the_same_address() {
    // Rule 1 across outputs: one 170 ms later than the other, both under an 80 ms look-ahead.
    let early = TestReceiver::bind().unwrap();
    let late = TestReceiver::bind().unwrap();
    let mut p = stepping_under_a_brief_variable(early.addr().port());
    let mut output = Track::new_output(TrackId(3), "Late", "127.0.0.1", late.addr().port());
    output.delay_ms = 170.0;
    p.outputs.push(output);
    p[CHASE].route = Route::Outputs(vec![BOXES, TrackId(3)]);
    p[CHASE].delay_ms = -80.0;
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(messages(&early, 4), stepped());
    assert_eq!(messages(&late, 4), stepped());
}

#[test]
fn an_envelope_step_on_a_parameter_s_tick_applies_before_its_send() {
    // Rule 3. The variable and the parameter step on the same beat: the parameter's new value
    // goes to the new address.
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device, gain) = routed(receiver.addr().port(), "0..3");
    automate(
        &mut p,
        box_argument(device),
        &[(0, 0.0), (960, 0.0), (960, 2.0)],
    );
    let argument = gain_argument(&p, &gain);
    automate(&mut p, argument, &[(0, 0.0), (960, 0.0), (960, 0.5)]);
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(
        messages(&receiver, 2),
        [to("/0/gain", 0.0), to("/2/gain", 0.5)]
    );
}

#[test]
fn an_envelope_jump_goes_to_the_address_the_variable_gives_at_the_jump() {
    // A clip launched while the transport runs jumps its parameters to its envelopes' values
    // at the launch instant; the variable's envelope starts on that same tick, so the jump goes
    // to its new address (rule 3 on an exact tick).
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device, gain) = routed(receiver.addr().port(), "0..3");
    let mut second = p[CHASE].slots[0].clip.clone().unwrap();
    second.id = ClipId(2);
    p[CHASE].slots[1].clip = Some(second);
    let argument = gain_argument(&p, &gain);
    for (target, value) in [(box_argument(device), 3.0), (argument, 0.7)] {
        let clip = p[CHASE].slots[1].clip.as_mut().unwrap();
        clip.lanes.push(Lane::Envelope(AutomationEnvelope {
            target,
            region: None,
            points: vec![Breakpoint {
                time: BeatTime::ZERO,
                value,
                curve: 0.0,
            }],
        }));
    }
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(messages(&receiver, 1), [to("/0/gain", 0.0)]);
    engine
        .execute(Command::LaunchClip {
            track: CHASE,
            slot: 1,
        })
        .unwrap();
    assert_eq!(messages(&receiver, 1), [to("/3/gain", 0.7)]);
}

#[test]
fn the_routed_example_walks_hits_and_the_gain_across_four_boxes() {
    // examples/path-variable-routed.qtable: one envelope on box moves the following hits and the
    // gain together. A gain step and a hit on the same beat may leave in either order, so each
    // stream is checked in its own order.
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/path-variable-routed.qtable");
    let mut p = qtable_engine::file::load(&path).unwrap();
    let receiver = TestReceiver::bind().unwrap();
    for output in &mut p.outputs {
        output.destination_mut().unwrap().port = receiver.addr().port();
    }
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    let sent = receiver
        .wait_for_messages(8, Duration::from_secs(5))
        .unwrap();
    quiet_for(&receiver, 150, "more than eight messages");
    let (gains, hits): (Vec<_>, Vec<_>) = sent
        .into_iter()
        .map(|(_, m)| m)
        .partition(|m| m.addr.ends_with("/gain"));
    let gains: Vec<_> = gains.into_iter().map(|m| (m.addr, m.args)).collect();
    let hits: Vec<_> = hits.into_iter().map(|m| m.addr).collect();
    assert_eq!(
        gains,
        (0..4)
            .map(|i| (
                format!("/{i}/gain"),
                vec![rosc::OscType::Float((i + 1) as f32 / 4.0)]
            ))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        hits,
        (0..4).map(|i| format!("/{i}/debug/id")).collect::<Vec<_>>()
    );
}

/// Every message for `ms`, as address and first argument.
fn all(receiver: &TestReceiver, ms: u64) -> Vec<(String, f32)> {
    let started = std::time::Instant::now();
    let total = Duration::from_millis(ms);
    let mut out = Vec::new();
    while let Ok(sent) = receiver.wait_for_messages(1, total.saturating_sub(started.elapsed())) {
        for (_, m) in sent {
            let value = match m.args.first() {
                Some(rosc::OscType::Float(v)) => *v,
                other => panic!("{} sent {other:?}", m.addr),
            };
            out.push((m.addr, value));
        }
    }
    out
}

/// The addresses of `sent` with each run of repeats folded into one.
fn runs(sent: &[(String, f32)]) -> Vec<String> {
    let mut runs: Vec<String> = Vec::new();
    for (address, _) in sent {
        if runs.last() != Some(address) {
            runs.push(address.clone());
        }
    }
    runs
}

/// box stepping 0, 1, 2, 3 on beats 0 to 3.
fn stepping_box() -> [(u64, f64); 7] {
    [
        (0, 0.0),
        (960, 0.0),
        (960, 1.0),
        (1920, 1.0),
        (1920, 2.0),
        (2880, 2.0),
        (2880, 3.0),
    ]
}

#[test]
fn every_frame_repeats_go_to_the_address_the_variable_gives() {
    // Forced sends go to the current address only: an Every Frame gain held at 0 under a stepped
    // box repeats to /0, then /1, /2 and /3.
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device, gain) = routed(receiver.addr().port(), "0..3");
    let definition = p.surface_view(device).unwrap().instance.definition;
    apply(
        &mut p,
        ProjectEdit::EditDefinition {
            definition,
            edit: edit::DefinitionEdit::SetParameterSendMode {
                key: EntryKey(gain.key.0.clone()),
                mode: SendMode::EveryFrame,
            },
        },
    );
    automate(&mut p, box_argument(device), &stepping_box());
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(
        runs(&all(&receiver, 2300)),
        ["/0/gain", "/1/gain", "/2/gain", "/3/gain"]
    );
}

#[test]
fn refresh_repeats_go_to_the_box_moved_by_hand() {
    // Refresh resends the held gain every 0.2 s: to /0, and after a hand move (no envelope, so
    // the value stored then decides) to /2 only.
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device, _) = routed(receiver.addr().port(), "0..3");
    let stage = &mut p.outputs[0].output.as_mut().unwrap().stage;
    stage.refresh_on = true;
    stage.refresh = 0.2;
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    let before = all(&receiver, 700);
    assert!(before.len() >= 2, "{before:?}");
    assert_eq!(runs(&before), ["/0/gain"]);
    engine
        .execute(Command::Edit(set_control(device, 2.0)))
        .unwrap();
    let after = all(&receiver, 700);
    assert!(after.len() >= 2, "{after:?}");
    assert_eq!(runs(&after), ["/2/gain"]);
}

#[test]
fn a_restart_sends_to_the_box_moved_by_hand() {
    let receiver = TestReceiver::bind().unwrap();
    let (p, device, _) = routed(receiver.addr().port(), "0..3");
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(messages(&receiver, 1), [to("/0/gain", 0.0)]);
    engine
        .execute(Command::Edit(set_control(device, 2.0)))
        .unwrap();
    engine.execute(Command::Stop).unwrap();
    quiet_for(&receiver, 300, "a hand move or Stop sent a message");
    launch(&mut engine);
    assert_eq!(messages(&receiver, 1), [to("/2/gain", 0.0)]);
}

#[test]
fn a_delayed_send_keeps_the_box_of_its_own_beat_after_a_hand_move() {
    // Rule 1 under a hand move: 400 ms track delay; gain to 0.5, the control moved 150 ms later
    // (before that gain leaves), then gain to 0.6. The first belongs to its beat, at box 0.
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device, gain) = routed(receiver.addr().port(), "0..3");
    p[CHASE].delay_ms = 400.0;
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(messages(&receiver, 1), [to("/0/gain", 0.0)]);
    let edit = set_gain(engine.project(), &gain, 0.5);
    engine.execute(Command::Edit(edit)).unwrap();
    std::thread::sleep(Duration::from_millis(150));
    engine
        .execute(Command::Edit(set_control(device, 2.0)))
        .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let edit = set_gain(engine.project(), &gain, 0.6);
    engine.execute(Command::Edit(edit)).unwrap();
    assert_eq!(
        messages(&receiver, 2),
        [to("/0/gain", 0.5), to("/2/gain", 0.6)]
    );
}

#[test]
fn a_value_sent_to_one_box_goes_again_to_the_box_moved_to() {
    // Rule 5 through the engine: at 5 frames a second, gain goes 0.6 and back to 0.0 inside one
    // frame after the control moved to 2. 0.0 went to /0 only, so it goes to /2.
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device, gain) = routed(receiver.addr().port(), "0..3");
    p.outputs[0].output.as_mut().unwrap().stage.frame_rate = 5.0;
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(all(&receiver, 500), [to("/0/gain", 0.0)]);
    engine
        .execute(Command::Edit(set_control(device, 2.0)))
        .unwrap();
    assert_eq!(all(&receiver, 450), []);
    let up = set_gain(engine.project(), &gain, 0.6);
    let back = set_gain(engine.project(), &gain, 0.0);
    engine.execute(Command::Edit(up)).unwrap();
    engine.execute(Command::Edit(back)).unwrap();
    // A frame may fall between the two edits and send 0.6 first; 0.0 reaches /2 either way.
    assert_eq!(all(&receiver, 600).last(), Some(&to("/2/gain", 0.0)));
}

#[test]
fn a_new_set_of_values_mid_play_routes_the_next_change() {
    // Values widened from 0..3 to 0..7 while playing, the control moved to 5: nothing goes until
    // the gain changes, and then to /5.
    let receiver = TestReceiver::bind().unwrap();
    let (p, device, gain) = routed(receiver.addr().port(), "0..3");
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(messages(&receiver, 1), [to("/0/gain", 0.0)]);
    let variable = engine.project().surface_view(device).unwrap().variables()[0]
        .key
        .clone();
    engine
        .execute(Command::Edit(ProjectEdit::EditSurface {
            device,
            edit: SurfaceEdit::SetVariableValues {
                variable,
                values: VariableValues::parse("0..7").unwrap(),
            },
        }))
        .unwrap();
    engine
        .execute(Command::Edit(set_control(device, 5.0)))
        .unwrap();
    quiet_for(&receiver, 300, "a new set of values sent a message");
    let edit = set_gain(engine.project(), &gain, 0.3);
    engine.execute(Command::Edit(edit)).unwrap();
    assert_eq!(messages(&receiver, 1), [to("/5/gain", 0.3)]);
}

#[test]
fn renaming_the_variable_sends_nothing_and_a_typed_path_edit_resends() {
    // A rename rewrites the braces but moves no address: nothing goes, nor on its undo. A typed
    // Target Path edit moves the address: the value goes once, to the new one.
    let receiver = TestReceiver::bind().unwrap();
    let (p, device, gain) = routed(receiver.addr().port(), "0..3");
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(messages(&receiver, 1), [to("/0/gain", 0.0)]);
    let variable = engine.project().surface_view(device).unwrap().variables()[0]
        .key
        .clone();
    engine
        .execute(Command::Edit(ProjectEdit::EditSurface {
            device,
            edit: SurfaceEdit::RenameVariable {
                variable,
                name: "seat".into(),
            },
        }))
        .unwrap();
    quiet_for(&receiver, 300, "a rename sent a message");
    engine.execute(Command::Undo).unwrap();
    quiet_for(&receiver, 300, "undoing a rename sent a message");
    let edit = set_gain(engine.project(), &gain, 0.4);
    engine.execute(Command::Edit(edit)).unwrap();
    assert_eq!(messages(&receiver, 1), [to("/0/gain", 0.4)]);
    engine
        .execute(Command::Edit(ProjectEdit::EditSurface {
            device,
            edit: SurfaceEdit::SetPath("/x/{box}".into()),
        }))
        .unwrap();
    assert_eq!(messages(&receiver, 1), [to("/x/0/gain", 0.4)]);
}

#[test]
fn a_loop_jump_goes_to_the_box_the_variable_gives_at_the_wrap() {
    // A looping clip: box is 0 for two beats and 3 for two, while gain ramps 0 to 0.9. Every gain
    // below 0.45 goes to /0 and every one above to /3, across the wrap, at each delay.
    for delay_ms in [0.0, 200.0, -120.0] {
        let receiver = TestReceiver::bind().unwrap();
        let (mut p, device, gain) = routed(receiver.addr().port(), "0..3");
        p[CHASE].slots[0].clip.as_mut().unwrap().looping = true;
        automate(
            &mut p,
            box_argument(device),
            &[(0, 0.0), (1920, 0.0), (1920, 3.0), (3840, 3.0)],
        );
        let argument = gain_argument(&p, &gain);
        automate(&mut p, argument, &[(0, 0.0), (3840, 0.9)]);
        p[CHASE].delay_ms = delay_ms;
        p.validate().unwrap();
        let mut engine = Engine::new(p).unwrap();
        launch(&mut engine);
        let sent = all(&receiver, 4600);
        let wrong: Vec<_> = sent
            .iter()
            .filter(|(address, value)| {
                let want = if *value < 0.4499 {
                    "/0/gain"
                } else if *value > 0.4501 {
                    "/3/gain"
                } else {
                    return false;
                };
                address != want
            })
            .collect();
        assert!(wrong.is_empty(), "delay {delay_ms} ms: {wrong:?}");
        assert!(
            sent.windows(2).any(|w| w[1].1 < w[0].1),
            "delay {delay_ms} ms: no wrap in {sent:?}"
        );
    }
}

#[test]
fn a_hand_move_over_the_variable_s_envelope_routes_sends_after_its_beat() {
    // box held at 1 by an envelope, gain ramping, 150 ms track delay; the control moved by hand
    // overrides the envelope: the delayed tail still goes to /1, then everything to /3.
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device, gain) = routed(receiver.addr().port(), "0..3");
    automate(&mut p, box_argument(device), &[(0, 1.0), (3840, 1.0)]);
    let argument = gain_argument(&p, &gain);
    automate(&mut p, argument, &[(0, 0.0), (3840, 0.9)]);
    p[CHASE].delay_ms = 150.0;
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(runs(&all(&receiver, 700)), ["/1/gain"]);
    engine
        .execute(Command::Edit(set_control(device, 3.0)))
        .unwrap();
    assert_eq!(runs(&all(&receiver, 700)), ["/1/gain", "/3/gain"]);
}
