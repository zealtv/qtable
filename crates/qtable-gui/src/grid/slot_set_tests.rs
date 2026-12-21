//! ⌘E and ⌘R over a selection of slots across tracks, through the grid's own keys and the slot's
//! right-click menu (decided 2026-12-16): the stop button of every selected empty slot, all one
//! way, and one name for every selected clip, each one undo step, as Live 12 did on 2026-12-20.
use super::block_clipboard_tests::{command, menu};
use super::block_selection_tests::*;
use crate::app::App;
use crate::messages::{EditMessage, Message};
use iced::keyboard::Modifiers;
use qtable_engine::model::TrackId;

/// Each slot's stop button in `track`, `"■"` on and `"·"` off, `"C"` for a slot holding a clip.
fn stops(app: &App, track: TrackId) -> String {
    (0..ROWS)
        .map(|row| {
            let slot = app.project().clip_slot(track, row).unwrap();
            match (slot.clip.is_some(), slot.has_stop_button) {
                (true, _) => 'C',
                (false, true) => '■',
                (false, false) => '·',
            }
        })
        .collect()
}

/// The clip's name in each slot of `track`, "-" for an empty one.
fn names(app: &App, track: TrackId) -> Vec<String> {
    (0..ROWS)
        .map(|row| {
            app.project()
                .clip(track, row)
                .map_or("-".into(), |c| c.name.clone())
        })
        .collect()
}

/// Return in the cell's open field, as its `on_submit` sends it, after `typed` replaced the draft.
fn submit(app: &mut App, typed: &str) {
    let _ = crate::update::update(
        app,
        Message::Edit(EditMessage::RenameDraftChanged(typed.into())),
    );
    let _ = crate::update::update(
        app,
        Message::Edit(EditMessage::CommitRenameClip(typed.into())),
    );
}

#[test]
fn command_e_turns_every_selected_empty_slot_across_two_tracks_one_way_in_one_step() {
    let mut app = app(false);
    let clip_flag = app.project().clip_slot(PLAIN, 1).unwrap().has_stop_button;
    // Scenes 1 and 2 of NARROW and PLAIN: three empty slots and PLAIN's clip.
    click(&mut app, NARROW, 1, Modifiers::NONE);
    click(&mut app, PLAIN, 2, Modifiers::SHIFT);
    let revision = app.project_revision();
    command(&mut app, "e");
    assert_eq!(stops(&app, NARROW), "C··■■");
    assert_eq!(stops(&app, PLAIN), "■C·■■");
    assert_eq!(
        stops(&app, MEMBER),
        "■■C■■",
        "a track outside keeps its buttons"
    );
    assert_eq!(
        app.project().clip_slot(PLAIN, 1).unwrap().has_stop_button,
        clip_flag,
        "the clip's slot is skipped"
    );
    assert_eq!(app.project_revision(), revision + 1, "one edit");
    assert_eq!(app.engine.undo_label(), Some("Set Stop Buttons"));
    // The same slots stay selected; a second ⌘E turns them all back on.
    command(&mut app, "e");
    assert_eq!(stops(&app, NARROW), "C■■■■");
    assert_eq!(stops(&app, PLAIN), "■C■■■");
}

#[test]
fn mixed_stop_buttons_all_go_off_while_any_has_one_then_all_come_back() {
    let mut app = app(false);
    // NARROW's scene 1 alone loses its button first.
    click(&mut app, NARROW, 1, Modifiers::NONE);
    command(&mut app, "e");
    assert_eq!(stops(&app, NARROW), "C·■■■");
    assert_eq!(app.engine.undo_label(), Some("Set Stop Button"));
    // Ended on that slot, the one without a button: the others have theirs, so all go off,
    // as Live 12 removed them over a mixed selection on 2026-12-20.
    click(&mut app, PLAIN, 2, Modifiers::NONE);
    click(&mut app, NARROW, 1, Modifiers::SHIFT);
    command(&mut app, "e");
    assert_eq!(stops(&app, NARROW), "C··■■");
    assert_eq!(stops(&app, PLAIN), "■C·■■");
    // None left, so the next ⌘E gives every selected empty slot its button back.
    command(&mut app, "e");
    assert_eq!(stops(&app, NARROW), "C■■■■");
    assert_eq!(stops(&app, PLAIN), "■C■■■");
    // A selection of clips alone has no button to change.
    click(&mut app, NARROW, 0, Modifiers::NONE);
    click(&mut app, PLAIN, 1, Modifiers::COMMAND);
    let revision = app.project_revision();
    command(&mut app, "e");
    assert_eq!(app.project_revision(), revision);
}

