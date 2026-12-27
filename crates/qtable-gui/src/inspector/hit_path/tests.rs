//! The hit row's Variables group, against the example set of variables: one Surface (`/{box}`,
//! `box` = `0..3`), one event `/debug/id`, four hits pinned to 0 to 3 in the first clip and four
//! following hits in the second.
use super::*;
use crate::drafts::Controls;
use crate::messages::Message as RootMessage;
use iced::Size;
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Layout, layout};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::{OscAddress, TrackId};
use std::collections::HashMap;

pub(crate) fn example() -> Project {
    qtable_engine::file::load(std::path::Path::new("../../examples/path-variable.qtable")).unwrap()
}

/// Every text fragment the element lays out, in tree order.
pub(crate) fn texts<M>(mut element: Element<'_, M>, width: f32) -> Vec<String> {
    struct Texts(Vec<String>);
    impl Operation for Texts {
        fn text(&mut self, _: Option<&iced::widget::Id>, _: iced::Rectangle, text: &str) {
            self.0.push(text.to_owned());
        }
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
    }
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let node = element.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, Size::new(width, 400.0)),
    );
    let mut found = Texts(Vec::new());
    element
        .as_widget_mut()
        .operate(&mut tree, Layout::new(&node), &renderer, &mut found);
    found.0
}

fn strip(project: &Project, slot: usize, hit: usize) -> Vec<String> {
    let track = project.tracks[0].id;
    let (drafts, errors) = (HashMap::new(), HashMap::new());
    let focus = crate::drafts::ControlFocus::default();
    let fields = super::super::event_strip::Fields {
        track,
        slot,
        drafts: &drafts,
        errors: &errors,
        controls: Controls::new(crate::control::LIVE_DARK, &focus),
        automation: &[],
    };
    let clip = project.clip(track, slot).unwrap();
    texts(
        super::super::event_strip::view(project, clip, &fields, (Some(0), Some(hit), None, None)),
        2000.0,
    )
}

#[test]
fn a_hit_row_shows_a_path_field_before_the_arguments() {
    let project = example();
    let words = strip(&project, 0, 2);
    let at = |word: &str| {
        words
            .iter()
            .position(|w| w == word)
            .unwrap_or_else(|| panic!("no {word:?} in {words:?}"))
    };
    assert!(at("Variables") < at("box"), "{words:?}");
    assert!(at("box") < at("Remove hit"), "{words:?}");
    // The row carries no label of its own: the argument names label the fields.
    assert!(!words.iter().any(|w| w == "Hit arguments"), "{words:?}");
    // The field holds the hit's pinned value; a following hit's field is empty, its placeholder
    // the Surface's value.
    let track = project.tracks[0].id;
    let pinned = fields(&project, track, project.clip(track, 0).unwrap(), &[2]);
    assert_eq!(pinned.len(), 1);
    assert_eq!(pinned[0].name, "box");
    assert_eq!(pinned[0].pinned, Some(PathValue::Int(2)));
    let following = fields(&project, track, project.clip(track, 1).unwrap(), &[0]);
    assert_eq!(following[0].pinned, None);
    assert_eq!(following[0].placeholder, "0");
}

#[test]
fn a_hit_of_an_absolute_event_or_a_path_without_braces_has_no_path_group() {
    let mut project = example();
    let track = project.tracks[0].id;
    let definition = project.tracks[0].devices[0]
        .kind
        .surface()
        .unwrap()
        .definition;
    let event = &mut project.definitions.get_mut(definition).unwrap().events[0];
    event.path = OscAddress::Absolute("/debug/id".into());
    assert!(!strip(&project, 0, 0).iter().any(|w| w == "Variables"));
    assert!(fields(&project, track, project.clip(track, 0).unwrap(), &[0]).is_empty());
    let mut project = example();
    let device = project.tracks[0].devices[0].kind.surface_mut().unwrap();
    device.path = qtable_engine::model::Path::new("/boxes").unwrap();
    let words = strip(&project, 0, 0);
    assert!(!words.iter().any(|w| w == "Variables"), "{words:?}");
    assert!(words.iter().any(|w| w == "Remove hit"), "{words:?}");
}

fn app() -> (App, TrackId) {
    let mut app = App::new(Engine::new(example()).unwrap(), "120".into(), None);
    let track = app.project().tracks[0].id;
    app.selection.clip = Some(crate::grid::Selection { track, slot: 1 });
    crate::inspector::event_editor::reconcile(&mut app);
    (app, track)
}

