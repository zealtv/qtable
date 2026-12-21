//! A reference in a message (`{target.opacity}`, decided 2026-12-20) sends what the track's
//! Target would send at the hit's own beat: the stored value, a hand's move made since the hit
//! was planned, an envelope's value then. One that names nothing on the track sends nothing, and
//! the scheduler says so once per launch of the clip.
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use rosc::{OscMessage, OscType};
use std::time::{Duration, Instant};

const LAYER: TrackId = TrackId(1);
const OUT: TrackId = TrackId(201);
const SECOND: TrackId = TrackId(202);
const TARGET: DeviceId = DeviceId(1);
const BEAT: u64 = TICKS_PER_BEAT;

/// A track under no path whose Target has `/opacity` (a Float from 0 to 1, holding 0.8), and
/// whose slot 0 holds an unlooped clip of `beats` beats with one lane `text`, hit on each of
/// `hits` (beats). Routed to an output on `port`, and to a second on `second` when given.
fn project(port: u16, second: Option<u16>, text: &str, hits: &[u64], beats: u64) -> Project {
    let mut p = Project {
        tempo: Tempo::new(120.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        ..Project::default()
    };
    p.outputs
        .push(Track::new_output(OUT, "Out", "127.0.0.1", port));
    let mut track = Track::new(LAYER, "Layer 1", 1);
    track.route = Route::single(OUT);
    if let Some(port) = second {
        p.outputs
            .push(Track::new_output(SECOND, "Second", "127.0.0.1", port));
        track.route = Route::Outputs(vec![OUT, SECOND]);
    }
    let definition = track
        .first_target_mut_or_insert(&mut p.definitions, || TARGET)
        .into_definition();
    let mut opacity = FieldDef::new(FieldKey("f1".into()), FieldType::Float, true);
    opacity.range = Some([0.0, 1.0]);
    definition.parameters.push(ParameterDef {
        key: EntryKey("opacity".into()),
        name: String::new(),
        path: OscAddress::Relative("/opacity".into()),
        description: String::new(),
        fields: vec![opacity],
        send_mode: SendMode::Continuous,
        source: None,
    });
    let mut clip = Clip::new(
        ClipId(7),
        "Fade",
        BeatTime(beats * BEAT),
        LIVE_CLIP_PALETTE[0],
    )
    .unwrap();
    clip.looping = false;
    clip.lanes.push(Lane::Message(
        MessageLane::parse(MessageKey("m1".into()), text).unwrap(),
    ));
    clip.events = hits
        .iter()
        .map(|beat| Event {
            position: BeatTime(beat * BEAT),
            definition: HitRef::Message(MessageKey("m1".into())),
            arguments: vec![],
            variables: Default::default(),
        })
        .collect();
    track.slots[0].clip = Some(clip);
    p.tracks.push(track);
    p.seed_values();
    set_opacity(&mut p, 0.8);
    p
}

fn set_opacity(p: &mut Project, value: f64) {
    qtable_engine::edit::apply(
        p,
        ProjectEdit::SetParameter {
            target: opacity(),
            values: vec![(FieldKey("f1".into()), value)],
        },
    )
    .unwrap();
}

fn opacity() -> ParameterRef {
    ParameterRef {
        track: LAYER,
        device: DeviceRef::Chain(TARGET),
        key: ParameterKey("opacity".into()),
    }
}

/// An empty track with a delay of -900 ms makes the scheduler plan every track 900 ms ahead, so
/// a hit a beat (0.5 s) away is planned before a hand moves the control.
fn plan_early(p: &mut Project) {
    let mut early = Track::new(TrackId(3), "Early", 1);
    early.delay_ms = -900.0;
    p.tracks.push(early);
}

fn launch(engine: &mut Engine) {
    engine
        .execute(Command::LaunchClip {
            track: LAYER,
            slot: 0,
        })
        .unwrap();
}

/// The next `count` `/event` messages, the Target's own `/opacity` frames passed over; then none
/// for 150 ms.
fn events(receiver: &TestReceiver, count: usize) -> Vec<OscMessage> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut events = Vec::new();
    while events.len() < count {
        let left = deadline.saturating_duration_since(Instant::now());
        let (_, message) = receiver
            .wait_for_messages(1, left)
            .unwrap_or_else(|e| panic!("{e} after {events:?}"))
            .remove(0);
        if message.addr == "/event" {
            events.push(message);
        }
    }
    let quiet = Instant::now() + Duration::from_millis(150);
    while let Ok(mut more) =
        receiver.wait_for_messages(1, quiet.saturating_duration_since(Instant::now()))
    {
        let (_, message) = more.remove(0);
        assert_ne!(message.addr, "/event", "more than {count}: {message:?}");
    }
    events
}

