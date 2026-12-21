//! A message that reads a Target value (`{target.opacity}`), as the GUI shows it: the lane's
//! flag where it names nothing, its type tag and Info lines, Copy Reference on the Target face,
//! and the status bar's three warnings (decided 2026-12-20).
use super::*;
use crate::app::App;
use crate::context_menu::{Entry, MenuTarget};
use crate::info::{EntryRef, Subject};
use crate::inspector::event_editor::lanes::Identity;
use crate::inspector::message_line::Source;
use crate::messages::Message;
use qtable_engine::edit::{DefinitionEdit, ProjectEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use std::time::{Duration, Instant};

const LAYER: TrackId = TrackId(1);
const OUT: TrackId = TrackId(201);
const TARGET: DeviceId = DeviceId(1);

fn parameter(key: &str, name: &str, fields: &[&str]) -> ParameterDef {
    ParameterDef {
        key: EntryKey(key.into()),
        name: name.into(),
        path: OscAddress::Relative(format!("/{key}")),
        description: String::new(),
        fields: fields
            .iter()
            .map(|key| {
                let mut field = FieldDef::new(FieldKey((*key).into()), FieldType::Float, true);
                field.range = Some([0.0, 1.0]);
                if fields.len() > 1 {
                    field.name = (*key).into();
                }
                field
            })
            .collect(),
        send_mode: SendMode::Continuous,
        source: None,
    }
}

/// A track "Layer" whose Target has `opacity` (holding 0.8) and `pos` (`x`, `y`), and whose
/// slot 0 holds a looping clip "Fade" with a hit on each of its message lanes, `texts`. Nothing
/// checks the lanes, so one may name what the Target doesn't have.
fn project(port: u16, texts: &[&str]) -> Project {
    let mut p = Project {
        tempo: Tempo::new(120.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        ..Project::default()
    };
    p.outputs
        .push(Track::new_output(OUT, "Out", "127.0.0.1", port));
    let mut track = Track::new(LAYER, "Layer", 1);
    track.route = Route::single(OUT);
    let definition = track
        .first_target_mut_or_insert(&mut p.definitions, || TARGET)
        .into_definition();
    definition
        .parameters
        .push(parameter("opacity", "Opacity", &["f1"]));
    definition
        .parameters
        .push(parameter("pos", "Pos", &["x", "y"]));
    let beat = BeatTime::from_beats(1).unwrap().ticks();
    let mut clip = Clip::new(ClipId(7), "Fade", BeatTime(2 * beat), LIVE_CLIP_PALETTE[0]).unwrap();
    for (i, text) in texts.iter().enumerate() {
        let key = MessageKey(format!("m{}", i + 1));
        clip.lanes.push(Lane::Message(
            MessageLane::parse(key.clone(), text).unwrap(),
        ));
        clip.events.push(Event {
            position: BeatTime(0),
            definition: HitRef::Message(key),
            arguments: vec![],
            variables: Default::default(),
        });
    }
    track.slots[0].clip = Some(clip);
    p.tracks.push(track);
    p.seed_values();
    qtable_engine::edit::apply(
        &mut p,
        ProjectEdit::SetParameter {
            target: parameter_ref("opacity"),
            values: vec![(FieldKey("f1".into()), 0.8)],
        },
    )
    .unwrap();
    p
}

const READS: &str = "/event {target.opacity}";
const GONE: &str = "/event {target.gone}";

fn parameter_ref(key: &str) -> ParameterRef {
    ParameterRef {
        track: LAYER,
        device: DeviceRef::Chain(TARGET),
        key: ParameterKey(key.into()),
    }
}

fn field(parameter: &str, field: &str) -> FieldRef {
    FieldRef {
        parameter: parameter_ref(parameter),
        field: FieldKey(field.into()),
    }
}

fn app(project: Project) -> App {
    App::new(Engine::new(project).unwrap(), "120".into(), None)
}

fn lane(key: &str) -> Source {
    Source {
        track: LAYER,
        slot: 0,
        lane: Identity::Message(MessageKey(key.into())),
        items: vec![],
    }
}

/// The argument a message typed with `text` as its one argument reads on the layer.
fn read_back(project: &Project, text: &str) -> FieldRef {
    let lane = MessageLane::parse(MessageKey("m9".into()), &format!("/x {text}")).unwrap();
    let reference = lane.references().next().expect("a reference");
    let track = project.track(LAYER).unwrap();
    let resolved = track
        .resolve_reference(&project.definitions, reference)
        .unwrap();
    FieldRef {
        parameter: resolved.parameter_ref(LAYER),
        field: resolved.field.key.clone(),
    }
}

#[test]
fn copy_reference_gives_the_text_that_reads_the_argument_clicked() {
    let project = project(9000, &[]);
    for (clicked, text) in [
        (field("opacity", "f1"), "{target.opacity}"),
        (field("pos", "x"), "{target.pos.x}"),
        (field("pos", "y"), "{target.pos.y}"),
    ] {
        let copied = of(&project, &clicked).unwrap();
        assert_eq!(copied.text, text);
        assert_eq!(copied.reads, Ok(()));
        assert_eq!(read_back(&project, &copied.text), clicked);
    }
    // A path variable's argument is read in braces in a path, not by a message.
    assert_eq!(of(&project, &field(TARGET_PATH, "box")), None);
}

#[test]
fn the_argument_menu_offers_copy_reference_for_a_target_parameter() {
    let app = app(project(9000, &[]));
    let entries = crate::context_menu::current_entries(
        &app,
        MenuTarget::Argument {
            subject: Subject::TargetField(
                EntryRef::Parameter(parameter_ref("pos")),
                FieldKey("y".into()),
            ),
            revision: app.engine.project_revision(),
        },
    );
    let copy = entries.iter().find_map(|entry| match entry {
        Entry::Command {
            label: "Copy Reference",
            message,
            enabled,
            ..
        } => Some((message.clone(), *enabled)),
        _ => None,
    });
    assert!(
        matches!(copy, Some((Message::CopyReference(ref text), true)) if text == "{target.pos.y}"),
        "{copy:?}"
    );
}

#[test]
fn copy_reference_is_unavailable_where_two_targets_answer_to_the_key() {
    let mut project = project(9000, &[]);
    // A second Target sharing the first's definition.
    let mut second = project[LAYER].devices[0].clone();
    second.id = project.next_device_id();
    project[LAYER].devices.push(second);
    let copied = of(&project, &field("opacity", "f1")).unwrap();
    assert_eq!(copied.text, "{target.opacity}");
    assert_eq!(
        copied.reads,
        Err("two Targets on this track have a parameter 'opacity'".to_owned())
    );
    assert_eq!(
        info_line(&[copied]).unwrap(),
        "In a message: {target.opacity} reads nothing here: two Targets on this track have a \
         parameter 'opacity'"
    );
}

#[test]
fn a_target_parameter_s_info_says_how_a_message_reads_it() {
    let project = project(9000, &[]);
    let line = |subject: Subject| crate::info::reference_line_of(&project, &subject);
    assert_eq!(
        line(Subject::TargetField(
            EntryRef::Parameter(parameter_ref("opacity")),
            FieldKey("f1".into())
        ))
        .as_deref(),
        Some("In a message: {target.opacity}")
    );
    assert_eq!(
        line(Subject::TargetEntry(EntryRef::Parameter(parameter_ref(
            "pos"
        ))))
        .as_deref(),
        Some("In a message: {target.pos.x}, {target.pos.y}")
    );
}

#[test]
fn a_message_lane_s_info_tells_each_reference_on_its_track() {
    let project = project(9000, &["/event 0.0 {target.opacity} {target.pos.y}", GONE]);
    assert_eq!(
        crate::info::expression_lines(&project, &lane("m1")),
        [
            "target.opacity: Opacity on Layer, a Float, read at each send; now 0.80",
            "target.pos.y: Pos y on Layer, a Float, read at each send; now 0.00",
        ]
    );
    assert_eq!(
        crate::info::expression_lines(&project, &lane("m2")),
        ["target.gone: no such parameter on this track's Target; sends nothing"]
    );
}

/// A reference whose parameter is there but that still names nothing says why: two Targets have
/// the parameter, or it has several arguments and the reference names none.
#[test]
fn a_message_lane_s_info_names_why_a_reference_reads_nothing() {
    let mut project = project(9000, &["/event {target.pos}", READS]);
    assert_eq!(
        crate::info::expression_lines(&project, &lane("m1")),
        ["target.pos: pos has 2 arguments: target.pos.x, target.pos.y; sends nothing"]
    );
    let mut second = project[LAYER].devices[0].clone();
    second.id = project.next_device_id();
    project[LAYER].devices.push(second);
    assert_eq!(
        crate::info::expression_lines(&project, &lane("m2")),
        ["target.opacity: two Targets on this track have a parameter 'opacity'; sends nothing"]
    );
}

#[test]
fn the_message_line_tags_a_reference_with_its_parameter_s_type() {
    let project = project(9000, &[READS, GONE]);
    let tags = |key: &str| -> Vec<String> {
        crate::inspector::message_line::of_source(&project, &lane(key))
            .unwrap()
            .arguments
            .into_iter()
            .map(|argument| argument.tag)
            .collect()
    };
    assert_eq!(tags("m1"), ["f"]);
    // One that names nothing here has no type to tell.
    assert_eq!(tags("m2"), [""]);
}

#[test]
fn a_lane_that_reads_nothing_is_flagged() {
    let project = project(9000, &[READS, GONE]);
    let clip = project.clip(LAYER, 0).unwrap();
    let model = crate::inspector::lane_model::LaneModel::build(&project, LAYER, clip);
    let flags: Vec<_> = model.rows.iter().map(|row| row.dangling).collect();
    assert_eq!(flags, [false, true]);
}

#[test]
fn a_set_that_opens_holding_dangling_messages_says_how_many() {
    let one = app(project(9000, &[READS, GONE]));
    assert_eq!(
        one.status.message(),
        Some("1 message refers to a parameter its track doesn't have")
    );
    let two = app(project(9000, &[GONE, "/other {target.pos.z}"]));
    assert_eq!(
        two.status.message(),
        Some("2 messages refer to parameters their tracks don't have")
    );
    assert_eq!(app(project(9000, &[READS])).status.message(), None);
}

#[test]
fn an_edit_that_strands_a_message_says_so() {
    let mut app = app(project(9000, &[READS]));
    let definition = app.project().tracks[0].devices[0].definition_id().unwrap();
    let report = crate::edit_actions::run_edit_report(
        &mut app,
        Command::Edit(ProjectEdit::EditDefinition {
            definition,
            edit: DefinitionEdit::RemoveEntries {
                keys: vec![EntryKey("opacity".into())],
            },
        }),
        None,
    )
    .expect("the removal is accepted");
    assert_eq!(report.stranded_messages, 1);
    assert_eq!(
        app.status.message(),
        Some("1 message now refers to a parameter its track doesn't have")
    );
    // The Target face's Delete says what it removed first.
    crate::edit_actions::notify_removal(&mut app, &report, "Opacity");
    assert_eq!(
        app.status.message(),
        Some("Removed Opacity; 1 message now refers to a parameter its track doesn't have")
    );
}

/// `project` with a second track, "Bare", holding no Target, and two scenes.
fn with_bare_track(texts: &[&str]) -> App {
    let mut p = project(9000, texts);
    p.scenes.push(Scene::new(SceneId(2), "Two"));
    p.tracks[0].slots.push(Default::default());
    let mut bare = Track::new(BARE, "Bare", 2);
    bare.route = Route::single(OUT);
    p.tracks.push(bare);
    app(p)
}

const BARE: TrackId = TrackId(2);

fn grid(app: &mut App, action: crate::grid::Action) {
    let _ = crate::update::update(app, Message::Grid(action));
}

#[test]
fn a_paste_or_block_drag_to_a_track_without_the_key_says_the_message_now_refers_to_nothing() {
    const NOW: &str = "1 message now refers to a parameter its track doesn't have";
    let at = |track, slot| crate::grid::Selection { track, slot };
    // One clip copied and pasted.
    let mut app = with_bare_track(&[READS]);
    grid(&mut app, crate::grid::Action::Select(LAYER, 0));
    crate::clip_actions::copy(&mut app);
    grid(&mut app, crate::grid::Action::Select(BARE, 0));
    crate::clip_actions::paste(&mut app);
    assert!(app.project().clip(BARE, 0).is_some(), "pasted");
    assert_eq!(app.status.message(), Some(NOW));
    // A block (the clip and the empty slot below it) copied and pasted.
    let mut app = with_bare_track(&[READS]);
    grid(&mut app, crate::grid::Action::Select(LAYER, 0));
    grid(
        &mut app,
        crate::grid::Action::ClickClip {
            track: LAYER,
            slot: 1,
            range: true,
        },
    );
    crate::clip_actions::copy(&mut app);
    grid(&mut app, crate::grid::Action::Select(BARE, 0));
    crate::clip_actions::paste(&mut app);
    assert!(app.project().clip(BARE, 0).is_some(), "pasted");
    assert_eq!(
        app.status.message().map(str::to_owned),
        Some(format!("Pasted 1 clip; {NOW}"))
    );
    // A block drag, moved and copied.
    for (copy, verb) in [(false, "Moved"), (true, "Copied")] {
        let mut app = with_bare_track(&[READS]);
        grid(
            &mut app,
            crate::grid::Action::DropBlock {
                from: at(LAYER, 0),
                moves: vec![(at(LAYER, 0), at(BARE, 1))],
                copy,
            },
        );
        assert!(app.project().clip(BARE, 1).is_some(), "{verb}");
        assert_eq!(
            app.status.message().map(str::to_owned),
            Some(format!("{verb} 1 clip; {NOW}"))
        );
    }
}

#[test]
fn an_undo_or_redo_that_strands_a_message_says_so() {
    const NOW: &str = "; 1 message now refers to a parameter its track doesn't have";
    let mut app = app(project(9000, &[READS]));
    let definition = app.project().tracks[0].devices[0].definition_id().unwrap();
    crate::edit_actions::run_edit_report(
        &mut app,
        Command::Edit(ProjectEdit::EditDefinition {
            definition,
            edit: DefinitionEdit::RemoveEntries {
                keys: vec![EntryKey("opacity".into())],
            },
        }),
        None,
    )
    .expect("the removal is accepted");
    // Undo heals the lane, and says only what it undid.
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(app.project().dangling_messages(), 0);
    let healed = app.status.message().unwrap().to_owned();
    assert!(
        healed.starts_with("Undo: ") && !healed.contains("refers"),
        "{healed}"
    );
    // Redo strands it again.
    let _ = crate::undo::update(&mut app, crate::undo::Step::Redo);
    assert_eq!(app.project().dangling_messages(), 1);
    let redone = app.status.message().unwrap();
    assert!(
        redone.starts_with("Redo: ") && redone.ends_with(NOW),
        "{redone}"
    );
    // An undo that takes back a healing strands it too.
    crate::edit_actions::run_edit_report(
        &mut app,
        Command::Edit(ProjectEdit::EditDefinition {
            definition,
            edit: DefinitionEdit::AddParameter {
                path: OscAddress::Relative("/opacity".into()),
                name: String::new(),
            },
        }),
        None,
    )
    .expect("the parameter is added");
    assert_eq!(app.project().dangling_messages(), 0);
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    let undone = app.status.message().unwrap();
    assert!(
        undone.starts_with("Undo: ") && undone.ends_with(NOW),
        "{undone}"
    );
}

#[test]
fn retyping_a_message_that_still_names_nothing_is_accepted_and_says_so() {
    let mut app = app(project(9000, &["/event 0.0 {target.gone} 3000"]));
    let text = |app: &App| {
        app.project().clip(LAYER, 0).unwrap().lanes[0]
            .message()
            .unwrap()
            .text()
    };
    let retype = |app: &mut App, text: &str| {
        crate::edit_actions::run_edit_report(
            app,
            Command::Edit(ProjectEdit::EditLane {
                track: LAYER,
                slot: 0,
                edit: qtable_engine::edit::LaneEdit::SetMessage {
                    lane: MessageKey("m1".into()),
                    text: text.into(),
                },
            }),
            None,
        )
    };
    app.status.clear();
    let report = retype(&mut app, "/event 0.0 {target.gone} 2000").expect("accepted");
    assert_eq!(report.still_dangling, 1);
    assert_eq!(text(&app), "/event 0.0 {target.gone} 2000");
    assert_eq!(
        app.status.message(),
        Some("1 message refers to a parameter its track doesn't have"),
        "a warning, not a refusal, and not \"now\": it dangled before"
    );
    crate::edit_actions::execute(&mut app, Command::Undo);
    assert_eq!(text(&app), "/event 0.0 {target.gone} 3000", "one undo step");
    crate::edit_actions::execute(&mut app, Command::Redo);
    assert_eq!(text(&app), "/event 0.0 {target.gone} 2000");
    // Retyped to read what the track has, it says nothing.
    app.status.clear();
    retype(&mut app, "/event 0.0 {target.opacity} 2000").expect("accepted");
    assert_eq!(app.status.message(), None);
    assert_eq!(app.project().dangling_messages(), 0);
}

#[test]
fn a_hit_skipped_at_play_reaches_the_status_bar_once_per_launch() {
    // A receiver listens on the output's port, so the Target's own sends meet no refusal.
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let mut app = app(project(receiver.addr().port(), &[GONE]));
    app.status.clear();
    for launch in 1..=2 {
        crate::edit_actions::execute(
            &mut app,
            Command::LaunchClip {
                track: LAYER,
                slot: 0,
            },
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            app.engine.poll_events();
            app.snapshot = app.engine.snapshot();
            if app.snapshot.status.warning_count >= launch || Instant::now() > deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // The clip loops every second: the warning stays one through two more passes.
        std::thread::sleep(Duration::from_millis(1200));
        app.engine.poll_events();
        let _ = crate::update::update(&mut app, Message::Tick);
        assert_eq!(app.snapshot.status.warning_count, launch);
        assert_eq!(
            app.status.message(),
            Some("Clip 'Fade' skipped /event: no target.gone on this track")
        );
        app.status.clear();
    }
}

/// Writes `tests/fixtures/target-values.ron`, the captures' set: a lane that reads the
/// Target's opacity, then one that also names a parameter the Target doesn't have. Run once by
/// hand (`--ignored`) when its shape changes.
#[test]
#[ignore]
fn write_the_capture_fixture() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/target-values.ron");
    let project = project(
        9000,
        &[
            "/event 0.0 {target.opacity} 3000",
            "/fade {target.pos.y} {target.gone}",
        ],
    );
    // Loading seeds every argument's default, so the fixture holds the set as loaded.
    qtable_engine::file::save(&path, &project).unwrap();
    let loaded = qtable_engine::file::load(&path).unwrap();
    qtable_engine::file::save(&path, &loaded).unwrap();
}
