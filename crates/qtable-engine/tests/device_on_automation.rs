//! Device On is every Surface's first parameter (decided 2026-12-10), so a clip envelope or a
//! mapping can switch it. Playback samples it at each send's beat: while it is off the Surface
//! sends nothing, neither hits nor parameter values, and turning it back on resends nothing;
//! sending resumes with the next hit or value change. A Monitor switched off by automation stops
//! reading.
use qtable_engine::edit::{self, DefinitionEdit, ProjectEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use rosc::OscType;
use std::time::{Duration, Instant};

const TRACK: TrackId = TrackId(1);
const OUT: TrackId = TrackId(2);
const BEAT: u64 = TICKS_PER_BEAT;

/// A set at 480 BPM (a beat is 125 ms, a bar of 4/4 half a second) with one Output on `port`
/// and one track routed to it. Its Surface has an event `/hit` and a Float parameter `/level`;
/// slot 0 holds an unlooped clip of three bars with a hit in the middle of every beat, each
/// carrying its beat's index. Returns the set and the Surface's device.
fn set(port: u16) -> (Project, DeviceId) {
    let mut p = Project {
        tempo: Tempo::new(480.0).unwrap(),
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
        .push(Track::new_output(OUT, "Out", "127.0.0.1", port));
    let mut track = Track::new(TRACK, "Track", 1);
    track.route = Route::single(OUT);
    p.tracks.push(track);
    let mut clip = Clip::new(ClipId(1), "Clip", BeatTime(12 * BEAT), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = false;
    let hits: Vec<Event> = (0..12)
        .map(|beat| {
            p.hit(
                TRACK,
                BeatTime(beat * BEAT + BEAT / 2),
                OscAddress::Relative("/hit".into()),
                vec![OscArgument::Int(beat as i32)],
            )
            .unwrap()
        })
        .collect();
    let device = hits[0].definition.event().unwrap().device;
    clip.events = hits;
    p[TRACK].slots[0].clip = Some(clip);
    p.validate().unwrap();
    let definition = p.surface_view(device).unwrap().instance.definition;
    edit::apply(
        &mut p,
        ProjectEdit::EditDefinition {
            definition,
            edit: DefinitionEdit::AddParameter {
                path: OscAddress::Relative("/level".into()),
                name: "level".into(),
            },
        },
    )
    .unwrap();
    (p, device)
}

fn device_on(device: DeviceId) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(device),
        parameter: ParameterKey(DEVICE_ON.into()),
        field: FieldKey(DEVICE_ON_FIELD.into()),
    }
}

fn level(p: &Project, device: DeviceId) -> ArgumentRef {
    let view = p.surface_view(device).unwrap();
    let parameter = &view.parameters()[0];
    ArgumentRef {
        device: DeviceRef::Chain(device),
        parameter: ParameterKey(parameter.key.0.clone()),
        field: parameter.fields[0].key.clone(),
    }
}

/// Put an envelope on `argument` in the clip at slot 0; two points at one time make a step.
fn automate(p: &mut Project, argument: ArgumentRef, points: &[(u64, f64)]) {
    let clip = p[TRACK].slots[0].clip.as_mut().unwrap();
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

/// Device On off for bar 2 (beats 4 to 8), on either side.
fn off_for_bar_two(p: &mut Project, device: DeviceId) {
    automate(
        p,
        device_on(device),
        &[
            (0, 1.0),
            (4 * BEAT, 1.0),
            (4 * BEAT, 0.0),
            (8 * BEAT, 0.0),
            (8 * BEAT, 1.0),
        ],
    );
}

fn launch(engine: &mut Engine) {
    engine
        .execute(Command::LaunchClip {
            track: TRACK,
            slot: 0,
        })
        .unwrap();
}

/// What the receiver heard, in order, over the next `span`.
fn heard(receiver: &TestReceiver, span: Duration) -> Vec<rosc::OscMessage> {
    let until = Instant::now() + span;
    let mut all = Vec::new();
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        if let Ok(mut more) = receiver.wait_for_messages(1, left) {
            all.extend(more.drain(..).map(|(_, message)| message));
        }
    }
    all
}

fn hits(messages: &[rosc::OscMessage]) -> Vec<i32> {
    messages
        .iter()
        .filter(|m| m.addr.ends_with("/hit"))
        .map(|m| match m.args[..] {
            [OscType::Int(beat)] => beat,
            ref other => panic!("a hit sent {other:?}"),
        })
        .collect()
}

fn levels(messages: &[rosc::OscMessage]) -> Vec<f32> {
    messages
        .iter()
        .filter(|m| m.addr.ends_with("/level"))
        .map(|m| match m.args[..] {
            [OscType::Float(value)] => value,
            ref other => panic!("the level sent {other:?}"),
        })
        .collect()
}

#[test]
fn an_envelope_turns_a_surface_off_for_bar_two_and_it_resumes_in_bar_three_without_a_resend() {
    // The level steps to 0.6 in bar 2, while the Surface is off, and to 0.9 in bar 3. A track
    // delay or a look-ahead shifts the switch with what it gates: each send samples Device On at
    // its own beat.
    for delay_ms in [0.0, 150.0, -100.0] {
        let receiver = TestReceiver::bind().unwrap();
        let (mut p, device) = set(receiver.addr().port());
        p[TRACK].delay_ms = delay_ms;
        off_for_bar_two(&mut p, device);
        let argument = level(&p, device);
        automate(
            &mut p,
            argument,
            &[
                (0, 0.2),
                (6 * BEAT, 0.2),
                (6 * BEAT, 0.6),
                (10 * BEAT, 0.6),
                (10 * BEAT, 0.9),
            ],
        );
        let mut engine = Engine::new(p).unwrap();
        launch(&mut engine);
        let messages = heard(&receiver, Duration::from_millis(2_200));
        assert_eq!(
            hits(&messages),
            [0, 1, 2, 3, 8, 9, 10, 11],
            "delay {delay_ms}: no hit in bar 2"
        );
        // Bar 2's 0.6 never goes, coming back on in bar 3 resends nothing, and the next change
        // (0.9 on beat 10) sends.
        assert_eq!(levels(&messages), [0.2, 0.9], "delay {delay_ms}");
        let at_ten = messages
            .iter()
            .position(|m| m.addr.ends_with("/level") && m.args == [OscType::Float(0.9)])
            .unwrap();
        assert_eq!(
            hits(&messages[..at_ten]),
            [0, 1, 2, 3, 8, 9],
            "delay {delay_ms}: the change goes on beat 10, not when the Target comes back on"
        );
    }
}

#[test]
fn an_envelope_turns_a_stored_off_surface_on() {
    // The envelope wins over the stored switch while the clip plays, as any automated
    // parameter's does.
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device) = set(receiver.addr().port());
    p.device_mut(device).unwrap().active = false;
    automate(
        &mut p,
        device_on(device),
        &[(0, 0.0), (8 * BEAT, 0.0), (8 * BEAT, 1.0)],
    );
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    let messages = heard(&receiver, Duration::from_millis(2_200));
    assert_eq!(hits(&messages), [8, 9, 10, 11]);
}

