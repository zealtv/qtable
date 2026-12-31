//! Delete, Cut and Copy on a selection of slots across tracks and scenes, through the grid's own
//! keys and the slot's right-click menu: every selected clip in one undo step, empty slots
//! skipped, and Copy keeping the block's layout (decided 2026-12-16).
use super::block_selection_tests::*;
use super::cache::GridState;
use super::*;
use crate::app::App;
use crate::clip_actions::{BlockClip, GridClipboard};
use crate::context_menu::{Entry, MenuTarget};
use crate::messages::Message;
use iced::keyboard::{Key, Modifiers, key::Named};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::{BeatTime, ClipId, LIVE_CLIP_PALETTE};

/// The block-selection fixture with NARROW and PLAIN filled in scenes 0 to 2: six clips in two
/// tracks over three scenes, scene 3 empty in both. MEMBER (scene 2) and WIDE (scene 3) keep
/// their one clip each.
fn filled(folded: bool) -> App {
    let mut project = project(folded);
    for (track, row) in [(NARROW, 1), (NARROW, 2), (PLAIN, 0), (PLAIN, 2)] {
        let id = ClipId(100 + track.0 * 10 + row as u64);
        let clip = Clip::new(
            id,
            format!("C{}.{row}", track.0),
            BeatTime(960),
            LIVE_CLIP_PALETTE[0],
        );
        project.track_mut(track).unwrap().slots[row].clip = Some(clip.unwrap());
    }
    App::new(Engine::new(project).unwrap(), "120".into(), None)
}

/// A key pressed and released with the grid focused, through the window's own key path; the
/// release ends the gesture, so the next key's edit makes its own undo step.
pub(super) fn key(app: &mut App, key: Key, held: Modifiers) {
    app.focus = crate::focus::Focus::Grid;
    let message = crate::focus::event_message(&key, held, false, true).expect("a grid shortcut");
    let _ = crate::update::update(app, message);
    let _ = crate::update::update(app, Message::KeyReleased(key));
}

pub(super) fn command(app: &mut App, letter: &str) {
    key(app, Key::Character(letter.into()), Modifiers::COMMAND);
}

/// The clip's name in each slot of `track`, "-" for an empty one.
pub(super) fn column(app: &App, track: TrackId) -> Vec<String> {
    (0..ROWS)
        .map(|row| {
            app.project()
                .clip(track, row)
                .map_or("-".into(), |c| c.name.clone())
        })
        .collect()
}

/// A right-click on `track`'s slot on `row`, through the canvas, then the slot menu's row
/// `label` chosen.
pub(super) fn menu(app: &mut App, track: TrackId, row: usize, label: &str) {
    let grid = grid(app);
    let right = event(
        &grid,
        &mut GridState::default(),
        canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
        at(&grid, track, row),
    )
    .expect("a right-click opens the slot menu");
    drop(grid);
    let _ = crate::update::update(app, Message::Grid(right));
    let _ = crate::update::update(app, Message::ReleaseKeys);
    let message = crate::context_menu::current_entries(app, MenuTarget::Slot)
        .into_iter()
        .find_map(|entry| match entry {
            Entry::Command {
                label: l,
                message,
                enabled: true,
                ..
            } if l == label => Some(message),
            _ => None,
        })
        .unwrap_or_else(|| panic!("the slot menu offers {label}"));
    app.close_overlay();
    let _ = crate::update::update(app, message);
}

/// A block's size in columns and rows, and its clips as (column, row, name).
type Copied = ((usize, usize), Vec<(usize, usize, String)>);

/// The block on the clipboard.
fn copied(app: &App) -> Copied {
    let Some(GridClipboard::Block {
        columns,
        rows,
        clips,
    }) = &app.clip_actions.clipboard
    else {
        panic!(
            "a block on the clipboard, not {:?}",
            app.clip_actions.clipboard
        );
    };
    let clips = clips
        .iter()
        .map(
            |BlockClip {
                 column, row, clip, ..
             }| (*column, *row, clip.name.clone()),
        )
        .collect();
    ((*columns, *rows), clips)
}

#[test]
fn delete_empties_six_clips_in_two_tracks_and_one_undo_restores_them() {
    let mut app = filled(false);
    let before = app.project().clone();
    click(&mut app, NARROW, 0, Modifiers::NONE);
    click(&mut app, PLAIN, 3, Modifiers::SHIFT);
    let slots = selected(&app);
    assert_eq!(slots, block(&[NARROW, PLAIN], 0..=3));
    let revision = app.project_revision();
    key(&mut app, Key::Named(Named::Delete), Modifiers::NONE);
    assert_eq!(column(&app, NARROW), ["-"; ROWS]);
    assert_eq!(column(&app, PLAIN), ["-"; ROWS]);
    // Clips outside the selection, and every slot, stay where they were.
    assert_eq!(column(&app, MEMBER), ["-", "-", "C3", "-", "-"]);
    assert_eq!(column(&app, WIDE), ["-", "-", "-", "C4", "-"]);
    assert_eq!(app.project().scenes.len(), ROWS);
    assert_eq!(app.project_revision(), revision + 1, "one edit");
    assert_eq!(app.engine.undo_label(), Some("Delete Clips"));
    // The same slots stay selected, so the gaps show where the clips were.
    assert_eq!(selected(&app), slots);
    assert_eq!(app.selection.clip, Some(sel(PLAIN, 3)));
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(*app.project(), before, "one undo brings all six back");
}

