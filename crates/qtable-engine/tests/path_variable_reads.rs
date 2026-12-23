//! A message reads a path variable of its track's Surface, `{var.box}` or `{path.box}`, the word release
//! 4.6.0 shipped (decided 2026-12-22, `var.` 2026-12-23): by
//! the name the PATH cell shows, in an argument or in the address, with a rename rewriting the
//! messages that read it. Typed and checked against the track, stored as its text, and one that
//! comes to name nothing stays as typed and sends nothing.
use qtable_engine::clock::{InternalClock, TempoClock};
use qtable_engine::edit::{
    self, EditReport, LaneEdit, NewTriggerRow, ProjectEdit, SurfaceEdit, TriggersEdit,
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
const FIRST: DeviceId = DeviceId(11);
const SECOND: DeviceId = DeviceId(12);
const LIST: DeviceId = DeviceId(13);
const THERE: DeviceId = DeviceId(21);

fn apply(p: &mut Project, edit: ProjectEdit) -> Result<EditReport, String> {
    let before = p.clone();
    edit::apply(p, edit).map_err(|error| {
        assert_eq!(*p, before, "a refused edit changed the set");
        error.0
    })
}

fn surface(p: &mut Project, device: DeviceId, edit: SurfaceEdit) -> Result<EditReport, String> {
    apply(p, ProjectEdit::EditSurface { device, edit })
}

/// What + Var does: a variable named `var`, `var2` or so on, whose key is that name.
fn add(p: &mut Project, device: DeviceId, name: &str, values: &str) {
    let edit = SurfaceEdit::AddVariable {
        name: name.into(),
        values: VariableValues::parse(values).unwrap(),
    };
    surface(p, device, edit).unwrap();
}

fn key_of(p: &Project, device: DeviceId, name: &str) -> VariableKey {
    let surface = p.surface_view(device).unwrap();
    let variable = surface.variables().iter().find(|v| v.name == name);
    variable
        .unwrap_or_else(|| panic!("no variable {name}"))
        .key
        .clone()
}

fn rename(p: &mut Project, device: DeviceId, from: &str, to: &str) -> Result<EditReport, String> {
    let variable = key_of(p, device, from);
    let name = to.into();
    surface(p, device, SurfaceEdit::RenameVariable { variable, name })
}

fn set_values(p: &mut Project, device: DeviceId, name: &str, values: &str) -> EditReport {
    let variable = key_of(p, device, name);
    let values = VariableValues::parse(values).unwrap();
    surface(
        p,
        device,
        SurfaceEdit::SetVariableValues { variable, values },
    )
    .unwrap()
}

/// Turn the control of the variable `name` to the value shown as `value`.
fn turn(p: &mut Project, device: DeviceId, name: &str, value: &str) {
    let key = key_of(p, device, name);
    let mut surface = p.surface_view_mut(device).unwrap();
    let variable = surface
        .instance_mut()
        .variables
        .iter_mut()
        .find(|v| v.key == key)
        .unwrap();
    let value = variable.values.value_of(value).expect("one of its values");
    variable.set_current(value);
}

/// Two tracks with a Surface each and a clip each in slot 0 that holds no lane yet; the first
/// also has an empty Triggers list. No Surface has a variable yet.
fn project() -> Project {
    let mut definitions = Definitions::default();
    let definition = definitions.add(DefinitionData::new(DefinitionId(1), "Boxes"));
    let track = |id: TrackId, name: &str, device: DeviceId| {
        let mut track = Track::new(id, name, 2);
        track.route = Route::single(OUT);
        track.devices.push(Device::new_surface(
            device,
            "Boxes",
            SurfaceDevice::new(definition),
        ));
        let clip = Clip::new(
            ClipId(id.0),
            name,
            BeatTime::from_beats(8).unwrap(),
            LIVE_CLIP_PALETTE[0],
        );
        track.slots[0].clip = Some(clip.unwrap());
        track
    };
    let mut layer = track(LAYER, "Fade", FIRST);
    layer.devices.push(Device::new(
        LIST,
        DeviceKind::Triggers(TriggersDevice::default()),
    ));
    let project = Project {
        definitions,
        tracks: vec![layer, track(OTHER, "Other", THERE)],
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

/// `project` with `box` (0 to 3, holding 2) on the first track's Surface, made by + Var and
/// renamed, so its key is `var`.
fn boxes() -> Project {
    let mut p = project();
    add(&mut p, FIRST, "var", "0..3");
    rename(&mut p, FIRST, "var", "box").unwrap();
    assert_eq!(key_of(&p, FIRST, "box"), VariableKey("var".into()));
    turn(&mut p, FIRST, "box", "2");
    p
}

/// With a second Surface on the first track, which has no variable yet.
fn two_surfaces(mut p: Project) -> Project {
    let definition = p[LAYER].devices[0].definition_id().unwrap();
    p[LAYER].devices.push(Device::new_surface(
        SECOND,
        "More",
        SurfaceDevice::new(definition),
    ));
    p.validate().unwrap();
    p
}

fn type_on(p: &mut Project, track: TrackId, text: &str) -> Result<EditReport, String> {
    let edit = LaneEdit::AddMessage(text.into());
    apply(
        p,
        ProjectEdit::EditLane {
            track,
            slot: 0,
            edit,
        },
    )
}

fn type_lane(p: &mut Project, text: &str) -> Result<EditReport, String> {
    type_on(p, LAYER, text)
}

fn type_row(p: &mut Project, text: &str) -> Result<EditReport, String> {
    let rows = vec![NewTriggerRow {
        name: String::new(),
        text: text.into(),
    }];
    let edit = TriggersEdit::Add { before: None, rows };
    apply(p, ProjectEdit::EditTriggers { device: LIST, edit })
}

/// Each message lane of the track's clip, as it reads.
fn lanes(p: &Project, track: TrackId) -> Vec<String> {
    let clip = p.track(track).unwrap().slots[0].clip.as_ref().unwrap();
    clip.lanes
        .iter()
        .filter_map(Lane::message)
        .map(MessageLane::text)
        .collect()
}

fn rows(p: &Project) -> Vec<String> {
    let list = p.track(LAYER).unwrap().device(LIST).unwrap();
    let list = list.triggers().unwrap();
    list.entries.iter().map(|row| row.block.text()).collect()
}

/// What a hit of `text` on the first track sends from the stored values, its address and
/// arguments; None where it sends nothing. The text goes in unchecked, as a set file's does.
fn sent(p: &Project, text: &str) -> Option<(String, Vec<OscType>)> {
    let mut p = p.clone();
    let key = MessageKey("t1".into());
    let clip = p[LAYER].slots[0].clip.as_mut().unwrap();
    clip.lanes = vec![Lane::Message(
        MessageLane::parse(key.clone(), text).unwrap_or_else(|e| panic!("{text}: {e}")),
    )];
    clip.events = vec![Event {
        position: BeatTime::ZERO,
        definition: HitRef::Message(key),
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    }];
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(p, Duration::from_millis(500)).unwrap();
    planner.launch_at(LAYER, 0, BeatTime::ZERO).unwrap();
    let plan = planner.plan(&clock, start);
    let mut sends = plan.iter().filter_map(|event| match &event.action {
        PlannedAction::Send { packet, .. } => Some(packet.clone()),
        _ => None,
    });
    match sends.next().expect("the hit is planned")? {
        OscPacket::Message(message) => Some((message.addr, message.args)),
        OscPacket::Bundle(_) => panic!("one line sends a message"),
    }
}

fn address(p: &Project, text: &str) -> Option<String> {
    sent(p, text).map(|(address, _)| address)
}

fn argument(p: &Project, value: &str) -> Option<OscType> {
    sent(p, &format!("/x {value}")).map(|(_, mut args)| args.remove(0))
}

#[test]
fn a_variable_made_by_the_app_and_renamed_reads_by_the_name_it_shows() {
    let mut p = boxes();
    type_lane(&mut p, "/{path.box}/debug/id {path.box}").unwrap();
    assert_eq!(
        sent(&p, "/{path.box}/debug/id {path.box}"),
        Some(("/2/debug/id".into(), vec![OscType::Int(2)]))
    );
    // Its key, which nothing shows, reads nothing.
    assert_eq!(
        type_lane(&mut p, "/x {path.var}").unwrap_err(),
        "no variable 'var' on this track's Surface: box"
    );
}

#[test]
fn a_read_sits_wherever_a_number_may() {
    let p = boxes();
    for (text, expected) in [
        ("{path.box + 1}", OscType::Int(3)),
        ("{path.box+1}", OscType::Int(3)),
        ("{(path.box)}", OscType::Int(2)),
        ("{path.box / 4}", OscType::Float(0.5)),
        ("{max(path.box, 8)}", OscType::Int(8)),
        ("{pick(path.box)}", OscType::Int(2)),
    ] {
        assert_eq!(argument(&p, text), Some(expected), "{text}");
    }
    for (text, expected) in [
        ("/{path.box + 1}/x", "/3/x"),
        ("/b{path.box}-{path.box * 2}", "/b2-4"),
        ("/{pick(path.box)}/x", "/2/x"),
        ("/{max(0, path.box - 5)}/x", "/0/x"),
    ] {
        assert_eq!(address(&p, text).as_deref(), Some(expected), "{text}");
    }
}

#[test]
fn a_rename_rewrites_the_reads_on_its_track_and_one_undo_restores_them() {
    let mut p = two_surfaces(boxes());
    add(&mut p, SECOND, "box-2", "0..3");
    add(&mut p, THERE, "box", "0..3");
    let typed = [
        "/{path.box}/x 1",
        "/b {path.box}  {  path.box +  1 }",
        "/c {pick(0, rand(0, path.box); a)}\n-- path.box\n/d {pick(\"path.box\", b)} path.box",
        "/e {path.box-2}",
        "/{pick(\"path.box\", path.box-2, path.box)}/f",
        "/{var.box}/g {path.box + var.box} {pick(\"var.box\", b)} {var.box-2} var.box",
    ];
    for text in typed {
        type_lane(&mut p, text).unwrap();
    }
    type_row(&mut p, "/row/{path.box}").unwrap();
    type_row(&mut p, "/row {var.box}").unwrap();
    type_row(&mut p, "/plain 1").unwrap();
    type_on(&mut p, OTHER, "/{path.box}/x 1").unwrap();
    let (lanes_before, rows_before) = (lanes(&p, LAYER), rows(&p));

    let mut engine = Engine::new(p.clone()).unwrap();
    let edit = ProjectEdit::EditSurface {
        device: FIRST,
        edit: SurfaceEdit::RenameVariable {
            variable: key_of(&p, FIRST, "box"),
            name: "seat".into(),
        },
    };
    let report = engine.execute(Command::Edit(edit)).unwrap();
    assert_eq!((report.renamed_messages, report.stranded_messages), (7, 0));
    let renamed = engine.project();
    let expected: Vec<String> = [
        "/{path.seat}/x 1",
        "/b {path.seat} {  path.seat +  1 }",
        "/c {pick(0, rand(0, path.seat); a)}\n-- path.box\n/d {pick(\"path.box\", b)} path.box",
        "/e {path.box-2}",
        "/{pick(\"path.box\", path.box-2, path.seat)}/f",
        "/{var.seat}/g {path.seat + var.seat} {pick(\"var.box\", b)} {var.box-2} var.box",
    ]
    .map(str::to_owned)
    .to_vec();
    assert_eq!(lanes(renamed, LAYER), expected);
    assert_eq!(
        rows(renamed),
        ["/row/{path.seat}", "/row {var.seat}", "/plain 1"]
    );
    assert_eq!(lanes(renamed, OTHER), ["/{path.box}/x 1"]);
    assert_eq!(renamed.dangling_messages(), 0);
    engine.execute(Command::Undo).unwrap();
    assert_eq!(lanes(engine.project(), LAYER), lanes_before);
    assert_eq!(rows(engine.project()), rows_before);
    assert_eq!(
        engine.project().surface_view(FIRST).unwrap().path(),
        p.surface_view(FIRST).unwrap().path()
    );
}

#[test]
fn a_rename_into_a_clash_leaves_the_text_and_counts_it_stranded() {
    let mut p = two_surfaces(boxes());
    add(&mut p, SECOND, "group", "0..7");
    type_lane(&mut p, "/{path.box}/x 1").unwrap();
    type_lane(&mut p, "/{path.group}/x 1").unwrap();
    let report = rename(&mut p, FIRST, "box", "group").unwrap();
    assert_eq!((report.renamed_messages, report.stranded_messages), (0, 2));
    assert_eq!(lanes(&p, LAYER), ["/{path.box}/x 1", "/{path.group}/x 1"]);
    assert_eq!(address(&p, "/{path.box}/x 1"), None);
    assert_eq!(
        type_lane(&mut p, "/y {path.group}").unwrap_err(),
        "two Surfaces on this track have a variable 'group'"
    );
    // Renaming one of them again gives each its own name back: only a reference that reads
    // this variable is rewritten, so the text that waited stays.
    let report = rename(&mut p, SECOND, "group", "row").unwrap();
    assert_eq!((report.renamed_messages, report.stranded_messages), (0, 0));
    assert_eq!(lanes(&p, LAYER), ["/{path.box}/x 1", "/{path.group}/x 1"]);
    assert_eq!(address(&p, "/{path.group}/x 1").as_deref(), Some("/2/x"));
}

/// Two Surfaces show `box`, so `path.box` reads nothing. Renaming one leaves the text alone, and it
/// reads the other.
#[test]
fn a_rename_out_of_a_clash_leaves_the_text_to_read_the_other() {
    let mut p = two_surfaces(boxes());
    type_lane(&mut p, "/{path.box}/x 1").unwrap();
    add(&mut p, SECOND, "box", "0..7");
    turn(&mut p, SECOND, "box", "6");
    assert_eq!(p.dangling_messages(), 1);
    let report = rename(&mut p, FIRST, "box", "seat").unwrap();
    assert_eq!((report.renamed_messages, report.stranded_messages), (0, 0));
    assert_eq!(lanes(&p, LAYER), ["/{path.box}/x 1"]);
    assert_eq!(address(&p, "/{path.box}/x 1").as_deref(), Some("/6/x"));
}

#[test]
fn a_rename_that_would_give_a_clip_one_message_twice_is_refused() {
    let mut p = boxes();
    type_lane(&mut p, "/{path.box}/x 1").unwrap();
    let clip = p[LAYER].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Message(
        MessageLane::parse(MessageKey("m9".into()), "/{path.seat}/x 1").unwrap(),
    ));
    assert_eq!(
        rename(&mut p, FIRST, "box", "seat").unwrap_err(),
        "renaming box to seat would give two lanes in clip 'Fade' the same message: \
         /{path.seat}/x 1"
    );
}

#[test]
fn two_surfaces_whose_variables_share_a_key_each_read_by_name() {
    let mut p = two_surfaces(boxes());
    add(&mut p, SECOND, "var", "0..7");
    rename(&mut p, SECOND, "var", "group").unwrap();
    turn(&mut p, SECOND, "group", "5");
    assert_eq!(key_of(&p, FIRST, "box"), key_of(&p, SECOND, "group"));
    type_lane(&mut p, "/{path.group}/{path.box}/x").unwrap();
    assert_eq!(
        address(&p, "/{path.group}/{path.box}/x").as_deref(),
        Some("/5/2/x")
    );
    // The known names come in chain order.
    assert_eq!(
        type_lane(&mut p, "/x {path.bx}").unwrap_err(),
        "no variable 'bx' on this track's Surface: box, group"
    );
}

#[test]
fn a_variable_of_numbers_sends_an_int_and_one_of_names_a_string() {
    let mut p = boxes();
    for (values, value, sends, goes) in [
        // A lone number in a list is kept as a name, and still counts as a number.
        ("0..3, 8", "8", OscType::Int(8), "/8/x"),
        ("0..3, 8", "3", OscType::Int(3), "/3/x"),
        // The address's number, not the control's step.
        ("48..0", "48", OscType::Int(48), "/48/x"),
        ("48..0", "0", OscType::Int(0), "/0/x"),
        (
            "strings, brass",
            "brass",
            OscType::String("brass".into()),
            "/brass/x",
        ),
        ("08", "08", OscType::String("08".into()), "/08/x"),
    ] {
        set_values(&mut p, FIRST, "box", values);
        turn(&mut p, FIRST, "box", value);
        assert_eq!(argument(&p, "{path.box}"), Some(sends), "{values}: {value}");
        assert_eq!(
            address(&p, "/{path.box}/x").as_deref(),
            Some(goes),
            "{values}: {value}"
        );
    }
}

#[test]
fn a_mix_of_numbers_and_names_reads_only_in_an_address() {
    let mut p = boxes();
    set_values(&mut p, FIRST, "box", "0..3, main");
    for (value, goes) in [("3", "/3/x"), ("main", "/main/x")] {
        turn(&mut p, FIRST, "box", value);
        assert_eq!(address(&p, "/{path.box}/x").as_deref(), Some(goes));
        assert_eq!(argument(&p, "{path.box}"), None);
    }
    type_lane(&mut p, "/{path.box}/x 1").unwrap();
    const WHY: &str =
        "path.box has numbers and names among its values, so it reads only in an address";
    for text in [
        "/x {path.box}",
        "/x {pick(path.box, 1)}",
        "/x {path.box * 2}",
    ] {
        assert_eq!(type_lane(&mut p, text).unwrap_err(), WHY, "{text}");
    }
    assert_eq!(
        type_lane(&mut p, "/{path.box + 1}/x").unwrap_err(),
        "text can't take part in arithmetic: path.box"
    );
}

#[test]
fn an_address_is_checked_against_the_variables_values() {
    let mut p = boxes();
    assert_eq!(
        type_lane(&mut p, "/{path.box - 1}/x").unwrap_err(),
        "an address can't take -1, which path.box - 1 can reach; write max(0, path.box - 1)"
    );
    assert_eq!(
        type_lane(&mut p, "/{8 % path.box}/x").unwrap_err(),
        "an address needs a value at every send, and path.box can be 0: % 0 has none"
    );
    set_values(&mut p, FIRST, "box", "1..4");
    type_lane(&mut p, "/{path.box - 1}/x").unwrap();
    // Values that bring 0 back into reach leave it reading nothing, and values without it heal it.
    assert_eq!(
        set_values(&mut p, FIRST, "box", "0..3").stranded_messages,
        1
    );
    assert_eq!(address(&p, "/{path.box - 1}/x"), None);
    assert_eq!(
        set_values(&mut p, FIRST, "box", "1..3").stranded_messages,
        0
    );
    assert_eq!(p.dangling_messages(), 0);
    // An argument stops at the largest Int; an address says it can't.
    set_values(&mut p, FIRST, "box", "0..4000000000");
    turn(&mut p, FIRST, "box", "4000000000");
    assert_eq!(argument(&p, "{path.box}"), Some(OscType::Int(i32::MAX)));
    assert_eq!(
        type_lane(&mut p, "/{path.box}/y").unwrap_err(),
        "an address can't take path.box: its values reach 4000000000, past the largest Int"
    );
}

#[test]
fn a_refusal_says_how_to_spell_the_read() {
    let mut p = boxes();
    let mut refused = |text: &str| type_lane(&mut p, text).unwrap_err();
    for text in ["/{box}/x", "/x {box}", "/a/{box} {pik(1)}"] {
        assert_eq!(refused(text), "did you mean {var.box}?", "{text}");
    }
    assert_eq!(refused("/a\n/{box}/x"), "Line 2: did you mean {var.box}?");
    assert_eq!(
        refused("/{bx}/x"),
        "a plain value needs no braces: bx",
        "no variable has that name"
    );
    assert_eq!(
        refused("/x {path.box-1}"),
        "no variable 'box-1' on this track's Surface: box; to subtract, write path.box - 1"
    );
    for (text, why) in [
        (
            "/x {path.box.x}",
            "a variable is read by its name: {var.box}",
        ),
        (
            "/x {path.box[0]}",
            "a variable is read by its name: {var.box}",
        ),
        ("/x {path.}", "a variable is read by its name: {var.box}"),
        ("/x {path}", "path needs a variable's name: {var.box}"),
        ("/x {var}", "var needs a variable's name: {var.box}"),
        ("var = 1", "var needs a variable's name: var.box"),
        ("/x {var.}", "a variable is read by its name: {var.box}"),
        ("/x {Var.box}", "the scope is lowercase: var.box"),
        ("/x {var.Box}", "a variable's name is lowercase: var.box"),
        ("var.box", "a setter needs an = and a value: var.box = 0.5"),
        ("/x {var. box}", "a read has no spaces in it: var.box"),
        ("/x {var .box}", "a read has no spaces in it: var.box"),
        (
            "/x {-var.box}",
            "a minus goes between two values; to negate, write 0 - var.box",
        ),
        (
            "/x {var.box-1}",
            "no variable 'box-1' on this track's Surface: box; to subtract, write \
             var.box - 1",
        ),
        (
            "/x {var.box = 3}",
            "a setter needs a line of its own: var.box = 3",
        ),
        ("/x {Path.box}", "the scope is lowercase: path.box"),
        ("/x {path.Box}", "a variable's name is lowercase: path.box"),
        ("/x {path. box}", "a read has no spaces in it: path.box"),
        (
            "/x {-path.box}",
            "a minus goes between two values; to negate, write 0 - path.box",
        ),
    ] {
        assert_eq!(refused(text), why, "{text}");
    }
    // Outside braces it is text, and the edit says so.
    let report = type_lane(&mut p, "/x path.box").unwrap();
    assert_eq!(report.bare_reads, ["path.box"]);
    let mut none = project();
    assert_eq!(
        type_lane(&mut none, "/x {path.box}").unwrap_err(),
        "no variable 'box' on this track's Surface, which has none"
    );
}

#[test]
fn a_removed_variable_leaves_its_readers_as_typed_sending_nothing() {
    let mut p = boxes();
    type_lane(&mut p, "/{path.box}/x 1").unwrap();
    type_lane(&mut p, "/y {path.box}").unwrap();
    type_row(&mut p, "/z {path.box * 2}").unwrap();
    let healthy = p.clone();
    let variable = key_of(&p, FIRST, "box");
    let report = surface(&mut p, FIRST, SurfaceEdit::RemoveVariable(variable)).unwrap();
    assert_eq!(report.stranded_messages, 3);
    assert_eq!(p.dangling_messages(), 3);
    assert_eq!(lanes(&p, LAYER), lanes(&healthy, LAYER));
    assert_eq!(sent(&p, "/{path.box}/x 1"), None);
    // The other values of a lane that dangles can still be retyped.
    let clip = p[LAYER].slots[0].clip.as_ref().unwrap();
    let key = clip.lanes[0].message().unwrap().key.clone();
    let retype = |p: &mut Project, text: &str| {
        apply(
            p,
            ProjectEdit::EditLane {
                track: LAYER,
                slot: 0,
                edit: LaneEdit::SetMessage {
                    lane: key.clone(),
                    text: text.into(),
                },
            },
        )
    };
    let report = retype(&mut p, "/{path.box}/x 2").unwrap();
    assert_eq!(report.still_dangling, 1);
    assert!(retype(&mut p, "/{path.box}/{path.seat} 2").is_err());
}

/// A message that reads a mix in its address may not take it into an argument when retyped,
/// though it already held that read.
#[test]
fn a_retyped_message_may_not_move_a_mix_into_an_argument() {
    let mut p = boxes();
    set_values(&mut p, FIRST, "box", "0..3, main");
    type_lane(&mut p, "/{path.box}/x 1").unwrap();
    let clip = p[LAYER].slots[0].clip.as_ref().unwrap();
    let edit = LaneEdit::SetMessage {
        lane: clip.lanes[0].message().unwrap().key.clone(),
        text: "/{path.box}/x {path.box}".into(),
    };
    assert_eq!(
        apply(
            &mut p,
            ProjectEdit::EditLane {
                track: LAYER,
                slot: 0,
                edit,
            },
        )
        .unwrap_err(),
        "path.box has numbers and names among its values, so it reads only in an address"
    );
}

/// A setter's left side is written and not read, so a mix can stand there: `=` takes a number or a
/// name. It gives an argument in the same block no leave to read the mix.
#[test]
fn a_mix_of_numbers_and_names_can_be_set() {
    let mut p = boxes();
    set_values(&mut p, FIRST, "box", "0..3, main");
    for text in ["path.box = main", "path.box = 2", "path.box += 1"] {
        type_lane(&mut p, text).unwrap();
        type_row(&mut p, text).unwrap();
    }
    assert_eq!(p.dangling_messages(), 0);
    p.validate().unwrap();
    assert_eq!(
        type_lane(&mut p, "path.box = true").unwrap_err(),
        "path.box takes one of its values"
    );
    // A left side that names nothing is refused as a read of it is.
    let read = type_lane(&mut p, "/x {path.gone}").unwrap_err();
    assert_eq!(type_lane(&mut p, "path.gone = main").unwrap_err(), read);
    let clip = p[LAYER].slots[0].clip.as_ref().unwrap();
    let mut messages = clip.lanes.iter().filter_map(Lane::message);
    let lane = messages.find(|m| m.text() == "path.box = main").unwrap();
    let edit = LaneEdit::SetMessage {
        lane: lane.key.clone(),
        text: "path.box = main\n/x {path.box}".into(),
    };
    let edit = ProjectEdit::EditLane {
        track: LAYER,
        slot: 0,
        edit,
    };
    assert_eq!(
        apply(&mut p, edit).unwrap_err(),
        "Line 2: path.box has numbers and names among its values, so it reads only in an address"
    );
}

/// `var.box` and `path.box` are two spellings of one read: each reads, sets, draws and stores alike, and
/// each stays as typed.
#[test]
fn var_and_path_read_one_variable_and_stay_as_typed() {
    let read = |text: &str| Expression::parse(text, Place::Argument).unwrap();
    for (var, path) in [("var.box", "path.box"), ("(var.box)", "(path.box)")] {
        assert_eq!(read(var).reference(), read(path).reference());
        assert_eq!((read(var).text(), read(path).text()), (var, path));
    }
    assert_eq!(read("var.box + path.box").references().len(), 1);
    // They draw alike, on the key that `path.` shipped with, so no saved set draws anew.
    for (var, path) in [
        ("rand(0, var.box)", "rand(0, path.box)"),
        ("pick(var.box, 100)", "pick(path.box, 100)"),
        (
            "pick(0, rand(0, var.box - 1))",
            "pick(0, rand(0, path.box - 1))",
        ),
    ] {
        assert_eq!(read(var).key(), read(path).key(), "{var}");
    }
    assert_eq!(read("rand(0, path.box)").key(), 6418745479108229409);
    assert_ne!(
        read("rand(0, var.box)").key(),
        read("rand(0, var.seat)").key()
    );

    let mut p = boxes();
    let both = "/{var.box}/{path.box} {var.box + 1} {path.box + 1}";
    type_lane(&mut p, both).unwrap();
    assert_eq!(
        sent(&p, both),
        Some(("/2/2".into(), vec![OscType::Int(3), OscType::Int(3)]))
    );
    for text in ["var.box = 3", "var.box += path.box", "path.box = 3"] {
        type_lane(&mut p, text).unwrap();
        type_row(&mut p, text).unwrap();
    }
    assert_eq!(p.dangling_messages(), 0);
    // The file holds each as typed, and opens to the same set.
    let path = std::env::temp_dir().join(format!("qtable-var-reads-{}.qtable", std::process::id()));
    file::save(&path, &p).unwrap();
    let opened = file::load(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(lanes(&opened, LAYER), lanes(&p, LAYER));
    assert_eq!(
        rows(&opened),
        ["var.box = 3", "var.box += path.box", "path.box = 3"]
    );

    // Removing the variable strands them all alike: the message, and each setter's lane and row.
    let variable = key_of(&p, FIRST, "box");
    surface(&mut p, FIRST, SurfaceEdit::RemoveVariable(variable)).unwrap();
    assert_eq!(p.dangling_messages(), 7);
}

/// `surface.box` and `path.box` are two things: a parameter by key and a variable by name. Neither
/// reads as the other, and calls that hold them draw apart.
#[test]
fn a_parameter_and_a_variable_of_one_name_stay_apart() {
    let read = |text: &str| Expression::parse(text, Place::Argument).unwrap();
    let (surface, path) = (read("surface.box"), read("path.box"));
    assert_ne!(surface.reference(), path.reference());
    assert_eq!(read("target.box").reference(), surface.reference());
    assert_eq!(read("surface.box + path.box").references().len(), 2);
    assert_ne!(
        read("rand(0, surface.box)").key(),
        read("rand(0, path.box)").key()
    );
    assert_eq!(
        read("rand(0, surface.box)").key(),
        read("rand(0, target.box)").key()
    );
}

/// A set saved in format 28, whose variable was renamed before messages could read one: its key is
/// still `var`, and its name reads at once. The file keeps the text as typed.
#[test]
fn an_older_sets_renamed_variable_reads_by_its_name() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/format-28/path-variables.ron");
    let old = std::fs::read_to_string(fixture).unwrap();
    let renamed = old.replace("(\"box\")", "(\"var\")");
    assert_ne!(renamed, old);
    let path = std::env::temp_dir().join(format!(
        "qtable-path-variable-reads-{}.ron",
        std::process::id()
    ));
    std::fs::write(&path, renamed).unwrap();
    let mut p = file::load(&path).unwrap();
    let device = p[LAYER].devices[0].id;
    assert_eq!(key_of(&p, device, "box"), VariableKey("var".into()));
    type_lane(&mut p, "/{path.box}/x {path.box + 1}").unwrap();
    turn(&mut p, device, "box", "3");
    assert_eq!(
        sent(&p, "/{path.box}/x {path.box + 1}"),
        Some(("/3/x".into(), vec![OscType::Int(4)]))
    );
    file::save(&path, &p).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("Expr(\"path.box + 1\")"), "{text}");
    let loaded = file::load(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(loaded, p);
}
