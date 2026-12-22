//! Capture to Clip (designed and accepted 2026-12-15): the engine writes each
//! named argument's value in force (what its control shows: a curve's value, a held value, a
//! hand's override, else the stored value) into a clip as a one-point envelope. A new clip goes
//! in the chosen slot if it is empty, else the next empty slot below, else a new scene at the
//! bottom; a capture into an existing clip replaces that argument's envelope and keeps the rest.
//! Launching the clip sends each addressed parameter once, on its launch beat, changed or not.
//! The capture is one undo step and sends nothing itself.
use qtable_engine::edit::{self, CaptureDestination, DefinitionEdit, ProjectEdit, SurfaceEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use rosc::{OscMessage, OscType};
use std::time::{Duration, Instant};

const RIG: TrackId = TrackId(1);
const OTHER: TrackId = TrackId(2);
const OUT: TrackId = TrackId(9);
const BEAT: u64 = TICKS_PER_BEAT;
const MS: fn(u64) -> Duration = Duration::from_millis;

fn apply(p: &mut Project, edit: ProjectEdit) -> edit::EditReport {
    edit::apply(p, edit).unwrap()
}

fn define(p: &mut Project, device: DeviceId, edit: DefinitionEdit) {
    let edit = ProjectEdit::edit_definition_of(p, device, edit).unwrap();
    apply(p, edit);
}

/// A Surface named `name` on `track`, with a one-argument parameter at `/<name>/level` and a
/// two-argument one at `/<name>/xy`.
fn add_surface(p: &mut Project, track: TrackId, name: &str) -> DeviceId {
    apply(
        p,
        ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Surface,
            at: None,
        },
    );
    let device = p.track(track).unwrap().devices.last().unwrap().id;
    apply(
        p,
        ProjectEdit::RenameDevice {
            device,
            name: name.into(),
        },
    );
    for path in ["level", "xy"] {
        define(
            p,
            device,
            DefinitionEdit::AddParameter {
                path: OscAddress::Relative(format!("/{name}/{path}")),
                name: path.into(),
            },
        );
    }
    let xy = p.surface_view(device).unwrap().parameters()[1].key.clone();
    define(
        p,
        device,
        DefinitionEdit::AddField {
            entry: xy,
            value_type: FieldType::Float,
        },
    );
    device
}

/// A set at 480 BPM (a bar of 4/4 lasts half a second) with launch quantisation off, two scenes,
/// and two tracks routed to one Output on `port`. Rig holds the Surface "Kick"; Other holds nothing.
fn set(port: u16) -> (Project, DeviceId) {
    let mut p = Project {
        tempo: Tempo::new(480.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
        ..Project::default()
    };
    p.outputs
        .push(Track::new_output(OUT, "Out", "127.0.0.1", port));
    for (id, name) in [(RIG, "Rig"), (OTHER, "Other")] {
        let mut track = Track::new(id, name, 0);
        track.route = Route::single(OUT);
        p.tracks.push(track);
    }
    for at in 0..2 {
        apply(
            &mut p,
            ProjectEdit::AddScene {
                at,
                name: format!("Scene {}", at + 1),
            },
        );
    }
    let kick = add_surface(&mut p, RIG, "kick");
    (p, kick)
}

/// The `index`th parameter's argument `field` (0 or 1) on `device`.
fn argument(p: &Project, device: DeviceId, index: usize, field: usize) -> ArgumentRef {
    let key = ParameterKey(
        p.surface_view(device).unwrap().parameters()[index]
            .key
            .0
            .clone(),
    );
    let (track, _) = p.device(device).unwrap();
    let parameter = ParameterRef {
        track: track.id,
        device: DeviceRef::Chain(device),
        key: key.clone(),
    };
    ArgumentRef {
        device: DeviceRef::Chain(device),
        parameter: key,
        field: p.parameter(&parameter).unwrap().fields[field]
            .key
            .clone()
            .into_owned(),
    }
}

fn level(p: &Project, device: DeviceId) -> ArgumentRef {
    argument(p, device, 0, 0)
}

fn device_on(device: DeviceId) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(device),
        parameter: ParameterKey(DEVICE_ON.into()),
        field: FieldKey(DEVICE_ON_FIELD.into()),
    }
}

