//! A message that reads a Surface value (`{target.opacity}`), as the GUI shows it: the lane's
//! flag where it names nothing, its type tag and Info lines, Copy Reference on the Surface face,
//! and the status bar's three warnings (decided 2026-12-20).
use super::*;
use crate::app::App;
use crate::context_menu::{Entry, MenuTarget};
use crate::info::{EntryRef, Subject};
use crate::inspector::event_editor::lanes::Identity;
use crate::inspector::message_line::Source;
use crate::messages::Message;
use qtable_engine::edit::{DefinitionEdit, ProjectEdit, SurfaceEdit};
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

/// A track "Layer" whose Surface has `opacity` (holding 0.8) and `pos` (`x`, `y`), and whose
/// slot 0 holds a looping clip "Fade" with a hit on each of its message lanes, `texts`. Nothing
/// checks the lanes, so one may name what the Surface doesn't have.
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
        .first_surface_mut_or_insert(&mut p.definitions, || TARGET)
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
            chance: Default::default(),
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
        (field("opacity", "f1"), "{surface.opacity}"),
        (field("pos", "x"), "{surface.pos.x}"),
        (field("pos", "y"), "{surface.pos.y}"),
    ] {
        let copied = of(&project, &clicked).unwrap();
        assert_eq!(copied.text, text);
        assert_eq!(copied.reads, Ok(()));
        assert_eq!(read_back(&project, &copied.text), clicked);
    }
    // A variable the Surface doesn't have.
    assert_eq!(of(&project, &field(TARGET_PATH, "box")), None);
}

/// `project` with a variable made as + Var makes one and renamed `box`, holding 2.
fn with_box(texts: &[&str]) -> Project {
    let mut p = project(9000, texts);
    let edit = |edit| ProjectEdit::EditSurface {
        device: TARGET,
        edit,
    };
    let key = VariableKey("var".into());
    for edit in [
        edit(SurfaceEdit::AddVariable {
            name: "var".into(),
            values: VariableValues::range(0, 48),
        }),
        edit(SurfaceEdit::RenameVariable {
            variable: key,
            name: "box".into(),
        }),
        ProjectEdit::SetParameter {
            target: parameter_ref(TARGET_PATH),
            values: vec![(FieldKey("var".into()), 2.0)],
        },
    ] {
        qtable_engine::edit::apply(&mut p, edit).unwrap();
    }
    p
}

#[test]
fn the_path_cell_offers_copy_reference_by_the_name_it_shows() {
    let cell = || {
        Subject::SurfaceField(
            EntryRef::Parameter(parameter_ref(TARGET_PATH)),
            FieldKey("var".into()),
        )
    };
    let copy = |project: Project| {
        let app = app(project);
        let entries = crate::context_menu::current_entries(
            &app,
            MenuTarget::Argument {
                subject: cell(),
                revision: app.engine.project_revision(),
            },
        );
        entries.into_iter().find_map(|entry| match entry {
            Entry::Command {
                label: "Copy Reference",
                message,
                enabled,
                ..
            } => Some((message, enabled)),
            _ => None,
        })
    };
    let mut p = with_box(&[]);
    let copied = copy(p.clone());
    assert!(
        matches!(copied, Some((Message::CopyReference(ref text), true)) if text == "{var.box}"),
        "{copied:?}"
    );
    assert_eq!(
        crate::info::reference_line_of(&p, &cell()).as_deref(),
        Some("In a message: {var.box}")
    );
    // A second Surface that shows a `box` too: neither can be read.
    let mut second = p[LAYER].devices[0].clone();
    second.id = p.next_device_id();
    p[LAYER].devices.push(second);
    assert!(matches!(copy(p.clone()), Some((_, false))));
    assert_eq!(
        crate::info::reference_line_of(&p, &cell()).as_deref(),
        Some(
            "In a message: {var.box} reads nothing here: two Surfaces on this track have a \
             variable 'box'"
        )
    );
}