#[test]
fn the_slot_menu_deletes_the_selection_from_inside_it_and_one_slot_from_outside() {
    let mut app = filled(false);
    // Command-picked slots across three tracks: two clips and an empty slot.
    click(&mut app, NARROW, 1, Modifiers::NONE);
    click(&mut app, PLAIN, 2, Modifiers::COMMAND);
    click(&mut app, WIDE, 4, Modifiers::COMMAND);
    menu(&mut app, PLAIN, 2, "Delete");
    assert_eq!(column(&app, NARROW), ["C1", "-", "C1.2", "-", "-"]);
    assert_eq!(column(&app, PLAIN), ["C2.0", "C2", "-", "-", "-"]);
    assert_eq!(app.engine.undo_label(), Some("Delete Clips"));
    // A right-click outside the selection selects that slot alone, and Delete reaches it only.
    click(&mut app, NARROW, 0, Modifiers::NONE);
    click(&mut app, NARROW, 2, Modifiers::SHIFT);
    menu(&mut app, PLAIN, 0, "Delete");
    assert_eq!(column(&app, NARROW), ["C1", "-", "C1.2", "-", "-"]);
    assert_eq!(column(&app, PLAIN), ["-", "C2", "-", "-", "-"]);
    assert_eq!(app.engine.undo_label(), Some("Delete Clip"));
}

#[test]
fn copy_keeps_the_blocks_layout_with_its_empty_slots_and_changes_nothing() {
    let mut app = filled(false);
    let before = app.project().clone();
    click(&mut app, NARROW, 0, Modifiers::NONE);
    click(&mut app, PLAIN, 3, Modifiers::SHIFT);
    command(&mut app, "c");
    let ((columns, rows), clips) = copied(&app);
    assert_eq!(
        (columns, rows),
        (2, 4),
        "the empty scene 3 counts in the block"
    );
    let want: Vec<(usize, usize, String)> = [
        (0, 0, "C1"),
        (0, 1, "C1.1"),
        (0, 2, "C1.2"),
        (1, 0, "C2.0"),
        (1, 1, "C2"),
        (1, 2, "C2.2"),
    ]
    .into_iter()
    .map(|(c, r, n)| (c, r, n.to_string()))
    .collect();
    assert_eq!(clips, want);
    assert_eq!(*app.project(), before);
    assert!(!app.engine.can_undo());
    // A held block makes Paste available.
    assert!(crate::clip_actions::can_paste(&app));
    // From the menu, Command-picked slots measure from the selection's top-left, though that
    // corner is empty and unselected: PLAIN's empty scene 4 sets the left, WIDE's scene 3 the
    // top. The group's own column between them doesn't count; its member's does.
    click(&mut app, PLAIN, 4, Modifiers::NONE);
    click(&mut app, WIDE, 3, Modifiers::COMMAND);
    menu(&mut app, WIDE, 3, "Copy");
    assert_eq!(copied(&app), ((3, 2), vec![(2, 0, "C4".to_string())]));
}

#[test]
fn copy_and_delete_leave_out_a_member_its_folded_group_now_hides() {
    let mut app = filled(false);
    click(&mut app, NARROW, 2, Modifiers::NONE);
    click(&mut app, WIDE, 3, Modifiers::SHIFT);
    assert!(selected(&app).contains(&sel(MEMBER, 2)));
    let fold = ProjectEdit::SetGroupFolded {
        group: GROUP,
        folded: true,
    };
    assert!(crate::edit_actions::run_edit(&mut app, Command::Edit(fold)));
    command(&mut app, "c");
    // MEMBER's column has gone from view, so WIDE is the block's third column now.
    let want = [(0, 0, "C1.2"), (1, 0, "C2.2"), (2, 1, "C4")]
        .map(|(c, r, n)| (c, r, n.to_string()))
        .to_vec();
    assert_eq!(copied(&app), ((3, 2), want));
    key(&mut app, Key::Named(Named::Backspace), Modifiers::NONE);
    assert_eq!(
        column(&app, MEMBER),
        ["-", "-", "C3", "-", "-"],
        "unseen, kept"
    );
    assert_eq!(column(&app, WIDE), ["-"; ROWS]);
    assert_eq!(column(&app, NARROW)[2], "-");
}