fn store(p: &mut Project, track: TrackId, argument: &ArgumentRef, value: f64) {
    apply(p, set_value(track, argument, value));
}

fn set_value(track: TrackId, argument: &ArgumentRef, value: f64) -> ProjectEdit {
    let field = argument.on(track);
    ProjectEdit::SetParameter {
        target: field.parameter,
        values: vec![(field.field, value)],
    }
}

fn capture(
    track: TrackId,
    arguments: Vec<ArgumentRef>,
    destination: CaptureDestination,
) -> Command {
    Command::CaptureToClip {
        track,
        arguments,
        destination,
    }
}

fn new_clip(from: usize) -> CaptureDestination {
    CaptureDestination::NewClip { from: Some(from) }
}

/// Every message until the receiver has been quiet for `quiet`.
fn drain(receiver: &TestReceiver, quiet: Duration) -> Vec<(Instant, OscMessage)> {
    let mut got = Vec::new();
    while let Ok(mut more) = receiver.wait_for_messages(1, quiet) {
        got.append(&mut more);
    }
    got
}

fn float(message: &OscMessage, at: usize) -> f32 {
    match message.args[at] {
        OscType::Float(value) => value,
        ref other => panic!("{}: a float, not {other:?}", message.addr),
    }
}

/// The clip's envelope on `target`: its points as (tick, value) and whether it follows the clip.
fn envelope(clip: &Clip, target: &ArgumentRef) -> Option<(Vec<(u64, f64)>, bool)> {
    clip.lanes.iter().filter_map(Lane::envelope).find_map(|e| {
        (e.target == *target).then(|| {
            (
                e.points.iter().map(|p| (p.time.0, p.value)).collect(),
                e.region.is_none(),
            )
        })
    })
}

/// Every message for `span`, however busy the receiver.
fn window(receiver: &TestReceiver, span: Duration) -> Vec<(Instant, OscMessage)> {
    let end = Instant::now() + span;
    let mut got = Vec::new();
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        if let Ok(mut more) = receiver.wait_for_messages(1, left) {
            got.append(&mut more);
        }
    }
    got
}

/// Play, and wait until what starting sent has arrived.
fn play(engine: &mut Engine, receiver: &TestReceiver) {
    engine.execute(Command::Play).unwrap();
    drain(receiver, MS(200));
}

fn launch(engine: &mut Engine, track: TrackId, slot: usize) {
    engine.execute(Command::LaunchClip { track, slot }).unwrap();
}

