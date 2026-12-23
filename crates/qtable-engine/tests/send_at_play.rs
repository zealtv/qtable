//! Send at Play (decided 2026-12-23): a Control Surface with the switch off sends a value only
//! once something moves its control, so a receiver such as Live keeps its own settings. Play, a
//! track or an Output turned on, a Solo released, a new route, a new address and a new receiver
//! send nothing by themselves. A hand, a setter, an envelope and a hit send as ever, Every Frame
//! streams, and Refresh repeats only what the Surface has sent, to where it sent it. Every
//! destination here is a UDP socket of the test's own on 127.0.0.1.
use std::time::Duration;

use qtable_engine::edit::{self, DefinitionEdit, ProjectEdit, SurfaceEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use rosc::{OscMessage, OscType};

const LAYER: TrackId = TrackId(1);
const OTHER: TrackId = TrackId(2);
const DESK: TrackId = TrackId(201);
const SURFACE: DeviceId = DeviceId(1);
const LIST: DeviceId = DeviceId(2);
/// Long enough for several output frames (30 Hz by default) to have gone.
const QUIET: Duration = Duration::from_millis(250);

fn change(set: &mut Project, change: ProjectEdit) {
    edit::apply(set, change).unwrap();
}

fn run(engine: &mut Engine, edit: ProjectEdit) {
    engine.execute(Command::Edit(edit)).unwrap();
}

fn surface(edit: SurfaceEdit) -> ProjectEdit {
    let device = SURFACE;
    ProjectEdit::EditSurface { device, edit }
}

fn switch(on: bool) -> ProjectEdit {
    surface(SurfaceEdit::SetSendAtPlay(on))
}

fn parameter(name: &str) -> ParameterDef {
    ParameterDef {
        key: EntryKey(name.into()),
        name: name.into(),
        path: OscAddress::Relative(format!("/{name}")),
        fields: vec![FieldDef::new(FieldKey("v".into()), FieldType::Float, true)],
        send_mode: SendMode::Continuous,
        description: String::new(),
        source: None,
    }
}

/// A track routed to the Output "Desk" at `port`, whose Surface has the path `/{box}` (0 to 3)
/// and the parameters `gain` (0.25) and `tone` (0.5), and whose Triggers list has a row that writes 0.75
/// to `gain`; a second track with nothing on it; and a clip of four beats on the first. Send at Play
/// is off.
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
        .extend([parameter("gain"), parameter("tone")]);
    let mut list = TriggersDevice::default();
    list.entries
        .push(TriggerRow::parse(EntryKey("t1".into()), "Up", "surface.gain = 0.75").unwrap());
    let list = Device::new(LIST, DeviceKind::Triggers(list));
    track.devices.push(list);
    let clip = Clip::new(ClipId(7), "Clip", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    track.slots[0].clip = Some(clip);
    p.tracks.push(track);
    p.tracks.push(Track::new(OTHER, "Other", 1));
    p.seed_values();
    for edit in [
        surface(SurfaceEdit::AddVariable {
            name: "box".into(),
            values: VariableValues::range(0, 3),
        }),
        hand("gain", 0.25),
        hand("tone", 0.5),
        switch(false),
    ] {
        change(&mut p, edit);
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

fn to_box(value: f64) -> ProjectEdit {
    ProjectEdit::SetParameter {
        target: target(TARGET_PATH),
        values: vec![(FieldKey("box".into()), value)],
    }
}

fn active(strip: TrackId, active: bool) -> ProjectEdit {
    ProjectEdit::SetActive {
        strips: vec![strip],
        active,
    }
}

/// Fire the Triggers row that writes `gain`.
fn fire(engine: &mut Engine) {
    let event = EventRef {
        device: LIST,
        key: EntryKey("t1".into()),
    };
    let track = LAYER;
    engine.execute(Command::FireEvent { track, event }).unwrap();
}

fn silent(receiver: &TestReceiver, after: &str) {
    if let Ok(messages) = receiver.wait_for_messages(1, QUIET) {
        panic!("{after} sent {:?}", messages[0].1);
    }
}

fn is(address: &str, value: f32) -> (String, f32) {
    (address.to_owned(), value)
}

/// A message's address and its one Float.
fn level(message: OscMessage) -> (String, f32) {
    match message.args[..] {
        [OscType::Float(value)] => (message.addr, value),
        ref other => panic!("{} sent {other:?}", message.addr),
    }
}

/// Every message for `ms`, as address and first argument.
fn heard(receiver: &TestReceiver, ms: u64) -> Vec<(String, f32)> {
    let end = std::time::Instant::now() + Duration::from_millis(ms);
    let mut out = Vec::new();
    while let Ok(sent) =
        receiver.wait_for_messages(1, end.saturating_duration_since(std::time::Instant::now()))
    {
        out.extend(sent.into_iter().map(|(_, m)| level(m)));
    }
    out
}

/// The next `count` messages, by address, and then a quiet stretch.
fn next(receiver: &TestReceiver, count: usize, after: &str) -> Vec<(String, f32)> {
    let sent = receiver
        .wait_for_messages(count, Duration::from_secs(5))
        .unwrap_or_else(|error| panic!("{after}: {error:?}"));
    silent(receiver, &format!("{after}: more than {count}; it"));
    let mut sent: Vec<_> = sent.into_iter().map(|(_, m)| level(m)).collect();
    sent.sort_by(|a, b| a.0.cmp(&b.0));
    sent
}

#[test]
fn play_sends_nothing_until_the_switch_is_on_at_a_play() {
    let desk = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(set(desk.addr().port())).unwrap();
    engine.execute(Command::Play).unwrap();
    silent(&desk, "Play");
    // The control that moves sends, alone.
    run(&mut engine, hand("gain", 0.75));
    assert_eq!(next(&desk, 1, "a hand"), [is("/0/gain", 0.75)]);
    engine.execute(Command::Stop).unwrap();
    engine.execute(Command::Play).unwrap();
    silent(&desk, "Play, once a control had moved");

    // Turning it on sends nothing either; the next Play sends every value.
    run(&mut engine, switch(true));
    silent(&desk, "the switch turned on");
    engine.execute(Command::Stop).unwrap();
    engine.execute(Command::Play).unwrap();
    let every = [is("/0/gain", 0.75), is("/0/tone", 0.5)];
    assert_eq!(next(&desk, 2, "Play, switched on"), every);

    engine.execute(Command::Undo).unwrap();
    silent(&desk, "undoing the switch");
    engine.execute(Command::Stop).unwrap();
    engine.execute(Command::Play).unwrap();
    silent(&desk, "Play, the switch undone");
}

/// What brings a slot in, or points it elsewhere, for a Surface that sends by itself.
#[test]
fn an_opened_route_and_a_new_address_or_receiver_send_nothing() {
    for playing in [false, true] {
        let (desk, moved) = (TestReceiver::bind().unwrap(), TestReceiver::bind().unwrap());
        let mut engine = Engine::new(set(desk.addr().port())).unwrap();
        if playing {
            engine.execute(Command::Play).unwrap();
        }
        // Sent once, so a new address or receiver would have it to send again.
        run(&mut engine, hand("gain", 0.75));
        assert_eq!(next(&desk, 1, "a hand"), [is("/0/gain", 0.75)]);
        let solo = |solo| ProjectEdit::SetSolo {
            strips: vec![OTHER],
            solo,
            exclusive: false,
        };
        let route = |route| ProjectEdit::SetTrackRoutes {
            routes: vec![(LAYER, route)],
        };
        let path = ProjectEdit::SetTrackPath {
            track: LAYER,
            path: "/rig".into(),
        };
        for (what, edits) in [
            ("the track", vec![active(LAYER, false), active(LAYER, true)]),
            ("the Output", vec![active(DESK, false), active(DESK, true)]),
            ("Solo", vec![solo(true), solo(false)]),
            (
                "the route",
                vec![route(Route::empty()), route(Route::single(DESK))],
            ),
            ("the path", vec![path]),
        ] {
            for edit in edits {
                run(&mut engine, edit);
                silent(&desk, &format!("{what} (playing: {playing})"));
            }
        }
        let mut destination = engine.project().outputs[0].output.clone();
        destination.as_mut().unwrap().destination.port = moved.addr().port();
        let output = DESK;
        let to = ProjectEdit::SetDestination {
            output,
            destination,
        };
        run(&mut engine, to);
        silent(&moved, "a new port");
        run(&mut engine, hand("tone", 0.125));
        assert_eq!(next(&moved, 1, "a hand"), [is("/rig/0/tone", 0.125)]);
        silent(&desk, "a new port");
    }
}

/// A setter wrote `gain`, so what stands there differs from what the set stores. Turning the
/// track on is still no move of it.
#[test]
fn a_track_turned_on_sends_nothing_that_a_setter_had_written() {
    let desk = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(set(desk.addr().port())).unwrap();
    engine.execute(Command::Play).unwrap();
    fire(&mut engine);
    assert_eq!(next(&desk, 1, "a setter"), [is("/0/gain", 0.75)]);
    run(&mut engine, active(LAYER, false));
    run(&mut engine, active(LAYER, true));
    silent(&desk, "the track turned on");
    run(&mut engine, hand("tone", 0.125));
    assert_eq!(next(&desk, 1, "a hand"), [is("/0/tone", 0.125)]);
}

/// An envelope moves its control even where its first value is the one that stood there.
#[test]
fn a_launched_envelope_sends_from_its_start() {
    let desk = TestReceiver::bind().unwrap();
    let mut p = set(desk.addr().port());
    let clip = p[LAYER].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        target: ArgumentRef {
            device: DeviceRef::Chain(SURFACE),
            parameter: ParameterKey("gain".into()),
            field: FieldKey("v".into()),
        },
        region: None,
        points: [(0, 0.25), (1920, 0.25), (1920, 1.0)]
            .map(|(time, value)| Breakpoint {
                time: BeatTime(time),
                value,
                curve: 0.0,
            })
            .to_vec(),
    }));
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    let (track, slot) = (LAYER, 0);
    engine.execute(Command::LaunchClip { track, slot }).unwrap();
    let sent = heard(&desk, 700);
    assert_eq!(sent, [is("/0/gain", 0.25), is("/0/gain", 1.0)]);
}

