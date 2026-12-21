//! A selection across tracks dragged as one: by whole visible clip-track columns (group columns
//! stepped over) and whole scenes, clamped to the grid; only its clips travel, replacing what
//! they land on, and Option copies (decided 2026-12-16; Live's drag couldn't be observed on
//! 2026-12-16 or 2026-12-20). Every gesture is a press, a pointer move and a release through
//! the canvas, with tracks of differing widths so each point lands where the layout puts it.
use super::block_selection_tests::*;
use super::cache::GridState;
use super::*;
use crate::app::App;
use crate::messages::Message;
use iced::keyboard::{self, Modifiers};
use qtable_engine::engine::Engine;
use qtable_engine::model::{BeatTime, ClipId, LIVE_CLIP_PALETTE};

/// The block-selection fixture (C1 to C4 on the diagonal, MEMBER inside group 107) with N1 below
/// C1 in NARROW and W1 in WIDE's scene 1.
fn app(folded: bool) -> App {
    let mut project = project(folded);
    for (track, row, name) in [(NARROW, 1, "N1"), (WIDE, 1, "W1")] {
        let clip = Clip::new(
            ClipId(200 + track.0 * 10 + row as u64),
            name,
            BeatTime(960),
            LIVE_CLIP_PALETTE[0],
        );
        project.track_mut(track).unwrap().slots[row].clip = Some(clip.unwrap());
    }
    App::new(Engine::new(project).unwrap(), "120".into(), None)
}

/// The clip's name in each slot of `track`, "-" for an empty one.
fn column(app: &App, track: TrackId) -> Vec<String> {
    (0..app.project().scenes.len())
        .map(|row| {
            app.project()
                .clip(track, row)
                .map_or("-".into(), |c| c.name.clone())
        })
        .collect()
}

/// Presses the clip at (`track`, `row`), moves the pointer to the slot at (`to`, `to_row`) and
/// releases there with `held`; returns what the release publishes.
fn drag(
    app: &App,
    (track, row): (TrackId, usize),
    (to, to_row): (TrackId, usize),
    held: Modifiers,
) -> Option<Action> {
    let grid = grid(app);
    let mut state = GridState::default();
    let from = at(&grid, track, row);
    let target = at(&grid, to, to_row);
    let left = mouse::Button::Left;
    assert_eq!(
        event(
            &grid,
            &mut state,
            canvas::Event::Mouse(mouse::Event::ButtonPressed(left)),
            from
        ),
        None,
        "a press on a member waits"
    );
    event(
        &grid,
        &mut state,
        canvas::Event::Mouse(mouse::Event::CursorMoved { position: target }),
        target,
    );
    event(
        &grid,
        &mut state,
        canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(held)),
        Point::ORIGIN,
    );
    event(
        &grid,
        &mut state,
        canvas::Event::Mouse(mouse::Event::ButtonReleased(left)),
        target,
    )
}

fn copy_key() -> Modifiers {
    if cfg!(target_os = "windows") {
        Modifiers::CTRL
    } else {
        Modifiers::ALT
    }
}

/// C1, N1 and C2: three clips in two tracks, with PLAIN's empty scene-0 slot, by a click and a
/// Shift-click ending on C2.
fn select_three(app: &mut App) {
    click(app, NARROW, 0, Modifiers::NONE);
    click(app, PLAIN, 1, Modifiers::SHIFT);
}

#[test]
fn three_clips_in_two_tracks_drag_two_tracks_right_and_a_scene_down_as_one_step() {
    let mut app = app(false);
    let before = app.project().clone();
    select_three(&mut app);
    // C2 to WIDE's scene 2: two clip tracks right (over the group's column) and a scene down.
    let action = drag(&app, (PLAIN, 1), (WIDE, 2), Modifiers::NONE).expect("a drop");
    assert_eq!(
        action,
        Action::DropBlock {
            from: sel(PLAIN, 1),
            moves: vec![
                (sel(NARROW, 0), sel(MEMBER, 1)),
                (sel(NARROW, 1), sel(MEMBER, 2)),
                (sel(PLAIN, 1), sel(WIDE, 2)),
            ],
            copy: false,
        }
    );
    let revision = app.project_revision();
    let _ = crate::update::update(&mut app, Message::Grid(action));
    assert_eq!(column(&app, NARROW), ["-", "-", "-", "-", "-"]);
    assert_eq!(column(&app, PLAIN), ["-", "-", "-", "-", "-"]);
    // C3, in N1's way, is replaced.
    assert_eq!(column(&app, MEMBER), ["-", "C1", "N1", "-", "-"]);
    // W1, under the selection's empty slot, stays: only clips travel.
    assert_eq!(column(&app, WIDE), ["-", "W1", "C2", "C4", "-"]);
    assert_eq!(app.project_revision(), revision + 1, "one edit");
    assert_eq!(app.engine.undo_label(), Some("Move Clips"));
    // The clips are selected where they landed; the Detail View follows C2.
    assert_eq!(
        selected(&app),
        [sel(MEMBER, 1), sel(MEMBER, 2), sel(WIDE, 2)]
    );
    assert_eq!(app.selection.clip, Some(sel(WIDE, 2)));
    assert_eq!(app.status.message(), Some("Moved 3 clips, replaced 1"));
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(*app.project(), before, "one undo puts every clip back");
}