fn send(app: &mut App, message: Message) {
    let _ = crate::update::update(app, RootMessage::Inspector(message));
}

/// The example's `box`, as a Variables field addresses it.
fn boxes(app: &App) -> FieldRef {
    FieldRef {
        place: 0,
        device: app.project().tracks[0].devices[0].id,
        key: VariableKey("box".into()),
    }
}

fn pins(app: &App, track: TrackId, slot: usize) -> Vec<Option<PathValue>> {
    let key = VariableKey("box".into());
    app.project()
        .clip(track, slot)
        .unwrap()
        .events
        .iter()
        .map(|e| e.variables.get(&key).cloned())
        .collect()
}

#[test]
fn typing_pins_clearing_unpins_and_a_bad_value_stays_with_its_error() {
    let (mut app, track) = app();
    let key = boxes(&app);
    send(
        &mut app,
        Message::HitPath(track, 1, vec![2], key.clone(), "3".into()),
    );
    assert_eq!(
        pins(&app, track, 1),
        [None, None, Some(PathValue::Int(3)), None]
    );
    send(
        &mut app,
        Message::HitPath(track, 1, vec![2], key.clone(), " ".into()),
    );
    assert_eq!(pins(&app, track, 1), [const { None }; 4]);
    let field = &fields(
        app.project(),
        track,
        app.project().clip(track, 1).unwrap(),
        &[2],
    )[0];
    let draft = draft_key(track, 1, field, 0);
    let _ = crate::update::update(
        &mut app,
        RootMessage::Inspector(Message::Draft(draft, "x".into())),
    );
    send(
        &mut app,
        Message::HitPath(track, 1, vec![2], key.clone(), "x".into()),
    );
    assert_eq!(
        pins(&app, track, 1),
        [const { None }; 4],
        "x is no value of 0..3"
    );
    assert!(app.drafts.errors.contains_key(&draft));
    assert_eq!(app.drafts.values.get(&draft).map(String::as_str), Some("x"));
    assert!(
        app.status
            .message()
            .is_some_and(|m| m.contains("isn't one of box's values")),
        "{:?}",
        app.status.message()
    );
    // A number past the range pins its nearest end.
    send(
        &mut app,
        Message::HitPath(track, 1, vec![2], key, "4".into()),
    );
    let last = Some(PathValue::Int(3));
    assert_eq!(pins(&app, track, 1), [None, None, last, None]);
}

#[test]
fn a_mixed_variable_s_field_lists_its_values_in_order_and_pins_by_value() {
    let (mut app, track) = app();
    let key = boxes(&app);
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(qtable_engine::edit::ProjectEdit::EditSurface {
            device: key.device,
            edit: qtable_engine::edit::SurfaceEdit::SetVariableValues {
                variable: key.key.clone(),
                values: VariableValues::parse("0..3, all, g1").unwrap(),
            },
        }),
    );
    let field = &fields(
        app.project(),
        track,
        app.project().clip(track, 1).unwrap(),
        &[0],
    )[0];
    let labels: Vec<_> = choices(&field.values)
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(labels, ["Follow", "0", "1", "2", "3", "all", "g1"]);
    for (hit, text) in [(0, "g1"), (1, "2")] {
        send(
            &mut app,
            Message::HitPath(track, 1, vec![hit], key.clone(), text.into()),
        );
    }
    assert_eq!(
        pins(&app, track, 1),
        [
            Some(PathValue::String("g1".into())),
            Some(PathValue::Int(2)),
            None,
            None
        ]
    );
    assert_eq!(
        parse(&field.values, "box", "7").unwrap_err(),
        "7 isn't one of box's values (0..3, all, g1)"
    );
}

#[test]
fn several_selected_hits_are_set_or_cleared_together_in_one_undo_step() {
    let (mut app, track) = app();
    let key = boxes(&app);
    let clip = app.project().clip(track, 1).unwrap();
    let found = fields(app.project(), track, clip, &[0, 1, 3]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].hits, [0, 1, 3]);
    assert_eq!(found[0].placeholder, "0", "all follow: the Target's value");
    send(
        &mut app,
        Message::HitPath(track, 1, vec![0, 1, 3], key.clone(), "2".into()),
    );
    let two = Some(PathValue::Int(2));
    assert_eq!(
        pins(&app, track, 1),
        [two.clone(), two.clone(), None, two.clone()]
    );
    let clip = app.project().clip(track, 1).unwrap();
    assert_eq!(
        fields(app.project(), track, clip, &[0, 1, 3])[0].pinned,
        two
    );
    let mixed = &fields(app.project(), track, clip, &[0, 2])[0];
    assert_eq!(
        (mixed.pinned.clone(), mixed.placeholder.as_str()),
        (None, MIXED)
    );
    assert_eq!(app.engine.undo_label(), Some("Set Variable Value"));
    app.engine.execute(Command::Undo).unwrap();
    assert_eq!(
        pins(&app, track, 1),
        [const { None }; 4],
        "one step undoes all three"
    );
    app.engine.execute(Command::Redo).unwrap();
    send(
        &mut app,
        Message::HitPath(track, 1, vec![0, 3], key, String::new()),
    );
    assert_eq!(pins(&app, track, 1), [None, two, None, None]);
    assert_eq!(app.engine.undo_label(), Some("Clear Variable Value"));
}

