//! Column resizing through the real gesture path: canvas events on a title-bar edge publish an
//! action, the app runs it as an edit, and the next layout draws the new width.
use super::cache::{GridState, MasterState};
use super::scene_area::{HeaderState, OutputArea};
use super::{Action, Layout, TRACK_H, layout, test_support, width};
use crate::app::App;
use crate::messages::{EditMessage, Message};
use iced::widget::canvas::{self, Program};
use iced::{Point, Rectangle, keyboard, mouse};
use qtable_engine::engine::Engine;
use qtable_engine::model::{Region, Track, TrackId};
use std::rc::Rc;

/// A set with four tracks and two outputs.
fn app() -> App {
    let mut project = crate::files::new_project();
    project.outputs = (201..=202)
        .map(|id| Track::new_output(TrackId(id), "Out", "localhost", 9000 + id as u16))
        .collect();
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    for _ in 0..3 {
        let _ = crate::update::update(&mut app, Message::Edit(EditMessage::AddTrack));
    }
    app.mark_saved();
    app
}

fn ids(app: &App) -> Vec<TrackId> {
    app.project().tracks.iter().map(|t| t.id).collect()
}

fn widths(app: &App) -> Vec<f32> {
    layout::columns(app.project(), Region::Tracks)
        .iter()
        .map(|c| c.width)
        .collect()
}

fn press() -> canvas::Event {
    canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
}

fn release() -> canvas::Event {
    canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
}

fn moved(position: Point) -> canvas::Event {
    canvas::Event::Mouse(mouse::Event::CursorMoved { position })
}

fn option(held: bool) -> canvas::Event {
    canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(if held {
        keyboard::Modifiers::ALT
    } else {
        keyboard::Modifiers::empty()
    }))
}

const BOUNDS: Rectangle = Rectangle {
    x: 0.0,
    y: 0.0,
    width: 2000.0,
    height: 400.0,
};

/// Send `event` with the pointer `at` to the track grid as the window draws it now, and run what
/// it publishes. Returns whether it published anything.
fn on_tracks(app: &mut App, state: &mut GridState, event: canvas::Event, at: Point) -> bool {
    let action = {
        let selected = app.selection.tracks.clone();
        let mut grid = test_support::grid(app.project());
        grid.selected_tracks = &selected;
        grid.update(state, &event, BOUNDS, mouse::Cursor::Available(at))
            .and_then(|a| a.into_inner().0)
    };
    run(app, action)
}

fn run(app: &mut App, action: Option<Action>) -> bool {
    let published = action.is_some();
    if let Some(action) = action {
        let _ = crate::update::update(app, Message::Grid(action));
    }
    published
}

/// Track column `ci`'s right edge, in the title row.
fn right_edge(app: &App, ci: usize) -> Point {
    let cols = layout::columns(app.project(), Region::Tracks);
    let xs = layout::x_positions(&cols);
    Point::new(xs[ci] + cols[ci].width - 1.0, TRACK_H / 2.0)
}

/// Press track column `ci`'s right edge, move `dx`, release.
fn drag_track(app: &mut App, ci: usize, dx: f32) {
    let mut state = GridState::default();
    let at = right_edge(app, ci);
    on_tracks(app, &mut state, press(), at);
    let to = Point::new(at.x + dx, at.y);
    on_tracks(app, &mut state, moved(to), to);
    on_tracks(app, &mut state, release(), to);
}

#[test]
fn dragging_a_title_edge_snaps_the_track_to_the_set_sizes() {
    let mut app = app();
    let first = ids(&app)[0];
    let next_x =
        |app: &App| layout::x_positions(&layout::columns(app.project(), Region::Tracks))[1];
    let before = next_x(&app);
    let mut state = GridState::default();
    let at = right_edge(&app, 0);
    assert!(
        !on_tracks(&mut app, &mut state, press(), at),
        "a press only grabs"
    );
    assert!(app.selection.tracks.is_empty(), "the edge selects nothing");
    // 104 + 60 is nearer 208 than 104: the track snaps there while the button is held.
    let to = Point::new(at.x + 60.0, at.y);
    assert!(on_tracks(&mut app, &mut state, moved(to), to));
    assert_eq!(app.project().track(first).unwrap().width, Some(208));
    assert_eq!(widths(&app)[0], 208.0);
    assert_eq!(next_x(&app), before + 104.0, "the next column moves over");
    // A little further stays at 208 and asks nothing.
    let on = Point::new(to.x + 10.0, at.y);
    assert!(!on_tracks(&mut app, &mut state, moved(on), on));
    // Back past the start to the narrowest size.
    let narrow = Point::new(at.x - 95.0, at.y);
    assert!(on_tracks(&mut app, &mut state, moved(narrow), narrow));
    assert_eq!(widths(&app)[0], 24.0);
    on_tracks(&mut app, &mut state, release(), narrow);
    // Released: moving the pointer resizes nothing.
    let after = Point::new(at.x + 200.0, at.y);
    assert!(!on_tracks(&mut app, &mut state, moved(after), after));
    assert_eq!(widths(&app)[0], 24.0);
    // Back to the default stores nothing.
    drag_track(&mut app, 0, 80.0);
    assert_eq!(app.project().track(first).unwrap().width, None);
}

#[test]
fn a_width_marks_the_set_changed_and_makes_no_undo_step() {
    let mut app = app();
    let label = app.engine.undo_label();
    assert!(!app.is_dirty());
    drag_track(&mut app, 1, 200.0);
    assert_eq!(widths(&app)[1], 292.0);
    assert!(app.is_dirty(), "the saved file would differ");
    assert_eq!(app.engine.undo_label(), label);
}