#[test]
fn launching_a_capture_sends_each_addressed_parameter_once_on_its_launch_beat_changed_or_not() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, kick) = set(receiver.addr().port());
    let (level, x, y) = (
        level(&p, kick),
        argument(&p, kick, 1, 0),
        argument(&p, kick, 1, 1),
    );
    store(&mut p, RIG, &level, 0.25);
    store(&mut p, RIG, &x, 0.5);
    apply(
        &mut p,
        ProjectEdit::SetParameter {
            target: y.on(RIG).parameter,
            values: vec![(y.field.clone(), 0.75)],
        },
    );
    let mut engine = Engine::new(p).unwrap();
    play(&mut engine, &receiver);
    let report = engine
        .execute(capture(
            RIG,
            edit::device_arguments(engine.project(), RIG, kick),
            new_clip(0),
        ))
        .unwrap();
    assert_eq!(report.captured_slot, Some(0));
    assert!(
        receiver.wait_for_messages(1, MS(300)).is_err(),
        "the capture sends nothing"
    );
    let clip = engine.project().clip(RIG, 0).unwrap();
    for (target, value) in [
        (&device_on(kick), 1.0),
        (&level, 0.25),
        (&x, 0.5),
        (&y, 0.75),
    ] {
        assert_eq!(envelope(clip, target), Some((vec![(0, value)], true)));
    }
    assert_eq!(clip.lanes.len(), 4, "Device On and three arguments");

    // Unchanged since they were last sent: still sent, once each, together.
    let launched = Instant::now();
    launch(&mut engine, RIG, 0);
    let sent = drain(&receiver, MS(700));
    let mut addresses: Vec<_> = sent.iter().map(|(_, m)| m.addr.as_str()).collect();
    addresses.sort();
    assert_eq!(addresses, ["/kick/level", "/kick/xy"], "{sent:?}");
    let level_message = &sent
        .iter()
        .find(|(_, m)| m.addr == "/kick/level")
        .unwrap()
        .1;
    let xy_message = &sent.iter().find(|(_, m)| m.addr == "/kick/xy").unwrap().1;
    assert_eq!(float(level_message, 0), 0.25);
    assert_eq!((float(xy_message, 0), float(xy_message, 1)), (0.5, 0.75));
    let (first, last) = (sent[0].0, sent[1].0);
    assert!(last.duration_since(first) < MS(20), "on one beat");
    assert!(first.duration_since(launched) < MS(100), "at the launch");

    // Changed by hand since: the launch puts them back.
    engine
        .execute(Command::Edit(set_value(RIG, &level, 0.9)))
        .unwrap();
    let sent = drain(&receiver, MS(200));
    assert_eq!(sent.len(), 1, "the hand's change went out: {sent:?}");
    launch(&mut engine, RIG, 0);
    let sent = drain(&receiver, MS(700));
    let mut values: Vec<_> = sent
        .iter()
        .map(|(_, m)| (m.addr.as_str(), float(m, 0)))
        .collect();
    values.sort_by(|a, b| a.0.cmp(b.0));
    assert_eq!(values, [("/kick/level", 0.25), ("/kick/xy", 0.5)]);
}

#[test]
fn a_device_captured_on_comes_back_on_and_one_captured_off_sends_nothing() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, kick) = set(receiver.addr().port());
    let level = level(&p, kick);
    store(&mut p, RIG, &level, 0.4);
    let mut engine = Engine::new(p).unwrap();
    play(&mut engine, &receiver);
    let on = vec![device_on(kick), level.clone()];
    engine
        .execute(capture(RIG, on.clone(), new_clip(0)))
        .unwrap();
    engine
        .execute(Command::Edit(ProjectEdit::SetDevicesActive {
            devices: vec![kick],
            active: false,
        }))
        .unwrap();
    engine.execute(capture(RIG, on, new_clip(0))).unwrap();
    let clip = engine.project().clip(RIG, 1).unwrap();
    assert_eq!(
        envelope(clip, &device_on(kick)),
        Some((vec![(0, 0.0)], true)),
        "the second capture took the next slot down, and the device off"
    );
    drain(&receiver, MS(200));
    // Off: the captured Off holds it off, so the launch sends nothing.
    launch(&mut engine, RIG, 1);
    assert!(drain(&receiver, MS(500)).is_empty());
    // On: the captured On turns it on, on the beat its values send.
    launch(&mut engine, RIG, 0);
    let sent = drain(&receiver, MS(500));
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(
        (sent[0].1.addr.as_str(), float(&sent[0].1, 0)),
        ("/kick/level", 0.4)
    );
}