#[test]
fn command_r_with_the_selected_slot_empty_opens_on_the_last_clip_in_reading_order() {
    let mut app = app(false);
    // Scenes 0 and 1 of NARROW and PLAIN, ended on PLAIN's empty scene-0 slot: C1 at
    // (NARROW, 0) and C2 at (PLAIN, 1); C2 comes last reading scene by scene.
    click(&mut app, NARROW, 1, Modifiers::NONE);
    click(&mut app, PLAIN, 0, Modifiers::SHIFT);
    assert_eq!(app.selection.clip, Some(sel(PLAIN, 0)));
    command(&mut app, "r");
    assert_eq!(app.clip_actions.renaming, Some(sel(PLAIN, 1)));
    assert_eq!(app.clip_actions.draft, "C2");
    submit(&mut app, "R1");
    assert_eq!(names(&app, NARROW), ["R1", "-", "-", "-", "-"]);
    assert_eq!(names(&app, PLAIN), ["-", "R1", "-", "-", "-"]);
    assert_eq!(
        app.project().clip(PLAIN, 0),
        None,
        "an empty slot stays empty"
    );
    assert_eq!(app.engine.undo_label(), Some("Rename Clips"));
    // One empty slot alone opens no field.
    click(&mut app, WIDE, 0, Modifiers::NONE);
    command(&mut app, "r");
    assert_eq!(app.clip_actions.renaming, None);
}

#[test]
fn the_slot_menu_toggles_stop_buttons_over_the_selection_from_inside_it_and_one_from_outside() {
    let mut app = app(false);
    // Command-picked slots across three tracks: two empty slots and a clip.
    click(&mut app, NARROW, 3, Modifiers::NONE);
    click(&mut app, PLAIN, 1, Modifiers::COMMAND);
    click(&mut app, WIDE, 4, Modifiers::COMMAND);
    menu(&mut app, NARROW, 3, "Toggle Stop Button");
    assert_eq!(stops(&app, NARROW), "C■■·■");
    assert_eq!(stops(&app, WIDE), "■■■C·");
    assert_eq!(app.engine.undo_label(), Some("Set Stop Buttons"));
    // A right-click outside the selection selects that slot alone, and the row reaches it only.
    menu(&mut app, PLAIN, 4, "Toggle Stop Button");
    assert_eq!(stops(&app, PLAIN), "■C■■·");
    assert_eq!(stops(&app, NARROW), "C■■·■");
    assert_eq!(stops(&app, WIDE), "■■■C·");
    assert_eq!(app.engine.undo_label(), Some("Set Stop Button"));
}

#[test]
fn command_r_names_every_selected_clip_across_three_tracks_in_one_step() {
    let mut app = app(false);
    let before = app.project().clone();
    // Three clips and an empty slot, picked with Command; the last pick is a clip.
    click(&mut app, NARROW, 0, Modifiers::NONE);
    click(&mut app, MEMBER, 4, Modifiers::COMMAND);
    click(&mut app, WIDE, 3, Modifiers::COMMAND);
    click(&mut app, PLAIN, 1, Modifiers::COMMAND);
    command(&mut app, "r");
    // The field opens on the selected slot's clip, holding its name.
    assert_eq!(app.clip_actions.renaming, Some(sel(PLAIN, 1)));
    assert_eq!(app.clip_actions.draft, "C2");
    let revision = app.project_revision();
    submit(&mut app, "Verse");
    assert_eq!(app.clip_actions.renaming, None, "Return closes the field");
    assert_eq!(names(&app, NARROW), ["Verse", "-", "-", "-", "-"]);
    assert_eq!(names(&app, PLAIN), ["-", "Verse", "-", "-", "-"]);
    assert_eq!(names(&app, WIDE), ["-", "-", "-", "Verse", "-"]);
    assert_eq!(
        names(&app, MEMBER),
        ["-", "-", "C3", "-", "-"],
        "unselected"
    );
    assert_eq!(app.project_revision(), revision + 1, "one edit");
    assert_eq!(app.engine.undo_label(), Some("Rename Clips"));
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(*app.project(), before, "one undo takes every name back");
}

#[test]
fn the_slot_menu_renames_the_selection_from_inside_it_and_one_clip_from_outside() {
    let mut app = app(false);
    click(&mut app, NARROW, 0, Modifiers::NONE);
    click(&mut app, PLAIN, 3, Modifiers::SHIFT);
    // Inside: the field opens on the right-clicked clip, and the name reaches both clips.
    menu(&mut app, NARROW, 0, "Rename");
    assert_eq!(app.clip_actions.renaming, Some(sel(NARROW, 0)));
    submit(&mut app, "Intro");
    assert_eq!(names(&app, NARROW)[0], "Intro");
    assert_eq!(names(&app, PLAIN)[1], "Intro");
    assert_eq!(app.engine.undo_label(), Some("Rename Clips"));
    // Outside: a right-click on WIDE's clip selects it alone, and only it is renamed.
    menu(&mut app, WIDE, 3, "Rename");
    submit(&mut app, "Outro");
    assert_eq!(names(&app, WIDE)[3], "Outro");
    assert_eq!(names(&app, NARROW)[0], "Intro");
    assert_eq!(names(&app, PLAIN)[1], "Intro");
    assert_eq!(app.engine.undo_label(), Some("Rename Clip"));
}
