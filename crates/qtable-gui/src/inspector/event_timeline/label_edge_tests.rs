//! The lane-name column's edge through the real path: canvas events into the Events editor's
//! `Timeline`, what it publishes through `update::update`, and the next view's layout.
use super::*;
use crate::app::App;
use crate::inspector::{event_editor, label_width, lane_view::EditorTab, message_field};
use canvas::Program;
use qtable_engine::{
    edit::ProjectEdit,
    engine::Command,
    model::{ClipId, TrackId},
};

/// A message reported on 2026-12-16, which the default column cut before the part that tells it
/// from its neighbour.
const LONG: &str = "/{shuffle(0..49)}/cue/hp/freq {rand(200, 4000)}";

fn app_with(project: qtable_engine::model::Project) -> (App, ClipKey) {
    let mut app = App::new(
        qtable_engine::engine::Engine::new(project).unwrap(),
        "120".into(),
        None,
    );
    if app.project().clip(TrackId(1), 0).is_none() {
        crate::edit_actions::execute_edit(
            &mut app,
            Command::Edit(ProjectEdit::CreateClip {
                track: TrackId(1),
                slot: 0,
                length: BeatTime(3840),
            }),
        );
    }
    app.chrome.detail_open = true;
    app.selection.inspector_tab = crate::inspector_panel::Tab::Clip;
    app.selection.clip = Some(crate::grid::Selection {
        track: TrackId(1),
        slot: 0,
    });
    event_editor::reconcile(&mut app);
    message_field::submit(&mut app, (TrackId(1), 0), "/play 1");
    message_field::submit(&mut app, (TrackId(1), 0), LONG);
    crate::inspector::lane_view::choose_tab(&mut app, TrackId(1), 0, EditorTab::Events);
    let key = key(&app);
    (app, key)
}

fn app() -> (App, ClipKey) {
    app_with(crate::files::new_project())
}

fn key(app: &App) -> ClipKey {
    ClipKey {
        track: TrackId(1),
        slot: 0,
        id: app
            .project()
            .clip(TrackId(1), 0)
            .map_or(ClipId(0), |c| c.id),
        epoch: app.clip_view.editor.epoch,
    }
}

/// The canvas as the clip editor builds it now: its width from the set, or a drag's preview.
fn timeline(app: &App, part: Part) -> Timeline {
    let key = key(app);
    let clip = app.project().clip(key.track, key.slot).unwrap();
    Timeline {
        theme: crate::control::LIVE_DARK,
        playhead: None,
        lane_playheads: vec![],
        context: Context {
            events_only: true,
            revision: app.project_revision(),
            label_width: label_width::current(app.project(), app.clip_view.editor.label_drag),
            ..Context::default()
        },
        model: LaneModel::build(app.project(), key.track, clip).into(),
        live: vec![None; 8],
        envelope: None,
        point: None,
        clip: clip.clone().into(),
        key,
        lane: None,
        selected: None,
        grid: Grid::Sixteenth,
        signature: TimeSignature::default(),
        part,
    }
}

fn bounds() -> Rectangle {
    Rectangle::new(Point::new(20.0, 30.0), Size::new(558.0, 134.0))
}

/// A canvas point in window coordinates.
fn at(x: f32, y: f32) -> mouse::Cursor {
    mouse::Cursor::Available(Point::new(x + 20.0, y + 30.0))
}

fn mouse(event: mouse::Event) -> canvas::Event {
    canvas::Event::Mouse(event)
}

fn press() -> canvas::Event {
    mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
}

fn release() -> canvas::Event {
    mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
}

fn moved(x: f32, y: f32) -> canvas::Event {
    mouse(mouse::Event::CursorMoved {
        position: Point::new(x + 20.0, y + 30.0),
    })
}

/// What the canvas publishes, through the app's own update.
fn send(app: &mut App, action: Option<canvas::Action<Message>>) -> Option<Action> {
    let message = action.and_then(|action| action.into_inner().0)?;
    let crate::inspector::Message::Timeline(action) = message.clone() else {
        let _ = crate::update::update(app, crate::messages::Message::Inspector(message));
        return None;
    };
    let _ = crate::update::update(app, crate::messages::Message::Inspector(message));
    Some(action)
}

/// One event to the canvas built from the app as it stands, through to the app.
fn event(
    app: &mut App,
    part: Part,
    state: &mut State,
    event: canvas::Event,
    cursor: mouse::Cursor,
) -> Option<Action> {
    let timeline = timeline(app, part);
    let action = timeline.update(state, &event, bounds(), cursor);
    send(app, action)
}