#[test]
fn a_lane_that_reads_a_path_variable_says_so_and_a_rename_says_what_it_rewrote() {
    let texts = [
        "/{path.box}/x {path.box} {path.box + 1}",
        "/{path.gone}/x 1",
    ];
    let mut app = app(with_box(&texts));
    let lines =
        |app: &App, key: &str| crate::info::expression_lines(app.project(), &[], &lane(key), None);
    const READ: &str =
        "path.box: variable box on Layer, a whole number from 0 to 48, read at each send; now 2";
    assert_eq!(
        lines(&app, "m1"),
        [
            READ,
            READ,
            "path.box + 1: an Int from 1 to 49, worked out at each send; now 3"
        ]
    );
    assert_eq!(
        lines(&app, "m2"),
        ["path.gone: no such variable on this track's Surface; sends nothing"]
    );
    crate::edit_actions::run_edit_report(
        &mut app,
        Command::Edit(ProjectEdit::EditSurface {
            device: TARGET,
            edit: SurfaceEdit::RenameVariable {
                variable: VariableKey("var".into()),
                name: "seat".into(),
            },
        }),
        None,
    )
    .expect("the rename is accepted");
    assert_eq!(
        app.status.message(),
        Some("1 message now reads it by the new name")
    );
}

#[test]
fn the_argument_menu_offers_copy_reference_for_a_surface_parameter() {
    let app = app(project(9000, &[]));
    let entries = crate::context_menu::current_entries(
        &app,
        MenuTarget::Argument {
            subject: Subject::SurfaceField(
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
        matches!(copy, Some((Message::CopyReference(ref text), true)) if text == "{surface.pos.y}"),
        "{copy:?}"
    );
}

#[test]
fn copy_reference_is_unavailable_where_two_surfaces_answer_to_the_key() {
    let mut project = project(9000, &[]);
    // A second Surface sharing the first's definition.
    let mut second = project[LAYER].devices[0].clone();
    second.id = project.next_device_id();
    project[LAYER].devices.push(second);
    let copied = of(&project, &field("opacity", "f1")).unwrap();
    assert_eq!(copied.text, "{surface.opacity}");
    assert_eq!(
        copied.reads,
        Err("two Surfaces on this track have a parameter 'opacity'".to_owned())
    );
    assert_eq!(
        info_line(&[copied]).unwrap(),
        "In a message: {surface.opacity} reads nothing here: two Surfaces on this track have a \
         parameter 'opacity'"
    );
}

/// Told apart by their names, each of the two gives the text that names it, and pasted into a
/// message that text reads this very argument.
#[test]
fn copy_reference_names_the_surface_where_two_have_the_key() {
    let mut project = project(9000, &["/a 1", "/b 1"]);
    project[LAYER].devices[0].name = "Layer A".into();
    let mut second = project[LAYER].devices[0].clone();
    second.id = project.next_device_id();
    second.name = "Layer \"B\"".into();
    let there = second.id;
    project[LAYER].devices.push(second);
    let copied = of(&project, &field("opacity", "f1")).unwrap();
    assert_eq!(copied.text, r#"{surface("Layer A").opacity}"#);
    assert_eq!(copied.reads, Ok(()));
    let mut other = field("pos", "y");
    other.parameter.device = DeviceRef::Chain(there);
    let copied = of(&project, &other).unwrap();
    assert_eq!(copied.text, r#"{surface("Layer \"B\"").pos.y}"#);
    assert_eq!(copied.reads, Ok(()));
    let inner = copied.text.trim_start_matches('{').trim_end_matches('}');
    let read = Expression::parse(inner, Place::Argument).unwrap();
    let resolved = project[LAYER]
        .resolve_reference(&project.definitions, read.reference().unwrap())
        .unwrap();
    assert_eq!(resolved.surface.id(), there);
    let line = crate::info::reference_line_of(
        &project,
        &Subject::SurfaceField(
            EntryRef::Parameter(parameter_ref("opacity")),
            FieldKey("f1".into()),
        ),
    );
    assert_eq!(
        line.as_deref(),
        Some(r#"In a message: {surface("Layer A").opacity}"#)
    );
}

#[test]
fn a_lane_that_names_its_surface_says_what_it_reads() {
    let text =
        r#"/x {surface("Layer A").opacity} {surface("Layer A").gone} {surface("Gone").pos.x}"#;
    let mut project = project(9000, &[text]);
    project[LAYER].devices[0].name = "Layer A".into();
    let mut app = app(project);
    let lines = |app: &App| crate::info::expression_lines(app.project(), &[], &lane("m1"), None);
    assert_eq!(
        lines(&app),
        [
            r#"surface("Layer A").opacity: Opacity on Layer, a Float, read at each send; now 0.80"#,
            r#"surface("Layer A").gone: no such parameter on Surface 'Layer A'; sends nothing"#,
            r#"surface("Gone").pos.x: no Surface 'Gone' on this track; sends nothing"#,
        ]
    );
    crate::edit_actions::run_edit_report(
        &mut app,
        Command::Edit(ProjectEdit::RenameDevice {
            device: TARGET,
            name: "Haze".into(),
        }),
        None,
    )
    .expect("the rename is accepted");
    assert_eq!(
        lines(&app)[0],
        r#"surface("Haze").opacity: Opacity on Layer, a Float, read at each send; now 0.80"#
    );
}

/// Renaming a Surface from its title bar rewrites the messages that name it, and says how many; with
/// no name to give them, it says how many are left reading nothing.
#[test]
fn renaming_a_surface_a_message_names_says_so_in_the_status_bar() {
    let mut project = project(9000, &[r#"/x {surface("Layer A").opacity}"#]);
    project[LAYER].devices[0].name = "Layer A".into();
    let mut app = app(project);
    app.device_chain.renaming = Some(crate::device_chain::Renaming::Device(TARGET));
    app.device_chain.draft = "Haze".into();
    crate::device_chain::commit_rename(&mut app);
    assert_eq!(app.project()[LAYER].devices[0].name, "Haze");
    assert_eq!(
        app.status.message(),
        Some("1 message now reads it by the new name")
    );
    app.device_chain.renaming = Some(crate::device_chain::Renaming::Device(TARGET));
    app.device_chain.draft = String::new();
    crate::device_chain::commit_rename(&mut app);
    assert_eq!(
        app.status.message(),
        Some("1 message now refers to a parameter or variable its track doesn't have")
    );
}

#[test]
fn a_surface_parameter_s_info_says_how_a_message_reads_it() {
    let project = project(9000, &[]);
    let line = |subject: Subject| crate::info::reference_line_of(&project, &subject);
    assert_eq!(
        line(Subject::SurfaceField(
            EntryRef::Parameter(parameter_ref("opacity")),
            FieldKey("f1".into())
        ))
        .as_deref(),
        Some("In a message: {surface.opacity}")
    );
    assert_eq!(
        line(Subject::SurfaceEntry(EntryRef::Parameter(parameter_ref(
            "pos"
        ))))
        .as_deref(),
        Some("In a message: {surface.pos.x}, {surface.pos.y}")
    );
}

#[test]
fn a_message_lane_s_info_tells_each_reference_on_its_track() {
    let project = project(9000, &["/event 0.0 {target.opacity} {target.pos.y}", GONE]);
    assert_eq!(
        crate::info::expression_lines(&project, &[], &lane("m1"), None),
        [
            "target.opacity: Opacity on Layer, a Float, read at each send; now 0.80",
            "target.pos.y: Pos y on Layer, a Float, read at each send; now 0.00",
        ]
    );
    assert_eq!(
        crate::info::expression_lines(&project, &[], &lane("m2"), None),
        ["target.gone: no such parameter on this track's Surface; sends nothing"]
    );
}

/// A reference whose parameter is there but that still names nothing says why: two Surfaces have
/// the parameter, or it has several arguments and the reference names none.
#[test]
fn a_message_lane_s_info_names_why_a_reference_reads_nothing() {
    let mut project = project(9000, &["/event {target.pos}", READS]);
    assert_eq!(
        crate::info::expression_lines(&project, &[], &lane("m1"), None),
        ["target.pos: pos has 2 arguments: target.pos.x, target.pos.y; sends nothing"]
    );
    let mut second = project[LAYER].devices[0].clone();
    second.id = project.next_device_id();
    project[LAYER].devices.push(second);
    assert_eq!(
        crate::info::expression_lines(&project, &[], &lane("m2"), None),
        ["target.opacity: two Surfaces on this track have a parameter 'opacity'; sends nothing"]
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

/// An expression round a Surface value says what it gives on its track, and its value now where
/// the values it reads settle it; then each of them, once.
#[test]
fn a_message_lane_s_info_tells_an_expression_and_what_it_reads() {
    let project = project(
        9000,
        &[
            "/event {surface.opacity * 0.5}",
            "/event {pick(0, surface.opacity)} {surface.opacity + surface.pos.x}",
            "/at/{clamp(round(surface.opacity * 100), 0, 48)}/on {round(surface.opacity)}",
            "/event {surface.gone * 2}",
            "/{surface.opacity}/on",
        ],
    );
    let opacity = "surface.opacity: Opacity on Layer, a Float, read at each send; now 0.80";
    let lines = |key: &str| crate::info::expression_lines(&project, &[], &lane(key), None);
    assert_eq!(
        lines("m1"),
        [
            "surface.opacity * 0.5: a Float, worked out at each send; now 0.40",
            opacity
        ]
    );
    // One that draws has no one value now.
    assert_eq!(
        lines("m2"),
        [
            "pick(0, surface.opacity): one of 2 values, chosen at each send",
            opacity,
            "surface.opacity + surface.pos.x: a Float, worked out at each send; now 0.80",
            "surface.pos.x: Pos x on Layer, a Float, read at each send; now 0.00",
        ]
    );
    assert_eq!(
        lines("m3"),
        [
            "clamp(round(surface.opacity * 100), 0, 48): a whole number from 0 to 48, worked out \
             at each send; now 48",
            opacity,
            "round(surface.opacity): an Int, worked out at each send; now 1",
        ]
    );
    assert_eq!(
        lines("m4"),
        [
            "surface.gone * 2: no parameter 'gone' on this track's Surface: opacity, pos; sends \
             nothing",
            "surface.gone: no such parameter on this track's Surface; sends nothing",
        ]
    );
    assert_eq!(
        lines("m5")[0],
        "surface.opacity: an address takes a whole number, and surface.opacity gives a Float; \
         write max(0, round(surface.opacity)); sends nothing"
    );
}

#[test]
fn the_message_line_tags_an_expression_with_what_it_gives_on_its_track() {
    let project = project(
        9000,
        &[
            "/event {surface.opacity * 2} {round(surface.opacity)} {pick(0, surface.opacity)} \
             {chance(surface.opacity)}",
            "/event {surface.gone * 2}",
        ],
    );
    let tags = |key: &str| -> Vec<String> {
        crate::inspector::message_line::of_source(&project, &lane(key))
            .unwrap()
            .arguments
            .into_iter()
            .map(|argument| argument.tag)
            .collect()
    };
    assert_eq!(tags("m1"), ["f", "i", "f", "T"]);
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
        Some("1 message refers to a parameter or variable its track doesn't have")
    );
    let two = app(project(9000, &[GONE, "/other {target.pos.z}"]));
    assert_eq!(
        two.status.message(),
        Some("2 messages refer to parameters or variables their tracks don't have")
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
        Some("1 message now refers to a parameter or variable its track doesn't have")
    );
    // The Surface face's Delete says what it removed first.
    crate::edit_actions::notify_removal(&mut app, &report, "Opacity");
    assert_eq!(
        app.status.message(),
        Some(
            "Removed Opacity; 1 message now refers to a parameter or variable its track doesn't have"
        )
    );
}

/// `project` with a second track, "Bare", holding no Surface, and two scenes.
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
    const NOW: &str = "1 message now refers to a parameter or variable its track doesn't have";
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
    const NOW: &str = "; 1 message now refers to a parameter or variable its track doesn't have";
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
        Some("1 message refers to a parameter or variable its track doesn't have"),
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
fn an_argument_spelled_like_a_read_outside_braces_is_accepted_with_a_notice() {
    let mut app = app(project(9000, &["/event 0.0 {target.opacity} 3000"]));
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
    retype(&mut app, "/event 0.0 surface.opacity 3000").expect("accepted, as it always was");
    assert_eq!(
        app.status.message(),
        Some("surface.opacity outside braces sends as text; {surface.opacity} reads the value")
    );
    assert_eq!(
        app.status.severity(),
        crate::status::Severity::Notice,
        "a notice, not a refusal"
    );
    retype(&mut app, "/event 0.0 clip.phase 3000").expect("accepted");
    assert_eq!(
        app.status.message(),
        Some("clip.phase outside braces sends as text; {clip.phase} reads the value")
    );
    // Two in one message are counted; the one the message holds in braces is not.
    retype(
        &mut app,
        "/event target.opacity surface.pos.y {surface.opacity}",
    )
    .expect("accepted");
    assert_eq!(
        app.status.message(),
        Some("2 arguments spelled like reads send as text; in braces they read the value")
    );
    app.status.clear();
    retype(&mut app, "/event 0.0 {surface.opacity} 3000").expect("accepted");
    assert_eq!(app.status.message(), None);
}

#[test]
fn a_hit_skipped_at_play_reaches_the_status_bar_once_per_launch() {
    // A receiver listens on the output's port, so the Surface's own sends meet no refusal.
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

/// A setter's Info View line says what it does and to what, and what its control holds; its right
/// side reads as a message's expression does; one that can write nothing says why.
#[test]
fn a_setter_s_info_says_what_it_does() {
    let texts = [
        "surface.opacity = 0.5",
        "surface.opacity += 0.1",
        "surface.opacity -= 0.1",
        "surface.opacity *= 0.5",
        "surface.opacity /= 2",
        "surface.pos.y = surface.opacity",
        "surface.pos.x += rand(-0.1, 0.1)",
        "path.box = 12",
        "surface.opacity /= 0",
        "surface.gone = 1",
        "surface.opacity = loud",
        "surface.opacity = surface.gone",
    ];
    let project = with_box(&texts);
    let lines = |at: usize| {
        let key = format!("m{}", at + 1);
        crate::info::expression_lines(&project, &[], &lane(&key), None)
    };
    let opacity = "Opacity on Layer at each hit; now 0.80";
    assert_eq!(
        lines(0),
        ["surface.opacity = 0.5: sets Opacity on Layer to 0.5 at each hit; now 0.80"]
    );
    assert_eq!(
        lines(1),
        [format!("surface.opacity += 0.1: adds 0.1 to {opacity}")]
    );
    assert_eq!(
        lines(2),
        [format!("surface.opacity -= 0.1: takes 0.1 from {opacity}")]
    );
    assert_eq!(
        lines(3),
        ["surface.opacity *= 0.5: multiplies Opacity on Layer by 0.5 at each hit; now 0.80"]
    );
    assert_eq!(
        lines(4),
        ["surface.opacity /= 2: divides Opacity on Layer by 2 at each hit; now 0.80"]
    );
    assert_eq!(
        lines(5),
        [
            "surface.pos.y = surface.opacity: sets Pos y on Layer to surface.opacity at each hit; \
             now 0.00",
            "surface.opacity: Opacity on Layer, a Float, read at each hit; now 0.80",
        ]
    );
    assert_eq!(
        lines(6),
        [
            "surface.pos.x += rand(-0.1, 0.1): adds rand(-0.1, 0.1) to Pos x on Layer at each hit; \
             now 0.00",
            "rand(-0.1, 0.1): a Float from -0.1 to 0.1, chosen at each hit",
        ]
    );
    assert!(
        lines(7)[0]
            .starts_with("path.box = 12: sets variable box on Layer to 12 at each hit; now "),
        "{:?}",
        lines(7)
    );
    assert_eq!(
        lines(8),
        ["surface.opacity /= 0: it gives no value; writes nothing"]
    );
    assert_eq!(
        lines(9),
        ["surface.gone: no such parameter on this track's Surface; writes nothing"]
    );
    assert_eq!(
        lines(10),
        ["surface.opacity = loud: surface.opacity takes a number; writes nothing"]
    );
    assert_eq!(
        lines(11),
        ["surface.gone: no such parameter on this track's Surface; writes nothing"]
    );
}

/// An Enum is a choice: `=` takes one of its options, `+=` and `-=` step through them.
#[test]
fn a_setter_s_info_steps_an_enum_through_its_options() {
    let texts = [
        "surface.blend = screen",
        "surface.blend += 1",
        "surface.blend -= 1",
        "surface.blend = scren",
        r#"surface.blend = "1/4""#,
    ];
    let mut project = project(9000, &texts);
    let mut blend = parameter("blend", "Blend", &["f1"]);
    let option = |name: &str| EnumOption {
        label: String::new(),
        value: OscArgument::String(name.into()),
    };
    let mut field = FieldDef::new(FieldKey("f1".into()), FieldType::String, true);
    field.control = Control::Enum;
    field.options = ["add", "screen", "multiply", "1/4"].map(option).to_vec();
    field.default = field.options[0].value.clone();
    blend.fields = vec![field];
    let track = project.tracks.iter_mut().find(|t| t.id == LAYER).unwrap();
    track
        .first_surface_mut_or_insert(&mut project.definitions, || TARGET)
        .into_definition()
        .parameters
        .push(blend);
    project.seed_values();
    let told = |key| crate::info::expression_lines(&project, &[], &lane(key), None).remove(0);
    let now = "at each hit; now add";
    assert_eq!(
        ["m1", "m2", "m3", "m4", "m5"].map(told),
        [
            format!("surface.blend = screen: sets Blend on Layer to screen {now}"),
            format!("surface.blend += 1: steps Blend on Layer on by 1 {now}"),
            format!("surface.blend -= 1: steps Blend on Layer back by 1 {now}"),
            "surface.blend = scren: surface.blend has no option scren; writes nothing".to_owned(),
            format!(r#"surface.blend = "1/4": sets Blend on Layer to "1/4" {now}"#),
        ]
    );
}

/// "Now" is the value in force: after a setter wrote, what it wrote, in the setter's line and in
/// the line of a message that reads it, though the set still stores the old one.
#[test]
fn now_follows_what_a_setter_wrote() {
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let mut app = app(project(
        receiver.addr().port(),
        &["surface.opacity = 0.25", "/x {surface.opacity * 2}"],
    ));
    let lines = |app: &App, key: &str| {
        crate::info::expression_lines(app.project(), &app.snapshot.automation, &lane(key), None)
    };
    let setter = "surface.opacity = 0.25: sets Opacity on Layer to 0.25 at each hit; now ";
    assert_eq!(lines(&app, "m1"), [format!("{setter}0.80")]);
    crate::edit_actions::execute(
        &mut app,
        Command::LaunchClip {
            track: LAYER,
            slot: 0,
        },
    );
    until(&mut app, |app| lines(app, "m1")[0].ends_with("now 0.25"));
    assert_eq!(lines(&app, "m1"), [format!("{setter}0.25")]);
    assert_eq!(
        lines(&app, "m2"),
        [
            "surface.opacity * 2: a Float, worked out at each send; now 0.50",
            "surface.opacity: Opacity on Layer, a Float, read at each send; now 0.25",
        ]
    );
    let stored = app.project().field(&field("opacity", "f1")).unwrap().value;
    assert_eq!(stored, 0.8, "the set stores what it did");
}

/// A setter that can write nothing says so in the status bar once per launch, as a message that can
/// send nothing does.
#[test]
fn a_setter_that_writes_nothing_reaches_the_status_bar_once_per_launch() {
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let mut app = app(project(receiver.addr().port(), &["surface.gone = 1"]));
    app.status.clear();
    for launch in 1..=2 {
        crate::edit_actions::execute(
            &mut app,
            Command::LaunchClip {
                track: LAYER,
                slot: 0,
            },
        );
        until(&mut app, |app| app.snapshot.status.warning_count >= launch);
        // The clip loops every second: the warning stays one through another pass.
        std::thread::sleep(Duration::from_millis(1200));
        app.engine.poll_events();
        let _ = crate::update::update(&mut app, Message::Tick);
        assert_eq!(app.snapshot.status.warning_count, launch);
        assert_eq!(
            app.status.message(),
            Some("Clip 'Fade' skipped surface.gone = 1: no surface.gone on this track")
        );
        app.status.clear();
    }
}

/// Polls the engine until `done`, for five seconds at most.
fn until(app: &mut App, done: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        app.engine.poll_events();
        app.snapshot = app.engine.snapshot();
        if done(app) || Instant::now() > deadline {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Writes `tests/fixtures/target-values.ron`, the captures' set: a lane that reads the
/// Surface's opacity, then one that also names a parameter the Surface doesn't have. Run once by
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

/// Writes `tests/fixtures/setters.ron`, the captures' set for setters: a lane of one setter, a
/// block that writes and then reads, a setter whose parameter has gone, an envelope one of them
/// overrides, and a Triggers list with rows of the same kinds. Run once by hand (`--ignored`)
/// when its shape changes.
#[test]
#[ignore]
fn write_the_setters_capture_fixture() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/setters.ron");
    let block = "-- next step\nsurface.pos.x += 0.1\n/step/go {surface.pos.x}";
    let mut project = project(9000, &["surface.opacity += 0.1", block, "surface.gone = 1"]);
    let list = project.next_device_id();
    let mut triggers = TriggersDevice::default();
    for (name, text) in [
        ("", "surface.opacity = 0"),
        ("Next", block),
        ("", "surface.pos.y = rand(0, 1.0)"),
        ("", "/cue/go 1"),
    ] {
        let row = TriggerRow::parse(triggers.fresh_key(), name, text).unwrap();
        triggers.entries.push(row);
    }
    let track = &mut project.tracks[0];
    track
        .devices
        .push(Device::new(list, DeviceKind::Triggers(triggers)));
    let clip = track.slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        target: ArgumentRef {
            device: DeviceRef::Chain(TARGET),
            parameter: ParameterKey("opacity".into()),
            field: FieldKey("f1".into()),
        },
        points: vec![Breakpoint {
            time: BeatTime::ZERO,
            value: 0.5,
            curve: 0.0,
        }],
        region: None,
    }));
    project.validate().unwrap();
    // Loading seeds every argument's default, so the fixture holds the set as loaded.
    qtable_engine::file::save(&path, &project).unwrap();
    let loaded = qtable_engine::file::load(&path).unwrap();
    qtable_engine::file::save(&path, &loaded).unwrap();
}
