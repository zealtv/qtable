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
use crate::device_chain::typing_tests::Window;
use crate::focus::Focus;
use crate::messages::Message;
use iced::keyboard::{Key, Modifiers, key::Named};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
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

/// A place on the body of the group's slot on `row`.
fn group_point(grid: &Grid<'_>, row: usize) -> Point {
    let (ci, col) = grid
        .layout
        .columns
        .iter()
        .enumerate()
        .find(|(_, c)| c.group_track().is_some_and(|i| grid.tracks[i].id == GROUP))
        .expect("the group has a column");
    Point::new(
        grid.layout.xs[ci] + col.width - 6.0,
        grid.layout.header_h + row as f32 * (CELL_H + GAP) + CELL_H / 2.0,
    )
}

/// A click on the body of the group's slot on `row`, through the canvas.
fn click_group(app: &mut App, row: usize) {
    let grid = grid(app);
    let point = group_point(&grid, row);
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

/// The group's slot is still the one selected, on `row`.
fn stays_on_the_group(app: &App, row: usize) {
    let cell = app.selection.cell.map(|c| (c.owner, c.row));
    let group = crate::selection::ColumnOwner::Group(GROUP);
    assert_eq!(cell, Some((group, row)));
    assert_eq!(app.selection.clip, None);
}

/// Live 12.1.1 lost the first clip and put the rest wherever the grid went on (2026-12-30); here they go into
/// the group from its first track.
#[test]
fn clips_pasted_on_a_groups_slot_go_into_the_group_from_its_first_track_folded_or_not() {
    for folded in [false, true] {
        let mut app = app(folded);
        click(&mut app, OUTSIDE, 0, Modifiers::NONE);
        command(&mut app, "c");
        click_group(&mut app, 2);
        command(&mut app, "v");
        assert_eq!(names(&app, FIRST), ["B", "D", "A"], "folded: {folded}");
        assert_eq!(names(&app, SECOND), ["C", "-", "-"]);
        assert_eq!(names(&app, AFTER), ["E", "-", "-"]);
        stays_on_the_group(&app, 2);
        app.engine.execute(Command::Undo).unwrap();
        assert_eq!(names(&app, FIRST), ["B", "D", "-"], "one undo");
    }
}

#[test]
fn a_copied_groups_slot_pastes_each_clip_on_its_own_track_folded_or_not() {
    for folded in [false, true] {
        let mut app = app(folded);
        // Only the second track has a clip to copy, so its place in the group is what counts.
        let first = (FIRST, 0);
        let delete = ProjectEdit::DeleteClip {
            track: first.0,
            slot: first.1,
        };
        app.engine.execute(Command::Edit(delete)).unwrap();
        click_group(&mut app, 0);
        command(&mut app, "c");
        click_group(&mut app, 1);
        command(&mut app, "v");
        assert_eq!(names(&app, FIRST), ["-", "D", "-"], "folded: {folded}");
        assert_eq!(names(&app, SECOND), ["C", "C", "-"]);
        assert_eq!(names(&app, AFTER), ["E", "-", "-"]);
        stays_on_the_group(&app, 1);
    }
}

/// Clips past the group's last track go on over the tracks to the right of it, as they do from the slot of
/// its first track, and a block wider than what is left is refused.
#[test]
fn more_clips_than_the_group_has_tracks_go_on_to_its_right() {
    for folded in [false, true] {
        let mut app = app(folded);
        let copied = |app: &App, track| BlockClip {
            column: 0,
            row: 0,
            clip: app.project().clip(track, 0).unwrap().clone(),
            carried: vec![],
        };
        let mut clips: Vec<_> = [OUTSIDE, FIRST, SECOND]
            .into_iter()
            .enumerate()
            .map(|(column, track)| BlockClip {
                column,
                ..copied(&app, track)
            })
            .collect();
        let block = |clips: &[BlockClip]| GridClipboard::Block {
            columns: clips.len(),
            rows: 1,
            clips: clips.to_vec(),
        };
        app.clip_actions.clipboard = Some(block(&clips));
        click_group(&mut app, 2);
        command(&mut app, "v");
        let row = |app: &App| [OUTSIDE, FIRST, SECOND, AFTER].map(|t| names(app, t)[2].clone());
        assert_eq!(row(&app), ["-", "A", "B", "C"], "folded: {folded}");

        clips.push(BlockClip {
            column: 3,
            ..copied(&app, AFTER)
        });
        app.clip_actions.clipboard = Some(block(&clips));
        let revision = app.project_revision();
        command(&mut app, "v");
        assert_eq!(app.project_revision(), revision);
        let said = "Paste Clips: the clips span 4 tracks, and 3 clip tracks stand from the group's first to the right";
        assert_eq!(app.status.message(), Some(said));
    }
}

/// As Live 12.1.1 did on 2026-12-30: every empty slot in the row loses its stop button, then all have one.
#[test]
fn command_e_on_a_groups_slot_acts_on_every_empty_slot_in_its_row() {
    for folded in [false, true] {
        let mut app = app(folded);
        let stops = |app: &App, row: usize| {
            [OUTSIDE, FIRST, SECOND, AFTER]
                .map(|t| app.project().track(t).unwrap().slots[row].has_stop_button)
        };
        for row in [2, 1] {
            // On row 1 the first track has a clip, whose slot is left alone.
            click_group(&mut app, row);
            command(&mut app, "e");
            assert_eq!(stops(&app, row), [true, row == 1, false, true]);
            command(&mut app, "e");
            assert_eq!(stops(&app, row), [true; 4]);
            stays_on_the_group(&app, row);
        }
        let revision = app.project_revision();
        click_group(&mut app, 0);
        command(&mut app, "e");
        assert_eq!(app.project_revision(), revision, "no slot is empty there");
    }
}

/// A right-click on the group's slot on `row`, through the canvas, and what its menu then offers: each
/// command's name and whether it can be chosen.
fn menu_on_group(app: &mut App, row: usize) -> Vec<(&'static str, bool)> {
    use crate::context_menu::{Entry, MenuTarget, current_entries};
    let grid = grid(app);
    let at = group_point(&grid, row);
    let right = canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right));
    let action = event(&grid, &mut GridState::default(), right, at);
    drop(grid);
    assert_eq!(action, Some(Action::GroupSlotMenu(GROUP, row)));
    let _ = crate::update::update(app, Message::Grid(action.unwrap()));
    let _ = crate::update::update(app, Message::ReleaseKeys);
    assert!(app.menu_target() == Some(MenuTarget::GroupSlot));
    let offered = current_entries(app, MenuTarget::GroupSlot).into_iter();
    offered
        .filter_map(|entry| match entry {
            Entry::Command { label, enabled, .. } => Some((label, enabled)),
            Entry::Palette { .. } => Some(("the colours", true)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_menu_on_a_groups_slot_acts_on_its_tracks_clips() {
    for folded in [false, true] {
        let mut app = app(folded);
        let clips = |paste, active, stop| {
            vec![
                ("Cut", true),
                ("Copy", true),
                ("Paste", paste),
                ("Duplicate", true),
                ("Delete", true),
                (active, true),
                ("Toggle Stop Button", stop),
                ("the colours", true),
            ]
        };
        let both = menu_on_group(&mut app, 0);
        assert_eq!(both, clips(false, "Deactivate Clips", false));
        stays_on_the_group(&app, 0);
        let one = menu_on_group(&mut app, 1);
        assert_eq!(one, clips(false, "Deactivate Clip", true));
        let none = menu_on_group(&mut app, 2);
        assert_eq!(none, [("Paste", false), ("Toggle Stop Button", true)]);
        click_group(&mut app, 0);
        command(&mut app, "c");
        let copied = menu_on_group(&mut app, 2);
        assert_eq!(copied[0], ("Paste", true));

        menu_on_group(&mut app, 0);
        let colour = LIVE_CLIP_PALETTE[9];
        crate::clip_actions::recolour_selected(&mut app, colour);
        let colours = [OUTSIDE, FIRST, SECOND, AFTER]
            .map(|track| app.project().clip(track, 0).unwrap().colour == colour);
        assert_eq!(colours, [false, true, true, false], "folded: {folded}");
    }
}

/// Opens a menu on the grid by `opens` and chooses its row `label`, by the keyboard or as a click on it does.
fn choose(window: &mut Window, opens: Action, label: &str, by_key: bool) {
    use crate::context_menu::{Entry, current_entries};
    let _ = crate::update::update(&mut window.app, Message::Grid(opens));
    let target = window.app.menu_target().expect("a menu is open");
    let rows: Vec<_> = (current_entries(&window.app, target).into_iter())
        .filter_map(|entry| match entry {
            Entry::Command {
                label,
                message,
                enabled: true,
                ..
            } => Some((label, message)),
            _ => None,
        })
        .collect();
    let row = rows.iter().position(|(row, _)| *row == label).expect(label);
    if by_key {
        for _ in 0..=row {
            window.key(Key::Named(Named::ArrowDown));
        }
        window.key(Key::Named(Named::Enter));
    } else {
        let _ = crate::update::update(&mut window.app, rows[row].1.clone());
        let _ = crate::update::update(&mut window.app, Message::ReleaseKeys);
    }
    assert!(window.app.overlay.is_none(), "the menu closes");
}

/// Seen in the app on 2026-12-30: after Duplicate from the menu Command-D did nothing, the keys having gone to
/// the Detail View.
#[test]
fn after_a_row_of_a_slots_menu_the_keys_are_still_the_grids() {
    for by_key in [false, true] {
        for (opens, tracks) in [
            (Action::GroupSlotMenu(GROUP, 0), &[FIRST, SECOND][..]),
            (Action::ContextMenu(OUTSIDE, 0), &[OUTSIDE][..]),
        ] {
            let mut window = Window::new(app(false));
            choose(&mut window, opens.clone(), "Duplicate", by_key);
            assert_eq!(window.app.focus, Focus::Grid, "{opens:?}");
            window.chord(Key::Character("d".into()), Modifiers::COMMAND);
            for track in tracks {
                let empty = names(&window.app, *track)[..ROWS].contains(&"-".into());
                assert!(!empty, "{opens:?}: a second copy, under the first");
            }
        }
    }
}

/// As the keys that do the same leave them.
#[test]
fn after_a_row_of_the_grids_other_menus_the_keys_are_still_the_grids() {
    for by_key in [false, true] {
        for (opens, label) in [
            (Action::HeaderMenu(OUTSIDE), "Duplicate"),
            (Action::HeaderMenu(OUTSIDE), "Insert Track"),
            (Action::HeaderMenu(OUTSIDE), "Group Tracks"),
            (Action::HeaderMenu(GROUP), "Ungroup Tracks"),
            (Action::SceneMenu(SceneId(1)), "Insert Scene"),
            (Action::GroundMenu, "Insert Track"),
            (Action::GroundMenu, "Insert Output"),
            (Action::GroundMenu, "Insert Scene"),
        ] {
            let mut window = Window::new(app(false));
            let revision = window.app.project_revision();
            choose(&mut window, opens, label, by_key);
            assert_eq!(window.app.project_revision(), revision + 1, "{label}");
            assert_eq!(window.app.focus, Focus::Grid, "{label}");
        }
    }
}

#[test]
fn rename_in_a_slots_menu_gives_the_keys_to_the_name() {
    let mut window = Window::new(app(false));
    choose(&mut window, Action::ContextMenu(OUTSIDE, 0), "Rename", true);
    // 0 and Backspace are the grid's too, for a slot.
    window.type_text("X0");
    window.key(Key::Named(Named::Backspace));
    window.type_text("Y");
    window.key(Key::Named(Named::Enter));
    assert_eq!(names(&window.app, OUTSIDE)[0], "XY");
    assert!(window.app.project().clip(OUTSIDE, 0).unwrap().active);
}

fn edit(app: &mut App, edit: ProjectEdit) {
    assert!(crate::edit_actions::run_edit(app, Command::Edit(edit)));
    // The end of the gesture, so the next edit is an undo step of its own.
    let _ = crate::update::update(app, Message::ReleaseKeys);
}

fn add_scene_at_the_top(app: &mut App) {
    let name = "New".into();
    edit(app, ProjectEdit::AddScene { at: 0, name });
}

#[test]
fn a_selected_groups_slot_keeps_its_scene_when_an_edit_or_an_undo_moves_the_rows() {
    for folded in [false, true] {
        // An edit moves the rows down, then the next key.
        let mut moved = app(folded);
        click_group(&mut moved, 1);
        add_scene_at_the_top(&mut moved);
        stays_on_the_group(&moved, 2);
        key(&mut moved, Key::Named(Named::Delete), Modifiers::NONE);
        assert_eq!(names(&moved, FIRST), ["-", "B", "-", "-"], "D went");
        assert_eq!(names(&moved, SECOND), ["-", "C", "-", "-"]);

        // An undo moves them up, then the next key.
        let mut undone = app(folded);
        add_scene_at_the_top(&mut undone);
        click_group(&mut undone, 2);
        let _ = crate::undo::update(&mut undone, crate::undo::Step::Undo);
        assert_eq!(undone.project().scenes.len(), ROWS);
        stays_on_the_group(&undone, 1);
        key(&mut undone, Key::Named(Named::Delete), Modifiers::NONE);
        assert_eq!(names(&undone, FIRST), ["B", "-", "-"], "D went");
        assert_eq!(names(&undone, SECOND), ["C", "-", "-"]);

        // Scenes reordered under it.
        let mut reordered = app(folded);
        click_group(&mut reordered, 0);
        edit(&mut reordered, ProjectEdit::MoveScene { from: 0, to: 2 });
        stays_on_the_group(&reordered, 2);
    }
}

#[test]
fn an_open_menu_on_a_groups_slot_acts_on_its_scene_after_the_rows_move() {
    use crate::context_menu::MenuTarget;
    let mut app = app(false);
    menu_on_group(&mut app, 1);
    // As a controller's edit, which leaves the menu open.
    let name = "New".into();
    let add = Command::Edit(ProjectEdit::AddScene { at: 0, name });
    crate::edit_actions::submit(&mut app, add).unwrap();
    app.validate_overlay();
    assert!(app.menu_target() == Some(MenuTarget::GroupSlot));
    crate::clip_actions::delete(&mut app);
    assert_eq!(names(&app, FIRST), ["-", "B", "-", "-"], "D went");
    assert_eq!(names(&app, SECOND), ["-", "C", "-", "-"]);
}

#[test]
fn a_groups_slot_whose_scene_goes_leaves_nothing_selected_for_delete() {
    use crate::context_menu::MenuTarget;
    let mut app = app(false);
    menu_on_group(&mut app, 1);
    let scenes = vec![app.project().scenes[1].id];
    let remove = Command::Edit(ProjectEdit::RemoveScenes { scenes });
    crate::edit_actions::submit(&mut app, remove).unwrap();
    app.validate_overlay();
    assert!(
        app.menu_target() != Some(MenuTarget::GroupSlot),
        "it closes"
    );
    assert_eq!(app.selection.cell, None);
    let revision = app.project_revision();
    key(&mut app, Key::Named(Named::Delete), Modifiers::NONE);
    assert_eq!(
        app.project_revision(),
        revision,
        "no clip and no track goes"
    );
}

/// The group itself goes, by an undo of the grouping or by Ungroup: its tracks stay, and none of them is left selected for Delete.
#[test]
fn a_groups_slot_whose_group_goes_leaves_nothing_selected_for_delete() {
    for ungroup in [false, true] {
        let mut app = app(false);
        let tracks = vec![AFTER];
        let group = Command::Edit(ProjectEdit::CreateGroup { tracks });
        crate::edit_actions::submit(&mut app, group).unwrap();
        let project = app.project();
        let made = project.tracks.iter().find(|t| t.id == AFTER).unwrap();
        let made = made.group.expect("it is in the new group");
        let owner = crate::selection::ColumnOwner::Group(made);
        let click = Action::SelectColumn(owner, Some(0));
        let _ = crate::update::update(&mut app, Message::Grid(click));
        assert_eq!(app.selection.tracks, [AFTER], "its track is selected");
        if ungroup {
            let edit = Command::Edit(ProjectEdit::Ungroup { group: made });
            crate::edit_actions::submit(&mut app, edit).unwrap();
        } else {
            let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
        }
        assert!(app.project().track(made).is_none());
        assert_eq!(app.selection.cell, None);
        let revision = app.project_revision();
        key(&mut app, Key::Named(Named::Delete), Modifiers::NONE);
        assert_eq!(app.project_revision(), revision, "no track goes");
        assert!(app.project().track(AFTER).is_some());
    }
}