#[test]
fn setting_device_on_by_hand_or_mapping_switches_hits_and_overrides_its_envelope() {
    // A mapping sets Device On as any control sets a parameter: a `SetParameter` on its one
    // argument. While an envelope drives it, that overrides the envelope (Live's rule).
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device) = set(receiver.addr().port());
    // At 240 BPM a beat is 250 ms: each switch lands 125 ms from the nearest hit.
    p.tempo = Tempo::new(240.0).unwrap();
    automate(&mut p, device_on(device), &[(0, 1.0), (12 * BEAT, 1.0)]);
    let mut engine = Engine::new(p).unwrap();
    let switch = |on: bool| {
        Command::Edit(ProjectEdit::SetParameter {
            target: ParameterRef {
                track: TRACK,
                device: DeviceRef::Chain(device),
                key: ParameterKey(DEVICE_ON.into()),
            },
            values: vec![(FieldKey(DEVICE_ON_FIELD.into()), f64::from(u8::from(on)))],
        })
    };
    let started = Instant::now();
    launch(&mut engine);
    // Off between the first hit (125 ms) and the second (375 ms), on again between the fourth
    // (875 ms) and the fifth (1,125 ms).
    std::thread::sleep(Duration::from_millis(250).saturating_sub(started.elapsed()));
    engine.execute(switch(false)).unwrap();
    assert!(!engine.project().device(device).unwrap().1.active);
    std::thread::sleep(Duration::from_millis(1_000).saturating_sub(started.elapsed()));
    engine.execute(switch(true)).unwrap();
    let messages = heard(&receiver, Duration::from_millis(2_600));
    let heard = hits(&messages);
    assert_eq!(heard[0], 0);
    assert!(
        !heard.contains(&1) && !heard.contains(&2) && !heard.contains(&3),
        "nothing while off: {heard:?}"
    );
    assert_eq!(heard[1..], [4, 5, 6, 7, 8, 9, 10, 11]);
}