#[test]
fn every_frame_still_streams_while_playing() {
    let desk = TestReceiver::bind().unwrap();
    let mut p = set(desk.addr().port());
    let mode = DefinitionEdit::SetParameterSendMode {
        key: EntryKey("gain".into()),
        mode: SendMode::EveryFrame,
    };
    let edit = ProjectEdit::edit_definition_of(&p, SURFACE, mode).unwrap();
    change(&mut p, edit);
    let mut engine = Engine::new(p).unwrap();
    silent(&desk, "stopped");
    engine.execute(Command::Play).unwrap();
    let sent = heard(&desk, 400);
    assert!(sent.len() > 5, "{sent:?}");
    assert!(sent.iter().all(|m| *m == is("/0/gain", 0.25)), "{sent:?}");
}

#[test]
fn refresh_repeats_only_what_was_sent_to_where_it_was_sent() {
    let desk = TestReceiver::bind().unwrap();
    let mut p = set(desk.addr().port());
    let stage = &mut p.outputs[0].output.as_mut().unwrap().stage;
    (stage.refresh_on, stage.refresh) = (true, 0.2);
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    engine.execute(Command::Play).unwrap();
    assert_eq!(heard(&desk, 600), [], "nothing has moved");
    let only = |sent: Vec<(String, f32)>, what: &str, wanted: (String, f32)| {
        assert!(sent.len() >= 2, "{what}: {sent:?}");
        assert!(sent.iter().all(|m| *m == wanted), "{what}: {sent:?}");
    };
    run(&mut engine, hand("gain", 0.75));
    only(heard(&desk, 700), "moved", is("/0/gain", 0.75));
    // Another box holds a value of its own, which a repeat would reset.
    run(&mut engine, to_box(2.0));
    // One repeat may have been on its way.
    heard(&desk, 100);
    assert_eq!(heard(&desk, 600), [], "another box");
    run(&mut engine, to_box(0.0));
    only(heard(&desk, 700), "the same box", is("/0/gain", 0.75));
    let path = "/rig".into();
    let track = LAYER;
    run(&mut engine, ProjectEdit::SetTrackPath { track, path });
    heard(&desk, 100);
    assert_eq!(heard(&desk, 600), [], "another address");
}