#[test]
fn colour_and_the_clip_activator_leave_out_a_member_its_folded_group_now_hides() {
    let mut app = filled(false);
    click(&mut app, NARROW, 2, Modifiers::NONE);
    click(&mut app, WIDE, 3, Modifiers::SHIFT);
    assert!(selected(&app).contains(&sel(MEMBER, 2)));
    let fold = ProjectEdit::SetGroupFolded {
        group: GROUP,
        folded: true,
    };
    assert!(crate::edit_actions::run_edit(&mut app, Command::Edit(fold)));
    assert!(
        !selected(&app).contains(&sel(MEMBER, 2)),
        "hidden, unselected"
    );
    let hidden = |app: &App| {
        let clip = app.project().clip(MEMBER, 2).expect("MEMBER's clip");
        (clip.colour, clip.active)
    };
    let before = hidden(&app);
    let shown_clip = |app: &App| {
        let clip = app.project().clip(NARROW, 2).expect("NARROW's clip");
        (clip.colour, clip.active)
    };
    crate::clip_actions::recolour_clip(&mut app, sel(NARROW, 2), LIVE_CLIP_PALETTE[1]);
    assert_eq!(
        shown_clip(&app).0,
        LIVE_CLIP_PALETTE[1],
        "the seen clip changes"
    );
    assert_eq!(hidden(&app), before, "the colour leaves the unseen clip");
    crate::clip_actions::toggle_selected_active(&mut app);
    assert!(!shown_clip(&app).1, "the seen clip switches off");
    assert_eq!(hidden(&app), before, "the Activator leaves the unseen clip");
}

#[test]
fn cut_empties_the_sources_at_once_and_keeps_the_block_in_one_undo_step() {
    let mut app = filled(false);
    click(&mut app, NARROW, 1, Modifiers::NONE);
    click(&mut app, PLAIN, 2, Modifiers::SHIFT);
    let revision = app.project_revision();
    command(&mut app, "x");
    let want = [(0, 0, "C1.1"), (0, 1, "C1.2"), (1, 0, "C2"), (1, 1, "C2.2")]
        .map(|(c, r, n)| (c, r, n.to_string()))
        .to_vec();
    assert_eq!(copied(&app), ((2, 2), want.clone()));
    assert_eq!(column(&app, NARROW), ["C1", "-", "-", "-", "-"]);
    assert_eq!(column(&app, PLAIN), ["C2.0", "-", "-", "-", "-"]);
    assert_eq!(app.project_revision(), revision + 1, "one edit");
    assert_eq!(app.engine.undo_label(), Some("Cut Clips"));
    // Cut of a selection with no clip in it deletes nothing and keeps the block.
    click(&mut app, NARROW, 3, Modifiers::NONE);
    click(&mut app, PLAIN, 4, Modifiers::SHIFT);
    command(&mut app, "x");
    assert_eq!(copied(&app), ((2, 2), want));
    assert_eq!(app.project_revision(), revision + 1);
    // One slot still cuts as one clip.
    click(&mut app, PLAIN, 0, Modifiers::NONE);
    command(&mut app, "x");
    assert!(matches!(
        &app.clip_actions.clipboard,
        Some(GridClipboard::Clip { clip, .. }) if clip.name == "C2.0"
    ));
    assert_eq!(app.engine.undo_label(), Some("Delete Clip"));
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(column(&app, NARROW), ["C1", "C1.1", "C1.2", "-", "-"]);
    assert_eq!(column(&app, PLAIN), ["C2.0", "C2", "C2.2", "-", "-"]);
}

/// The slot's track was selected only for the slot, so it doesn't stay for Delete to remove.
#[test]
fn delete_after_a_selected_slots_scene_goes_removes_no_track() {
    let removed = |app: &mut App| {
        click(app, PLAIN, 1, Modifiers::NONE);
        let scenes = vec![app.project().scenes[1].id];
        let remove = Command::Edit(ProjectEdit::RemoveScenes { scenes });
        crate::edit_actions::submit(app, remove).unwrap();
    };
    let undone = |app: &mut App| {
        let name = "New".into();
        let add = Command::Edit(ProjectEdit::AddScene { at: 1, name });
        crate::edit_actions::submit(app, add).unwrap();
        click(app, PLAIN, 1, Modifiers::NONE);
        let _ = crate::undo::update(app, crate::undo::Step::Undo);
    };
    for (how, goes) in [
        ("an edit", &removed as &dyn Fn(&mut App)),
        ("an undo", &undone),
    ] {
        let mut app = filled(false);
        goes(&mut app);
        assert_eq!(app.selection.clip, None, "{how}");
        let before = app.project().clone();
        key(&mut app, Key::Named(Named::Delete), Modifiers::NONE);
        assert!(
            app.project().track(PLAIN).is_some(),
            "{how}: the track stays"
        );
        assert_eq!(*app.project(), before, "{how}: nothing goes");
    }
}
