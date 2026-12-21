//! A click on a group's slot selects the clips it refers to: every member's slot in that scene
//! (the grid already drew them selected while the group is unfolded), so Delete, Copy, Cut, Duplicate and the Clip
//! Activator reach them, folded too (Live 12, 2026-12-20). The group's own slot stays the one
//! launched and moved from. Presses go through the canvas; keys through the window's key path.
use super::block_clipboard_tests::{command, key, menu};
use super::block_selection_tests::{click, event, sel};
use super::cache::GridState;
use super::*;
use crate::app::App;
use crate::clip_actions::{BlockClip, GridClipboard};
use crate::messages::Message;
use iced::keyboard::{Key, Modifiers, key::Named};
use qtable_engine::engine::Engine;
use qtable_engine::model::{BeatTime, ClipId, LIVE_CLIP_PALETTE, Project, Scene};

const OUTSIDE: TrackId = TrackId(1);
const FIRST: TrackId = TrackId(2);
const SECOND: TrackId = TrackId(3);
const AFTER: TrackId = TrackId(4);
const GROUP: TrackId = TrackId(107);
const ROWS: usize = 3;

/// Tracks 1 to 4 over three scenes, 2 and 3 in group 107. Scene 0 holds a clip on every
/// track (A, B, C, E); FIRST also holds D in scene 1. Every other slot is empty.
fn app(folded: bool) -> App {
    let mut tracks: Vec<_> = [OUTSIDE, FIRST, SECOND, AFTER]
        .into_iter()
        .map(|id| Track::new(id, format!("T{}", id.0), ROWS))
        .collect();
    for (track, row, name) in [
        (0, 0, "A"),
        (1, 0, "B"),
        (2, 0, "C"),
        (1, 1, "D"),
        (3, 0, "E"),
    ] {
        let clip = Clip::new(
            ClipId(10 * track as u64 + row as u64 + 1),
            name,
            BeatTime(960),
            LIVE_CLIP_PALETTE[track],
        );
        tracks[track].slots[row].clip = Some(clip.unwrap());
    }
    let mut project = Project {
        tracks,
        scenes: (1..=ROWS as u64)
            .map(|id| Scene {
                id: SceneId(id),
                name: String::new(),
                follow_actions: Default::default(),
                tempo: None,
                time_signature: None,
            })
            .collect(),
        ..Project::default()
    };
    let mut group = Track::new_group(GROUP, "G", ROWS);
    group.fold_state = folded;
    project.insert_group(group, &[FIRST, SECOND]);
    App::new(Engine::new(project).unwrap(), "120".into(), None)
}

fn grid(app: &App) -> Grid<'_> {
    let mut grid = test_support::grid(app.project());
    grid.selected = app.selection.clip;
    grid.selected_clips = app.selection.selected_clips(app.project());
    grid.cell = app.selection.cell;
    grid
}

/// A click on the body of the group's slot on `row`, through the canvas.
fn click_group(app: &mut App, row: usize) {
    let grid = grid(app);
    let (ci, col) = grid
        .layout
        .columns
        .iter()
        .enumerate()
        .find(|(_, c)| c.group_track().is_some_and(|i| grid.tracks[i].id == GROUP))
        .expect("the group has a column");
    let point = Point::new(
        grid.layout.xs[ci] + col.width - 6.0,
        grid.layout.header_h + row as f32 * (CELL_H + GAP) + CELL_H / 2.0,
    );
    let action = event(
        &grid,
        &mut GridState::default(),
        canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        point,
    )
    .expect("a click on the group's slot selects it");
    drop(grid);
    assert_eq!(
        action,
        Action::SelectColumn(crate::selection::ColumnOwner::Group(GROUP), Some(row))
    );
    let _ = crate::update::update(app, Message::Grid(action));
}

/// The clip's name in each slot of `track`, "-" for an empty one.
fn names(app: &App, track: TrackId) -> Vec<String> {
    (0..app.project().scenes.len())
        .map(|row| {
            app.project()
                .clip(track, row)
                .map_or("-".into(), |c| c.name.clone())
        })
        .collect()
}

fn selected(app: &App) -> Vec<Selection> {
    app.selection.selected_clips(app.project())
}

#[test]
fn a_group_slot_selects_its_members_slots_in_that_scene_and_moves_with_the_arrows() {
    let mut app = app(false);
    click_group(&mut app, 0);
    assert_eq!(selected(&app), [sel(FIRST, 0), sel(SECOND, 0)]);
    // The group's slot stays the cursor: Down moves it, and the members follow.
    key(&mut app, Key::Named(Named::ArrowDown), Modifiers::NONE);
    assert_eq!(selected(&app), [sel(FIRST, 1), sel(SECOND, 1)]);
    assert_eq!(app.selection.clip, None);
}

