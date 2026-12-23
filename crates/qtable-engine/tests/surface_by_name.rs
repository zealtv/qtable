//! A message names the Surface it reads, `{surface("Layer B").opacity}` (accepted 2026-12-21, built
//! 2026-12-22): by the name on the device's title bar, for a track where two Surfaces have the key.
//! Resolved on the clip's own track. A rename of the Surface rewrites the messages there that name it
//! (decided 2026-12-22), and two Surfaces of one name stay refused.
use qtable_engine::clock::{InternalClock, TempoClock};
use qtable_engine::edit::{
    self, DefinitionEdit, EditReport, LaneEdit, NewTriggerRow, ProjectEdit, TriggersEdit,
};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::file;
use qtable_engine::model::*;
use qtable_engine::scheduler::{PlannedAction, Planner};
use rosc::{OscPacket, OscType};
use std::time::{Duration, Instant};

const LAYER: TrackId = TrackId(1);
const OTHER: TrackId = TrackId(2);
const OUT: TrackId = TrackId(201);
const DEFINITION: DefinitionId = DefinitionId(1);
const A: DeviceId = DeviceId(11);
const B: DeviceId = DeviceId(12);
const MIXER: DeviceId = DeviceId(13);
const LIST: DeviceId = DeviceId(14);
const THERE: DeviceId = DeviceId(21);

/// A Float parameter of 0 to 1 for each argument named.
fn parameter(key: &str, arguments: &[&str]) -> ParameterDef {
    ParameterDef {
        key: EntryKey(key.into()),
        name: String::new(),
        path: OscAddress::Relative(format!("/{key}")),
        description: String::new(),
        fields: arguments
            .iter()
            .map(|argument| {
                let key = FieldKey((*argument).into());
                let mut field = FieldDef::new(key, FieldType::Float, true);
                field.control = Control::Slider;
                field.range = Some([0.0, 1.0]);
                field
            })
            .collect(),
        send_mode: SendMode::Continuous,
        source: None,
    }
}

fn surface(id: DeviceId, name: &str, definition: DefinitionId, opacity: f64) -> Device {
    let mut instance = SurfaceDevice::new(definition);
    for (entry, field, value) in [("opacity", "f1", opacity), ("pos", "y", opacity / 2.0)] {
        if definition == DEFINITION {
            instance
                .values
                .set_number(&EntryKey(entry.into()), &FieldKey(field.into()), value);
        }
    }
    Device::new_surface(id, name, instance)
}

/// "Layer" holds Layer A (`opacity` 0.25) and Layer B (0.75) on one definition, a Surface Mixer
/// with a `gain` of its own, and an empty Triggers list; "Other" holds a Layer B at 0.5.
fn project() -> Project {
    let mut definitions = Definitions::default();
    let layer = DefinitionData {
        parameters: vec![parameter("opacity", &["f1"]), parameter("pos", &["x", "y"])],
        ..DefinitionData::new(DEFINITION, "Layer")
    };
    assert_eq!(definitions.add(layer), DEFINITION);
    let mixer = definitions.add(DefinitionData {
        parameters: vec![parameter("gain", &["f1"])],
        ..DefinitionData::new(DefinitionId(0), "Mixer")
    });
    let track = |id: TrackId, name: &str, devices: Vec<Device>| {
        let mut track = Track::new(id, name, 2);
        track.route = Route::single(OUT);
        track.devices = devices;
        track
    };
    let project = Project {
        tracks: vec![
            track(
                LAYER,
                "Layer",
                vec![
                    surface(A, "Layer A", DEFINITION, 0.25),
                    surface(B, "Layer B", DEFINITION, 0.75),
                    surface(MIXER, "Mixer", mixer, 0.0),
                    Device::new(LIST, DeviceKind::Triggers(TriggersDevice::default())),
                ],
            ),
            track(
                OTHER,
                "Other",
                vec![surface(THERE, "Layer B", DEFINITION, 0.5)],
            ),
        ],
        definitions,
        outputs: vec![Track::new_output(OUT, "Out", "127.0.0.1", 9000)],
        scenes: vec![Scene::new(SceneId(1), "1"), Scene::new(SceneId(2), "2")],
        ..Project::default()
    };
    project.validate().expect("the rig is a valid set");
    project
}