#[test]
fn a_monitor_turned_off_by_automation_stops_reading() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, target) = set(receiver.addr().port());
    p.tempo = Tempo::new(120.0).unwrap();
    let monitor = p.next_device_id();
    edit::apply(
        &mut p,
        ProjectEdit::AddDevice {
            track: TRACK,
            kind: NewDevice::Monitor,
            at: None,
        },
    )
    .unwrap();
    assert!(matches!(
        p.device(monitor).unwrap().1.kind,
        DeviceKind::Monitor(_)
    ));
    // At 120 BPM: the Monitor is on for the first beat (500 ms), then off.
    automate(
        &mut p,
        device_on(monitor),
        &[(0, 1.0), (BEAT, 1.0), (BEAT, 0.0)],
    );
    let mut engine = Engine::new(p).unwrap();
    assert!(engine.device_on(monitor), "stored on");
    launch(&mut engine);
    let read = |engine: &Engine| {
        engine
            .monitor_table(monitor, Instant::now())
            .unwrap()
            .iter()
            .map(|row| row.count)
            .sum::<u64>()
    };
    let deadline = Instant::now() + Duration::from_millis(400);
    while read(&engine) == 0 && Instant::now() < deadline {
        engine.poll_events();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(read(&engine) > 0, "on: the tap runs and the Monitor reads");
    let deadline = Instant::now() + Duration::from_secs(2);
    while engine.device_on(monitor) && Instant::now() < deadline {
        engine.poll_events();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!engine.device_on(monitor), "automation switched it off");
    assert!(engine.project().device(monitor).unwrap().1.active);
    // Off by automation: with no other reader the tap stops, so the log stays as it was while
    // the Surface goes on sending.
    engine.poll_events();
    let before = read(&engine);
    receiver
        .wait_for_messages(2, Duration::from_secs(2))
        .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    engine.poll_events();
    assert_eq!(read(&engine), before, "an off Monitor reads nothing");
    let _ = target;
}

#[test]
fn a_device_on_lane_stays_on_its_own_track_and_goes_when_its_clip_moves_to_another() {
    // The switch belongs to the device: on another track the lane has nothing to switch and
    // goes, counted, as a path variable's lane does. On its own track (a paste over itself) it
    // stays.
    let (mut p, device) = set(9000);
    off_for_bar_two(&mut p, device);
    let clip = p[TRACK].slots[0].clip.clone().unwrap();
    let carried = edit::Carried::from_clip(&p.definitions, &p[TRACK], &clip);
    let report = edit::apply(
        &mut p,
        ProjectEdit::PasteClip {
            track: TRACK,
            slot: 0,
            clip: Box::new(clip),
            carried,
        },
    )
    .unwrap();
    assert_eq!(report.removed_lanes, 0);
    let lanes = |p: &Project, track: TrackId| {
        p[track].slots[0]
            .clip
            .as_ref()
            .unwrap()
            .lanes
            .iter()
            .filter_map(Lane::envelope)
            .count()
    };
    assert_eq!(lanes(&p, TRACK), 1);
    let mut other = Track::new(TrackId(3), "Other", 1);
    other.route = Route::single(OUT);
    p.tracks.push(other);
    p.validate().unwrap();
    let report = edit::apply(
        &mut p,
        ProjectEdit::MoveClip {
            from: (TRACK, 0),
            to: (TrackId(3), 0),
        },
    )
    .unwrap();
    assert_eq!(report.removed_lanes, 1);
    assert_eq!(lanes(&p, TrackId(3)), 0);
    assert_eq!(
        p[TrackId(3)].slots[0].clip.as_ref().unwrap().events.len(),
        12,
        "the hits came with it"
    );
}