#[test]
fn delete_on_a_group_slot_empties_its_members_clips_there_folded_or_not() {
    for folded in [false, true] {
        let mut app = app(folded);
        let before = app.project().clone();
        click_group(&mut app, 0);
        key(&mut app, Key::Named(Named::Delete), Modifiers::NONE);
        assert_eq!(names(&app, FIRST), ["-", "D", "-"], "folded: {folded}");
        assert_eq!(names(&app, SECOND), ["-", "-", "-"]);
        assert_eq!(names(&app, OUTSIDE), ["A", "-", "-"], "outside the group");
        assert_eq!(names(&app, AFTER), ["E", "-", "-"]);
        assert_eq!(
            app.project().tracks.len(),
            before.tracks.len(),
            "no track goes"
        );
        assert_eq!(app.engine.undo_label(), Some("Delete Clips"));
        let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
        assert_eq!(*app.project(), before, "one undo brings both back");
    }
}

#[test]
fn copy_on_a_group_slot_copies_its_members_clips_as_a_block_folded_or_not() {
    for folded in [false, true] {
        let mut app = app(folded);
        click_group(&mut app, 0);
        command(&mut app, "c");
        let Some(GridClipboard::Block {
            columns,
            rows,
            clips,
        }) = &app.clip_actions.clipboard
        else {
            panic!("a block, not {:?}", app.clip_actions.clipboard);
        };
        let clips: Vec<_> = clips
            .iter()
            .map(
                |BlockClip {
                     column, row, clip, ..
                 }| (*column, *row, clip.name.as_str()),
            )
            .collect();
        assert_eq!((*columns, *rows), (2, 1), "folded: {folded}");
        assert_eq!(clips, [(0, 0, "B"), (1, 0, "C")]);
    }
    // Unfolded, the block pastes back into the members from the first member's slot.
    let mut app = app(false);
    click_group(&mut app, 0);
    command(&mut app, "c");
    click(&mut app, FIRST, 2, Modifiers::NONE);
    command(&mut app, "v");
    assert_eq!(names(&app, FIRST), ["B", "D", "B"]);
    assert_eq!(names(&app, SECOND), ["C", "-", "C"]);
}

#[test]
fn cut_on_a_folded_group_slot_empties_the_hidden_members_and_keeps_the_block() {
    let mut app = app(true);
    click_group(&mut app, 0);
    command(&mut app, "x");
    assert_eq!(names(&app, FIRST), ["-", "D", "-"]);
    assert_eq!(names(&app, SECOND), ["-", "-", "-"]);
    assert!(matches!(
        app.clip_actions.clipboard,
        Some(GridClipboard::Block { columns: 2, .. })
    ));
    assert_eq!(app.engine.undo_label(), Some("Cut Clips"));
}

#[test]
fn duplicate_on_a_group_slot_copies_its_members_clips_below_and_selects_the_slot_there() {
    let mut app = app(false);
    click_group(&mut app, 0);
    command(&mut app, "d");
    // D below B is replaced; the empty slot below C takes C's copy.
    assert_eq!(names(&app, FIRST), ["B", "B copy", "-"]);
    assert_eq!(names(&app, SECOND), ["C", "C copy", "-"]);
    assert_eq!(names(&app, OUTSIDE), ["A", "-", "-"]);
    assert_eq!(app.engine.undo_label(), Some("Duplicate Clips"));
    assert_eq!(selected(&app), [sel(FIRST, 1), sel(SECOND, 1)]);
    assert_eq!(
        app.selection.cell.map(|c| (c.owner, c.row)),
        Some((crate::selection::ColumnOwner::Group(GROUP), 1))
    );
}

#[test]
fn zero_on_a_group_slot_turns_its_members_clips_off_folded() {
    let mut app = app(true);
    click_group(&mut app, 0);
    key(&mut app, Key::Character("0".into()), Modifiers::NONE);
    let active = |track| app.project().clip(track, 0).unwrap().active;
    assert_eq!([active(FIRST), active(SECOND)], [false, false]);
    assert!(active(OUTSIDE));
    assert!(active(AFTER));
}

#[test]
fn a_right_click_on_a_member_clip_keeps_the_group_slots_selection() {
    let mut app = app(false);
    click_group(&mut app, 0);
    menu(&mut app, SECOND, 0, "Delete");
    assert_eq!(names(&app, FIRST), ["-", "D", "-"]);
    assert_eq!(names(&app, SECOND), ["-", "-", "-"]);
    assert_eq!(app.engine.undo_label(), Some("Delete Clips"));
    // A right-click on a clip outside the group selects it alone, as before.
    click_group(&mut app, 1);
    menu(&mut app, OUTSIDE, 0, "Delete");
    assert_eq!(names(&app, OUTSIDE), ["-", "-", "-"]);
    assert_eq!(names(&app, FIRST), ["-", "D", "-"]);
}
