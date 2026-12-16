//! Duplicate of a selected block, through the grid's own keys and the slot's right-click menu:
//! the clips copied directly below the selection's bounding box, replacing what they land on
//! and leaving what is under the block's empty slots, as Live 12 duplicated a 2 by 2 block on
//! 2026-12-16; scenes added only past the last one, one undo step, and the copies selected so
//! that Command-D again continues the chain (decided 2026-12-16).
use super::block_clipboard_tests::{command, menu};
use super::block_paste_tests::{LIVE, status, with};
use super::block_selection_tests::*;
use super::*;
use crate::app::App;
use iced::keyboard::Modifiers;

/// The clip's name in each slot of `track`, "-" for an empty one, over every scene.
fn names(app: &App, track: TrackId) -> Vec<String> {
    (0..app.project().scenes.len())
        .map(|row| {
            app.project()
                .clip(track, row)
                .map_or("-".into(), |c| c.name.clone())
        })
        .collect()
}

/// A 2 by 2 block of A, B (NARROW) and C, D (PLAIN) over scenes 1 and 2, a clip X under one of
/// its copies and Y further down.
const SQUARE: [(TrackId, usize, &str); 6] = [
    (NARROW, 0, "A"),
    (NARROW, 1, "B"),
    (PLAIN, 0, "C"),
    (PLAIN, 1, "D"),
    (PLAIN, 3, "X"),
    (NARROW, 4, "Y"),
];

fn select_square(app: &mut App) {
    click(app, NARROW, 0, Modifiers::NONE);
    click(app, PLAIN, 1, Modifiers::SHIFT);
}

#[test]
fn a_block_duplicates_below_itself_replacing_the_clips_under_its_copies_in_one_undo_step() {
    let mut app = with(false, &SQUARE);
    select_square(&mut app);
    let before = app.project().clone();
    let revision = app.project_revision();
    command(&mut app, "d");
    assert_eq!(
        names(&app, NARROW),
        ["A", "B", "A copy", "B copy", "Y"],
        "no scene inserted, Y not pushed down"
    );
    // X, under the copy of D, is replaced.
    assert_eq!(names(&app, PLAIN), ["C", "D", "C copy", "D copy", "-"]);
    assert_eq!(app.project().scenes, before.scenes);
    assert_eq!(app.project_revision(), revision + 1, "one edit");
    assert_eq!(app.engine.undo_label(), Some("Duplicate Clips"));
    assert_eq!(status(&app), "Duplicated 4 clips, replaced 1");
    // The copies are selected, the Detail View on the moved corner (PLAIN, scene 2 -> 4).
    assert_eq!(
        selected(&app),
        [sel(NARROW, 2), sel(NARROW, 3), sel(PLAIN, 2), sel(PLAIN, 3)]
    );
    assert_eq!(app.selection.clip, Some(sel(PLAIN, 3)));
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(*app.project(), before, "one undo restores what it replaced");
}

#[test]
fn duplicating_again_continues_the_chain_and_at_the_bottom_adds_scenes() {
    let mut app = with(false, &SQUARE);
    select_square(&mut app);
    command(&mut app, "d");
    let before = app.project().clone();
    // The copies fill scenes 3 and 4; the next pair would be scenes 5 and 6, one past the last.
    command(&mut app, "d");
    assert_eq!(app.project().scenes.len(), ROWS + 1);
    assert_eq!(
        names(&app, NARROW),
        ["A", "B", "A copy", "B copy", "A copy copy", "B copy copy"],
        "Y, under the first copy, is replaced"
    );
    assert_eq!(
        names(&app, PLAIN),
        ["C", "D", "C copy", "D copy", "C copy copy", "D copy copy"]
    );
    assert_eq!(
        status(&app),
        "Duplicated 4 clips, replaced 1, added 1 scene"
    );
    assert_eq!(
        selected(&app),
        [sel(NARROW, 4), sel(NARROW, 5), sel(PLAIN, 4), sel(PLAIN, 5)]
    );
    for track in &app.project().tracks {
        assert_eq!(track.slots.len(), ROWS + 1, "every track gains the scene");
    }
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(*app.project(), before, "one undo takes the scene away too");
}

#[test]
fn the_selections_empty_rows_and_columns_set_how_far_down_it_lands_and_its_gaps_leave_what_is_there()
 {
    // Live's 2 by 4 shape: four rows tall, so the copies land four scenes down.
    let mut app = with(false, &LIVE);
    click(&mut app, NARROW, 0, Modifiers::NONE);
    click(&mut app, PLAIN, 3, Modifiers::SHIFT);
    command(&mut app, "d");
    assert_eq!(app.project().scenes.len(), ROWS + 3);
    assert_eq!(
        names(&app, NARROW),
        ["A", "B", "-", "-", "A copy", "B copy", "-", "-"]
    );
    assert_eq!(
        names(&app, PLAIN),
        ["-", "-", "C", "D", "-", "-", "C copy", "D copy"]
    );
    assert_eq!(status(&app), "Duplicated 4 clips, added 3 scenes");

    // A block with a gap: the slot under the empty one stays.
    let mut app = with(
        false,
        &[
            (NARROW, 0, "A"),
            (PLAIN, 1, "D"),
            (NARROW, 3, "X"),
            (PLAIN, 3, "Z"),
        ],
    );
    select_square(&mut app);
    command(&mut app, "d");
    // X, under the empty slot's landing, stays; Z, under D's copy, is replaced.
    assert_eq!(names(&app, NARROW), ["A", "-", "A copy", "X", "-"]);
    assert_eq!(names(&app, PLAIN), ["-", "D", "-", "D copy", "-"]);
    assert_eq!(selected(&app), [sel(NARROW, 2), sel(PLAIN, 3)]);
}

#[test]
fn the_slot_menu_duplicates_the_selection_from_inside_it_and_one_slot_from_outside() {
    let mut app = with(false, &SQUARE);
    select_square(&mut app);
    menu(&mut app, PLAIN, 0, "Duplicate");
    assert_eq!(names(&app, NARROW), ["A", "B", "A copy", "B copy", "Y"]);
    assert_eq!(app.engine.undo_label(), Some("Duplicate Clips"));

    // A right-click on a clip outside the selection duplicates that clip alone.
    let mut app = with(false, &SQUARE);
    select_square(&mut app);
    menu(&mut app, NARROW, 4, "Duplicate");
    assert_eq!(
        names(&app, NARROW),
        ["A", "B", "-", "-", "Y", "Y copy"],
        "the one clip, with a scene added below it"
    );
    assert_eq!(names(&app, PLAIN), ["C", "D", "-", "X", "-", "-"]);
    assert_eq!(app.engine.undo_label(), Some("Duplicate Clip"));
    assert_eq!(selected(&app), [sel(NARROW, 5)]);
}

#[test]
fn a_selection_holding_no_clip_duplicates_nothing() {
    let mut app = with(false, &SQUARE);
    click(&mut app, NARROW, 2, Modifiers::NONE);
    click(&mut app, PLAIN, 2, Modifiers::SHIFT);
    let revision = app.project_revision();
    command(&mut app, "d");
    assert_eq!(app.project_revision(), revision);
    assert!(!app.engine.can_undo());
    click(&mut app, NARROW, 3, Modifiers::NONE);
    command(&mut app, "d");
    assert_eq!(app.project_revision(), revision);
}