fn label(app: &App) -> f32 {
    timeline(app, Part::Lanes).layout(bounds()).label
}

/// The first lane's row, half way down.
fn row_y() -> f32 {
    RULER_HEIGHT + crate::inspector::event_timeline_math::EVENT_LANE_HEIGHT / 2.0
}

#[test]
fn dragging_the_edge_widens_every_canvas_and_the_timeline_keeps_its_right_edge() {
    let (mut app, _) = app();
    let before = timeline(&app, Part::Lanes).layout(bounds());
    assert_eq!(before.label, label_width::DEFAULT);
    let right = before.label + before.span();
    let saved = app.engine.content_id();
    let undo = app.engine.undo_label();
    let mut state = State::default();
    let y = row_y();
    event(&mut app, Part::Lanes, &mut state, press(), at(150.0, y));
    let published = event(
        &mut app,
        Part::Lanes,
        &mut state,
        moved(250.0, y),
        at(250.0, y),
    );
    assert!(matches!(published, Some(Action::LabelDrag(w)) if w == 248.0));
    // While held, both canvases draw the preview; the set holds nothing yet.
    for part in [Part::Lanes, Part::Header] {
        let layout = timeline(&app, part).layout(bounds());
        assert_eq!(layout.label, 248.0, "{part:?}");
        assert_eq!(
            layout.axis.left, 248.0,
            "{part:?}: the time area starts at the edge"
        );
        assert_eq!(
            layout.label + layout.span(),
            right,
            "{part:?}: same right edge"
        );
    }
    assert_eq!(app.project().lane_label_width, None);
    event(&mut app, Part::Lanes, &mut state, release(), at(250.0, y));
    assert_eq!(app.project().lane_label_width, Some(248));
    assert_eq!(app.clip_view.editor.label_drag, None);
    assert_eq!(label(&app), 248.0);
    assert_eq!(app.engine.undo_label(), undo, "view state: no undo step");
    assert_ne!(app.engine.content_id(), saved, "the set is changed");

    // The range: 64 at the least, the editor less 240 at the most.
    let mut state = State::default();
    event(&mut app, Part::Lanes, &mut state, press(), at(247.0, y));
    event(
        &mut app,
        Part::Lanes,
        &mut state,
        moved(-200.0, y),
        at(-200.0, y),
    );
    assert_eq!(label(&app), label_width::MIN);
    event(
        &mut app,
        Part::Lanes,
        &mut state,
        moved(900.0, y),
        at(900.0, y),
    );
    assert_eq!(label(&app), 558.0 - label_width::TIMELINE_KEEPS);
    // Back to the default stores nothing.
    event(
        &mut app,
        Part::Lanes,
        &mut state,
        moved(147.0, y),
        at(147.0, y),
    );
    event(&mut app, Part::Lanes, &mut state, release(), at(147.0, y));
    assert_eq!(app.project().lane_label_width, None);
    assert_eq!(label(&app), label_width::DEFAULT);
}

#[test]
fn the_ruler_corner_drags_the_same_edge() {
    let (mut app, _) = app();
    let mut state = State::default();
    let y = RULER_HEIGHT / 2.0;
    event(&mut app, Part::Header, &mut state, press(), at(146.0, y));
    event(
        &mut app,
        Part::Header,
        &mut state,
        moved(96.0, y),
        at(96.0, y),
    );
    event(&mut app, Part::Header, &mut state, release(), at(96.0, y));
    assert_eq!(app.project().lane_label_width, Some(98));
    assert_eq!(timeline(&app, Part::Header).layout(bounds()).label, 98.0);
    assert_eq!(label(&app), 98.0);
}

