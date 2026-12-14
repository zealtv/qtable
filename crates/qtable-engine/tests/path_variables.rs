//! Path variables (format 21, the first of four builds): a Target declares variables and places
//! them in its Target Path with braces; a hit may pin a value for each; one resolution rule (a
//! pinned value, else the Target's, which is the first value in this build) gives the address
//! for hits, the bang and parameters, and no brace reaches the wire.
use qtable_engine::edit::{self, Carried, EditReport, ProjectEdit, TargetEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::file;
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use std::path::PathBuf;
use std::time::Duration;

const CHASE: TrackId = TrackId(1);
const BOXES: TrackId = TrackId(2);

fn relative(path: &str) -> OscAddress {
    OscAddress::Relative(path.into())
}

fn key(name: &str) -> VariableKey {
    VariableKey(name.into())
}

fn range(start: u32, end: u32) -> VariableValues {
    VariableValues::range(start, end)
}

fn apply(p: &mut Project, edit: ProjectEdit) -> EditReport {
    edit::apply(p, edit).unwrap()
}

fn refused(p: &Project, edit: ProjectEdit) -> String {
    let mut copy = p.clone();
    let error = edit::apply(&mut copy, edit).unwrap_err().0;
    assert_eq!(&copy, p, "a refused edit changed the set");
    error
}

fn edit_target(device: DeviceId, edit: TargetEdit) -> ProjectEdit {
    ProjectEdit::EditTarget { device, edit }
}

fn pin(slot: usize, events: Vec<usize>, variable: &str, value: Option<PathValue>) -> ProjectEdit {
    ProjectEdit::SetHitsVariable {
        track: CHASE,
        slot,
        events,
        variable: key(variable),
        value,
    }
}

/// A set with one Output on `port` and one track routed to it, whose slot 0 holds a one-bar,
/// unlooped clip of `hits` hits of `/debug/id`, a beat apart, on a Target with no Target Path
/// and no variables yet. Returns the set and the Target's device.
fn set_with_hits(port: u16, hits: u64) -> (Project, DeviceId) {
    let mut p = Project {
        tempo: Tempo::new(120.0).unwrap(),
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
        .push(Track::new_output(BOXES, "Boxes", "127.0.0.1", port));
    let mut track = Track::new(CHASE, "Chase", 1);
    track.route = Route::single(BOXES);
    p.tracks.push(track);
    let mut clip = Clip::new(ClipId(1), "Chase", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = false;
    clip.events = (0..hits)
        .map(|i| {
            p.hit(CHASE, BeatTime(i * 960), relative("/debug/id"), vec![])
                .unwrap()
        })
        .collect();
    let device = clip.events[0].definition.event().unwrap().device;
    p[CHASE].slots[0].clip = Some(clip);
    p.validate().unwrap();
    (p, device)
}

/// The acceptance case decided 2026-12-09: one track, one Target (`/{box}`, `box` = `0..3`), one event
/// `/debug/id`, one lane, four hits pinning box 0 to 3.
fn four_box_chase(port: u16) -> (Project, DeviceId) {
    let (mut p, device) = set_with_hits(port, 4);
    apply(
        &mut p,
        edit_target(
            device,
            TargetEdit::AddVariable {
                name: "box".into(),
                values: range(0, 3),
            },
        ),
    );
    for hit in 0..4 {
        apply(
            &mut p,
            pin(0, vec![hit], "box", Some(PathValue::Int(hit as u32))),
        );
    }
    (p, device)
}

fn launch(engine: &mut Engine) {
    engine
        .execute(Command::LaunchClip {
            track: CHASE,
            slot: 0,
        })
        .unwrap();
}

fn addresses(receiver: &TestReceiver, count: usize) -> Vec<String> {
    let messages = receiver
        .wait_for_messages(count, Duration::from_secs(5))
        .unwrap();
    assert!(
        receiver
            .wait_for_messages(1, Duration::from_millis(150))
            .is_err(),
        "more than {count} messages"
    );
    messages.into_iter().map(|(_, m)| m.addr).collect()
}

#[test]
fn four_pinned_hits_reach_four_addresses() {
    let receiver = TestReceiver::bind().unwrap();
    let (p, device) = four_box_chase(receiver.addr().port());
    assert_eq!(p.target_view(device).unwrap().path().as_str(), "/{box}");
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(
        addresses(&receiver, 4),
        ["/0/debug/id", "/1/debug/id", "/2/debug/id", "/3/debug/id"]
    );
}

#[test]
fn no_brace_reaches_the_wire() {
    // Two variables mid-segment and whole, a parameter, a pinned hit, a following hit and the
    // bang: each sends with every brace replaced, the unpinned at each variable's first value.
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, device) = set_with_hits(receiver.addr().port(), 2);
    for (name, values) in [
        ("box", range(0, 3)),
        ("n", VariableValues::parse("a, b").unwrap()),
    ] {
        apply(
            &mut p,
            edit_target(
                device,
                TargetEdit::AddVariable {
                    name: name.into(),
                    values,
                },
            ),
        );
    }
    apply(
        &mut p,
        edit_target(device, TargetEdit::SetPath("/kites/{box}/x{n}".into())),
    );
    let definition = p.target_view(device).unwrap().instance.definition;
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
    apply(&mut p, pin(0, vec![1], "box", Some(PathValue::Int(2))));
    apply(
        &mut p,
        pin(0, vec![1], "n", Some(PathValue::String("b".into()))),
    );
    let event = p[CHASE].slots[0].clip.as_ref().unwrap().events[0]
        .definition
        .clone();
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    let mut sent = addresses(&receiver, 3);
    engine
        .execute(Command::FireEvent {
            track: CHASE,
            event: event.event().unwrap().clone(),
        })
        .unwrap();
    sent.extend(addresses(&receiver, 1));
    for address in &sent {
        assert!(!address.contains(['{', '}']), "{address}");
    }
    sent[..3].sort();
    assert_eq!(
        sent,
        [
            "/kites/0/xa/debug/id",
            "/kites/0/xa/gain",
            "/kites/2/xb/debug/id",
            "/kites/0/xa/debug/id",
        ]
    );
}

#[test]
fn the_example_set_plays_the_four_addresses() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/path-variable.ron");
    let mut p = file::load(&path).unwrap();
    let receiver = TestReceiver::bind().unwrap();
    for output in &mut p.outputs {
        output.destination_mut().unwrap().port = receiver.addr().port();
    }
    let (built, _) = four_box_chase(9000);
    let hits = |p: &Project| p[CHASE].slots[0].clip.as_ref().unwrap().events.clone();
    assert_eq!(hits(&p), hits(&built));
    p.global_quantisation = GlobalQuantisation::None;
    let mut engine = Engine::new(p).unwrap();
    launch(&mut engine);
    assert_eq!(
        addresses(&receiver, 4),
        ["/0/debug/id", "/1/debug/id", "/2/debug/id", "/3/debug/id"]
    );
}

#[test]
fn braces_go_in_the_target_path_only_and_name_a_declared_variable() {
    let (mut p, device) = set_with_hits(9000, 1);
    let error = refused(
        &p,
        edit_target(device, TargetEdit::SetPath("/{box}".into())),
    );
    assert!(
        error.contains("no path variable named box on this Target"),
        "{error}"
    );
    apply(
        &mut p,
        edit_target(
            device,
            TargetEdit::AddVariable {
                name: "box".into(),
                values: range(0, 3),
            },
        ),
    );
    apply(
        &mut p,
        edit_target(device, TargetEdit::SetPath("kites/{box}/in".into())),
    );
    assert_eq!(
        p.target_view(device).unwrap().path().as_str(),
        "/kites/{box}/in"
    );
    for bad in ["/{boxx}", "/{box", "/box}", "/{box}/", "/{box} x"] {
        refused(&p, edit_target(device, TargetEdit::SetPath(bad.into())));
    }
    let error = refused(
        &p,
        ProjectEdit::SetTrackPath {
            track: CHASE,
            path: "/{box}".into(),
        },
    );
    assert!(
        error.contains("a path variable goes in the Target Path"),
        "{error}"
    );
    let definition = p.target_view(device).unwrap().instance.definition;
    let error = refused(
        &p,
        ProjectEdit::EditDefinition {
            definition,
            edit: edit::DefinitionEdit::AddEvent {
                path: relative("/{box}/go"),
                name: "go".into(),
            },
        },
    );
    assert!(
        error.contains("a path variable goes in the Target Path"),
        "{error}"
    );
}

#[test]
fn adding_a_variable_places_it_and_it_works_at_once() {
    let (mut p, device) = set_with_hits(9000, 1);
    apply(
        &mut p,
        edit_target(device, TargetEdit::SetPath("/kites".into())),
    );
    let add = |name: &str| {
        edit_target(
            device,
            TargetEdit::AddVariable {
                name: name.into(),
                values: range(0, 3),
            },
        )
    };
    apply(&mut p, add("box"));
    let view = p.target_view(device).unwrap();
    assert_eq!(view.path().as_str(), "/kites/{box}");
    assert_eq!(view.variables()[0].key, key("box"));
    assert_eq!(
        p.event_path(
            CHASE,
            p[CHASE].slots[0].clip.as_ref().unwrap().events[0]
                .definition
                .event()
                .unwrap()
        ),
        Some(relative("/kites/0/debug/id"))
    );
    // Names differ from each other; a bad name is refused.
    refused(&p, add("box"));
    refused(&p, add("Box"));
    refused(&p, add(""));
}

#[test]
fn a_rename_rewrites_the_braces_and_hits_keep_their_values() {
    let (mut p, device) = four_box_chase(9000);
    apply(
        &mut p,
        edit_target(device, TargetEdit::SetPath("/{box}/b{box}".into())),
    );
    let report = apply(
        &mut p,
        edit_target(
            device,
            TargetEdit::RenameVariable {
                variable: key("box"),
                name: "seat".into(),
            },
        ),
    );
    assert_eq!(report.unpinned_hits, 0);
    let view = p.target_view(device).unwrap();
    assert_eq!(view.path().as_str(), "/{seat}/b{seat}");
    assert_eq!(view.variables()[0].key, key("box"));
    let hit = &p[CHASE].slots[0].clip.as_ref().unwrap().events[3];
    assert_eq!(hit.variables[&key("box")], PathValue::Int(3));
    assert_eq!(
        p.hit_send(CHASE, hit).unwrap().0,
        relative("/3/b3/debug/id")
    );
    refused(
        &p,
        edit_target(
            device,
            TargetEdit::RenameVariable {
                variable: key("missing"),
                name: "x".into(),
            },
        ),
    );
}

#[test]
fn removing_a_variable_takes_its_braces_and_unpins_its_hits() {
    let (mut p, device) = four_box_chase(9000);
    apply(
        &mut p,
        edit_target(device, TargetEdit::SetPath("/kites/{box}/in".into())),
    );
    let report = apply(
        &mut p,
        edit_target(device, TargetEdit::RemoveVariable(key("box"))),
    );
    assert_eq!(report.unpinned_hits, 4);
    let view = p.target_view(device).unwrap();
    assert_eq!(view.path().as_str(), "/kites/in");
    assert!(view.variables().is_empty());
    let clip = p[CHASE].slots[0].clip.as_ref().unwrap();
    assert!(clip.events.iter().all(|h| h.variables.is_empty()));
}

#[test]
fn new_values_unpin_the_hits_outside_them_and_reset_the_control_value() {
    let (mut p, device) = four_box_chase(9000);
    // The control's value, as a later build sets it: here by hand, as a set file may hold it.
    p.target_view_mut(device).unwrap().instance_mut().variables[0].value = Some(PathValue::Int(3));
    p.validate().unwrap();
    let set = |values| {
        edit_target(
            device,
            TargetEdit::SetVariableValues {
                variable: key("box"),
                values,
            },
        )
    };
    let report = apply(&mut p, set(range(1, 2)));
    assert_eq!(report.unpinned_hits, 2);
    let pins: Vec<_> = p[CHASE].slots[0]
        .clip
        .as_ref()
        .unwrap()
        .events
        .iter()
        .map(|h| h.variables.get(&key("box")).cloned())
        .collect();
    assert_eq!(
        pins,
        [None, Some(PathValue::Int(1)), Some(PathValue::Int(2)), None]
    );
    let variable = &p.target_view(device).unwrap().variables()[0];
    assert_eq!(variable.value, None);
    // A following hit takes the new first value.
    let hit = &p[CHASE].slots[0].clip.as_ref().unwrap().events[0];
    assert_eq!(p.hit_send(CHASE, hit).unwrap().0, relative("/1/debug/id"));
    // Names hold no number: every pin goes.
    let report = apply(&mut p, set(VariableValues::parse("a, b").unwrap()));
    assert_eq!(report.unpinned_hits, 2);
}

#[test]
fn many_hits_are_pinned_or_cleared_in_one_edit_or_none_are() {
    let (mut p, device) = set_with_hits(9000, 4);
    apply(
        &mut p,
        edit_target(
            device,
            TargetEdit::AddVariable {
                name: "box".into(),
                values: range(0, 48),
            },
        ),
    );
    apply(
        &mut p,
        pin(0, vec![0, 2, 3], "box", Some(PathValue::Int(48))),
    );
    let pins = |p: &Project| -> Vec<Option<PathValue>> {
        p[CHASE].slots[0]
            .clip
            .as_ref()
            .unwrap()
            .events
            .iter()
            .map(|h| h.variables.get(&key("box")).cloned())
            .collect()
    };
    let n = |v| Some(PathValue::Int(v));
    assert_eq!(pins(&p), [n(48), None, n(48), n(48)]);
    apply(&mut p, pin(0, vec![2, 3], "box", None));
    assert_eq!(pins(&p), [n(48), None, None, None]);
    for bad in [
        pin(0, vec![1, 2], "box", Some(PathValue::Int(49))),
        pin(0, vec![1], "box", Some(PathValue::String("a".into()))),
        pin(0, vec![1], "seat", Some(PathValue::Int(1))),
        pin(0, vec![1, 9], "box", Some(PathValue::Int(1))),
        pin(0, vec![], "box", Some(PathValue::Int(1))),
    ] {
        refused(&p, bad);
    }
}

#[test]
fn a_set_holding_a_pin_its_target_does_not_allow_fails_to_validate() {
    let (mut p, _) = four_box_chase(9000);
    p.validate().unwrap();
    let hit = &mut p[CHASE].slots[0].clip.as_mut().unwrap().events[0];
    hit.variables.insert(key("box"), PathValue::Int(4));
    assert!(p.validate().is_err());
    let hit = &mut p[CHASE].slots[0].clip.as_mut().unwrap().events[0];
    hit.variables.clear();
    hit.variables.insert(key("seat"), PathValue::Int(0));
    assert!(p.validate().is_err());
}

#[test]
fn a_clip_pasted_across_tracks_keeps_a_value_only_where_it_fits() {
    let (mut p, _) = four_box_chase(9000);
    // Track 3's Target declares `box` with two values; track 4's declares nothing.
    for (id, values) in [(TrackId(3), Some(range(0, 1))), (TrackId(4), None)] {
        let mut track = Track::new(id, "Other", 1);
        track.route = Route::single(BOXES);
        p.tracks.push(track);
        let hit = p
            .hit(id, BeatTime::ZERO, relative("/debug/id"), vec![])
            .unwrap();
        if let Some(values) = values {
            apply(
                &mut p,
                edit_target(
                    hit.definition.event().unwrap().device,
                    TargetEdit::AddVariable {
                        name: "box".into(),
                        values,
                    },
                ),
            );
        }
    }
    let clip = p[CHASE].slots[0].clip.clone().unwrap();
    let carried = Carried::from_clip(&p.definitions, &p[CHASE], &clip);
    let pins = |p: &Project, id: TrackId| -> Vec<Option<PathValue>> {
        p[id].slots[0]
            .clip
            .as_ref()
            .unwrap()
            .events
            .iter()
            .map(|h| h.variables.get(&key("box")).cloned())
            .collect()
    };
    let mut paste = |id: TrackId| {
        apply(
            &mut p,
            ProjectEdit::PasteClip {
                track: id,
                slot: 0,
                clip: Box::new(clip.clone()),
                carried: carried.clone(),
            },
        )
        .unpinned_hits
    };
    assert_eq!(paste(TrackId(3)), 2);
    assert_eq!(paste(TrackId(4)), 4);
    let n = |v| Some(PathValue::Int(v));
    assert_eq!(pins(&p, TrackId(3)), [n(0), n(1), None, None]);
    assert_eq!(pins(&p, TrackId(4)), [None, None, None, None]);
}

#[test]
fn variables_live_on_the_instance_and_copies_carry_them() {
    let (mut p, device) = four_box_chase(9000);
    let definition = p.target_view(device).unwrap().instance.definition;
    let before = p.definitions.get(definition).unwrap().clone();
    apply(
        &mut p,
        ProjectEdit::DuplicateDevices {
            devices: vec![device],
        },
    );
    // The definition never learns of the variable.
    assert_eq!(p.definitions.get(definition).unwrap(), &before);
    let copies: Vec<_> = p[CHASE]
        .targets(&p.definitions)
        .map(|t| (t.path().as_str().to_owned(), t.variables().to_vec()))
        .collect();
    assert_eq!(copies.len(), 2);
    assert_eq!(copies[0], copies[1]);
}

#[test]
fn a_set_round_trips_its_variables_pins_and_control_value() {
    let (mut p, device) = four_box_chase(9000);
    apply(
        &mut p,
        edit_target(
            device,
            TargetEdit::AddVariable {
                name: "group".into(),
                values: VariableValues::parse("strings, brass").unwrap(),
            },
        ),
    );
    p.target_view_mut(device).unwrap().instance_mut().variables[1].value =
        Some(PathValue::String("brass".into()));
    let dir = std::env::temp_dir().join(format!("qtable-path-variables-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("round-trip.ron");
    file::save(&path, &p).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let loaded = file::load(&path);
    // A value outside the variable's set is refused on load.
    std::fs::write(
        &path,
        text.replace("value: String(\"brass\")", "value: String(\"wind\")"),
    )
    .unwrap();
    let outside = file::load(&path);
    std::fs::remove_dir_all(&dir).unwrap();
    for written in [
        "version: 24,",
        "path: \"/{box}/{group}\"",
        "values: [Range(0, 3),]",
        "values: [Name(\"strings\"), Name(\"brass\")",
        "value: String(\"brass\")",
        "variables: {(\"box\"): Int(2)",
    ] {
        assert!(
            text.replace(['\n', ' '], "")
                .contains(&written.replace(' ', "")),
            "{written} not in {text}"
        );
    }
    assert_eq!(loaded.unwrap(), p);
    assert!(outside.is_err());
}

#[test]
fn a_lane_retyped_onto_another_target_keeps_a_value_only_where_it_fits() {
    // Two Targets on one track: the copy declares `box` with two values and an event `/other`.
    let (mut p, device) = four_box_chase(9000);
    apply(
        &mut p,
        ProjectEdit::DuplicateDevices {
            devices: vec![device],
        },
    );
    let copy = p[CHASE]
        .devices
        .iter()
        .map(|d| d.id)
        .find(|&d| d != device)
        .unwrap();
    let definition = p.target_view(copy).unwrap().instance.definition;
    apply(
        &mut p,
        ProjectEdit::EditDefinition {
            definition,
            edit: edit::DefinitionEdit::AddEvent {
                path: relative("/other"),
                name: "other".into(),
            },
        },
    );
    apply(
        &mut p,
        edit_target(
            copy,
            TargetEdit::SetVariableValues {
                variable: key("box"),
                values: range(0, 1),
            },
        ),
    );
    let report = apply(
        &mut p,
        ProjectEdit::EditLane {
            track: CHASE,
            slot: 0,
            edit: edit::LaneEdit::SetPath {
                lane: 0,
                path: "/other".into(),
            },
        },
    );
    assert_eq!(report.unpinned_hits, 2);
    let hits = &p[CHASE].slots[0].clip.as_ref().unwrap().events;
    assert!(
        hits.iter()
            .all(|h| h.definition.event().unwrap().device == copy)
    );
    let pins: Vec<_> = hits
        .iter()
        .map(|h| h.variables.get(&key("box")).cloned())
        .collect();
    let n = |v| Some(PathValue::Int(v));
    assert_eq!(pins, [n(0), n(1), None, None]);
}

#[test]
fn removing_a_variable_placed_twice_in_one_segment_takes_the_segment() {
    let (mut p, device) = four_box_chase(9000);
    apply(
        &mut p,
        edit_target(device, TargetEdit::SetPath("/k/{box}{box}/in".into())),
    );
    apply(
        &mut p,
        edit_target(device, TargetEdit::RemoveVariable(key("box"))),
    );
    assert_eq!(p.target_view(device).unwrap().path().as_str(), "/k/in");
}

#[test]
fn a_definition_is_not_made_relative_while_a_target_path_holds_braces() {
    let (mut p, device) = four_box_chase(9000);
    apply(
        &mut p,
        edit_target(device, TargetEdit::SetPath("/kites/{box}".into())),
    );
    let definition = p.target_view(device).unwrap().instance.definition;
    let make_relative = ProjectEdit::EditDefinition {
        definition,
        edit: edit::DefinitionEdit::MakeRelative {
            mount: Path::new("/kites").unwrap(),
        },
    };
    let error = refused(&p, make_relative.clone());
    assert!(error.contains("path variable"), "{error}");
    // Without braces the edit is judged by its own rules again: here, that the entries are
    // already relative.
    apply(
        &mut p,
        edit_target(device, TargetEdit::SetPath("/kites".into())),
    );
    let error = refused(&p, make_relative);
    assert!(!error.contains("path variable"), "{error}");
}

/// The example set with `from` replaced by `to`, loaded from a file as a hand edit would be.
fn load_edited(from: &str, to: &str) -> Result<Project, String> {
    load_edited_in(example_path(), from, to)
}

/// `set` with `from` replaced by `to`, loaded from a file as a hand edit would be.
fn load_edited_in(set: PathBuf, from: &str, to: &str) -> Result<Project, String> {
    let text = std::fs::read_to_string(set).unwrap();
    assert!(text.contains(from), "the example holds {from}");
    let edited = text.replacen(from, to, 1);
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "braces-{}.ron",
        std::process::id() ^ from.len() as u32
    ));
    std::fs::write(&path, edited).unwrap();
    let loaded = file::load(&path).map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&path);
    loaded
}

