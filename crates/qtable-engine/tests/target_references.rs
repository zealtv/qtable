//! References in a clip's message text (`{target.opacity}`, decided 2026-12-20): typed and checked
//! against the clip's track, stored as their text, resolved by key across the track's Targets, and
//! sent as the Target would send its value. One that names nothing stays, reads nothing and sends
//! nothing; the edit that left it so says how many.
use qtable_engine::clock::{InternalClock, TempoClock};
use qtable_engine::edit::{
    self, DefinitionEdit, LaneEdit, NewTriggerRow, ProjectEdit, TriggersEdit,
};
use qtable_engine::file;
use qtable_engine::model::*;
use qtable_engine::scheduler::{PlannedAction, Planner};
use rosc::{OscPacket, OscType};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const LAYER: TrackId = TrackId(1);
const LAYER_2: TrackId = TrackId(2);
const BARE: TrackId = TrackId(3);
const TWICE: TrackId = TrackId(4);
const OUT: TrackId = TrackId(201);
const DEFINITION: DefinitionId = DefinitionId(1);

fn key(k: &str) -> EntryKey {
    EntryKey(k.into())
}

fn argument(k: &str, value_type: FieldType, control: Control) -> FieldDef {
    let mut field = FieldDef::new(FieldKey(k.into()), value_type, true);
    field.control = control;
    field
}

fn parameter(k: &str, fields: Vec<FieldDef>) -> ParameterDef {
    ParameterDef {
        key: key(k),
        name: String::new(),
        path: OscAddress::Relative(format!("/{k}")),
        description: String::new(),
        fields,
        send_mode: SendMode::Continuous,
        source: None,
    }
}

/// The design's worked-example Target: `/opacity` (Float 0 to 1), `/pos` (x, y, r), `/blend` (a
/// String Enum: add, screen) and `/solo` (a Toggle on an Int).
fn definition() -> DefinitionData {
    let mut opacity = argument("f1", FieldType::Float, Control::Slider);
    opacity.range = Some([0.0, 1.0]);
    let pos = ["x", "y", "r"]
        .into_iter()
        .map(|k| {
            let mut field = argument(k, FieldType::Float, Control::Slider);
            field.range = Some([-10.0, 10.0]);
            field
        })
        .collect();
    let mut blend = argument("f1", FieldType::String, Control::Enum);
    blend.options = ["add", "screen"]
        .into_iter()
        .map(|o| EnumOption {
            label: o.into(),
            value: OscArgument::String(o.into()),
        })
        .collect();
    blend.default = OscArgument::String("add".into());
    let mut solo = argument("f1", FieldType::Int, Control::Toggle);
    solo.range = Some([0.0, 1.0]);
    let mut lit = argument("f1", FieldType::Bool, Control::Toggle);
    lit.default = OscArgument::Bool(false);
    DefinitionData {
        parameters: vec![
            parameter("opacity", vec![opacity]),
            parameter("pos", pos),
            parameter("blend", vec![blend]),
            parameter("solo", vec![solo]),
            parameter("lit", vec![lit]),
        ],
        ..DefinitionData::new(DEFINITION, "Layer")
    }
}

/// A Target on `definition` holding `opacity`, with `pos.y` at 2.5, `blend` on screen, `solo`
/// and `lit` on.
fn target(id: u64, opacity: f64) -> Device {
    let mut instance = TargetDevice::new(DEFINITION);
    let values = [
        ("opacity", "f1", opacity),
        ("pos", "y", 2.5),
        ("blend", "f1", 1.0),
        ("solo", "f1", 1.0),
        ("lit", "f1", 1.0),
    ];
    for (entry, field, value) in values {
        instance
            .values
            .set_number(&key(entry), &FieldKey(field.into()), value);
    }
    Device::new_target(DeviceId(id), "Layer", instance)
}

fn lane(text: &str) -> Lane {
    Lane::Message(
        MessageLane::parse(MessageKey("m1".into()), text).unwrap_or_else(|e| panic!("{text}: {e}")),
    )
}

/// A clip whose lane `m1` holds `text`, hit on beats 0 and 4 of a two-bar loop.
fn clip(id: u64, text: &str) -> Clip {
    let mut clip = Clip::new(
        ClipId(id),
        "Fade",
        BeatTime::from_beats(8).unwrap(),
        LIVE_CLIP_PALETTE[0],
    )
    .unwrap();
    clip.lanes.push(lane(text));
    clip.events = [0, 4]
        .into_iter()
        .map(|beat| Event {
            position: BeatTime::from_beats(beat).unwrap(),
            definition: HitRef::Message(MessageKey("m1".into())),
            arguments: vec![],
            variables: Default::default(),
        })
        .collect();
    clip
}

