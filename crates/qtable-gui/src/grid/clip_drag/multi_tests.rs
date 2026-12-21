//! Several clips of one track selected with Shift and Command, then dragged together
//! (Live's behaviour within a track, decided 2026-12-10). Selections across tracks are in
//! `grid/block_selection_tests.rs`.
use super::*;
use crate::app::App;
use crate::grid::{GAP, TRACK_W, cache::GridState, test_support};
use crate::messages::Message;
use iced::widget::canvas::Program;
use qtable_engine::engine::Engine;
use qtable_engine::model::{
    BeatTime, Clip, LIVE_CLIP_PALETTE, Project, Scene, SceneId, Track, TrackId,
};

const T1: TrackId = TrackId(1);
const T2: TrackId = TrackId(2);

/// Track 1 holds A, B, C on rows 0, 1 and 3, X on 4 and Y on 5; track 2 holds Z on row 0.
fn project() -> Project {
    let mut p = Project {
        scenes: (1..=6)
            .map(|id| Scene {
                id: SceneId(id),
                name: String::new(),
                follow_actions: Default::default(),
                tempo: None,
                time_signature: None,
            })
            .collect(),
        tracks: vec![Track::new(T1, "One", 6), Track::new(T2, "Two", 6)],
        ..Project::default()
    };
    for (track, slot, name) in [
        (0, 0, "A"),
        (0, 1, "B"),
        (0, 3, "C"),
        (0, 4, "X"),
        (0, 5, "Y"),
        (1, 0, "Z"),
    ] {
        let id = ClipId(10 * track as u64 + slot as u64 + 1);
        let clip = Clip::new(
            id,
            name,
            BeatTime::from_beats(4).unwrap(),
            LIVE_CLIP_PALETTE[0],
        );
        p.tracks[track].slots[slot].clip = Some(clip.unwrap());
    }
    p
}

fn app() -> App {
    App::new(Engine::new(project()).unwrap(), "120".into(), None)
}

fn names(app: &App) -> Vec<String> {
    app.project().tracks[0]
        .slots
        .iter()
        .map(|s| s.clip.as_ref().map_or("-".into(), |c| c.name.clone()))
        .collect()
}

fn at(column: usize, row: usize) -> Point {
    Point::new(
        GAP + column as f32 * (TRACK_W + GAP) + 45.0,
        draw::row_y(row) + 10.0,
    )
}

fn sel(track: TrackId, slot: usize) -> Selection {
    Selection { track, slot }
}

/// The grid as the window draws it for `app`'s selection.
fn grid(app: &App) -> Grid<'_> {
    let mut grid = test_support::grid(app.project());
    grid.selected = app.selection.clip;
    grid.selected_clips = app.selection.selected_clips(app.project());
    grid
}

fn event(grid: &Grid<'_>, state: &mut GridState, e: canvas::Event, at: Point) -> Option<Action> {
    grid.update(
        state,
        &e,
        Rectangle::new(Point::ORIGIN, Size::new(600.0, 400.0)),
        mouse::Cursor::Available(at),
    )
    .and_then(|a| a.into_inner().0)
}

fn modifiers(state: &mut GridState, grid: &Grid<'_>, modifiers: keyboard::Modifiers) {
    event(
        grid,
        state,
        canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)),
        Point::ORIGIN,
    );
}

/// A pointer press on a clip with `held` modifiers, as the canvas publishes it to the app.
fn click(app: &mut App, column: usize, row: usize, held: keyboard::Modifiers) {
    let mut state = GridState::default();
    let action = {
        let grid = grid(app);
        modifiers(&mut state, &grid, held);
        let pressed = event(
            &grid,
            &mut state,
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            at(column, row),
        );
        pressed.or_else(|| {
            event(
                &grid,
                &mut state,
                canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                at(column, row),
            )
        })
    };
    let _ = crate::update::update(app, Message::Grid(action.expect("a click selects")));
}

