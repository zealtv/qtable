//! A Triggers row reads the Surface on its own track (decided 2026-12-21): checked against that
//! track when typed, read at the hit's beat when a clip hits it, at the moment of the press when
//! fired, and carried with a clip to another track, where it reads that track's Surface. One that
//! names nothing sends nothing and says so, as a message lane's does.
use qtable_engine::clock::{InternalClock, TempoClock};
use qtable_engine::edit::{self, DefinitionEdit, NewTriggerRow, ProjectEdit, TriggersEdit};
use qtable_engine::file;
use qtable_engine::model::*;
use qtable_engine::scheduler::{PlannedAction, Planner};
use rosc::{OscPacket, OscType};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const ONE: TrackId = TrackId(1);
const TWO: TrackId = TrackId(2);
const BARE: TrackId = TrackId(3);
const OUT: TrackId = TrackId(201);
const DEFINITION: DefinitionId = DefinitionId(1);
const LIST: DeviceId = DeviceId(21);

fn key(k: &str) -> EntryKey {
    EntryKey(k.into())
}

fn row() -> EventRef {
    EventRef {
        device: LIST,
        key: key("t1"),
    }
}

fn argument(k: &str) -> FieldDef {
    let mut field = FieldDef::new(FieldKey(k.into()), FieldType::Float, true);
    field.control = Control::Slider;
    field.range = Some([0.0, 1.0]);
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

/// `/opacity` and `/pos` (x, y, r).
fn definition() -> DefinitionData {
    let mut data = DefinitionData::new(DEFINITION, "Layer");
    data.parameters = vec![
        parameter("opacity", vec![argument("f1")]),
        parameter("pos", ["x", "y", "r"].map(argument).to_vec()),
    ];
    data
}

fn surface(id: u64, opacity: f64) -> Device {
    let mut instance = SurfaceDevice::new(DEFINITION);
    instance
        .values
        .set_number(&key("opacity"), &FieldKey("f1".into()), opacity);
    Device::new_surface(DeviceId(id), "Layer", instance)
}

fn clip(id: u64) -> Clip {
    let mut clip = Clip::new(
        ClipId(id),
        "Fade",
        BeatTime::from_beats(8).unwrap(),
        LIVE_CLIP_PALETTE[0],
    )
    .unwrap();
    clip.events = [0, 4]
        .into_iter()
        .map(|beat| Event {
            position: BeatTime::from_beats(beat).unwrap(),
            definition: row().into(),
            arguments: vec![],
            variables: Default::default(),
            chance: Default::default(),
        })
        .collect();
    clip
}

/// Track "One" (Surface opacity 0.8, a Triggers list with the row `/fade {surface.opacity} 2000`,
/// and a clip hitting it on beats 0 and 4), "Two" (a Surface at 0.3, no list) and "Bare" (nothing).
fn project(text: &str) -> Project {
    let mut definitions = Definitions::default();
    assert_eq!(definitions.add(definition()), DEFINITION);
    let track = |id: TrackId, name: &str| {
        let mut track = Track::new(id, name, 2);
        track.route = Route::single(OUT);
        track
    };
    let mut one = track(ONE, "One");
    one.devices.push(surface(11, 0.8));
    let mut list = TriggersDevice::default();
    list.entries
        .push(TriggerRow::parse(list.fresh_key(), "", text).unwrap());
    one.devices
        .push(Device::new(LIST, DeviceKind::Triggers(list)));
    one.slots[0].clip = Some(clip(7));
    let mut two = track(TWO, "Two");
    two.devices.push(surface(12, 0.3));
    let project = Project {
        definitions,
        tracks: vec![one, two, track(BARE, "Bare")],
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

fn edit_list(project: &mut Project, edit: TriggersEdit) -> Result<edit::EditReport, String> {
    apply(project, ProjectEdit::EditTriggers { device: LIST, edit })
}

fn change(project: &mut Project, text: &str) -> Result<edit::EditReport, String> {
    edit_list(
        project,
        TriggersEdit::Change {
            row: key("t1"),
            text: text.into(),
        },
    )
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

const FADE_0_8: [OscType; 2] = [OscType::Float(0.8), OscType::Int(2000)];

#[test]
fn a_row_is_checked_against_its_own_tracks_surface_when_typed() {
    let mut project = project("/fade {surface.opacity} 2000");
    // What the track has reads; either scope word.
    change(&mut project, "/fade {target.pos.y}").unwrap();
    change(&mut project, "/fade {surface.opacity} 2000").unwrap();
    edit_list(
        &mut project,
        TriggersEdit::Add {
            before: None,
            rows: vec![NewTriggerRow::message("/also {surface.opacity}")],
        },
    )
    .unwrap();
    // What it hasn't is refused with the resolver's reason, as a lane's is, for a new row and a
    // retyped one, and a block names its line.
    for text in ["/fade {surface.gone}", "/ok 1\n/fade {surface.gone}"] {
        let line = if text.contains('\n') { "Line 2: " } else { "" };
        let error = format!("{line}no parameter 'gone' on this track's Surface: opacity, pos");
        assert_eq!(
            change(&mut project, text).map(drop),
            Err(error.clone()),
            "{text}"
        );
        assert_eq!(
            edit_list(
                &mut project,
                TriggersEdit::Add {
                    before: None,
                    rows: vec![NewTriggerRow::message(text)],
                }
            )
            .map(drop),
            Err(error)
        );
    }
    assert_eq!(
        change(&mut project, "/fade {surface.pos}").map(drop),
        Err("pos has 3 arguments: surface.pos.x, surface.pos.y, surface.pos.r".into())
    );
    // The same words as a lane, and the better ones the track allows.
    assert_eq!(
        change(&mut project, "/fade {opacity}").map(drop),
        Err("did you mean {surface.opacity}?".into())
    );
    assert_eq!(
        change(&mut project, "/fade {surface.pos[1]}").map(drop),
        Err("name an argument by its key: surface.pos.x, surface.pos.y, surface.pos.r".into())
    );
    // One whose value an address can't be sure of is refused with a spelling that can.
    assert_eq!(
        change(&mut project, "/{surface.opacity}/x").map(drop),
        Err(
            "an address takes a whole number, and surface.opacity gives a Float; \
             write max(0, round(surface.opacity))"
                .into()
        )
    );
    // A track with no Surface refuses every one, a row with none still adds.
    let mut bare = project.clone();
    bare.tracks[2].devices.push(Device::new(
        DeviceId(30),
        DeviceKind::Triggers(TriggersDevice::default()),
    ));
    let add = |project: &mut Project, text: &str| {
        apply(
            project,
            ProjectEdit::EditTriggers {
                device: DeviceId(30),
                edit: TriggersEdit::Add {
                    before: None,
                    rows: vec![NewTriggerRow::message(text)],
                },
            },
        )
    };
    assert_eq!(
        add(&mut bare, "/fade {surface.opacity}").map(drop),
        Err("this track has no Surface".into())
    );
    add(&mut bare, "/fade 1").unwrap();
    project.validate().unwrap();
}

#[test]
fn a_row_that_names_nothing_can_be_retyped_around_the_reference_it_holds() {
    let mut project = project("/fade {surface.opacity} 2000");
    apply(
        &mut project,
        ProjectEdit::EditDefinition {
            definition: DEFINITION,
            edit: DefinitionEdit::RemoveEntries {
                keys: vec![key("opacity")],
            },
        },
    )
    .unwrap();
    // Its value changes around the reference, which still names nothing; so does its address.
    for text in ["/fade {surface.opacity} 1000", "/fader {surface.opacity}"] {
        let report = change(&mut project, text).expect("accepted");
        assert_eq!(report.still_dangling, 1, "{text}");
        assert_eq!(report.stranded_messages, 0, "it dangled before the edit");
    }
    // A reference the retyping adds is checked as any typed one.
    assert_eq!(
        change(&mut project, "/fade {surface.opacity} {surface.gone}").map(drop),
        Err("no parameter 'gone' on this track's Surface: pos".into())
    );
    assert_eq!(
        change(&mut project, "/fade 1").unwrap().still_dangling,
        0,
        "retyped to read nothing, it no longer dangles"
    );
}

#[test]
fn a_rows_hit_in_a_clip_sends_the_value_the_surface_holds_to_each_hit() {
    let project = project("/fade {surface.opacity} 2000");
    let sends = played(&project, ONE, 0);
    assert_eq!(
        sends.len(),
        2,
        "beats 0 and 4 in 2.5 s at 120 bpm: {sends:?}"
    );
    for args in sends {
        assert_eq!(args, Some(FADE_0_8.to_vec()));
    }
}

#[test]
fn removing_the_parameter_keeps_the_row_says_so_and_its_hits_send_nothing() {
    let mut project = project("/fade {surface.opacity} 2000");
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
    assert_eq!(report.stranded_messages, 1, "the row, counted as a message");
    assert_eq!(project.dangling_messages(), 1);
    let list = project.device(LIST).unwrap().1.triggers().unwrap();
    assert_eq!(
        list.row(&key("t1")).unwrap().text(),
        "/fade {surface.opacity} 2000",
        "kept as typed"
    );
    assert_eq!(
        played(&project, ONE, 0),
        vec![None, None],
        "each hit is consumed on time and sends nothing"
    );
    // The set saves and opens with the row flagged, not refused.
    assert_eq!(through_the_file(&project).dangling_messages(), 1);
    // Another edit to the track counts it once only, when it went.
    let report = apply(
        &mut project,
        ProjectEdit::EditDefinition {
            definition: DEFINITION,
            edit: DefinitionEdit::RemoveEntries {
                keys: vec![key("pos")],
            },
        },
    )
    .unwrap();
    assert_eq!(report.stranded_messages, 0);
    assert_eq!(project.dangling_messages(), 1);
}

#[test]
fn a_clip_copied_to_a_track_reads_that_tracks_surface_or_dangles_there() {
    let mut project = project("/fade {surface.opacity} 2000");
    let mut copy = |to: TrackId| {
        apply(
            &mut project,
            ProjectEdit::MoveClipsAcross {
                moves: vec![((ONE, 0), (to, 0))],
                copy: true,
            },
        )
        .unwrap()
        .stranded_messages
    };
    assert_eq!(copy(TWO), 0, "Two's Surface has the key");
    assert_eq!(copy(BARE), 1, "the bare track has no Surface");
    // Where the track has no list, the row's message goes with the clip as a lane of its own,
    // reading the track it lands on.
    let sends = played(&project, TWO, 0);
    assert_eq!(
        sends[0],
        Some(vec![OscType::Float(0.3), OscType::Int(2000)]),
        "Two's value, not One's"
    );
    assert_eq!(played(&project, BARE, 0), vec![None, None]);
    assert_eq!(project.dangling_messages(), 1);
    // And the original, on One, still reads One's.
    assert_eq!(played(&project, ONE, 0)[0], Some(FADE_0_8.to_vec()));
}

fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "qtable-row-references-{name}-{}.ron",
        std::process::id()
    ))
}

fn through_the_file(project: &Project) -> Project {
    // A name for each call: under `cargo test` the tests of one file share a process.
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = scratch(&format!("roundtrip-{call}"));
    file::save(&path, project).unwrap();
    let loaded = file::load(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    loaded
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v29-row-references.ron")
}

#[test]
fn a_rows_reference_stores_as_its_text_and_the_fixture_saves_byte_for_byte() {
    let mut project = project("/fade {surface.opacity} 2000");
    edit_list(
        &mut project,
        TriggersEdit::Add {
            before: None,
            rows: vec![NewTriggerRow::message(
                "/spot {target.pos.x} {target.pos.y}",
            )],
        },
    )
    .unwrap();
    let loaded = through_the_file(&project);
    let texts = |project: &Project| -> Vec<String> {
        project
            .device(LIST)
            .unwrap()
            .1
            .triggers()
            .unwrap()
            .entries
            .iter()
            .map(TriggerRow::text)
            .collect()
    };
    assert_eq!(
        texts(&loaded),
        [
            "/fade {surface.opacity} 2000",
            "/spot {target.pos.x} {target.pos.y}"
        ]
    );
    let text = std::fs::read_to_string(fixture()).unwrap();
    assert!(
        text.contains(r#"Expr("surface.opacity")"#),
        "stored as its text"
    );
    assert!(text.contains(r#"Expr("target.pos.y")"#), "and as typed");
    let set = file::load(fixture()).unwrap();
    assert_eq!(texts(&set), texts(&project));
    let path = scratch("fixture");
    file::save(&path, &set).unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        saved, text,
        "the current writer saves the fixture as it stands"
    );
    assert_eq!(set.dangling_messages(), 0);
    // A row naming nothing opens and is counted, not refused.
    let dangling = text.replacen(r#"Expr("surface.opacity")"#, r#"Expr("surface.gone")"#, 1);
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
    let mut project = project("/fade {surface.opacity} 2000");
    edit_list(
        &mut project,
        TriggersEdit::Add {
            before: None,
            rows: vec![NewTriggerRow::message(
                "/spot {target.pos.x} {target.pos.y}",
            )],
        },
    )
    .unwrap();
    // Loading seeds every argument's default, so the fixture holds the set as loaded.
    file::save(fixture(), &through_the_file(&project)).unwrap();
}