#[test]
fn a_capture_of_a_path_variable_sends_to_the_captured_box() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, kick) = set(receiver.addr().port());
    apply(
        &mut p,
        ProjectEdit::EditSurface {
            device: kick,
            edit: SurfaceEdit::AddVariable {
                name: "box".into(),
                values: VariableValues::parse("0..3").unwrap(),
            },
        },
    );
    let level = level(&p, kick);
    let r#box = ArgumentRef {
        device: DeviceRef::Chain(kick),
        parameter: ParameterKey(TARGET_PATH.into()),
        field: FieldKey("box".into()),
    };
    assert!(
        edit::device_arguments(&p, RIG, kick).contains(&r#box),
        "a whole-device capture holds the path variable"
    );
    store(&mut p, RIG, &r#box, 2.0);
    store(&mut p, RIG, &level, 0.6);
    let mut engine = Engine::new(p).unwrap();
    play(&mut engine, &receiver);
    engine
        .execute(capture(
            RIG,
            vec![r#box.clone(), level.clone()],
            new_clip(0),
        ))
        .unwrap();
    // Box 0 now: a change of the variable sends nothing.
    engine
        .execute(Command::Edit(set_value(RIG, &r#box, 0.0)))
        .unwrap();
    drain(&receiver, MS(200));
    launch(&mut engine, RIG, 0);
    let sent = drain(&receiver, MS(500));
    let got: Vec<_> = sent
        .iter()
        .map(|(_, m)| (m.addr.as_str(), float(m, 0)))
        .collect();
    assert_eq!(got, [("/2/kick/level", 0.6)]);

    // A capture of the variable alone: a clip that only moves the box. The box in force is
    // the one the first capture's clip holds after it ended, not the stored one.
    engine
        .execute(capture(RIG, vec![r#box.clone()], new_clip(0)))
        .unwrap();
    let clip = engine.project().clip(RIG, 1).unwrap();
    assert_eq!(clip.lanes.len(), 1);
    assert_eq!(envelope(clip, &r#box), Some((vec![(0, 2.0)], true)));
}

#[test]
fn two_devices_go_into_one_clip_named_after_the_track() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, kick) = set(receiver.addr().port());
    let snare = add_surface(&mut p, RIG, "snare");
    let a = level(&p, kick);
    store(&mut p, RIG, &a, 0.1);
    let a = level(&p, snare);
    store(&mut p, RIG, &a, 0.2);
    let mut engine = Engine::new(p).unwrap();
    play(&mut engine, &receiver);
    let both = vec![
        level(engine.project(), kick),
        level(engine.project(), snare),
    ];
    engine
        .execute(capture(RIG, vec![both[0].clone()], new_clip(0)))
        .unwrap();
    engine.execute(capture(RIG, both, new_clip(0))).unwrap();
    let names: Vec<_> = (0..2)
        .map(|slot| engine.project().clip(RIG, slot).unwrap().name.clone())
        .collect();
    assert_eq!(names, ["kick", "Rig"]);
    launch(&mut engine, RIG, 1);
    let sent = drain(&receiver, MS(500));
    let mut got: Vec<_> = sent
        .iter()
        .map(|(_, m)| (m.addr.as_str(), float(m, 0)))
        .collect();
    got.sort_by(|a, b| a.0.cmp(b.0));
    assert_eq!(got, [("/kick/level", 0.1), ("/snare/level", 0.2)]);
}

#[test]
fn a_surface_sharing_a_definition_captures_its_own_values_and_leaves_the_others() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, kick) = set(receiver.addr().port());
    apply(
        &mut p,
        ProjectEdit::AddDevice {
            track: OTHER,
            kind: NewDevice::Surface,
            at: None,
        },
    );
    let twin = p.track(OTHER).unwrap().devices[0].id;
    let shared = p.device(kick).unwrap().1.definition_id().unwrap();
    apply(
        &mut p,
        ProjectEdit::EditSurface {
            device: twin,
            edit: SurfaceEdit::UseDefinition(shared),
        },
    );
    let a = level(&p, kick);
    store(&mut p, RIG, &a, 0.3);
    let a = level(&p, twin);
    store(&mut p, OTHER, &a, 0.8);
    let mut engine = Engine::new(p).unwrap();
    play(&mut engine, &receiver);
    let before = engine.project().track(OTHER).unwrap().clone();
    engine
        .execute(capture(
            RIG,
            vec![level(engine.project(), kick)],
            new_clip(0),
        ))
        .unwrap();
    assert_eq!(engine.project().track(OTHER).unwrap(), &before);
    let clip = engine.project().clip(RIG, 0).unwrap();
    assert_eq!(
        envelope(clip, &level(engine.project(), kick)),
        Some((vec![(0, 0.3)], true))
    );
    launch(&mut engine, RIG, 0);
    let sent = drain(&receiver, MS(500));
    let got: Vec<_> = sent
        .iter()
        .map(|(_, m)| (m.addr.as_str(), float(m, 0)))
        .collect();
    assert_eq!(
        got,
        [("/kick/level", 0.3)],
        "only the captured Target sends"
    );
}

/// A clip in slot `slot` of Rig whose envelope ramps `target` from 0 to 1 over `beats` beats.
fn ramp(p: &mut Project, slot: usize, target: ArgumentRef, beats: u64) {
    let mut clip = Clip::new(
        ClipId(50),
        "Ramp",
        BeatTime(beats * BEAT),
        LIVE_CLIP_PALETTE[0],
    )
    .unwrap();
    clip.looping = false;
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        target,
        region: None,
        points: [(0, 0.0), (beats * BEAT, 1.0)]
            .map(|(time, value)| Breakpoint {
                time: BeatTime(time),
                value,
                curve: 0.0,
            })
            .to_vec(),
    }));
    p[RIG].slots[slot].clip = Some(clip);
    p.validate().unwrap();
}

/// Waits until the engine publishes `field` in `state`.
fn wait_for(engine: &Engine, field: &FieldRef, state: qtable_engine::scheduler::AutomationState) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !engine
        .snapshot()
        .automation
        .iter()
        .any(|v| v.field == *field && v.state == state)
    {
        assert!(Instant::now() < deadline, "never {state:?}");
        std::thread::sleep(MS(5));
    }
}

#[test]
fn a_capture_under_a_playing_envelope_takes_the_curve_the_held_value_or_the_hand() {
    use qtable_engine::scheduler::AutomationState;
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, kick) = set(receiver.addr().port());
    let level = level(&p, kick);
    let field = level.on(RIG);
    // 16 beats at 480 BPM: two seconds from 0 to 1.
    ramp(&mut p, 0, level.clone(), 16);
    let mut engine = Engine::new(p).unwrap();
    play(&mut engine, &receiver);
    let captured = |engine: &Engine, slot| {
        envelope(engine.project().clip(RIG, slot).unwrap(), &level)
            .unwrap()
            .0[0]
            .1
    };

    // Following: the curve's value at the capture, between the readings either side of it.
    launch(&mut engine, RIG, 0);
    wait_for(&engine, &field, AutomationState::Following);
    std::thread::sleep(MS(300));
    let early = engine.value_in_force(&field).unwrap();
    engine
        .execute(capture(RIG, vec![level.clone()], new_clip(0)))
        .unwrap();
    let late = engine.value_in_force(&field).unwrap();
    let following = captured(&engine, 1);
    assert!(0.0 < early && early <= following && following <= late && late < 1.0);
    assert_eq!(engine.project().field(&field).unwrap().value, 0.0, "stored");

    // Overridden: the hand's value.
    engine
        .execute(Command::Edit(set_value(RIG, &level, 0.3)))
        .unwrap();
    wait_for(&engine, &field, AutomationState::Overridden);
    engine
        .execute(capture(RIG, vec![level.clone()], new_clip(0)))
        .unwrap();
    assert_eq!(captured(&engine, 2), 0.3);

    // Held: the curve's last value after its clip ended, not the stored one.
    engine
        .execute(Command::ReEnableAutomation { field: None })
        .unwrap();
    engine
        .execute(Command::Edit(set_value(RIG, &level, 0.0)))
        .unwrap();
    launch(&mut engine, RIG, 0);
    wait_for(&engine, &field, AutomationState::Held);
    let deadline = Instant::now() + Duration::from_secs(4);
    while engine.value_in_force(&field) != Some(1.0) {
        assert!(Instant::now() < deadline, "never held at the end");
        std::thread::sleep(MS(10));
    }
    engine
        .execute(capture(RIG, vec![level.clone()], new_clip(0)))
        .unwrap();
    assert_eq!(captured(&engine, 3), 1.0);
    assert_eq!(engine.project().field(&field).unwrap().value, 0.0, "stored");
}

#[test]
fn a_capture_into_a_clip_replaces_that_envelope_appends_a_new_one_and_keeps_the_rest() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, kick) = set(receiver.addr().port());
    let (level, x, y) = (
        level(&p, kick),
        argument(&p, kick, 1, 0),
        argument(&p, kick, 1, 1),
    );
    ramp(&mut p, 0, x.clone(), 4);
    let clip = p[RIG].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        target: level.clone(),
        region: Some(region::Region {
            start: BeatTime(0),
            end: BeatTime(2 * BEAT),
            loop_start: BeatTime(0),
            loop_end: BeatTime(2 * BEAT),
            looping: true,
        }),
        points: [(0, 0.1), (BEAT, 0.9)]
            .map(|(time, value)| Breakpoint {
                time: BeatTime(time),
                value,
                curve: 0.5,
            })
            .to_vec(),
    }));
    clip.looping = true;
    p.validate().unwrap();
    let hit = p
        .hit(
            RIG,
            BeatTime(BEAT),
            OscAddress::Relative("/kick/hit".into()),
            vec![],
        )
        .unwrap();
    p[RIG].slots[0].clip.as_mut().unwrap().events.push(hit);
    apply(
        &mut p,
        ProjectEdit::EditLane {
            track: RIG,
            slot: 0,
            edit: edit::LaneEdit::AddMessage("/note 60".into()),
        },
    );
    store(&mut p, RIG, &level, 0.45);
    store(&mut p, RIG, &y, 0.65);
    let before = p.clip(RIG, 0).unwrap().clone();
    let mut engine = Engine::new(p).unwrap();
    let report = engine
        .execute(capture(
            RIG,
            vec![level.clone(), y.clone()],
            CaptureDestination::Clip { slot: 0 },
        ))
        .unwrap();
    assert_eq!(
        (report.captured_slot, report.replaced_envelopes),
        (Some(0), 1)
    );
    let after = engine.project().clip(RIG, 0).unwrap();
    // The replaced lane keeps its place, follows the clip and holds one point.
    let position = |clip: &Clip, target: &ArgumentRef| {
        clip.lanes
            .iter()
            .position(|l| l.envelope().is_some_and(|e| e.target == *target))
    };
    assert_eq!(position(after, &level), position(&before, &level));
    assert_eq!(envelope(after, &level), Some((vec![(0, 0.45)], true)));
    // One argument of a two-argument parameter: a lane of its own, appended.
    assert_eq!(position(after, &y), Some(before.lanes.len()));
    assert_eq!(envelope(after, &y), Some((vec![(0, 0.65)], true)));
    // Everything else stays.
    assert_eq!(envelope(after, &x), envelope(&before, &x));
    let mut expected = before.clone();
    expected.lanes = after.lanes.clone();
    assert_eq!(after, &expected, "hits, name, length, Loop and the rest");
    assert_eq!(
        &after.lanes[..position(&before, &level).unwrap()],
        &before.lanes[..position(&before, &level).unwrap()]
    );
    assert_eq!(after.lanes.len(), before.lanes.len() + 1);

    // One undo step puts the old envelope back and takes the new lane away.
    let report = engine.execute(Command::Undo).unwrap();
    assert_eq!(report.history_step, Some("Capture to Clip"));
    assert_eq!(engine.project().clip(RIG, 0).unwrap(), &before);
    assert!(
        receiver.wait_for_messages(1, MS(200)).is_err(),
        "nothing sent"
    );
}