#[test]
fn a_press_inside_the_title_still_selects_and_moves_the_track() {
    let mut app = app();
    let mut state = GridState::default();
    let inside = Point::new(right_edge(&app, 0).x - 10.0, TRACK_H / 2.0);
    assert!(on_tracks(&mut app, &mut state, press(), inside));
    assert_eq!(app.selection.tracks, vec![ids(&app)[0]]);
    assert_eq!(widths(&app)[0], width::DEFAULT);
}

#[test]
fn selected_tracks_resize_together_and_option_resizes_every_track() {
    let mut app = app();
    let ids = ids(&app);
    app.selection.tracks = vec![ids[1], ids[2]];
    drag_track(&mut app, 2, -50.0);
    assert_eq!(widths(&app), [104.0, 64.0, 64.0, 104.0]);
    // A press on an unselected track's edge resizes that one alone.
    drag_track(&mut app, 0, 120.0);
    assert_eq!(widths(&app), [208.0, 64.0, 64.0, 104.0]);
    app.selection.tracks.clear();
    let mut state = GridState::default();
    on_tracks(&mut app, &mut state, option(true), Point::ORIGIN);
    let at = right_edge(&app, 3);
    on_tracks(&mut app, &mut state, press(), at);
    on_tracks(&mut app, &mut state, option(false), at);
    let to = Point::new(at.x + 200.0, at.y);
    on_tracks(&mut app, &mut state, moved(to), to);
    assert_eq!(widths(&app), [292.0; 4]);
}

#[test]
fn mains_left_edge_widens_it_and_the_track_viewport_gives_way() {
    let mut app = app();
    let mut state = MasterState::default();
    let scenes = app.project().scenes.clone();
    let send = |app: &mut App, state: &mut MasterState, event, at| {
        let main = app.project().main.clone();
        let mut master = test_support::master(&main, &scenes);
        master.width = width::of(&main);
        let action = master
            .update(state, &event, BOUNDS, mouse::Cursor::Available(at))
            .and_then(|a| a.into_inner().0);
        run(app, action)
    };
    let at = Point::new(2.0, TRACK_H / 2.0);
    assert!(!send(&mut app, &mut state, press(), at));
    // Main's edge is its left one: moving left widens it.
    let to = Point::new(at.x - 150.0, at.y);
    assert!(send(&mut app, &mut state, moved(to), to));
    assert_eq!(app.project().main.width, Some(208));
    let far = Point::new(at.x - 600.0, at.y);
    assert!(send(&mut app, &mut state, moved(far), far));
    assert_eq!(width::of(&app.project().main), 936.0);
    // Moving right narrows it, never below the default.
    let back = Point::new(at.x + 900.0, at.y);
    assert!(send(&mut app, &mut state, moved(back), back));
    assert_eq!(app.project().main.width, None);
    assert_eq!(
        layout::columns(app.project(), Region::Main)[0].width,
        width::DEFAULT - super::GAP
    );
}

#[test]
fn an_outputs_left_edge_resizes_it_and_the_output_area_follows() {
    let mut app = app();
    app.chrome.outputs_open = true;
    let mut state = HeaderState::default();
    let before = crate::outputs::width(&app);
    let send = |app: &mut App, state: &mut HeaderState, event, at| {
        let project = app.project().clone();
        let cols = layout::columns(&project, Region::Outputs);
        let area = OutputArea {
            theme: crate::control::LIVE_DARK,
            scenes: &project.scenes,
            selected_row: None,
            outputs: &project.outputs,
            selected_tracks: &[],
            owner: None,
            cell: None,
            layout: Rc::new(Layout {
                header_h: super::HEADER_H,
                xs: layout::x_positions(&cols),
                columns: cols,
            }),
            visible: true,
            moved: Default::default(),
            revision: 0,
            drag: Default::default(),
            pointer: Default::default(),
            drag_viewport: Default::default(),
            drag_h: 400.,
            shift_down: false,
        };
        let action = area
            .update(state, &event, BOUNDS, mouse::Cursor::Available(at))
            .and_then(|a| a.into_inner().0);
        run(app, action)
    };
    // The second output's left edge, dragged left: it widens.
    let xs = layout::x_positions(&layout::columns(app.project(), Region::Outputs));
    let at = Point::new(xs[1] + 2.0, TRACK_H / 2.0);
    assert!(!send(&mut app, &mut state, press(), at));
    let to = Point::new(at.x - 70.0, at.y);
    assert!(send(&mut app, &mut state, moved(to), to));
    send(&mut app, &mut state, release(), to);
    assert_eq!(app.project().outputs[1].width, Some(208));
    assert_eq!(app.project().outputs[0].width, None);
    assert_eq!(crate::outputs::width(&app), before + 104.0);
}

#[test]
fn a_narrow_column_draws_no_name_past_its_edge() {
    // 24 points leaves a clip's name no room at all, and a title room for a character or two.
    assert_eq!(super::draw::fit("Ramp", 24.0 - 20.0 - 8.0), "");
    assert_eq!(super::draw::fit("Ramp", 2.0), "");
    assert!(
        "Ramp".starts_with(&super::draw::fit("Ramp", 14.0))
            && !super::draw::fit("Ramp", 14.0).is_empty()
    );
}

#[test]
fn widths_load_with_the_set_and_draw_snapped() {
    let mut project = crate::files::new_project();
    project.tracks.push(Track::new(TrackId(2), "Two", 8));
    project.tracks[0].width = Some(208);
    project.tracks[1].width = Some(30);
    project.main.width = Some(416);
    let app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    assert_eq!(widths(&app)[..2], [208.0, 24.0]);
    assert_eq!(width::of(&app.project().main), 416.0);
    assert_eq!(
        layout::columns(app.project(), Region::Main)[0].width,
        416.0 - super::GAP
    );
}