/// Drags the clip at `(column, row)` to `to` with `held` modifiers; returns the drop published.
fn drag(app: &App, row: usize, to: Point, held: keyboard::Modifiers) -> Option<Action> {
    let grid = grid(app);
    let mut state = GridState::default();
    let pressed = event(
        &grid,
        &mut state,
        canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        at(0, row),
    );
    assert!(pressed.is_none(), "a press on a selected member waits");
    event(
        &grid,
        &mut state,
        canvas::Event::Mouse(mouse::Event::CursorMoved { position: to }),
        to,
    );
    modifiers(&mut state, &grid, held);
    event(
        &grid,
        &mut state,
        canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        to,
    )
}

/// A, B (adjacent) and C (one apart) selected by a click, a Shift-click and a Command-click.
fn select_three(app: &mut App) {
    click(app, 0, 0, keyboard::Modifiers::NONE);
    click(app, 0, 1, keyboard::Modifiers::SHIFT);
    click(app, 0, 3, keyboard::Modifiers::COMMAND);
}

#[test]
fn shift_selects_a_run_and_command_toggles_one_slot() {
    let mut app = app();
    select_three(&mut app);
    assert_eq!(
        app.selection.selected_clips(app.project()),
        [sel(T1, 0), sel(T1, 1), sel(T1, 3)]
    );
    // The Detail View shows the clicked clip.
    assert_eq!(app.selection.clip, Some(sel(T1, 3)));
    // Command again takes one out; the Detail View moves to a remaining member.
    click(&mut app, 0, 3, keyboard::Modifiers::COMMAND);
    assert_eq!(
        app.selection.selected_clips(app.project()),
        [sel(T1, 0), sel(T1, 1)]
    );
    assert_eq!(app.selection.clip, Some(sel(T1, 1)));
    // Shift runs from the anchor across the empty row 2, which it selects too, as Live 12 did on
    // 2026-12-16.
    click(&mut app, 0, 0, keyboard::Modifiers::NONE);
    click(&mut app, 0, 4, keyboard::Modifiers::SHIFT);
    assert_eq!(
        app.selection.selected_clips(app.project()),
        (0..5).map(|slot| sel(T1, slot)).collect::<Vec<_>>()
    );
    // A Command-click in another track adds that slot to the selection.
    click(&mut app, 1, 0, keyboard::Modifiers::COMMAND);
    assert_eq!(
        app.selection.selected_clips(app.project()),
        (0..5)
            .map(|slot| sel(T1, slot))
            .chain([sel(T2, 0)])
            .collect::<Vec<_>>()
    );
    // A plain click selects just that clip.
    select_three(&mut app);
    click(&mut app, 0, 4, keyboard::Modifiers::NONE);
    assert_eq!(app.selection.selected_clips(app.project()), [sel(T1, 4)]);
}

#[test]
fn a_plain_click_on_a_member_without_a_drag_selects_just_it_on_release() {
    let mut app = app();
    select_three(&mut app);
    let grid = grid(&app);
    let mut state = GridState::default();
    let press = event(
        &grid,
        &mut state,
        canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        at(0, 1),
    );
    assert_eq!(press, None);
    let release = event(
        &grid,
        &mut state,
        canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        at(0, 1),
    );
    assert_eq!(release, Some(Action::Select(T1, 1)));
}

#[test]
fn three_clips_dragged_down_two_slots_move_together_and_undo_as_one() {
    let mut app = app();
    select_three(&mut app);
    let start = names(&app);
    // Hold B (row 1) and drop it on row 3: every member moves down two.
    let action = drag(&app, 1, at(0, 3), keyboard::Modifiers::NONE).unwrap();
    assert_eq!(
        action,
        Action::DropClips {
            from: sel(T1, 1),
            slots: vec![0, 1, 3],
            offset: 2,
            copy: false,
        }
    );
    let _ = crate::update::update(&mut app, Message::Grid(action));
    // Spacing kept, Y on row 5 replaced by C, X passed over and kept, no scene added.
    assert_eq!(names(&app), ["-", "-", "A", "B", "X", "C"]);
    assert_eq!(app.project().scenes.len(), 6);
    // The moved clips stay selected, the Detail View on the clip it showed.
    assert_eq!(
        app.selection.selected_clips(app.project()),
        [sel(T1, 2), sel(T1, 3), sel(T1, 5)]
    );
    assert_eq!(app.selection.clip, Some(sel(T1, 5)));
    assert_eq!(app.engine.undo_label(), Some("Move Clips"));
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(names(&app), start);
    assert!(!app.engine.can_undo(), "one undo restores everything");
}