#[test]
fn a_new_clip_takes_the_chosen_slot_the_next_empty_one_below_or_a_new_scene() {
    let (mut p, kick) = set(9);
    let level = level(&p, kick);
    store(&mut p, RIG, &level, 0.5);
    let capture = |p: &mut Project, from| {
        edit::apply(
            p,
            ProjectEdit::CaptureToClip {
                track: RIG,
                values: vec![(level.clone(), 0.5)],
                destination: CaptureDestination::NewClip { from },
            },
        )
    };
    // Rig: clip, empty, clip, empty.
    for _ in 0..2 {
        let at = p.scenes.len();
        apply(
            &mut p,
            ProjectEdit::AddScene {
                at,
                name: "S".into(),
            },
        );
    }
    for slot in [0, 2] {
        apply(
            &mut p,
            ProjectEdit::CreateClip {
                track: RIG,
                slot,
                length: BeatTime(BEAT),
            },
        );
    }
    for (from, slot) in [
        (Some(1), 1),
        (Some(0), 1),
        (Some(2), 3),
        (Some(3), 3),
        (None, 1),
    ] {
        let mut q = p.clone();
        let report = capture(&mut q, from).unwrap();
        assert_eq!(report.captured_slot, Some(slot), "from {from:?}");
        assert_eq!(q.scenes.len(), 4, "from {from:?}");
    }
    // Every slot from the chosen one down is taken: a new scene at the bottom.
    let mut q = p.clone();
    capture(&mut q, Some(3)).unwrap();
    let report = capture(&mut q, Some(1)).unwrap();
    assert_eq!(report.captured_slot, Some(1), "above the bottom one");
    let report = capture(&mut q, Some(2)).unwrap();
    assert_eq!(report.captured_slot, Some(4));
    assert_eq!(q.scenes.len(), 5);
    assert!(q.tracks.iter().all(|t| t.slots.len() == 5));
    assert!(q[OTHER].slots[4].clip.is_none());

    // The clip as any new clip is made: one bar, Loop off, the track's colour, the device's name.
    let clip = q.clip(RIG, 4).unwrap();
    assert_eq!(clip.length(), q.time_signature.bar_length());
    assert!(!clip.looping);
    assert_eq!(clip.colour, q[RIG].colour);
    assert_eq!(clip.name, "kick");
    let made = {
        let mut m = p.clone();
        apply(
            &mut m,
            ProjectEdit::CreateMessageClip {
                track: RIG,
                slot: 1,
                text: "/x".into(),
            },
        );
        m.clip(RIG, 1).unwrap().clone()
    };
    let mut same = clip.clone();
    (same.id, same.name, same.lanes, same.events) = (
        made.id,
        made.name.clone(),
        made.lanes.clone(),
        made.events.clone(),
    );
    assert_eq!(same, made, "built as a message clip is");

    // Refusals leave the set as it was.
    let refused = |p: &Project, edit: ProjectEdit| {
        let mut q = p.clone();
        assert!(edit::apply(&mut q, edit).is_err());
        assert_eq!(&q, p);
    };
    let edit = |track, values: Vec<(ArgumentRef, f64)>, destination| ProjectEdit::CaptureToClip {
        track,
        values,
        destination,
    };
    let one = vec![(level.clone(), 0.5)];
    refused(&p, edit(RIG, vec![], new_clip(1)));
    refused(&p, edit(RIG, one.clone(), new_clip(4)));
    refused(
        &p,
        edit(RIG, one.clone(), CaptureDestination::Clip { slot: 1 }),
    );
    refused(&p, edit(OTHER, one.clone(), new_clip(1)));
    refused(&p, edit(OUT, one.clone(), new_clip(0)));
    refused(
        &p,
        edit(
            RIG,
            vec![(level.clone(), 0.5), (level.clone(), 0.6)],
            new_clip(1),
        ),
    );
    refused(&p, edit(RIG, vec![(level.clone(), 7.0)], new_clip(1)));
}