/// Each message's second argument, the reference's.
fn read(messages: &[OscMessage]) -> Vec<f32> {
    messages
        .iter()
        .map(|m| match m.args.as_slice() {
            [
                OscType::Float(0.0),
                OscType::Float(value),
                OscType::Int(3000),
            ] => *value,
            other => panic!("expected 0.0, a Float and 3000: {other:?}"),
        })
        .collect()
}

const FADE: &str = "/event 0.0 {target.opacity} 3000";

#[test]
fn the_fade_carries_the_value_the_target_holds() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(receiver.addr().port(), None, FADE, &[0], 2)).unwrap();
    launch(&mut engine);
    assert_eq!(read(&events(&receiver, 1)), [0.8]);
}

#[test]
fn a_hand_move_after_planning_reaches_the_hits_whose_beat_comes_after_it() {
    let receiver = TestReceiver::bind().unwrap();
    let mut p = project(receiver.addr().port(), None, FADE, &[0, 2, 4], 6);
    plan_early(&mut p);
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(read(&events(&receiver, 1)), [0.8]);
    // The next hit, a second away, is planned; the move is still heard.
    engine
        .execute(Command::Edit(ProjectEdit::SetParameter {
            target: opacity(),
            values: vec![(FieldKey("f1".into()), 0.5)],
        }))
        .unwrap();
    assert_eq!(read(&events(&receiver, 2)), [0.5, 0.5]);
}

#[test]
fn a_rebuilt_look_ahead_sends_the_same_value_and_an_edit_under_the_voice_silences_the_rest() {
    let receiver = TestReceiver::bind().unwrap();
    let mut p = project(receiver.addr().port(), None, FADE, &[0, 2, 4], 6);
    plan_early(&mut p);
    let definition = p[LAYER].devices[0].definition_id().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(read(&events(&receiver, 1)), [0.8]);
    // The hit on beat 2 is planned; an edit rebuilds the look-ahead, and it goes once, as it was.
    engine
        .execute(Command::Edit(ProjectEdit::RenameClip {
            track: LAYER,
            slot: 0,
            name: "Renamed".into(),
        }))
        .unwrap();
    assert_eq!(read(&events(&receiver, 1)), [0.8]);
    // The parameter removed while the clip plays: the hit on beat 4, planned, sends nothing.
    engine
        .execute(Command::Edit(ProjectEdit::EditDefinition {
            definition,
            edit: qtable_engine::edit::DefinitionEdit::RemoveEntries {
                keys: vec![EntryKey("opacity".into())],
            },
        }))
        .unwrap();
    let end = Instant::now() + Duration::from_millis(2200);
    while let Ok(mut more) =
        receiver.wait_for_messages(1, end.saturating_duration_since(Instant::now()))
    {
        let (_, message) = more.remove(0);
        assert_ne!(
            message.addr, "/event",
            "sent after the removal: {message:?}"
        );
    }
}