#[test]
fn undoing_a_multi_clip_move_collapses_the_set_to_the_primary_clip() {
    let mut app = app();
    select_three(&mut app);
    let action = drag(&app, 1, at(0, 3), keyboard::Modifiers::NONE).unwrap();
    let _ = crate::update::update(&mut app, Message::Grid(action));
    assert_eq!(app.selection.clip, Some(sel(T1, 5)));
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    // C stands again on row 3, where the moved set had been; it was never selected.
    assert_eq!(names(&app), ["A", "B", "-", "C", "X", "Y"]);
    assert_eq!(app.selection.selected_clips(app.project()), [sel(T1, 5)]);
    // The next drag carries the one clip, not C with it.
    let press = grid(&app)
        .press_clip(0, 5, (at(0, 5), at(0, 5)), false)
        .unwrap();
    assert!(press.carried.len() == 1 && !press.deferred);
}

#[test]
fn a_multi_clip_drag_clamps_to_the_scenes_and_moves_to_another_track_whole() {
    let mut app = app();
    select_three(&mut app);
    // Row 5 asks for four rows down; C can go only two, so the drop clamps to two.
    let clamped = drag(&app, 1, at(0, 5), keyboard::Modifiers::NONE);
    assert!(matches!(clamped, Some(Action::DropClips { offset: 2, .. })));
    // A is already on row 0: a drop above clamps to no move at all.
    assert_eq!(drag(&app, 1, at(0, 0), keyboard::Modifiers::NONE), None);
    // Over another track the three move there together (decided 2026-12-16).
    let across = drag(&app, 1, at(1, 3), keyboard::Modifiers::NONE);
    assert_eq!(
        across,
        Some(Action::DropBlock {
            from: sel(T1, 1),
            moves: vec![
                (sel(T1, 0), sel(T2, 2)),
                (sel(T1, 1), sel(T2, 3)),
                (sel(T1, 3), sel(T2, 5)),
            ],
            copy: false,
        })
    );
}

#[test]
fn option_drag_copies_the_selection() {
    let mut app = app();
    select_three(&mut app);
    let copy = if cfg!(target_os = "windows") {
        keyboard::Modifiers::CTRL
    } else {
        keyboard::Modifiers::ALT
    };
    let action = drag(&app, 1, at(0, 3), copy).unwrap();
    assert!(matches!(action, Action::DropClips { copy: true, .. }));
    let _ = crate::update::update(&mut app, Message::Grid(action));
    assert_eq!(names(&app), ["A", "B", "A", "B", "X", "C"]);
    assert_eq!(app.engine.undo_label(), Some("Copy Clips"));
    assert_eq!(
        app.selection.selected_clips(app.project()),
        [sel(T1, 2), sel(T1, 3), sel(T1, 5)]
    );
}

#[test]
fn the_preview_outlines_every_destination() {
    let mut app = app();
    select_three(&mut app);
    let grid = grid(&app);
    let drag = grid.press_clip(0, 1, (at(0, 1), at(0, 1)), false).unwrap();
    assert_eq!(
        grid.drop_targets(&drag, sel(T1, 3)),
        [sel(T1, 2), sel(T1, 3), sel(T1, 5)]
    );
}

#[test]
fn selecting_one_clip_elsewhere_leaves_a_single_selection() {
    let mut app = app();
    select_three(&mut app);
    // Keyboard and other programmatic paths select one slot.
    let _ = crate::update::update(&mut app, Message::Grid(Action::Select(T1, 4)));
    assert_eq!(app.selection.selected_clips(app.project()), [sel(T1, 4)]);
    // A path that sets the selected clip directly collapses the set the same way.
    select_three(&mut app);
    app.selection.clip = Some(sel(T2, 0));
    assert_eq!(app.selection.selected_clips(app.project()), [sel(T2, 0)]);
}
