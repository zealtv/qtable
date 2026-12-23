//! Setter lines in a playing engine: `surface.cue += 1` in a message lane or a Triggers row writes
//! its track's Surface at each hit, and what it writes is played and never becomes part of the set.
use qtable_engine::edit::{self, LaneEdit, ProjectEdit, SurfaceEdit, TriggersEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::file;
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use rosc::OscType;
use std::time::{Duration, Instant};

const LAYER: TrackId = TrackId(1);
const OUT: TrackId = TrackId(201);
const SURFACE: DeviceId = DeviceId(1);
const LIST: DeviceId = DeviceId(2);

/// A track whose Surface has `cue` (a Float from 0 to 100, holding 10) and the path variable
/// `box` (0 to 3), whose Triggers list has the row `row`, and whose looped clip of one beat (250 ms)
/// hits the lane `lane` on its start.
fn project(port: u16, lane: &str, row: &str) -> Project {
    let mut p = Project {
        tempo: Tempo::new(240.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        outputs: vec![Track::new_output(OUT, "Out", "127.0.0.1", port)],
        ..Project::default()
    };
    let mut track = Track::new(LAYER, "Layer", 1);
    track.route = Route::single(OUT);
    let mut field = FieldDef::new(FieldKey("v".into()), FieldType::Float, true);
    field.range = Some([0.0, 100.0]);
    track
        .first_surface_mut_or_insert(&mut p.definitions, || SURFACE)
        .into_definition()
        .parameters
        .push(ParameterDef {
            key: EntryKey("cue".into()),
            name: String::new(),
            path: OscAddress::Relative("/cue".into()),
            description: String::new(),
            fields: vec![field],
            send_mode: SendMode::Continuous,
            source: None,
        });
    let mut list = TriggersDevice::default();
    list.entries
        .push(TriggerRow::parse(EntryKey("t1".into()), "Go", row).unwrap());
    let list = Device::new(LIST, DeviceKind::Triggers(list));
    track.devices.push(list);
    let mut clip = Clip::new(ClipId(7), "Count", BeatTime(960), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.lanes.push(Lane::Message(
        MessageLane::parse(MessageKey("m1".into()), lane).unwrap(),
    ));
    clip.events.push(Event {
        position: BeatTime(0),
        definition: HitRef::Message(MessageKey("m1".into())),
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    });
    track.slots[0].clip = Some(clip);
    p.tracks.push(track);
    p.seed_values();
    let edit = SurfaceEdit::AddVariable {
        name: "box".into(),
        values: VariableValues::parse("0..3").unwrap(),
    };
    apply(
        &mut p,
        ProjectEdit::EditSurface {
            device: SURFACE,
            edit,
        },
    )
    .unwrap();
    apply(&mut p, hand(10.0)).unwrap();
    p.validate().unwrap();
    p
}

fn apply(p: &mut Project, edit: ProjectEdit) -> Result<(), String> {
    edit::apply(p, edit).map(|_| ()).map_err(|error| error.0)
}

fn cue() -> FieldRef {
    FieldRef {
        parameter: ParameterRef {
            track: LAYER,
            device: DeviceRef::Chain(SURFACE),
            key: ParameterKey("cue".into()),
        },
        field: FieldKey("v".into()),
    }
}

fn hand(value: f64) -> ProjectEdit {
    ProjectEdit::SetParameter {
        target: cue().parameter,
        values: vec![(cue().field, value)],
    }
}

fn typed(text: &str) -> ProjectEdit {
    ProjectEdit::EditLane {
        track: LAYER,
        slot: 0,
        edit: LaneEdit::SetMessage {
            lane: MessageKey("m1".into()),
            text: text.into(),
        },
    }
}

fn launch(engine: &mut Engine) {
    let slot = Command::LaunchClip {
        track: LAYER,
        slot: 0,
    };
    engine.execute(slot).unwrap();
}

fn fire(engine: &mut Engine) {
    let event = EventRef {
        device: LIST,
        key: EntryKey("t1".into()),
    };
    let fire = Command::FireEvent {
        track: LAYER,
        event,
    };
    engine.execute(fire).unwrap();
}

/// Wait until the value in force for `cue` is one `wanted` takes.
fn stands(engine: &Engine, wanted: impl Fn(f64) -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let value = engine.value_in_force(&cue()).unwrap();
        if wanted(value) {
            return;
        }
        assert!(Instant::now() < end, "still {value}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The first argument of the next `count` messages at `address`, the others passed over.
fn next(receiver: &TestReceiver, address: &str, count: usize) -> Vec<f32> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut values = Vec::new();
    while values.len() < count {
        let left = deadline.saturating_duration_since(Instant::now());
        let (_, message) = receiver
            .wait_for_messages(1, left)
            .unwrap_or_else(|e| panic!("{e} after {values:?}"))
            .remove(0);
        if message.addr == address {
            values.push(match message.args[0] {
                OscType::Float(value) => value,
                OscType::Int(value) => value as f32,
                ref other => panic!("a number: {other:?}"),
            });
        }
    }
    values
}

const COUNT: &str = "surface.cue += 1\n/go {surface.cue}";

#[test]
fn a_message_sends_what_the_setter_above_it_wrote_on_its_own_beat() {
    let receiver = TestReceiver::bind().unwrap();
    let port = receiver.addr().port();
    let mut engine = Engine::new(project(port, COUNT, "/row")).unwrap();
    launch(&mut engine);
    assert_eq!(next(&receiver, "/go", 4), [11.0, 12.0, 13.0, 14.0]);
}

#[test]
fn a_written_control_sends_its_own_message() {
    let receiver = TestReceiver::bind().unwrap();
    let p = project(receiver.addr().port(), "surface.cue += 1", "/row");
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    let sent = next(&receiver, "/0/cue", 4);
    let from = sent.iter().position(|value| *value == 11.0);
    assert!(from.is_some_and(|from| from <= 1), "{sent:?}");
    assert!(
        sent.windows(2).all(|pair| pair[1] == pair[0] + 1.0),
        "{sent:?}"
    );
}

#[test]
fn a_write_is_no_edit_of_the_set() {
    let receiver = TestReceiver::bind().unwrap();
    let p = project(receiver.addr().port(), COUNT, "/row");
    let mut engine = Engine::new(p.clone()).unwrap();
    launch(&mut engine);
    next(&receiver, "/go", 3);
    stands(&engine, |value| value >= 13.0);
    assert_eq!(*engine.project(), p, "the set still holds 10");
    assert!(!engine.can_undo());
    let path = std::env::temp_dir().join(format!("qtable-setter-{}.ron", std::process::id()));
    file::save(&path, engine.project()).unwrap();
    let opened = file::load(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(opened, p, "setter lines and stored values, as they were");
}

#[test]
fn a_write_stands_through_another_edit_and_a_hand_takes_it_back() {
    let receiver = TestReceiver::bind().unwrap();
    let p = project(receiver.addr().port(), "/idle", COUNT);
    let mut engine = Engine::new(p).unwrap();
    fire(&mut engine);
    fire(&mut engine);
    assert_eq!(next(&receiver, "/go", 2), [11.0, 12.0]);
    let rename = ProjectEdit::RenameClip {
        track: LAYER,
        slot: 0,
        name: "Renamed".into(),
    };
    engine.execute(Command::Edit(rename)).unwrap();
    fire(&mut engine);
    assert_eq!(next(&receiver, "/go", 1), [13.0]);
    // A hand puts it back to the value the set stores.
    engine.execute(Command::Edit(hand(10.0))).unwrap();
    fire(&mut engine);
    assert_eq!(next(&receiver, "/go", 1), [11.0]);
}

#[test]
fn a_setter_typed_into_a_playing_lane_writes_from_there_on() {
    let receiver = TestReceiver::bind().unwrap();
    let p = project(receiver.addr().port(), "/go {surface.cue}", "/row");
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(next(&receiver, "/go", 2), [10.0, 10.0]);
    engine.execute(Command::Edit(typed(COUNT))).unwrap();
    let all = next(&receiver, "/go", 4);
    // One hit may have gone before the edit was taken.
    let sent: Vec<_> = all.iter().copied().skip_while(|v| *v == 10.0).collect();
    assert!(sent.len() >= 3, "{all:?}");
    assert_eq!(sent[..3], [11.0, 12.0, 13.0], "{all:?}");
}

#[test]
fn an_envelope_lets_go_of_a_written_control_until_it_is_re_enabled() {
    let receiver = TestReceiver::bind().unwrap();
    let mut p = project(receiver.addr().port(), "/idle", "surface.cue = 80");
    let flat = |time| Breakpoint {
        time: BeatTime(time),
        value: 40.0,
        curve: 0.0,
    };
    let clip = p[LAYER].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        region: None,
        target: ArgumentRef {
            device: DeviceRef::Chain(SURFACE),
            parameter: cue().parameter.key,
            field: cue().field,
        },
        points: vec![flat(0), flat(960)],
    }));
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    stands(&engine, |value| value == 40.0);
    fire(&mut engine);
    stands(&engine, |value| value == 80.0);
    // Past a loop of the clip, still.
    std::thread::sleep(Duration::from_millis(400));
    stands(&engine, |value| value == 80.0);
    let back = Command::ReEnableAutomation { field: Some(cue()) };
    engine.execute(back).unwrap();
    stands(&engine, |value| value == 40.0);
}

#[test]
fn a_setter_with_no_value_says_so_once_per_launch() {
    let receiver = TestReceiver::bind().unwrap();
    let lane = "surface.gone = 1\n/go 1";
    let mut engine = Engine::new(project(receiver.addr().port(), lane, "/row")).unwrap();
    for launches in 1..=2 {
        launch(&mut engine);
        next(&receiver, "/go", 3);
        engine.poll_events();
        let status = engine.snapshot().status;
        assert_eq!(status.warning_count, launches, "{status:?}");
        let warning = status.last_warning.unwrap();
        assert_eq!(
            warning,
            "Clip 'Count' skipped line 1 surface.gone = 1: no surface.gone on this track"
        );
    }
}

#[test]
fn a_typed_setter_is_checked_against_its_track() {
    let p = project(9000, COUNT, "/row");
    for (text, says) in [
        ("/a\nsurface.gone = 1", "Line 2: "),
        ("/a\nsurface.cue = surface.gone", "Line 2: "),
        ("surface.cue = loud", "surface.cue takes a number"),
        ("/a\nhit.n = 1", "Line 2: hit.n can't be set"),
        ("set.tempo = 120", "set.tempo can't be set"),
    ] {
        for edit in [typed(text), row(text)] {
            let mut edited = p.clone();
            let refused = apply(&mut edited, edit).expect_err(text);
            assert!(refused.contains(says), "{text}: {refused}");
            assert_eq!(edited, p);
        }
    }
    let good = "-- next\nsurface.cue = path.box * 2\npath.box += 1";
    for edit in [typed(good), row(good)] {
        apply(&mut p.clone(), edit).unwrap();
    }
}

fn row(text: &str) -> ProjectEdit {
    ProjectEdit::EditTriggers {
        device: LIST,
        edit: TriggersEdit::Change {
            row: EntryKey("t1".into()),
            text: text.into(),
        },
    }
}

/// A setter stranded by a later edit stays as typed, and its lane can still be retyped round it.
#[test]
fn a_stranded_setter_may_stay_but_a_new_one_may_not() {
    let mut p = project(9000, "surface.gone = 1\n/a 1", "/row");
    apply(&mut p, typed("surface.gone = 1\n/a 2")).unwrap();
    let refused = apply(&mut p, typed("surface.gone = 1\nsurface.lost = 1")).unwrap_err();
    assert!(refused.starts_with("Line 2: "), "{refused}");
}

/// An Enum `blend` with these options, beside the path variable `side`, left or right.
fn choices(lane: &str, row: &str, options: &[&str]) -> Project {
    let mut p = project(9000, lane, row);
    let option = |name: &&str| EnumOption {
        label: (*name).into(),
        value: OscArgument::String((*name).into()),
    };
    let mut field = FieldDef::new(FieldKey("v".into()), FieldType::String, true);
    field.control = Control::Enum;
    field.options = options.iter().map(option).collect();
    field.default = field.options[0].value.clone();
    let definition = p[LAYER].devices[0].definition_id().unwrap();
    let mut blend = p.definitions.get(definition).unwrap().parameters[0].clone();
    blend.key = EntryKey("blend".into());
    blend.path = OscAddress::Relative("/blend".into());
    blend.fields = vec![field];
    p.definitions
        .get_mut(definition)
        .unwrap()
        .parameters
        .push(blend);
    p.seed_values();
    let edit = SurfaceEdit::AddVariable {
        name: "side".into(),
        values: VariableValues::parse("left, right").unwrap(),
    };
    let device = SURFACE;
    apply(&mut p, ProjectEdit::EditSurface { device, edit }).unwrap();
    p.validate().unwrap();
    p
}

#[test]
fn a_typed_option_that_is_not_there_is_refused_with_those_that_are() {
    let p = choices("/a", "/row", &["normal", "screen", "1/4"]);
    let blend = r#"normal, screen, "1/4""#;
    for (text, says) in [
        (
            "surface.blend = scren",
            format!("surface.blend has no option scren: {blend}"),
        ),
        (
            r#"surface.blend = "1/3""#,
            format!(r#"surface.blend has no option "1/3": {blend}"#),
        ),
        (
            "/a\npath.side = up",
            "Line 2: path.side has no option up: left, right".to_owned(),
        ),
        // The Surface comes first: with none of that name there is no list to look in.
        (
            r#"surface("Gone").blend = scren"#,
            "no Surface 'Gone' on this track: ".to_owned(),
        ),
    ] {
        for edit in [typed(text), row(text)] {
            let mut edited = p.clone();
            let refused = apply(&mut edited, edit).expect_err(text);
            assert!(refused.contains(&says), "{text}: {refused}");
            assert_eq!(edited, p);
        }
    }
    // Options that are there, and a value worked out at the hit, which only a hit can judge.
    for text in [
        "surface.blend = screen",
        r#"surface.blend = "1/4""#,
        "path.side = right",
        "surface.blend = pick(scren, normal)",
    ] {
        for edit in [typed(text), row(text)] {
            apply(&mut p.clone(), edit).unwrap_or_else(|why| panic!("{text}: {why}"));
        }
    }
    // A list too long for the status bar is left out.
    let names: Vec<String> = (0..64).map(|n| format!("option_{n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let refused = apply(
        &mut choices("/a", "/row", &names),
        typed("surface.blend = scren"),
    );
    let refused = refused.unwrap_err();
    assert!(refused.ends_with("has no option scren"), "{refused}");
}

/// A set that holds a setter whose option isn't there opens, plays and can be retyped round it.
#[test]
fn a_saved_setter_whose_option_is_not_there_stays() {
    let text = "surface.blend = scren\n/a 1";
    let p = choices(text, text, &["normal", "screen"]);
    let path = std::env::temp_dir().join(format!("qtable-no-option-{}.ron", std::process::id()));
    file::save(&path, &p).unwrap();
    let opened = file::load(&path);
    std::fs::remove_file(&path).unwrap();
    let mut opened = opened.unwrap();
    assert_eq!(opened, p);
    // The option is no parameter the track lacks, so neither the opening nor an edit counts it.
    assert_eq!(opened.dangling_messages(), 0);
    for edit in [typed, row] {
        let kept = edit("surface.blend = scren\n/a 2");
        let report = edit::apply(&mut opened, kept).unwrap();
        assert_eq!(report.still_dangling, 0);
        let refused = apply(&mut opened, edit("surface.blend = scren\npath.side = up"));
        let refused = refused.unwrap_err();
        assert!(refused.starts_with("Line 2: path.side has no"), "{refused}");
    }

    let mut engine = Engine::new(opened).unwrap();
    launch(&mut engine);
    let deadline = Instant::now() + Duration::from_secs(5);
    let warning = loop {
        engine.poll_events();
        if let Some(warning) = engine.snapshot().status.last_warning {
            break warning;
        }
        assert!(Instant::now() < deadline, "no warning");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(
        warning,
        "Clip 'Count' skipped line 1 surface.blend = scren: surface.blend has no option scren"
    );
}

#[test]
fn renaming_a_path_variable_rewrites_the_setters_that_name_it() {
    // Each read keeps the word it was typed with.
    let text = "path.box = path.box + 1\nvar.box += var.box\n/{path.box}/{var.box}/on";
    let mut p = project(9000, text, text);
    let surface = p.surface_view(SURFACE).unwrap();
    let edit = SurfaceEdit::RenameVariable {
        variable: surface.variables()[0].key.clone(),
        name: "tile".into(),
    };
    apply(
        &mut p,
        ProjectEdit::EditSurface {
            device: SURFACE,
            edit,
        },
    )
    .unwrap();
    let renamed = "path.tile = path.tile + 1\nvar.tile += var.tile\n/{path.tile}/{var.tile}/on";
    let clip = p[LAYER].slots[0].clip.as_ref().unwrap();
    assert_eq!(clip.lanes[0].message().unwrap().text(), renamed);
    let list = p[LAYER].devices.iter().find_map(Device::triggers).unwrap();
    assert_eq!(list.entries[0].text(), renamed);
}

/// A setter that can write nothing flags its lane and its row, as a message that can send nothing does.
#[test]
fn a_stranded_setter_flags_its_lane_and_its_row() {
    for (text, count) in [
        ("surface.cue = 1", 0),
        ("surface.gone = 1", 2),
        ("/a 1\nsurface.cue = surface.gone", 2),
        ("surface.cue = loud", 2),
        ("path.gone += 1", 2),
    ] {
        let p = project(9000, text, text);
        assert_eq!(p.dangling_messages(), count, "{text}");
    }
    // The parameter's removal strands what wrote it, and the edit says how many.
    let mut p = project(9000, "surface.cue += 1", "surface.cue += 1");
    let definition = p[LAYER].devices[0].definition_id().unwrap();
    let remove = ProjectEdit::EditDefinition {
        definition,
        edit: edit::DefinitionEdit::RemoveEntries {
            keys: vec![EntryKey("cue".into())],
        },
    };
    let report = edit::apply(&mut p, remove).unwrap();
    assert_eq!(report.stranded_messages, 2);
}

/// Typing a setter for a control the clip's own envelope drives is taken, and the report names the
/// control once, as typed.
#[test]
fn a_typed_setter_reports_the_envelope_it_overrides() {
    let mut p = project(9000, "/a 1", "/row");
    let clip = p[LAYER].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        region: None,
        target: ArgumentRef {
            device: DeviceRef::Chain(SURFACE),
            parameter: cue().parameter.key,
            field: cue().field,
        },
        points: vec![Breakpoint {
            time: BeatTime(0),
            value: 40.0,
            curve: 0.0,
        }],
    }));
    let reported =
        |p: &mut Project, edit: ProjectEdit| edit::apply(p, edit).unwrap().overridden_envelopes;
    let twice = "target.cue += 1\npath.box = 1\ntarget.cue *= 2";
    assert_eq!(reported(&mut p, typed(twice)), ["target.cue"]);
    let add = |text: &str| ProjectEdit::EditLane {
        track: LAYER,
        slot: 0,
        edit: LaneEdit::AddMessage(text.into()),
    };
    assert_eq!(reported(&mut p, add("surface.cue = 1")), ["surface.cue"]);
    // One that reads the control, or sets another, overrides nothing. A row has no clip.
    let none: [&str; 0] = [];
    assert_eq!(reported(&mut p, typed("path.box = surface.cue")), none);
    assert_eq!(reported(&mut p, row("surface.cue = 1")), none);
}

/// What a read gives at any control number, its stored value among them.
#[test]
fn a_read_gives_its_value_at_a_control_number() {
    let p = project(9000, COUNT, "/row");
    let track = p.track(LAYER).unwrap();
    let read = |text: &str| {
        let expression = Expression::parse(text, Place::Argument).unwrap();
        let reference = expression.reference().unwrap().clone();
        track.resolve_read(&p.definitions, &reference).unwrap()
    };
    let cue = read("surface.cue");
    assert_eq!(cue.stored().value, Some(OscArgument::Float(10.0)));
    assert_eq!(cue.at(12.5).value, Some(OscArgument::Float(12.5)));
    assert_eq!(cue.at(500.0).value, Some(OscArgument::Float(100.0)));
    let tile = read("path.box");
    assert_eq!(tile.stored().value, Some(OscArgument::Int(0)));
    assert_eq!(tile.at(2.2).value, Some(OscArgument::Int(2)));
}

/// A clip's lines run once and in order: each output, on time or 100 ms late or early, hears what each
/// message read as its line ran.
#[test]
fn a_clips_lines_send_in_order_what_each_read_on_every_output() {
    let [now, late, early] = [(); 3].map(|()| TestReceiver::bind().unwrap());
    let block = "/from {surface.cue} {path.box}\nsurface.cue += 1\npath.box += 1\n\
                 surface.cue += 1\n/to/{path.box} {surface.cue / 2}";
    let mut p = project(now.addr().port(), block, "/row");
    for (id, delay_ms, receiver) in [(900, 100.0, &late), (901, -100.0, &early)] {
        let mut output = p.outputs[0].clone();
        output.id = TrackId(id);
        output.delay_ms = delay_ms;
        output.destination_mut().unwrap().port = receiver.addr().port();
        p.outputs.push(output);
    }
    p[LAYER].route = Route::Outputs(p.outputs.iter().map(|output| output.id).collect());
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    let heard = |receiver: &TestReceiver| {
        let mut heard = Vec::new();
        while heard.len() < 6 {
            let (_, message) = receiver
                .wait_for_messages(1, Duration::from_secs(5))
                .unwrap()
                .remove(0);
            if message.addr == "/from" || message.addr.starts_with("/to/") {
                heard.push((message.addr, message.args));
            }
        }
        heard
    };
    let from = |cue, tile| {
        (
            "/from".to_string(),
            vec![OscType::Float(cue), OscType::Int(tile)],
        )
    };
    let to = |tile: i32, half| (format!("/to/{tile}"), vec![OscType::Float(half)]);
    let expected = [
        from(10.0, 0),
        to(1, 6.0),
        from(12.0, 1),
        to(2, 7.0),
        from(14.0, 2),
        to(3, 8.0),
    ];
    assert_eq!(heard(&now), expected);
    assert_eq!(heard(&late), expected);
    assert_eq!(heard(&early), expected);
}

/// The example set: every output names only this computer, nothing in it is flagged, and each scene
/// sends what its notes say.
#[test]
fn the_surfaces_example_plays_its_seven_scenes() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/surfaces.qtable");
    let shipped = file::load(&path).unwrap();
    shipped.validate().unwrap();
    assert_eq!(shipped.dangling_messages(), 0);

    let play = |scene: usize| {
        let mut p = shipped.clone();
        let mut receivers = Vec::new();
        for output in &mut p.outputs {
            let receiver = TestReceiver::bind().unwrap();
            let destination = output.destination_mut().unwrap();
            assert_eq!(destination.host, "127.0.0.1");
            destination.port = receiver.addr().port();
            receivers.push(receiver);
        }
        let id = p.scenes[scene].id;
        let mut engine = Engine::new(p).unwrap();
        engine.execute(Command::LaunchScene { scene: id }).unwrap();
        (engine, receivers)
    };
    assert_eq!(shipped.scenes.len(), 7);
    std::thread::scope(|scope| {
        // The first track's hits go to all three outputs, with the same numbers on each.
        scope.spawn(|| {
            let (_engine, receivers) = play(0);
            assert_eq!(receivers.len(), 3);
            for receiver in &receivers {
                assert_eq!(next(receiver, "/new", 2), [1.0, 2.0]);
            }
        });
        // The others: what the first hits send at the address that shows the scene's point.
        for (scene, address, sends) in [
            (1, "/below", vec![1.0, 2.0]),
            (3, "/box/now", vec![0.0, 1.0, 2.0]),
            (4, "/row/hit", vec![0.0, 0.0]),
            (5, "/wave", vec![0.0, 1.0, 0.0]),
            (6, "/mix", vec![0.25, 0.75]),
        ] {
            let play = &play;
            scope.spawn(move || {
                let (_engine, receivers) = play(scene);
                let got = next(&receivers[0], address, sends.len());
                let near = got.iter().zip(&sends).all(|(a, b)| (a - b).abs() < 1e-3);
                assert!(near, "scene {scene}: {got:?}");
            });
        }
        // The ramp climbs past the 0.2 the setter then puts it at.
        scope.spawn(|| {
            let (_engine, receivers) = play(2);
            let end = Instant::now() + Duration::from_secs(5);
            while next(&receivers[0], "/gain", 1)[0] < 0.4 {
                assert!(Instant::now() < end, "the ramp climbs");
            }
            while next(&receivers[0], "/gain", 1)[0] != 0.2 {
                assert!(Instant::now() < end, "the setter takes it");
            }
        });
    });
}

/// The control's own message goes ahead of the lines of the hit that wrote it, those above the
/// setter too, at every hit on an output that sends on time and on one that sends late (decided
/// 2026-12-22). Only order is judged, so a busy machine changes nothing.
#[test]
fn a_written_controls_message_goes_before_its_hits_lines_on_every_output() {
    let receivers = [TestReceiver::bind().unwrap(), TestReceiver::bind().unwrap()];
    let block = "/old {surface.cue}\nsurface.cue += 1\n/new {surface.cue}";
    let mut p = project(receivers[0].addr().port(), block, "/go 1");
    let late = TrackId(202);
    let port = receivers[1].addr().port();
    p.outputs
        .push(Track::new_output(late, "Late", "127.0.0.1", port));
    p.outputs[1].delay_ms = 40.0;
    p.tracks[0].route = Route::Outputs(vec![OUT, late]);
    apply(&mut p, hand(0.0)).unwrap();
    // A hit every 15.6 ms.
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    let first = clip.events.pop().unwrap();
    clip.events = (0..16)
        .map(|hit| Event {
            position: BeatTime(hit * 60),
            ..first.clone()
        })
        .collect();
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    for (receiver, output) in receivers.iter().zip(["on time", "late"]) {
        let hits = 60;
        let end = Instant::now() + Duration::from_secs(10);
        let mut lines = Vec::new();
        while lines.len() < hits * 3 {
            assert!(Instant::now() < end, "{output}: {lines:?}");
            let arrived = receiver
                .wait_for_messages(1, Duration::from_secs(1))
                .unwrap_or_default();
            for (_, message) in arrived {
                let [OscType::Float(value)] = message.args[..] else {
                    panic!("{message:?}")
                };
                // The Surface's own Path is its box, 0. What Play sends again is Cue as it stood.
                let address = message.addr.trim_start_matches("/0");
                if address != "/cue" || value > 0.0 {
                    lines.push(format!("{address} {value}"));
                }
            }
        }
        for (hit, lines) in lines.as_chunks::<3>().0.iter().enumerate() {
            let expected = [
                format!("/cue {}", hit + 1),
                format!("/old {hit}"),
                format!("/new {}", hit + 1),
            ];
            assert_eq!(*lines, expected, "{output}, hit {hit}");
        }
    }
}