/// The first value an envelope or a setter sends is forced out off the frame grid; Refresh
/// repeats it as any other.
#[test]
fn refresh_repeats_what_a_setter_sent() {
    let desk = TestReceiver::bind().unwrap();
    let mut p = set(desk.addr().port());
    let stage = &mut p.outputs[0].output.as_mut().unwrap().stage;
    (stage.refresh_on, stage.refresh) = (true, 0.2);
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    engine.execute(Command::Play).unwrap();
    fire(&mut engine);
    let sent = heard(&desk, 700);
    assert!(sent.len() >= 3, "{sent:?}");
    assert!(sent.iter().all(|m| *m == is("/0/gain", 0.75)), "{sent:?}");
}

/// The switch is the Surface's own: another Surface on the same definition keeps its own, and
/// a copy takes it along.
#[test]
fn the_switch_belongs_to_the_surface_and_not_the_definition() {
    let mut p = set(9);
    let definition = p.surface_view(SURFACE).unwrap().instance.definition;
    let place = ProjectEdit::PlaceSurfaces {
        definitions: vec![],
        surfaces: vec![edit::NewSurface {
            track: OTHER,
            definition: edit::PlacedDefinition::Existing(definition),
            path: Path::default(),
            at: None,
        }],
    };
    change(&mut p, place);
    let twin = p[OTHER].devices[0].id;
    let on = |p: &Project, id| p.surface_view(id).unwrap().instance.send_at_play;
    assert!(!on(&p, SURFACE));
    assert!(on(&p, twin), "a new Surface sends at Play");
    let copy = ProjectEdit::DuplicateDevices {
        devices: vec![SURFACE],
    };
    change(&mut p, copy);
    let copy = p[LAYER]
        .devices
        .iter()
        .find(|d| d.id != SURFACE && d.surface().is_some())
        .unwrap()
        .id;
    assert!(!on(&p, copy));
    change(&mut p, switch(true));
    assert!(on(&p, SURFACE) && !on(&p, copy));
    // Not a Surface, so refused.
    let device = LIST;
    let edit = SurfaceEdit::SetSendAtPlay(true);
    assert!(edit::apply(&mut p, ProjectEdit::EditSurface { device, edit }).is_err());
}
