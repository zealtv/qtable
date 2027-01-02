//! Send Mode Off (decided 2027-01-01): the control holds a value, takes lanes, mappings and LFOs, and
//! a message reads it, but it sends nothing: not when moved, at Play or at Refresh. Each test moves the
//! control one way, shows that the value did move (`/go {surface.gain}` says it) and that nothing went
//! to the control's own address. Every destination is a UDP socket of the test's own on 127.0.0.1.
//! A controller's mapping is tested in `qtable-remote`.
use std::time::{Duration, Instant};

use qtable_engine::edit::{self, DefinitionEdit, ProjectEdit, SurfaceEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use rosc::OscType;

const LAYER: TrackId = TrackId(1);
const OTHER: TrackId = TrackId(2);
const DESK: TrackId = TrackId(201);
const SIDE: TrackId = TrackId(202);
const SURFACE: DeviceId = DeviceId(1);
const LIST: DeviceId = DeviceId(2);
const LFO: DeviceId = DeviceId(3);
/// Long enough for several output frames (30 Hz by default) to have gone.
const QUIET: Duration = Duration::from_millis(250);

fn parameter(name: &str, send_mode: SendMode) -> ParameterDef {
    ParameterDef {
        key: EntryKey(name.into()),
        name: name.into(),
        path: OscAddress::Relative(format!("/{name}")),
        fields: vec![FieldDef::new(FieldKey("v".into()), FieldType::Float, true)],
        send_mode,
        description: String::new(),
        source: None,
    }
}

/// A track routed to "Desk" at `port`, whose Surface has `gain` (0.25, on Off) and `tone` (0.5,
/// Continuous), and whose Triggers list writes 0.75 to `gain` (`up`) and says what it stands at (`say`);
/// an empty track; and an empty looped clip of four beats (one second) on the first.
fn set(port: u16) -> Project {
    let mut p = Project {
        tempo: Tempo::new(240.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        outputs: vec![Track::new_output(DESK, "Desk", "127.0.0.1", port)],
        ..Project::default()
    };
    let mut track = Track::new(LAYER, "Layer", 1);
    track.route = Route::single(DESK);
    track
        .first_surface_mut_or_insert(&mut p.definitions, || SURFACE)
        .into_definition()
        .parameters
        .extend([
            parameter("gain", SendMode::Off),
            parameter("tone", SendMode::Continuous),
        ]);
    let mut list = TriggersDevice::default();
    for (key, text) in [("up", "surface.gain = 0.75"), ("say", "/go {surface.gain}")] {
        list.entries
            .push(TriggerRow::parse(EntryKey(key.into()), key, text).unwrap());
    }
    track
        .devices
        .push(Device::new(LIST, DeviceKind::Triggers(list)));
    let clip = Clip::new(ClipId(7), "Clip", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    track.slots[0].clip = Some(clip);
    p.tracks.push(track);
    p.tracks.push(Track::new(OTHER, "Other", 1));
    p.seed_values();
    for change in [hand("gain", 0.25), hand("tone", 0.5)] {
        edit::apply(&mut p, change).unwrap();
    }
    p.validate().unwrap();
    p
}

fn target(key: &str) -> ParameterRef {
    ParameterRef {
        track: LAYER,
        device: DeviceRef::Chain(SURFACE),
        key: ParameterKey(key.into()),
    }
}

fn hand(entry: &str, value: f64) -> ProjectEdit {
    ProjectEdit::SetParameter {
        target: target(entry),
        values: vec![(FieldKey("v".into()), value)],
    }
}

/// `gain` from 0.25 up to 1 over the clip's first half, with a jump at its middle.
fn envelope() -> Lane {
    Lane::Envelope(AutomationEnvelope {
        target: ArgumentRef {
            device: DeviceRef::Chain(SURFACE),
            parameter: ParameterKey("gain".into()),
            field: FieldKey("v".into()),
        },
        region: None,
        points: [(0, 0.5), (960, 0.625), (960, 0.75), (1920, 1.0)]
            .map(|(time, value)| Breakpoint::new(BeatTime(time), value))
            .to_vec(),
    })
}

fn run(engine: &mut Engine, edit: ProjectEdit) {
    engine.execute(Command::Edit(edit)).unwrap();
}

fn to(engine: &mut Engine, mode: SendMode) {
    let key = EntryKey("gain".into());
    let mode = DefinitionEdit::SetParameterSendMode { key, mode };
    let edit = ProjectEdit::edit_definition_of(engine.project(), SURFACE, mode).unwrap();
    run(engine, edit);
}

fn fire(engine: &mut Engine, row: &str) {
    let (device, key) = (LIST, EntryKey(row.into()));
    let (track, event) = (LAYER, EventRef { device, key });
    engine.execute(Command::FireEvent { track, event }).unwrap();
}

fn launch(engine: &mut Engine) {
    let (track, slot) = (LAYER, 0);
    engine.execute(Command::LaunchClip { track, slot }).unwrap();
}

/// Every message for `time`, as address and its one number.
fn heard(receiver: &TestReceiver, time: Duration) -> Vec<(String, f32)> {
    let end = Instant::now() + time;
    let mut out = Vec::new();
    while let Ok(sent) =
        receiver.wait_for_messages(1, end.saturating_duration_since(Instant::now()))
    {
        out.extend(sent.into_iter().map(|(_, m)| match m.args[..] {
            [OscType::Float(value)] => (m.addr, value),
            ref other => panic!("{} sent {other:?}", m.addr),
        }));
    }
    out
}

/// Nothing at all goes out.
fn silent(receiver: &TestReceiver, after: &str) {
    assert_eq!(heard(receiver, QUIET), [], "{after}");
}

/// What a message that reads `gain` says, and that it is all that goes out.
fn said(engine: &mut Engine, receiver: &TestReceiver) -> f32 {
    fire(engine, "say");
    match &heard(receiver, QUIET)[..] {
        [(address, value)] if address == "/go" => *value,
        other => panic!("one /go: {other:?}"),
    }
}

#[test]
fn a_hand_moves_it_and_a_message_reads_it_and_it_sends_nothing() {
    let desk = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(set(desk.addr().port())).unwrap();
    run(&mut engine, hand("gain", 0.5));
    silent(&desk, "a hand, stopped");
    assert_eq!(said(&mut engine, &desk), 0.5);
    engine.execute(Command::Play).unwrap();
    // Play says every value the track has but this one.
    assert_eq!(heard(&desk, QUIET), [("/tone".to_owned(), 0.5)], "Play");
    run(&mut engine, hand("gain", 1.0));
    silent(&desk, "a hand, playing");
    assert_eq!(said(&mut engine, &desk), 1.0);
    engine.execute(Command::Undo).unwrap();
    silent(&desk, "an undo");
    assert_eq!(said(&mut engine, &desk), 0.5);
}

#[test]
fn a_setter_moves_it_and_it_sends_nothing() {
    let desk = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(set(desk.addr().port())).unwrap();
    fire(&mut engine, "up");
    silent(&desk, "a setter, stopped");
    assert_eq!(said(&mut engine, &desk), 0.75);
}

/// A follow action fires what its clip holds; the clip it launches writes the value and reads it in
/// one hit.
#[test]
fn a_clip_that_a_follow_action_launches_moves_it_and_it_sends_nothing() {
    let desk = TestReceiver::bind().unwrap();
    let mut p = set(desk.addr().port());
    p.scenes.push(Scene::new(SceneId(2), "Next"));
    for track in &mut p.tracks {
        track.slots.push(Slot::default());
    }
    let hit = |clip: &mut Clip, text: &str| {
        let key = MessageKey("m1".into());
        clip.lanes.push(Lane::Message(
            MessageLane::parse(key.clone(), text).unwrap(),
        ));
        clip.events.push(Event {
            position: BeatTime(0),
            definition: HitRef::Message(key),
            arguments: vec![],
            variables: Default::default(),
            chance: Default::default(),
        });
    };
    let mut next = Clip::new(ClipId(8), "Next", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    hit(&mut next, "surface.gain = 1\n/go {surface.gain}");
    p[LAYER].slots[1].clip = Some(next);
    let first = p[LAYER].slots[0].clip.as_mut().unwrap();
    hit(first, "surface.gain = 0.75\n/go {surface.gain}");
    first.follow_actions.actions = FollowActions {
        enabled: true,
        action_a: FollowAction::Next,
        ..FollowActions::default()
    };
    p.follow_actions_enabled = true;
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    let mut sent = heard(&desk, Duration::from_millis(1600));
    sent.retain(|m| m.0 != "/tone");
    assert_eq!(
        sent[..2],
        [("/go".to_owned(), 0.75), ("/go".to_owned(), 1.0)]
    );
    assert!(sent.iter().all(|m| m.0 == "/go"), "{sent:?}");
}

/// A launch sends an envelope's first value, its jumps leave on their own beat and its slopes on
/// frames: none of the three here, and the same clip sends all of them once the control is Continuous.
#[test]
fn a_launched_envelope_moves_it_and_it_sends_nothing() {
    let desk = TestReceiver::bind().unwrap();
    let mut p = set(desk.addr().port());
    p[LAYER].slots[0].clip.as_mut().unwrap().lanes = vec![envelope()];
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    let sent = heard(&desk, Duration::from_millis(700));
    assert_eq!(sent, [("/tone".to_owned(), 0.5)]);
    assert_eq!(said(&mut engine, &desk), 1.0, "the envelope's end");
    to(&mut engine, SendMode::Continuous);
    launch(&mut engine);
    let sent = heard(&desk, Duration::from_millis(700));
    assert!(sent.len() > 5, "{sent:?}");
    for value in [0.5, 0.75, 1.0] {
        assert!(sent.contains(&("/gain".to_owned(), value)), "{sent:?}");
    }
}

#[test]
fn an_lfo_moves_it_and_it_sends_nothing() {
    let desk = TestReceiver::bind().unwrap();
    let mut p = set(desk.addr().port());
    let gain = FieldRef {
        parameter: target("gain"),
        field: FieldKey("v".into()),
    };
    let mut row = ModulationRow::new(1, gain.clone(), DepthRange::default());
    row.depth = 0.25;
    let lfo = LfoDevice {
        sync: LfoSync::Set,
        rate: LfoRate::Quarter,
        rows: vec![row],
        ..LfoDevice::default()
    };
    p[LAYER]
        .devices
        .push(Device::new(LFO, DeviceKind::Lfo(lfo)));
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    engine.execute(Command::Play).unwrap();
    let mut stood = Vec::new();
    let end = Instant::now() + Duration::from_millis(600);
    while Instant::now() < end {
        stood.extend(engine.snapshot().modulated.get(&gain));
        std::thread::sleep(Duration::from_millis(10));
    }
    let far = |from: f64, to: f64| stood.iter().any(|v| (from..to).contains(v));
    assert!(far(0.0, 0.15) && far(0.35, 0.51), "it swings: {stood:?}");
    assert_eq!(heard(&desk, QUIET), [("/tone".to_owned(), 0.5)]);
}

#[test]
fn refresh_repeats_the_others_and_not_it() {
    let desk = TestReceiver::bind().unwrap();
    let mut p = set(desk.addr().port());
    let stage = &mut p.outputs[0].output.as_mut().unwrap().stage;
    (stage.refresh_on, stage.refresh) = (true, 0.1);
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    engine.execute(Command::Play).unwrap();
    run(&mut engine, hand("gain", 1.0));
    let sent = heard(&desk, Duration::from_millis(600));
    assert!(sent.len() > 2, "{sent:?}");
    assert!(sent.iter().all(|m| m.0 == "/tone"), "{sent:?}");
}

/// What brings a control in, or points it elsewhere, sends its value: this one's never.
#[test]
fn an_opened_route_and_a_new_address_or_receiver_send_nothing_of_it() {
    for playing in [false, true] {
        let (desk, moved) = (TestReceiver::bind().unwrap(), TestReceiver::bind().unwrap());
        let mut p = set(desk.addr().port());
        let side = Track::new_output(SIDE, "Side", "127.0.0.1", moved.addr().port());
        p.outputs.push(side);
        let mut engine = Engine::new(p).unwrap();
        if playing {
            engine.execute(Command::Play).unwrap();
        }
        let active = |strip, active| ProjectEdit::SetActive {
            strips: vec![strip],
            active,
        };
        let solo = |solo| ProjectEdit::SetSolo {
            strips: vec![OTHER],
            solo,
            exclusive: false,
        };
        let route = |route| ProjectEdit::SetTrackRoutes {
            routes: vec![(LAYER, route)],
        };
        let both = Route::Outputs(vec![DESK, SIDE]);
        let track = LAYER;
        let path = "/rig".into();
        let variable = SurfaceEdit::AddVariable {
            name: "box".into(),
            values: VariableValues::range(0, 3),
        };
        let edits = [
            active(LAYER, false),
            active(LAYER, true),
            active(DESK, false),
            active(DESK, true),
            solo(true),
            solo(false),
            route(Route::empty()),
            route(both),
            ProjectEdit::SetTrackPath { track, path },
            ProjectEdit::EditSurface {
                device: SURFACE,
                edit: variable,
            },
        ];
        for edit in edits {
            let what = format!("{edit:?}, playing: {playing}");
            run(&mut engine, edit);
            for receiver in [&desk, &moved] {
                let sent = heard(receiver, Duration::from_millis(100));
                assert!(
                    sent.iter().all(|m| m.0.ends_with("/tone")),
                    "{what}: {sent:?}"
                );
            }
        }
    }
}

/// A Delivery remembers what passed through it. What it remembers of a control that has gone to Off
/// isn't said again, by its button or by its repeats.
#[test]
fn a_delivery_says_nothing_again_for_it() {
    let desk = TestReceiver::bind().unwrap();
    let mut p = set(desk.addr().port());
    let delivery = DeliveryDevice {
        resend: true,
        sent: 4,
        gap_ms: 200.0,
        ..DeliveryDevice::default()
    };
    let device = DeviceId(9);
    p.main
        .devices
        .push(Device::new(device, DeviceKind::Delivery(delivery)));
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    to(&mut engine, SendMode::Continuous);
    run(&mut engine, hand("gain", 1.0));
    run(&mut engine, hand("tone", 1.0));
    let sent = heard(&desk, QUIET);
    assert!(sent.contains(&("/gain".to_owned(), 1.0)), "{sent:?}");
    to(&mut engine, SendMode::Off);
    // What had left before the edit was taken may still be on its way.
    heard(&desk, Duration::from_millis(50));
    engine.execute(Command::SendAll { device }).unwrap();
    let sent = heard(&desk, Duration::from_millis(600));
    assert!(sent.len() > 2, "tone's own go on: {sent:?}");
    assert!(sent.iter().all(|m| m.0 == "/tone"), "{sent:?}");
}

/// A value that waits out its track's delay when the control goes to Off isn't sent.
#[test]
fn a_value_waiting_for_its_delay_goes_with_the_control() {
    let desk = TestReceiver::bind().unwrap();
    let mut p = set(desk.addr().port());
    p[LAYER].delay_ms = 400.0;
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    to(&mut engine, SendMode::Continuous);
    heard(&desk, Duration::from_millis(600));
    run(&mut engine, hand("gain", 1.0));
    to(&mut engine, SendMode::Off);
    assert_eq!(heard(&desk, Duration::from_millis(700)), []);
}

/// Back from Off it is a control that has just come in: while playing it says where it stands, once.
#[test]
fn back_from_off_it_says_its_value_once_and_sends_as_ever() {
    let gain = |value| ("/gain".to_owned(), value);
    for send_at_play in [true, false] {
        let desk = TestReceiver::bind().unwrap();
        let mut p = set(desk.addr().port());
        let edit = SurfaceEdit::SetSendAtPlay(send_at_play);
        let device = SURFACE;
        edit::apply(&mut p, ProjectEdit::EditSurface { device, edit }).unwrap();
        let mut engine = Engine::new(p).unwrap();
        engine.execute(Command::Play).unwrap();
        run(&mut engine, hand("gain", 1.0));
        heard(&desk, QUIET);
        to(&mut engine, SendMode::Continuous);
        let wanted = if send_at_play {
            vec![gain(1.0)]
        } else {
            vec![]
        };
        assert_eq!(heard(&desk, QUIET), wanted, "Send at Play: {send_at_play}");
        run(&mut engine, hand("gain", 0.5));
        assert_eq!(heard(&desk, QUIET), [gain(0.5)]);
        to(&mut engine, SendMode::Off);
        silent(&desk, "Off again");
    }
}