#[test]
fn the_strip_edits_every_hit_the_editor_selects() {
    let (mut app, track) = app();
    let key = crate::inspector::event_editor::ClipKey {
        track,
        slot: 1,
        id: app.project().clip(track, 1).unwrap().id,
        epoch: app.clip_view.editor.epoch,
    };
    assert!(selected_hits(&app, track, 1).is_empty());
    app.clip_view.editor.selected = Some((key, 2));
    assert_eq!(selected_hits(&app, track, 1), [2]);
    let mut content = crate::inspector::event_editor::content::Selection::time(
        key,
        qtable_engine::model::BeatTime::ZERO..qtable_engine::model::BeatTime(1920 * 4),
        vec![],
    );
    content.hits = vec![0, 1, 2, 3];
    app.clip_view.editor.content = Some(content);
    assert_eq!(selected_hits(&app, track, 1), [0, 1, 2, 3]);
    assert!(
        selected_hits(&app, track, 0).is_empty(),
        "another clip's selection"
    );
}

/// The strip's several-hits view of `hits` in `slot`.
fn strip_hits(project: &Project, slot: usize, hits: &[usize]) -> Vec<String> {
    let track = project.tracks[0].id;
    let (drafts, errors) = (HashMap::new(), HashMap::new());
    let focus = crate::drafts::ControlFocus::default();
    let fields = super::super::event_strip::Fields {
        track,
        slot,
        drafts: &drafts,
        errors: &errors,
        controls: Controls::new(crate::control::LIVE_DARK, &focus),
        automation: &[],
    };
    let clip = project.clip(track, slot).unwrap();
    texts(
        super::super::event_strip::several(project, clip, &fields, "hits".into(), hits),
        2000.0,
    )
}

#[test]
fn several_selected_hits_show_their_summary_beside_one_path_group() {
    let project = example();
    let track = project.tracks[0].id;
    let (drafts, errors) = (HashMap::new(), HashMap::new());
    let focus = crate::drafts::ControlFocus::default();
    let fields = super::super::event_strip::Fields {
        track,
        slot: 0,
        drafts: &drafts,
        errors: &errors,
        controls: Controls::new(crate::control::LIVE_DARK, &focus),
        automation: &[],
    };
    let clip = project.clip(track, 0).unwrap();
    let words = texts(
        super::super::event_strip::several(&project, clip, &fields, "4 hits".into(), &[0, 1, 2, 3]),
        2000.0,
    );
    assert_eq!(
        words.iter().filter(|w| *w == "box").count(),
        1,
        "one field for the four hits: {words:?}"
    );
    assert!(words.iter().any(|w| w == "Variables") && words.iter().any(|w| w == "4 hits"));
}

/// The example with a second Surface on the track, "Kites": its own variable keyed `box` too (each
/// Surface keys its variables apart from the others'), holding names, under `/{box}`, with an event
/// `/debug/id` and one hit at the end of the first clip (index 4).
pub(crate) fn two_surfaces() -> (Project, TrackId, qtable_engine::model::DeviceId) {
    use qtable_engine::edit::{DefinitionEdit, SurfaceEdit};
    use qtable_engine::model::{BeatTime, EventRef, NewDevice};
    let mut engine = Engine::new(example()).unwrap();
    let track = engine.project().tracks[0].id;
    let run = |engine: &mut Engine, edit| {
        engine.execute(Command::Edit(edit)).unwrap();
    };
    run(
        &mut engine,
        ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Surface,
            at: None,
        },
    );
    let device = engine.project().tracks[0].devices.last().unwrap().id;
    run(
        &mut engine,
        ProjectEdit::EditSurface {
            device,
            edit: SurfaceEdit::AddVariable {
                name: "box".into(),
                values: VariableValues::names(["x", "y"]),
            },
        },
    );
    let add = ProjectEdit::edit_definition_of(
        engine.project(),
        device,
        DefinitionEdit::AddEvent {
            path: OscAddress::Relative("/debug/id".into()),
            name: "id".into(),
        },
    )
    .unwrap();
    run(&mut engine, add);
    let mut project = engine.project().clone();
    project.tracks[0].devices.last_mut().unwrap().name = "Kites".into();
    let key = project.tracks[0]
        .devices
        .last()
        .unwrap()
        .kind
        .surface()
        .unwrap()
        .definition;
    let key = project.definitions.get(key).unwrap().events[0].key.clone();
    let clip = project.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.events.push(qtable_engine::model::Event {
        position: BeatTime(960 * 3 + 480),
        definition: EventRef { device, key }.into(),
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    });
    project.validate().unwrap();
    (project, track, device)
}