#[test]
fn a_press_off_the_edge_or_on_a_hit_keeps_its_old_meaning() {
    let (mut app, key) = app();
    // Inside the names: the lane's header takes it.
    let mut state = State::default();
    let pressed = event(
        &mut app,
        Part::Lanes,
        &mut state,
        press(),
        at(140.0, row_y()),
    );
    assert!(matches!(pressed, Some(Action::Header(..))), "{pressed:?}");
    event(
        &mut app,
        Part::Lanes,
        &mut state,
        release(),
        at(140.0, row_y()),
    );
    assert_eq!(app.project().lane_label_width, None);
    // A hit at the clip's start sits on the edge and keeps its press.
    let reference = match &timeline(&app, Part::Lanes).model.rows[0].kind {
        RowKind::Event { reference, .. } => reference.clone(),
        RowKind::Envelope(_) | RowKind::Group(_) => unreachable!(),
    };
    event_editor::handle(&mut app, Action::Add(key, BeatTime(0), reference));
    let mut state = State::default();
    let pressed = event(
        &mut app,
        Part::Lanes,
        &mut state,
        press(),
        at(148.0, row_y()),
    );
    assert!(matches!(pressed, Some(Action::SelectAt(..))), "{pressed:?}");
    assert!(state.resize.is_none());
}

#[test]
fn a_click_on_the_edge_changes_nothing() {
    let (mut app, _) = app();
    let saved = app.engine.content_id();
    let mut state = State::default();
    event(
        &mut app,
        Part::Lanes,
        &mut state,
        press(),
        at(149.0, row_y()),
    );
    event(
        &mut app,
        Part::Lanes,
        &mut state,
        release(),
        at(149.0, row_y()),
    );
    assert_eq!(app.engine.content_id(), saved);
    assert_eq!(app.project().lane_label_width, None);
}

#[test]
fn a_click_on_the_edge_leaves_a_stored_width_the_editor_holds_in() {
    let (mut app, _) = app();
    // 500 is over this editor's range (558 less 240), so the column draws narrower than stored.
    crate::edit_actions::execute_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetLaneLabelWidth { width: Some(500) }),
    );
    let drawn = label(&app);
    assert_eq!(drawn, 318.0);
    let saved = app.engine.content_id();
    let mut state = State::default();
    let at = at(drawn, row_y());
    event(&mut app, Part::Lanes, &mut state, press(), at);
    event(&mut app, Part::Lanes, &mut state, release(), at);
    assert_eq!(app.project().lane_label_width, Some(500));
    assert_eq!(app.engine.content_id(), saved);
}

#[test]
fn a_double_click_on_the_edge_fits_the_longest_name() {
    let (mut app, _) = app();
    let clock = crate::gesture_clock::test::Clock::new();
    let mut state = State::default();
    let y = row_y();
    event(&mut app, Part::Lanes, &mut state, press(), at(148.0, y));
    event(&mut app, Part::Lanes, &mut state, release(), at(148.0, y));
    clock.advance(Duration::from_millis(100));
    let fitted = event(&mut app, Part::Lanes, &mut state, press(), at(148.0, y));
    assert!(matches!(fitted, Some(Action::LabelWidth(_))), "{fitted:?}");
    let width = label(&app);
    assert!(
        width > label_width::DEFAULT && width <= label_width::FIT_MAX,
        "{width}"
    );
    assert_eq!(app.project().lane_label_width, Some(width as u16));
    let timeline = timeline(&app, Part::Lanes);
    let row = timeline
        .model
        .rows
        .iter()
        .position(|r| r.name.starts_with("/{shuffle"))
        .unwrap();
    assert_eq!(
        headers::message_header(&timeline.model.rows[row], width),
        LONG,
        "the longest message shows whole"
    );
}

#[test]
fn a_name_that_does_not_fit_loses_its_middle_not_its_end() {
    let (app, _) = app();
    let timeline = timeline(&app, Part::Lanes);
    let lane = timeline
        .model
        .rows
        .iter()
        .find(|r| r.name.starts_with("/{shuffle"))
        .unwrap();
    // The default column: the arguments go, then the address's middle.
    let shown = headers::message_header(lane, label_width::DEFAULT);
    assert!(shown.starts_with("/{shuffle(0..49)}/…/"), "{shown}");
    assert!(shown.contains("freq"), "{shown}");
    // The narrowest: still the last segment.
    let shown = headers::message_header(lane, label_width::MIN);
    assert!(shown.starts_with('…') && shown.contains("freq"), "{shown}");
}

#[test]
fn the_width_loads_with_the_set_and_an_old_set_opens_at_the_default() {
    let mut project = crate::files::new_project();
    project.lane_label_width = Some(300);
    let (stored, _) = app_with(project);
    assert_eq!(label(&stored), 300.0);
    assert_eq!(
        timeline(&stored, Part::Header).layout(bounds()).label,
        300.0
    );
    let (app, _) = app();
    assert_eq!(app.project().lane_label_width, None);
    assert_eq!(label(&app), label_width::DEFAULT);
}