/// "Layer 1" (opacity 0.8) and "Layer 2" (0.3) share one definition; a third track has no
/// Target; a fourth holds two Targets on the definition. The Layer 1 clip in slot 0 sends `text`.
fn project(text: &str) -> Project {
    let mut definitions = Definitions::default();
    let id = definitions.add(definition());
    assert_eq!(id, DEFINITION);
    let track = |id: TrackId, name: &str| {
        let mut track = Track::new(id, name, 2);
        track.route = Route::single(OUT);
        track
    };
    let mut layer = track(LAYER, "Layer 1");
    layer.devices.push(target(11, 0.8));
    layer.slots[0].clip = Some(clip(7, text));
    let mut layer_2 = track(LAYER_2, "Layer 2");
    layer_2.devices.push(target(12, 0.3));
    let mut twice = track(TWICE, "Twice");
    twice.devices.push(target(13, 0.1));
    twice.devices.push(target(14, 0.2));
    let project = Project {
        definitions,
        tracks: vec![layer, layer_2, track(BARE, "Bare"), twice],
        outputs: vec![Track::new_output(OUT, "Out", "127.0.0.1", 9000)],
        scenes: vec![
            Scene::new(SceneId(1), "Scene"),
            Scene::new(SceneId(2), "Scene 2"),
        ],
        ..Project::default()
    };
    project.validate().expect("the rig is a valid set");
    project
}

fn apply(project: &mut Project, edit: ProjectEdit) -> Result<edit::EditReport, String> {
    edit::apply(project, edit).map_err(|e| e.0)
}

fn type_lane(project: &mut Project, track: TrackId, text: &str) -> Result<(), String> {
    apply(
        project,
        ProjectEdit::EditLane {
            track,
            slot: 0,
            edit: LaneEdit::AddMessage(text.into()),
        },
    )
    .map(drop)
}

/// What the planner's sends carry, in order; a hit that sends nothing shows as None.
fn played(project: &Project, track: TrackId, slot: usize) -> Vec<Option<Vec<OscType>>> {
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(project.clone(), Duration::from_millis(2500)).unwrap();
    planner.launch_at(track, slot, BeatTime::ZERO).unwrap();
    planner
        .plan(&clock, start)
        .iter()
        .filter_map(|event| match &event.action {
            PlannedAction::Send { packet, .. } => Some(packet.as_ref().map(|p| match p {
                OscPacket::Message(message) => message.args.clone(),
                OscPacket::Bundle(_) => panic!("a hit sends a message"),
            })),
            _ => None,
        })
        .collect()
}

fn reference(text: &str) -> Reference {
    Expression::parse(text, Place::Argument)
        .unwrap()
        .reference()
        .unwrap()
        .clone()
}

fn resolve(project: &Project, track: TrackId, text: &str) -> Result<OscArgument, String> {
    let track = project.track(track).unwrap();
    let resolved = track
        .resolve_reference(&project.definitions, &reference(text))
        .map_err(|e| e.to_string())?;
    Ok(resolved.sent(resolved.stored()).expect("selects a value"))
}

#[test]
fn the_fade_sends_the_value_the_target_holds_in_the_type_it_sends() {
    let project = project("/event 0.0 {target.opacity} 3000");
    let sends = played(&project, LAYER, 0);
    assert_eq!(
        sends.len(),
        2,
        "beats 0 and 4 in 2.5 s at 120 bpm: {sends:?}"
    );
    for args in sends {
        assert_eq!(
            args,
            Some(vec![
                OscType::Float(0.0),
                OscType::Float(0.8),
                OscType::Int(3000)
            ])
        );
    }
}