fn apply(p: &mut Project, edit: ProjectEdit) -> Result<EditReport, String> {
    let before = p.clone();
    edit::apply(p, edit).map_err(|error| {
        assert_eq!(*p, before, "a refused edit changed the set");
        error.0
    })
}

fn make_clip(p: &mut Project, track: TrackId, text: &str) -> Result<EditReport, String> {
    let text = text.into();
    let slot = 0;
    apply(p, ProjectEdit::CreateMessageClip { track, slot, text })
}

fn rename(p: &mut Project, device: DeviceId, name: &str) -> EditReport {
    let name = name.into();
    apply(p, ProjectEdit::RenameDevice { device, name }).unwrap()
}

/// What the first hit of the clip in `track`'s first slot sends; None where it sends nothing.
fn first_sent(p: &Project, track: TrackId) -> Option<(String, Vec<OscType>)> {
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(p.clone(), Duration::from_millis(100)).unwrap();
    planner.launch_at(track, 0, BeatTime::ZERO).unwrap();
    let plan = planner.plan(&clock, start);
    let mut sends = plan.iter().filter_map(|event| match &event.action {
        PlannedAction::Send { packet, .. } => Some(packet.as_ref()),
        _ => None,
    });
    match sends.next().expect("the hit is planned")? {
        OscPacket::Message(message) => Some((message.addr.clone(), message.args.clone())),
        OscPacket::Bundle(_) => panic!("a hit sends a message"),
    }
}

/// What `text` sends from a clip on `track` of the rig, or why it is refused.
fn sent(track: TrackId, text: &str) -> Result<(String, Vec<OscType>), String> {
    let mut p = project();
    make_clip(&mut p, track, text)?;
    Ok(first_sent(&p, track).expect("it sends"))
}

fn arguments(track: TrackId, text: &str) -> Vec<OscType> {
    sent(track, text)
        .unwrap_or_else(|e| panic!("{text}: {e}"))
        .1
}

#[test]
fn a_message_reads_the_surface_it_names() {
    use OscType::Float;
    let both = r#"/x {surface("Layer A").opacity} {surface("Layer B").opacity}"#;
    assert_eq!(arguments(LAYER, both), [Float(0.25), Float(0.75)]);
    // One argument of several, and a Surface that needn't have been named.
    let others = r#"/x {surface("Layer B").pos.y} {surface("Mixer").gain}"#;
    assert_eq!(arguments(LAYER, others), [Float(0.375), Float(0.0)]);
    // A clip reads its own track's Surface of that name.
    let there = r#"/x {surface("Layer B").opacity}"#;
    assert_eq!(arguments(OTHER, there), [Float(0.5)]);
    // The word of release 4.5.0 names one as well.
    let older = r#"/x {target("Layer B").opacity}"#;
    assert_eq!(arguments(LAYER, older), [Float(0.75)]);
}