#[test]
fn a_delayed_hit_keeps_the_value_of_its_own_beat_after_a_hand_move() {
    // Under a 400 ms track delay hit 1's beat comes 500 ms after hit 0's and it is sent 400 ms
    // later. The control moves about 150 ms after that beat, before the send: hit 1 keeps the
    // value stored at its beat, and the hit whose beat follows the move takes the new one.
    let receiver = TestReceiver::bind().unwrap();
    let mut p = project(receiver.addr().port(), None, FADE, &[0, 1, 2], 4);
    p[LAYER].delay_ms = 400.0;
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(read(&events(&receiver, 1)), [0.8]);
    // Hit 0 was sent 400 ms after its beat; hit 1's beat is 100 ms from now.
    std::thread::sleep(Duration::from_millis(250));
    engine
        .execute(Command::Edit(ProjectEdit::SetParameter {
            target: opacity(),
            values: vec![(FieldKey("f1".into()), 0.5)],
        }))
        .unwrap();
    assert_eq!(read(&events(&receiver, 2)), [0.8, 0.5]);
}

#[test]
fn an_envelope_gives_the_value_at_the_hit_s_beat_on_every_output() {
    // The clip automates opacity from 0.2 to 1.0 over four beats; a hit on beat 2 carries 0.6,
    // through each of two outputs.
    let receiver = TestReceiver::bind().unwrap();
    let second = TestReceiver::bind().unwrap();
    let mut p = project(
        receiver.addr().port(),
        Some(second.addr().port()),
        FADE,
        &[2],
        4,
    );
    let clip = p[LAYER].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        region: None,
        target: ArgumentRef {
            device: DeviceRef::Chain(TARGET),
            parameter: ParameterKey("opacity".into()),
            field: FieldKey("f1".into()),
        },
        points: vec![
            Breakpoint {
                time: BeatTime(0),
                value: 0.2,
                curve: 0.0,
            },
            Breakpoint {
                time: BeatTime(4 * BEAT),
                value: 1.0,
                curve: 0.0,
            },
        ],
    }));
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    for receiver in [&receiver, &second] {
        let [value] = read(&events(receiver, 1))[..] else {
            unreachable!()
        };
        assert!((value - 0.6).abs() < 1e-4, "{value}");
    }
}

#[test]
fn a_dangling_reference_sends_nothing_and_says_so_once_per_launch() {
    let receiver = TestReceiver::bind().unwrap();
    // Typed into the set, so nothing checked it: the track's Target has no `gone`.
    let p = project(
        receiver.addr().port(),
        None,
        "/event {target.gone}",
        &[0, 1],
        2,
    );
    let mut constant = p.clone();
    let clip = constant[LAYER].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Message(
        MessageLane::parse(MessageKey("m2".into()), "/ok 1").unwrap(),
    ));
    clip.events.push(Event {
        position: BeatTime(BEAT),
        definition: HitRef::Message(MessageKey("m2".into())),
        arguments: vec![],
        variables: Default::default(),
    });
    let mut engine = Engine::new(constant).unwrap();
    let warnings = |engine: &Engine| {
        engine.poll_events();
        engine.snapshot().status
    };
    for launch_count in 1..=2 {
        launch(&mut engine);
        // The other lane's hit on beat 1 goes; neither of the lane's two hits does. The
        // Target's own `/opacity` frames are passed over.
        let quiet = Instant::now() + Duration::from_millis(1500);
        let mut sent = Vec::new();
        while let Ok(mut more) =
            receiver.wait_for_messages(1, quiet.saturating_duration_since(Instant::now()))
        {
            let (_, message) = more.remove(0);
            if message.addr != "/opacity" {
                sent.push(message.addr);
            }
        }
        assert_eq!(sent, ["/ok"], "the skipped hits send nothing");
        let status = warnings(&engine);
        assert_eq!(status.warning_count, launch_count, "{status:?}");
        assert_eq!(
            status.last_warning.as_deref(),
            Some("Clip 'Fade' skipped /event: no target.gone on this track")
        );
    }
}