#[test]
fn a_reference_resolves_by_key_across_the_tracks_targets() {
    let project = project("/x 1");
    assert_eq!(
        resolve(&project, LAYER, "target.opacity"),
        Ok(OscArgument::Float(0.8))
    );
    assert_eq!(
        resolve(&project, LAYER_2, "target.opacity"),
        Ok(OscArgument::Float(0.3))
    );
    assert_eq!(
        resolve(&project, LAYER, "target.pos.y"),
        Ok(OscArgument::Float(2.5))
    );
    assert_eq!(
        resolve(&project, LAYER, "target.pos.x"),
        Ok(OscArgument::Float(0.0)),
        "an argument the Target holds no value for reads its default"
    );
    // A second Target with other parameters: the key picks the one that holds it.
    let mut other = project.clone();
    let mut extra = definition();
    extra.parameters = vec![parameter(
        "gain",
        vec![argument("f1", FieldType::Int, Control::NumberBox)],
    )];
    let extra = other.definitions.add(extra);
    other[LAYER].devices.push(Device::new_target(
        DeviceId(15),
        "Mixer",
        TargetDevice::new(extra),
    ));
    assert_eq!(
        resolve(&other, LAYER, "target.opacity"),
        Ok(OscArgument::Float(0.8))
    );
    assert_eq!(
        resolve(&other, LAYER, "target.gain"),
        Ok(OscArgument::Int(0))
    );
    let resolved = other
        .track(LAYER)
        .unwrap()
        .resolve_reference(&other.definitions, &reference("target.gain"))
        .unwrap();
    assert_eq!(resolved.target.id(), DeviceId(15));
    assert_eq!(
        resolved.parameter_ref(LAYER),
        ParameterRef {
            track: LAYER,
            device: DeviceRef::Chain(DeviceId(15)),
            key: ParameterKey("gain".into()),
        }
    );
    for (track, text, error) in [
        (BARE, "target.opacity", "this track has no Target"),
        (
            LAYER,
            "target.opacty",
            "no parameter 'opacty' on this track's Target: opacity, pos, blend, solo, lit",
        ),
        (
            TWICE,
            "target.opacity",
            "two Targets on this track have a parameter 'opacity'",
        ),
        (
            LAYER,
            "target.pos",
            "pos has 3 arguments: target.pos.x, target.pos.y, target.pos.r",
        ),
        (
            LAYER,
            "target.pos.z",
            "no argument 'z' on pos: target.pos.x, target.pos.y, target.pos.r",
        ),
        (
            LAYER,
            "target.opacity.f2",
            "no argument 'f2' on opacity: target.opacity.f1",
        ),
    ] {
        assert_eq!(resolve(&project, track, text), Err(error.into()), "{text}");
    }
    assert_eq!(
        resolve(&project, LAYER, "target.opacity.f1"),
        Ok(OscArgument::Float(0.8)),
        "a one-argument parameter may name its argument too"
    );
}

#[test]
fn each_type_sends_what_the_target_itself_would_send() {
    let project = project("/x 1");
    let track = project.track(LAYER).unwrap();
    let host = track
        .host(&project.definitions, DeviceRef::Chain(DeviceId(11)))
        .unwrap();
    for (text, entry, field, expected) in [
        ("target.opacity", "opacity", "f1", OscArgument::Float(0.8)),
        (
            "target.blend",
            "blend",
            "f1",
            OscArgument::String("screen".into()),
        ),
        ("target.solo", "solo", "f1", OscArgument::Int(1)),
        ("target.lit", "lit", "f1", OscArgument::Bool(true)),
        ("target.pos.y", "pos", "y", OscArgument::Float(2.5)),
    ] {
        let info = host.parameter(&ParameterKey(entry.into())).unwrap();
        let field_info = info.fields.iter().find(|f| f.key.0 == field).unwrap();
        let resolved = track
            .resolve_reference(&project.definitions, &reference(text))
            .unwrap();
        assert_eq!(resolved.field_type(), field_info.value_type, "{text}");
        for value in [field_info.value, 0.0, 1.0, 0.6, -3.0, 40.0] {
            assert_eq!(
                resolved.sent(value),
                info.sent_argument(field_info, value),
                "{text} at {value}"
            );
        }
        assert_eq!(
            track.reference_value(&project.definitions, &reference(text)),
            Some(expected),
            "{text}"
        );
    }
    // An Enum value past its options selects nothing: the Target sends nothing, nor does a
    // reference to it.
    let blend = track
        .resolve_reference(&project.definitions, &reference("target.blend"))
        .unwrap();
    assert_eq!(blend.sent(5.0), None);
}