#[test]
fn a_named_read_sits_wherever_a_read_may() {
    use OscType::Float;
    for (text, value) in [
        (r#"/x {surface("Layer B").opacity*2}"#, 1.5),
        (r#"/x {2*surface("Layer B").opacity}"#, 1.5),
        (
            r#"/x {surface("Layer B").opacity - surface("Layer A").opacity}"#,
            0.5,
        ),
        (r#"/x {(surface("Layer B").opacity)}"#, 0.75),
        (r#"/x {pick(surface("Layer B").opacity)}"#, 0.75),
        (r#"/x {max(surface("Layer A").opacity, 0.5)}"#, 0.5),
    ] {
        assert_eq!(arguments(LAYER, text), [Float(value)], "{text}");
    }
    let address = r#"/{max(0, round(surface("Layer B").opacity * 4))}/x 1"#;
    assert_eq!(sent(LAYER, address).unwrap().0, "/3/x");
}

/// Any name the title bar can show, with the escapes quoted text takes.
#[test]
fn a_name_with_quotes_brackets_and_braces_is_read_whole() {
    for name in [r#"The "B" \ one"#, "B) (2)", "{B}", "B, C; d", "é.x"] {
        let mut p = project();
        rename(&mut p, B, name);
        let reference = Reference::new(EntryKey("opacity".into()), None).on_surface(name);
        let text = format!("/x {{{}}} 1", reference.text());
        make_clip(&mut p, LAYER, &text).unwrap_or_else(|e| panic!("{text}: {e}"));
        let expected = vec![OscType::Float(0.75), OscType::Int(1)];
        assert_eq!(first_sent(&p, LAYER), Some(("/x".into(), expected)));
        // It reads back as the reference it was written from.
        let parsed = Expression::parse(&reference.text(), Place::Argument).unwrap();
        assert_eq!(parsed.reference(), Some(&reference));
    }
}

#[test]
fn a_refusal_says_what_is_wrong_with_the_name_or_the_key() {
    for (text, why) in [
        (
            r#"/x {surface("Layer C").opacity}"#,
            "no Surface 'Layer C' on this track: Layer A, Layer B, Mixer",
        ),
        // Names are matched as shown.
        (
            r#"/x {surface("layer b").opacity}"#,
            "no Surface 'layer b' on this track: Layer A, Layer B, Mixer",
        ),
        (
            r#"/x {surface("Mixer").opacity}"#,
            "no parameter 'opacity' on Surface 'Mixer': gain",
        ),
        (
            r#"/x {surface("Mixer").gain-2}"#,
            "no parameter 'gain-2' on Surface 'Mixer': gain; to subtract, write \
             surface(\"Mixer\").gain - 2",
        ),
        (
            r#"/x {surface("Layer B").pos}"#,
            "pos has 2 arguments: surface(\"Layer B\").pos.x, surface(\"Layer B\").pos.y",
        ),
        (
            r#"/x {surface("Layer B").pos[1]}"#,
            "name an argument by its key: surface(\"Layer B\").pos.x, surface(\"Layer B\").pos.y",
        ),
        (
            r#"/x {surface(Layer B).opacity}"#,
            "surface(…) takes a Surface's name in quotes: surface(\"Layer B\").opacity",
        ),
        (
            r#"/x {surface().opacity}"#,
            "surface(…) takes a Surface's name in quotes: surface(\"Layer B\").opacity",
        ),
        (
            r#"/x {surface("Layer A", "Layer B").opacity}"#,
            "surface(…) takes one Surface's name in quotes: surface(\"Layer B\").opacity",
        ),
        (
            r#"/x {surface("").opacity}"#,
            "surface(…) takes one Surface's name in quotes: surface(\"Layer B\").opacity",
        ),
        (
            r#"/x {surface("Layer B")}"#,
            "surface(\"Layer B\") needs a parameter's key: {surface(\"Layer B\").opacity}",
        ),
        (
            r#"/x {surface ("Layer B").opacity}"#,
            "a read has no spaces in it: surface(\"Layer B\").opacity",
        ),
        (
            r#"/x {surface("Layer B") .opacity}"#,
            "a read has no spaces in it: surface(\"Layer B\").opacity",
        ),
        (
            r#"/x {Surface("Layer B").opacity}"#,
            "the scope is lowercase: surface(\"Layer B\").opacity",
        ),
        (
            r#"/x {-surface("Layer B").opacity}"#,
            "a minus goes between two values; to negate, write 0 - surface(\"Layer B\").opacity",
        ),
        (
            r#"/x {path("Layer B").box}"#,
            "a variable is read by its name: {var.box}",
        ),
        (
            r#"/x {var("Layer B").box}"#,
            "a variable is read by its name: {var.box}",
        ),
        (
            r#"/{surface("Layer B").opacity}/x 1"#,
            "an address takes a whole number, and surface(\"Layer B\").opacity gives a Float; \
             write max(0, round(surface(\"Layer B\").opacity))",
        ),
        // The key alone is still refused, now with the spellings that work.
        (
            "/x {surface.opacity}",
            "two Surfaces on this track have a parameter 'opacity'; write \
             surface(\"Layer A\").opacity or surface(\"Layer B\").opacity",
        ),
    ] {
        assert_eq!(sent(LAYER, text), Err(why.into()), "{text}");
    }
}

/// A parameter's shown name typed for its key is looked up on the Surface named.
#[test]
fn a_shown_name_typed_for_a_key_is_answered_on_the_surface_named() {
    let mut p = project();
    let edit = DefinitionEdit::SetName {
        key: EntryKey("opacity".into()),
        name: "Cut Off".into(),
    };
    let definition = DEFINITION;
    apply(&mut p, ProjectEdit::EditDefinition { definition, edit }).unwrap();
    assert_eq!(
        make_clip(&mut p, LAYER, r#"/x {surface("Layer B").Cut Off}"#).map(drop),
        Err("Cut Off's key is opacity: {surface(\"Layer B\").opacity}".into())
    );
}

/// Two Surfaces of one name stay refused, even where only one of them has the key.
#[test]
fn two_surfaces_of_one_name_leave_it_reading_nothing() {
    let mut p = project();
    make_clip(&mut p, LAYER, r#"/x {surface("Layer B").opacity}"#).unwrap();
    let report = rename(&mut p, MIXER, "Layer B");
    assert_eq!(report.stranded_messages, 1);
    assert_eq!(first_sent(&p, LAYER), None);
    let why = "two Surfaces on this track are named 'Layer B'; rename one";
    for key in ["opacity", "gain"] {
        let text = format!(r#"/x {{surface("Layer B").{key}}}"#);
        let slot = 1;
        let track = LAYER;
        let edit = ProjectEdit::CreateMessageClip { track, slot, text };
        assert_eq!(apply(&mut p, edit).map(drop), Err(why.into()));
    }
    // The spellings offered leave out a Surface no name tells apart.
    let edit = ProjectEdit::CreateMessageClip {
        track: LAYER,
        slot: 1,
        text: "/x {surface.opacity}".into(),
    };
    assert_eq!(
        apply(&mut p, edit).map(drop),
        Err(
            "two Surfaces on this track have a parameter 'opacity'; write \
             surface(\"Layer A\").opacity"
                .into()
        )
    );
}

/// Add a row to the Triggers list on "Layer".
fn add_row(p: &mut Project, text: &str) {
    let rows = vec![NewTriggerRow::message(text)];
    let edit = TriggersEdit::Add { rows, before: None };
    let device = LIST;
    apply(p, ProjectEdit::EditTriggers { device, edit }).unwrap();
}

fn add_lane(p: &mut Project, text: &str) {
    let edit = LaneEdit::AddMessage(text.into());
    let (track, slot) = (LAYER, 0);
    apply(p, ProjectEdit::EditLane { track, slot, edit }).unwrap();
}

/// Every message on "Layer", its clip's lanes and then its rows, as typed.
fn texts(p: &Project) -> Vec<String> {
    let lanes = p.clip(LAYER, 0).unwrap().lanes.iter();
    let lanes = lanes.map(|lane| lane.message().unwrap().text());
    let list = p[LAYER].device(LIST).unwrap().triggers().unwrap();
    let rows = list.entries.iter().map(|row| row.block.text());
    lanes.chain(rows).collect()
}

/// A rename of the Surface rewrites what names it on its track, in lanes and rows, in addresses and
/// arguments, and nothing else; one undo puts it all back.
#[test]
fn a_rename_rewrites_the_messages_that_name_the_surface() {
    let named = |name: &str| {
        [
            format!(r#"/a {{surface("{name}").opacity}} {{target("{name}").pos.y}}"#),
            format!(
                r#"/{{max(0, round(surface("{name}").opacity))}}/b {{1 + target("{name}").opacity * surface("{name}").opacity}}"#
            ),
            // Text that only looks like a read, another Surface's, and a key alone.
            r#"/c "surface(\"Layer B\").opacity" {surface("Layer A").opacity}"#.to_owned(),
            r#"/d {pick("surface(\"Layer B\").opacity", "Layer B")} {surface.gain}"#.to_owned(),
            format!("/e 1\n/f {{surface(\"{name}\").opacity}}"),
        ]
    };
    let mut p = project();
    let before = named("Layer B");
    make_clip(&mut p, LAYER, &before[0]).unwrap();
    for text in &before[1..4] {
        add_lane(&mut p, text);
    }
    add_row(&mut p, &before[4]);
    let there = r#"/x {surface("Layer B").opacity}"#;
    make_clip(&mut p, OTHER, there).unwrap();
    assert_eq!(texts(&p), before);
    let mut engine = Engine::new(p.clone()).unwrap();
    let report = rename(&mut p, B, "Haze");
    assert_eq!((report.renamed_messages, report.stranded_messages), (3, 0));
    assert_eq!(texts(&p), named("Haze"));
    assert_eq!(p.dangling_messages(), 0);
    let sent = first_sent(&p, LAYER).expect("it still reads the Surface");
    assert_eq!(sent.1, [OscType::Float(0.75), OscType::Float(0.375)]);
    let other = p.clip(OTHER, 0).unwrap().lanes[0].message().unwrap();
    assert_eq!(
        other.text(),
        there,
        "another track's Surface keeps its name"
    );
    // One undo step, and one redo.
    let start = engine.project().clone();
    let name = "Haze".into();
    let edit = ProjectEdit::RenameDevice { device: B, name };
    engine.execute(Command::Edit(edit)).unwrap();
    assert_eq!(texts(engine.project()), named("Haze"));
    engine.execute(Command::Undo).unwrap();
    assert_eq!(*engine.project(), start);
    engine.execute(Command::Redo).unwrap();
    assert_eq!(texts(engine.project()), named("Haze"));
}

/// The new name is written with the escapes it needs, and what a message then shows can be typed.
#[test]
fn a_rename_escapes_the_new_name() {
    for name in [r#"The "B" \ one"#, "a}b {c", "B) (2)", "x/y, z; w"] {
        let mut p = project();
        let text = r#"/{max(0, round(surface("Layer B").opacity))}/x {surface("Layer B").opacity}"#;
        make_clip(&mut p, LAYER, text).unwrap();
        assert_eq!(rename(&mut p, B, name).renamed_messages, 1, "{name}");
        let expected = ("/1/x".into(), vec![OscType::Float(0.75)]);
        assert_eq!(first_sent(&p, LAYER), Some(expected), "{name}");
        let shown = &texts(&p)[0];
        let typed = MessageLane::parse(MessageKey("m1".into()), shown);
        let typed = typed.unwrap_or_else(|e| panic!("{shown}: {e}"));
        assert_eq!(typed.text(), *shown);
        rename(&mut p, B, "Layer B");
        assert_eq!(texts(&p), [text], "and back");
    }
}

/// A name another Surface on the track has, or one no message can spell, leaves the text as typed:
/// what named either Surface is counted and sends nothing until the names tell them apart.
#[test]
fn a_rename_to_a_name_that_cannot_do_leaves_the_text() {
    let both = [
        r#"/a {surface("Layer B").opacity}"#,
        r#"/b {surface("Layer A").opacity}"#,
    ];
    for (name, stranded) in [("Layer A", 2), ("", 1), ("two\nlines", 1)] {
        let mut p = project();
        make_clip(&mut p, LAYER, both[0]).unwrap();
        add_row(&mut p, both[1]);
        let report = rename(&mut p, B, name);
        let counts = (report.renamed_messages, report.stranded_messages);
        assert_eq!(counts, (0, stranded), "{name:?}");
        assert_eq!(texts(&p), both, "{name:?}");
        assert_eq!(p.dangling_messages(), stranded);
        assert_eq!(first_sent(&p, LAYER), None);
        // Out of the clash, the text is nobody's to rewrite: it reads whoever has the name.
        let report = rename(&mut p, B, "Layer B");
        let counts = (report.renamed_messages, report.stranded_messages);
        assert_eq!(counts, (0, 0), "{name:?}");
        assert_eq!(texts(&p), both);
        assert_eq!(p.dangling_messages(), 0);
    }
}

/// Another kind of device may share a Surface's name, and its rename is none of a message's business.
#[test]
fn renaming_a_device_that_is_no_surface_rewrites_nothing() {
    let mut p = project();
    let text = r#"/a {surface("Layer B").opacity}"#;
    make_clip(&mut p, LAYER, text).unwrap();
    for name in ["Layer B", "Haze"] {
        let report = rename(&mut p, LIST, name);
        let counts = (report.renamed_messages, report.stranded_messages);
        assert_eq!(counts, (0, 0));
        assert_eq!(texts(&p), [text]);
    }
    assert_eq!(rename(&mut p, B, "Haze").renamed_messages, 1);
}

/// A lane left naming a Surface that has gone would be matched by the one renamed to that name.
#[test]
fn a_rename_that_would_give_a_clip_one_message_twice_is_refused() {
    let mut p = project();
    make_clip(&mut p, LAYER, r#"/x {surface("Layer A").opacity}"#).unwrap();
    add_lane(&mut p, r#"/x {surface("Layer B").opacity}"#);
    let devices = vec![A];
    apply(&mut p, ProjectEdit::RemoveDevices { devices }).unwrap();
    let edit = ProjectEdit::RenameDevice {
        device: B,
        name: "Layer A".into(),
    };
    let refusal = apply(&mut p, edit).map(drop).unwrap_err();
    let why = "renaming Layer B to Layer A would give two lanes in clip '";
    assert!(refusal.starts_with(why), "{refusal}");
    assert!(
        refusal.ends_with(r#"' the same message: /x {surface("Layer A").opacity}"#),
        "{refusal}"
    );
}

/// A draw follows its spelling: `target` counts as `surface`, and two Surfaces draw apart.
#[test]
fn a_call_holding_a_named_read_draws_by_the_name() {
    let key = |text: &str| Expression::parse(text, Place::Argument).unwrap().key();
    let named = key(r#"rand(0, surface("Layer B").opacity)"#);
    assert_eq!(named, key(r#"rand(0,target("Layer B").opacity)"#));
    assert_ne!(named, key(r#"rand(0, surface("LayerB").opacity)"#));
    assert_ne!(named, key(r#"rand(0, surface("Layer A").opacity)"#));
    assert_ne!(named, key("rand(0, surface.opacity)"));
}

/// Stored as typed, in an argument and an address.
#[test]
fn a_set_round_trips_a_named_read() {
    let mut p = project();
    // As a set that opens has them: a value for every argument.
    p.seed_values();
    let text = r#"/{max(0, round(surface("Layer B").opacity))}/x {surface("Layer B").opacity}"#;
    make_clip(&mut p, LAYER, text).unwrap();
    let path =
        std::env::temp_dir().join(format!("qtable-surface-by-name-{}.ron", std::process::id()));
    file::save(&path, &p).unwrap();
    let loaded = file::load(&path);
    let _ = std::fs::remove_file(&path);
    let loaded = loaded.unwrap();
    assert_eq!(loaded.tracks, p.tracks);
    let lane = loaded.clip(LAYER, 0).unwrap().lanes[0].message().unwrap();
    assert_eq!(lane.text(), text);
}

/// A setter writes the Surface it names, and a rename follows it on both sides of the line.
#[test]
fn a_setter_names_the_surface_it_writes_and_a_rename_follows() {
    let mut p = project();
    let refused = make_clip(&mut p, LAYER, "surface.opacity = 1").unwrap_err();
    assert!(refused.contains("two Surfaces"), "{refused}");
    let text = r#"surface("Layer B").opacity = surface("Layer B").opacity / 2
surface("Layer A").opacity += 0.1"#;
    make_clip(&mut p, LAYER, text).unwrap();
    add_row(&mut p, text);
    let written: Vec<_> = p
        .setter_targets()
        .into_iter()
        .map(|target| target.parameter.device)
        .collect();
    assert_eq!(written, [DeviceRef::Chain(B), DeviceRef::Chain(A)]);
    let report = rename(&mut p, B, "Front");
    assert_eq!(report.renamed_messages, 2);
    let renamed = r#"surface("Front").opacity = surface("Front").opacity / 2
surface("Layer A").opacity += 0.1"#;
    assert_eq!(texts(&p), [renamed, renamed]);
    assert_eq!(p.dangling_messages(), 0);
}