#[test]
fn loading_refuses_a_brace_outside_the_target_path_and_says_where() {
    // A track's Path: before this check it loaded and sent /{x}/1/debug/id.
    let track = load_edited(
        "                name: \"Chase\",\n                route",
        "                name: \"Chase\",\n                path: \"/{x}\",\n                route",
    )
    .expect_err("a brace in a track Path is refused");
    assert!(
        track.contains("the Path of track \"Chase\"")
            && track.contains("a path variable goes in the Target Path"),
        "{track}"
    );
    let entry = load_edited("Relative(\"/debug/id\")", "Relative(\"/debug/{box}\")")
        .expect_err("a brace in an entry path is refused");
    assert!(
        entry.contains("the path of event") && entry.contains("'{'"),
        "{entry}"
    );
    let closing = load_edited("Relative(\"/debug/id\")", "Relative(\"/debug/id}\")")
        .expect_err("a stray closing brace too");
    assert!(closing.contains("'}'"), "{closing}");
    // The Target Path's braces still load.
    file::load(example_path()).unwrap();
}

#[test]
fn every_other_path_that_reaches_an_address_refuses_a_brace_naming_itself() {
    // An output's Path, by hand.
    let output = load_edited(
        "                name: \"Boxes\",\n                colour",
        "                name: \"Boxes\",\n                path: \"/{x}\",\n                colour",
    )
    .expect_err("a brace in an output Path is refused");
    assert!(output.contains("the Path of output \"Boxes\""), "{output}");
    // A Particles message address, naming its track.
    let particles = load_edited_in(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/particles-small-groups.ron"),
        "Relative(\"/pt\")",
        "Relative(\"/p{t}\")",
    )
    .expect_err("a brace in a Particles address is refused");
    assert!(
        particles.contains("the address of Particles message \"/p{t}\" on track \""),
        "{particles}"
    );
    // A definition's parameter path: saving runs the same check as loading.
    let mut engine = Engine::new(file::load(example_path()).unwrap()).unwrap();
    let device = engine.project().tracks[0].devices[0].id;
    let add = ProjectEdit::edit_definition_of(
        engine.project(),
        device,
        edit::DefinitionEdit::AddParameter {
            path: OscAddress::Relative("/gain".into()),
            name: "Gain".into(),
        },
    )
    .unwrap();
    engine.execute(Command::Edit(add)).unwrap();
    let mut p = engine.project().clone();
    let definition = p.tracks[0].devices[0].kind.target().unwrap().definition;
    p.definitions.get_mut(definition).unwrap().parameters[0].path =
        OscAddress::Relative("/gain{box}".into());
    let saved = std::env::temp_dir().join(format!("qtable-braces-{}.ron", std::process::id()));
    let parameter = file::save(&saved, &p)
        .expect_err("a brace in a parameter path")
        .to_string();
    assert!(
        parameter.contains("the path of parameter \"Gain\" on Target \"Boxes\""),
        "{parameter}"
    );
    // A stored parameter output (only the test kinds keep one, a Probe's Level).
    let mut p = file::load(example_path()).unwrap();
    let mut probe = ProbeDevice::default();
    probe.level_output.address = "/level{box}".into();
    p.tracks[0]
        .devices
        .push(Device::new(DeviceId(99), DeviceKind::Probe(probe)));
    let stored = file::save(&saved, &p)
        .expect_err("a brace in a stored output")
        .to_string();
    assert!(
        stored.contains("the output path of a parameter on track \"Chase\""),
        "{stored}"
    );
    assert!(!saved.exists(), "nothing was written");
}

fn example_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/path-variable.ron")
}