#[test]
fn typing_a_reference_that_names_nothing_is_refused_with_what_the_track_has() {
    let mut project = project("/x 1");
    for (track, text, error) in [
        (
            LAYER,
            "/event {target.opacty}",
            "no parameter 'opacty' on this track's Target: opacity, pos, blend, solo, lit",
        ),
        (
            LAYER,
            "/spot {target.pos}",
            "pos has 3 arguments: target.pos.x, target.pos.y, target.pos.r",
        ),
        (
            LAYER,
            "/{target.opacity}/x",
            "a Target value can't sit in an address",
        ),
    ] {
        assert_eq!(
            type_lane(&mut project, track, text),
            Err(error.into()),
            "{text}"
        );
    }
    type_lane(&mut project, LAYER, "/spot {target.pos.x} {target.pos.y}").unwrap();
    for (track, error) in [
        (BARE, "this track has no Target"),
        (
            TWICE,
            "two Targets on this track have a parameter 'opacity'",
        ),
    ] {
        assert_eq!(
            apply(
                &mut project,
                ProjectEdit::CreateMessageClip {
                    track,
                    slot: 1,
                    text: "/event {target.opacity}".into(),
                },
            )
            .map(drop),
            Err(error.into())
        );
    }
    apply(
        &mut project,
        ProjectEdit::CreateMessageClip {
            track: LAYER_2,
            slot: 1,
            text: "/event {target.opacity}".into(),
        },
    )
    .unwrap();
    assert_eq!(
        apply(
            &mut project,
            ProjectEdit::EditLane {
                track: LAYER,
                slot: 0,
                edit: LaneEdit::SetMessage {
                    lane: MessageKey("m1".into()),
                    text: "/x {target.gone}".into(),
                },
            },
        )
        .map(drop),
        Err("no parameter 'gone' on this track's Target: opacity, pos, blend, solo, lit".into())
    );
    apply(
        &mut project,
        ProjectEdit::EditLane {
            track: LAYER,
            slot: 0,
            edit: LaneEdit::SetMessage {
                lane: MessageKey("m1".into()),
                text: "/x {target.solo}".into(),
            },
        },
    )
    .unwrap();
}

#[test]
fn removing_the_parameter_keeps_the_lane_says_so_and_its_hits_send_nothing() {
    let mut project = project("/event 0.0 {target.opacity} 3000");
    let report = apply(
        &mut project,
        ProjectEdit::EditDefinition {
            definition: DEFINITION,
            edit: DefinitionEdit::RemoveEntries {
                keys: vec![key("opacity")],
            },
        },
    )
    .unwrap();
    assert_eq!(report.stranded_messages, 1);
    let clip = project.track(LAYER).unwrap().slots[0]
        .clip
        .as_ref()
        .unwrap();
    assert_eq!(
        clip.lanes[0].message().unwrap().text(),
        "/event 0.0 {target.opacity} 3000",
        "kept as typed"
    );
    assert_eq!(clip.events.len(), 2, "its hits stay");
    assert_eq!(project.dangling_messages(), 1);
    assert_eq!(
        played(&project, LAYER, 0),
        vec![None, None],
        "each hit is consumed on time and sends nothing"
    );
    // The set saves and opens with the lane flagged, not refused.
    let loaded = through_the_file(&project);
    assert_eq!(loaded.dangling_messages(), 1);
    // Another edit that touches the track counts the lane once only, when it went.
    let report = apply(
        &mut project,
        ProjectEdit::EditDefinition {
            definition: DEFINITION,
            edit: DefinitionEdit::RemoveEntries {
                keys: vec![key("solo")],
            },
        },
    )
    .unwrap();
    assert_eq!(report.stranded_messages, 0);
    // A parameter added back under the same path takes the free key, and heals the lane.
    let report = apply(
        &mut project,
        ProjectEdit::EditDefinition {
            definition: DEFINITION,
            edit: DefinitionEdit::AddParameter {
                path: OscAddress::Relative("/opacity".into()),
                name: String::new(),
            },
        },
    )
    .unwrap();
    assert_eq!(report.stranded_messages, 0);
    assert_eq!(project.dangling_messages(), 0);
    assert!(played(&project, LAYER, 0).iter().all(Option::is_some));
}