#[test]
fn variables_of_two_surfaces_get_a_field_each_and_pin_only_their_own_hits() {
    let (project, track, kites) = two_surfaces();
    let clip = project.clip(track, 0).unwrap();
    let found = fields(&project, track, clip, &[0, 4]);
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(found[0].values, VariableValues::range(0, 3));
    assert_eq!(found[0].hits, [0]);
    assert_eq!(found[1].hits, [4]);
    assert!(found[1].values.is_listed());
    assert_eq!(
        (found[0].device, found[1].device.0),
        (project.tracks[0].devices[0].id, kites.0)
    );
    // Each field pins its own Surface's hit, by what the strip sends.
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    for (place, text) in [(1, "y"), (0, "2")] {
        let field = &found[place];
        send(
            &mut app,
            Message::HitPath(
                track,
                0,
                field.hits.clone(),
                field.reference(place),
                text.into(),
            ),
        );
        assert!(
            app.status.message().is_none_or(|m| !m.contains("invalid")),
            "{:?}",
            app.status.message()
        );
    }
    let events = &app.project().clip(track, 0).unwrap().events;
    let key = VariableKey("box".into());
    assert_eq!(events[0].variables.get(&key), Some(&PathValue::Int(2)));
    assert_eq!(
        events[4].variables.get(&key),
        Some(&PathValue::String("y".into()))
    );
    // Fields that share a name are told apart by their Surface's name.
    let project = app.project().clone();
    let words = strip_hits(&project, 0, &[0, 4]);
    assert!(words.iter().any(|w| w == "Kites box"), "{words:?}");
}

/// Selects `hits` of the second clip as the editor does: one as its selected hit, several as a
/// content selection.
fn select(app: &mut App, track: TrackId, hits: &[usize]) {
    let clip = app.project().clip(track, 1).unwrap().clone();
    let key = crate::inspector::event_editor::ClipKey {
        track,
        slot: 1,
        id: clip.id,
        epoch: app.clip_view.editor.epoch,
    };
    app.clip_view.editor.select_hit(&clip, key, Some(hits[0]));
    if hits.len() > 1 {
        // Picked hits on their lane, as a click and shift-clicks leave them: the selection
        // resolves its hits again after every edit.
        use crate::inspector::event_editor::content::Selection;
        let picks: Vec<_> = Selection::items(&clip)
            .into_iter()
            .filter(|(_, index)| hits.contains(index))
            .map(|(item, _)| item)
            .collect();
        let mut content = Selection::time(
            key,
            qtable_engine::model::BeatTime::ZERO..qtable_engine::model::BeatTime(1920 * 4),
            vec![picks[0].lane.clone()],
        );
        content.picks = Some(picks);
        content.resolve(&clip);
        app.clip_view.editor.selected = None;
        app.clip_view.editor.content = Some(content);
    }
    assert_eq!(selected_hits(app, track, 1), hits);
}

/// The draft key of the strip's first Variables field for the current selection.
fn typed_key(app: &App, track: TrackId) -> DraftKey {
    let hits = selected_hits(app, track, 1);
    let clip = app.project().clip(track, 1).unwrap();
    draft_key(track, 1, &fields(app.project(), track, clip, &hits)[0], 0)
}