#[test]
fn undo_takes_a_capture_away_with_the_scene_it_added() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, kick) = set(receiver.addr().port());
    for slot in 0..2 {
        apply(
            &mut p,
            ProjectEdit::CreateClip {
                track: RIG,
                slot,
                length: BeatTime(BEAT),
            },
        );
    }
    let mut engine = Engine::new(p).unwrap();
    let before = engine.project().clone();
    engine
        .execute(capture(
            RIG,
            edit::device_arguments(&before, RIG, kick),
            new_clip(0),
        ))
        .unwrap();
    assert_eq!(engine.project().scenes.len(), 3);
    assert_eq!(engine.undo_label(), Some("Capture to Clip"));
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &before);
    assert!(
        receiver.wait_for_messages(1, MS(200)).is_err(),
        "nothing sent"
    );
}

#[test]
fn a_capture_of_particles_is_what_the_device_reads_when_it_launches() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, _) = set(receiver.addr().port());
    apply(
        &mut p,
        ProjectEdit::AddDevice {
            track: OTHER,
            kind: NewDevice::Particles,
            at: None,
        },
    );
    let particles = p[OTHER].devices[0].id;
    let count = ArgumentRef {
        device: DeviceRef::Chain(particles),
        parameter: ParameterKey("count".into()),
        field: FieldKey("value".into()),
    };
    let arguments = edit::device_arguments(&p, OTHER, particles);
    assert!(arguments.contains(&count), "{arguments:?}");
    assert!(
        arguments.len() > 20,
        "every parameter, the other motions' too"
    );
    store(&mut p, OTHER, &count, 5.0);
    let mut engine = Engine::new(p).unwrap();
    engine
        .execute(capture(OTHER, arguments.clone(), new_clip(0)))
        .unwrap();
    assert_eq!(
        engine.project().clip(OTHER, 0).unwrap().lanes.len(),
        arguments.len()
    );
    assert_eq!(engine.project().clip(OTHER, 0).unwrap().name, "Particles");
    engine
        .execute(Command::Edit(set_value(OTHER, &count, 1.0)))
        .unwrap();
    // The ids of the points the stream moves in a window.
    let points = |receiver: &TestReceiver| {
        let sent = window(receiver, MS(300));
        sent.iter()
            .filter(|(_, m)| m.addr.ends_with("/pt"))
            .filter_map(|(_, m)| match m.args.first() {
                Some(OscType::Int(id)) => Some(*id),
                _ => None,
            })
            .collect::<std::collections::BTreeSet<_>>()
    };
    engine.execute(Command::Play).unwrap();
    window(&receiver, MS(300));
    assert_eq!(points(&receiver).len(), 1, "the stored Count");
    launch(&mut engine, OTHER, 0);
    window(&receiver, MS(200));
    assert_eq!(points(&receiver).len(), 5, "the captured Count");
}