#[test]
fn a_lane_that_names_nothing_can_be_retyped_around_the_reference_it_holds() {
    let mut project = project("/event 0.0 {target.gone} 3000");
    assert_eq!(project.dangling_messages(), 1);
    let retype = |project: &mut Project, text: &str| {
        apply(
            project,
            ProjectEdit::EditLane {
                track: LAYER,
                slot: 0,
                edit: LaneEdit::SetMessage {
                    lane: MessageKey("m1".into()),
                    text: text.into(),
                },
            },
        )
    };
    let text = |project: &Project| {
        project.track(LAYER).unwrap().slots[0]
            .clip
            .as_ref()
            .unwrap()
            .lanes[0]
            .message()
            .unwrap()
            .text()
    };
    // Its value and its address change around the reference, which still names nothing.
    for edited in [
        "/event 0.0 {target.gone} 2000",
        "/fade 0.0 {target.gone} 2000",
    ] {
        let report = retype(&mut project, edited).expect("accepted");
        assert_eq!(report.still_dangling, 1, "{edited}");
        assert_eq!(report.stranded_messages, 0, "it dangled before the edit");
        assert_eq!(text(&project), edited);
    }
    assert_eq!(played(&project, LAYER, 0), vec![None, None]);
    // A second reference typed beside it is checked as any typed one is.
    assert_eq!(
        retype(&mut project, "/fade {target.gone} {target.opacty}").map(drop),
        Err("no parameter 'opacty' on this track's Target: opacity, pos, blend, solo, lit".into())
    );
    let report = retype(&mut project, "/fade {target.gone} {target.opacity}").unwrap();
    assert_eq!(report.still_dangling, 1);
    // Retyped without it, the lane reads what the track has and sends again.
    let report = retype(&mut project, "/fade 0.0 {target.opacity} 2000").unwrap();
    assert_eq!(report.still_dangling, 0);
    assert_eq!(project.dangling_messages(), 0);
    assert!(played(&project, LAYER, 0).iter().all(Option::is_some));
    // Once healed, the old reference is a new one again, and refused as typed.
    assert_eq!(
        retype(&mut project, "/fade 0.0 {target.gone} 2000").map(drop),
        Err("no parameter 'gone' on this track's Target: opacity, pos, blend, solo, lit".into())
    );
}

#[test]
fn removing_an_argument_or_the_target_strands_the_lanes_that_read_it() {
    let mut project = project("/spot {target.pos.y} {target.pos.x}");
    let report = apply(
        &mut project,
        ProjectEdit::EditDefinition {
            definition: DEFINITION,
            edit: DefinitionEdit::RemoveField {
                entry: key("pos"),
                field: FieldKey("y".into()),
            },
        },
    )
    .unwrap();
    assert_eq!(
        report.stranded_messages, 1,
        "one lane, however many references"
    );
    let mut project = self::project("/event {target.opacity}");
    let report = apply(
        &mut project,
        ProjectEdit::RemoveDevices {
            devices: vec![DeviceId(11)],
        },
    )
    .unwrap();
    assert_eq!(report.stranded_messages, 1);
    assert_eq!(played(&project, LAYER, 0), vec![None, None]);
}

#[test]
fn a_clip_copied_to_a_track_reads_that_tracks_target_or_dangles_there() {
    let mut project = project("/event 0.0 {target.opacity} 3000");
    let mut copy = |to: TrackId| {
        apply(
            &mut project,
            ProjectEdit::MoveClipsAcross {
                moves: vec![((LAYER, 0), (to, 0))],
                copy: true,
            },
        )
        .unwrap()
        .stranded_messages
    };
    assert_eq!(copy(LAYER_2), 0, "Layer 2's Target has the key");
    assert_eq!(copy(BARE), 1, "the bare track has no Target");
    let sends = played(&project, LAYER_2, 0);
    assert_eq!(
        sends[0],
        Some(vec![
            OscType::Float(0.0),
            OscType::Float(0.3),
            OscType::Int(3000)
        ]),
        "the same lane reads Layer 2's value"
    );
    assert_eq!(played(&project, BARE, 0), vec![None, None]);
    assert_eq!(project.dangling_messages(), 1);
}

#[test]
fn renaming_or_moving_the_parameter_leaves_the_reference_working() {
    let mut project = project("/event {target.opacity}");
    for edit in [
        DefinitionEdit::SetEntryPath {
            key: key("opacity"),
            path: OscAddress::Relative("/alpha".into()),
        },
        DefinitionEdit::SetName {
            key: key("opacity"),
            name: "Alpha".into(),
        },
        DefinitionEdit::MoveEntry {
            key: key("opacity"),
            to: 3,
        },
    ] {
        let report = apply(
            &mut project,
            ProjectEdit::EditDefinition {
                definition: DEFINITION,
                edit: edit.clone(),
            },
        )
        .unwrap_or_else(|e| panic!("{edit:?}: {e}"));
        assert_eq!(report.stranded_messages, 0, "{edit:?}");
    }
    assert_eq!(
        played(&project, LAYER, 0)[0],
        Some(vec![OscType::Float(0.8)])
    );
}