#[test]
fn a_block_drag_clamps_so_every_clip_stays_on_the_grid() {
    let mut app = app(false);
    select_three(&mut app);
    // Held by C1, asked three tracks right and four scenes down: C2 can go only two tracks
    // right, N1 only three scenes down.
    let action = drag(&app, (NARROW, 0), (WIDE, 4), Modifiers::NONE);
    assert_eq!(
        action,
        Some(Action::DropBlock {
            from: sel(NARROW, 0),
            moves: vec![
                (sel(NARROW, 0), sel(MEMBER, 3)),
                (sel(NARROW, 1), sel(MEMBER, 4)),
                (sel(PLAIN, 1), sel(WIDE, 4)),
            ],
            copy: false,
        })
    );
    // Left of the first column it can't go at all: held by C2, a drop on NARROW clamps to its
    // own column, one scene down.
    let action = drag(&app, (PLAIN, 1), (NARROW, 2), Modifiers::NONE);
    assert!(
        matches!(&action, Some(Action::DropBlock { moves, .. }) if moves[2] == (sel(PLAIN, 1), sel(PLAIN, 2))),
        "{action:?}"
    );
}

#[test]
fn option_drag_copies_a_selection_across_tracks() {
    let mut app = app(false);
    select_three(&mut app);
    let action = drag(&app, (PLAIN, 1), (WIDE, 2), copy_key()).expect("a drop");
    assert!(matches!(action, Action::DropBlock { copy: true, .. }));
    let _ = crate::update::update(&mut app, Message::Grid(action));
    assert_eq!(column(&app, NARROW), ["C1", "N1", "-", "-", "-"]);
    assert_eq!(column(&app, PLAIN), ["-", "C2", "-", "-", "-"]);
    assert_eq!(column(&app, MEMBER), ["-", "C1", "N1", "-", "-"]);
    assert_eq!(column(&app, WIDE), ["-", "W1", "C2", "C4", "-"]);
    assert_eq!(app.engine.undo_label(), Some("Copy Clips"));
    assert_ne!(
        app.project().clip(MEMBER, 1).unwrap().id,
        app.project().clip(NARROW, 0).unwrap().id,
        "a copy is a new clip"
    );
}

#[test]
fn a_folded_groups_hidden_columns_are_stepped_over() {
    let mut app = app(true);
    select_three(&mut app);
    // With MEMBER hidden, WIDE is the next clip track right of PLAIN.
    let action = drag(&app, (PLAIN, 1), (WIDE, 1), Modifiers::NONE).expect("a drop");
    let _ = crate::update::update(&mut app, Message::Grid(action));
    assert_eq!(column(&app, NARROW), ["-", "-", "-", "-", "-"]);
    assert_eq!(column(&app, PLAIN), ["C1", "N1", "-", "-", "-"]);
    assert_eq!(
        column(&app, MEMBER),
        ["-", "-", "C3", "-", "-"],
        "hidden, untouched"
    );
    assert_eq!(column(&app, WIDE), ["-", "C2", "-", "C4", "-"]);
}

#[test]
fn the_preview_outlines_every_destination_across_tracks() {
    let mut app = app(false);
    select_three(&mut app);
    let grid = grid(&app);
    let point = at(&grid, PLAIN, 1);
    let drag = grid
        .press_clip(1, 1, (point, point), false)
        .expect("a press on C2");
    assert_eq!(
        grid.drop_targets(&drag, sel(WIDE, 2)),
        [sel(MEMBER, 1), sel(MEMBER, 2), sel(WIDE, 2)]
    );
}