#[test]
fn a_typed_value_commits_on_blur_for_one_hit_and_for_several() {
    let (mut app, track) = app();
    select(&mut app, track, &[2]);
    let key = typed_key(&app, track);
    let _ = crate::update::update(
        &mut app,
        RootMessage::Edit(crate::messages::EditMessage::FocusField(key)),
    );
    send(&mut app, Message::Draft(key, "3".into()));
    // Clicking away commits the draft, as for any field.
    let _ = crate::update::update(&mut app, RootMessage::CommitField);
    let three = Some(PathValue::Int(3));
    assert_eq!(pins(&app, track, 1), [None, None, three.clone(), None]);
    assert!(!app.drafts.values.contains_key(&key));
    crate::gesture_steps::boundary(&mut app);
    select(&mut app, track, &[0, 1, 3]);
    let key = typed_key(&app, track);
    send(&mut app, Message::Draft(key, "1".into()));
    let _ = crate::update::update(&mut app, RootMessage::CommitField);
    let one = Some(PathValue::Int(1));
    assert_eq!(pins(&app, track, 1), [one.clone(), one.clone(), three, one]);
    // Clearing the field and clicking away unpins them all.
    send(&mut app, Message::Draft(key, String::new()));
    let _ = crate::update::update(&mut app, RootMessage::CommitField);
    assert_eq!(pins(&app, track, 1)[0], None);
    assert_eq!(pins(&app, track, 1)[3], None);
}

#[test]
fn escape_cancels_a_refused_value_which_reports_once() {
    let (mut app, track) = app();
    select(&mut app, track, &[2]);
    let key = typed_key(&app, track);
    let (reported, variable) = (app.status.errors_reported(), boxes(&app));
    send(&mut app, Message::Draft(key, "x".into()));
    // Return sends the field's submit message with its text.
    send(
        &mut app,
        Message::HitPath(track, 1, vec![2], variable, "x".into()),
    );
    assert_eq!(app.status.errors_reported() - reported, 1, "one report");
    assert_eq!(
        app.pending_field,
        Some(key),
        "the refused field stays pending"
    );
    assert!(app.drafts.errors.contains_key(&key));
    let _ = crate::update::update(&mut app, RootMessage::CancelField);
    assert!(!app.drafts.values.contains_key(&key), "Escape drops the x");
    assert!(!app.drafts.errors.contains_key(&key));
    assert_eq!(pins(&app, track, 1), [const { None }; 4]);
}

#[test]
fn a_range_typed_high_to_low_nudges_between_its_ends() {
    // The arrow keys clamp to the span, which panics if the low end comes first typed high.
    for (start, end) in [(0, 48), (48, 0)] {
        let nudge = format!("{:?}", super::range_nudge(start, end));
        assert!(
            nudge.contains("min: 0.0, max: 48.0"),
            "{start}..{end}: {nudge}"
        );
    }
}

thread_local! {
    /// How often an event's variables were looked up on this thread.
    pub(crate) static LOOKUPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The example with `/debug/id` made absolute and given two arguments: `Track`, which takes the
/// variable `box`, and `Level`. Every hit stores 7 for the first.
pub(crate) fn linked_example() -> Project {
    use qtable_engine::model::{FieldDef, FieldKey, FieldType, OscArgument};
    let mut project = example();
    let definition = project.tracks[0].devices[0]
        .kind
        .surface()
        .unwrap()
        .definition;
    let field = |name: &str, value_type| FieldDef {
        name: name.into(),
        ..FieldDef::new(FieldKey(name.to_lowercase()), value_type, false)
    };
    let event = &mut project.definitions.get_mut(definition).unwrap().events[0];
    event.path = OscAddress::Absolute("/debug/id".into());
    event.fields = vec![
        FieldDef {
            variable: Some("box".into()),
            ..field("Track", FieldType::Int)
        },
        field("Level", FieldType::Float),
    ];
    let track = project.tracks[0].id;
    for slot in 0..2 {
        for hit in &mut project.clip_mut(track, slot).unwrap().events {
            hit.arguments = vec![OscArgument::Int(7), OscArgument::Float(0.5)];
        }
    }
    project.validate().unwrap();
    project
}

#[test]
fn an_argument_that_takes_a_variable_leaves_the_row_for_the_variables_group() {
    let project = linked_example();
    let words = strip(&project, 0, 2);
    let at = |word: &str| words.iter().position(|w| w == word);
    assert!(
        at("Variables") < at("box") && at("box") < at("Level"),
        "{words:?}"
    );
    assert!(
        at("Variables").is_some() && at("Track").is_none(),
        "{words:?}"
    );
    let track = project.tracks[0].id;
    let field = &fields(&project, track, project.clip(track, 0).unwrap(), &[2])[0];
    assert_eq!(field.pinned, Some(PathValue::Int(2)));
}