#[test]
fn a_triggers_row_refuses_a_reference() {
    let mut project = project("/x 1");
    project[LAYER].devices.push(Device {
        id: DeviceId(21),
        name: "Triggers".into(),
        active: true,
        expanded: false,
        kind: DeviceKind::Triggers(TriggersDevice::default()),
    });
    let refusal = Err("a Triggers row can't read a Target value: {target.opacity}".to_owned());
    let edit = |text: &str| ProjectEdit::EditTriggers {
        device: DeviceId(21),
        edit: TriggersEdit::Add {
            before: None,
            rows: vec![NewTriggerRow::message(text)],
        },
    };
    assert_eq!(
        apply(&mut project, edit("/fade {target.opacity}")).map(drop),
        refusal
    );
    apply(&mut project, edit("/fade 1")).unwrap();
    // A row typed by hand into a set is refused when it loads, as it would be typed.
    let row = &mut project[LAYER].devices[1];
    let DeviceKind::Triggers(list) = &mut row.kind else {
        unreachable!()
    };
    list.entries[0] = TriggerRow {
        key: key("t1"),
        name: String::new(),
        path: MessagePath::parse(OscAddress::Relative("/fade".into())).unwrap(),
        arguments: vec![MessageArgument::Expr(
            Expression::parse("target.opacity", Place::Argument).unwrap(),
        )],
    };
    assert_eq!(project.validate().map_err(|e| e.0), refusal.map(drop));
}

fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "qtable-target-references-{name}-{}.ron",
        std::process::id()
    ))
}

fn through_the_file(project: &Project) -> Project {
    let path = scratch("roundtrip");
    file::save(&path, project).unwrap();
    let loaded = file::load(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    loaded
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v28-target-references.ron")
}

#[test]
fn a_reference_stores_as_its_text_and_the_fixture_saves_byte_for_byte() {
    let project = project("/event 0.0 {target.opacity} 3000");
    let loaded = through_the_file(&project);
    assert_eq!(
        loaded.track(LAYER).unwrap().slots[0]
            .clip
            .as_ref()
            .unwrap()
            .lanes,
        project.track(LAYER).unwrap().slots[0]
            .clip
            .as_ref()
            .unwrap()
            .lanes
    );
    let text = std::fs::read_to_string(fixture()).unwrap();
    assert!(
        text.contains(r#"Expr("target.opacity")"#),
        "stored as its text"
    );
    assert!(text.contains(r#"Expr("target.pos.y")"#));
    let set = file::load(fixture()).unwrap();
    let path = scratch("fixture");
    file::save(&path, &set).unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        saved, text,
        "the current writer saves the fixture as it stands"
    );
    assert_eq!(set.dangling_messages(), 0);
}

#[test]
fn a_malformed_reference_typed_into_a_set_is_refused_when_it_loads() {
    let text = std::fs::read_to_string(fixture()).unwrap();
    for (bad, error) in [
        (
            r#"Expr("target.")"#,
            "a reference names a parameter by its key",
        ),
        (
            r#"Expr("target.a.b.c")"#,
            "a reference names a parameter by its key",
        ),
        (r#"Expr("target.Opacity")"#, "a key is lowercase: opacity"),
    ] {
        let broken = text.replacen(r#"Expr("target.opacity")"#, bad, 1);
        assert_ne!(broken, text);
        let path = scratch("malformed");
        std::fs::write(&path, broken).unwrap();
        let loaded = file::load(&path);
        let _ = std::fs::remove_file(&path);
        let error_text = format!("{:#}", loaded.expect_err("refused"));
        assert!(error_text.contains(error), "{bad}: {error_text}");
    }
}

#[test]
fn a_set_opens_with_its_dangling_references_counted() {
    let text = std::fs::read_to_string(fixture()).unwrap();
    let dangling = text.replacen(r#"Expr("target.opacity")"#, r#"Expr("target.gone")"#, 1);
    assert_ne!(dangling, text);
    let path = scratch("dangling");
    std::fs::write(&path, dangling).unwrap();
    let loaded = file::load(&path);
    let _ = std::fs::remove_file(&path);
    assert_eq!(loaded.unwrap().dangling_messages(), 1);
}

/// Writes the fixture from the rig. Run once by hand (`--ignored`) when its shape changes.
#[test]
#[ignore]
fn write_the_fixture() {
    let mut project = project("/event 0.0 {target.opacity} 3000");
    type_lane(&mut project, LAYER, "/spot {target.pos.x} {target.pos.y}").unwrap();
    // Loading seeds every argument's default, so the fixture holds the set as loaded.
    file::save(fixture(), &through_the_file(&project)).unwrap();
}