#[test]
fn the_value_in_force_is_the_curve_or_held_value_else_the_stored_one() {
    use qtable_engine::scheduler::{AutomationState, in_force};
    assert_eq!(in_force(0.2, Some((0.7, AutomationState::Following))), 0.7);
    assert_eq!(in_force(0.2, Some((0.7, AutomationState::Held))), 0.7);
    assert_eq!(in_force(0.2, Some((0.7, AutomationState::Overridden))), 0.2);
    // A write stored nothing: only the published value carries it.
    assert_eq!(in_force(0.2, Some((0.7, AutomationState::Written))), 0.7);
    assert_eq!(in_force(0.2, None), 0.2);
}

#[test]
fn a_captured_clip_comes_out_active_and_a_capture_into_a_deactivated_clip_keeps_it_off() {
    let (mut p, kick) = set(9);
    let level = level(&p, kick);
    let capture = |p: &mut Project, destination| {
        apply(
            p,
            ProjectEdit::CaptureToClip {
                track: RIG,
                values: vec![(level.clone(), 0.5)],
                destination,
            },
        )
    };
    capture(&mut p, CaptureDestination::NewClip { from: Some(0) });
    assert!(p.clip(RIG, 0).unwrap().active);
    apply(
        &mut p,
        ProjectEdit::SetClipsActive {
            clips: vec![(RIG, 0)],
            active: false,
        },
    );
    capture(&mut p, CaptureDestination::Clip { slot: 0 });
    assert!(!p.clip(RIG, 0).unwrap().active);
}
