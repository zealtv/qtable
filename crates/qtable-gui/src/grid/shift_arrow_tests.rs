//! Shift+arrows through the window's own key path: the moving corner steps one slot, track title
//! or scene and the selection re-forms from its anchor, growing, shrinking and crossing it, as
//! Live 12 did for slots on 2026-12-16 (Down, Right, then Up from a clicked slot).
use super::block_selection_tests::*;
use super::*;
use crate::app::App;
use crate::focus::Focus;
use crate::messages::Message;
use iced::keyboard::{Key, Modifiers, key::Named};

/// An arrow pressed with `held`, as the window routes it with the grid focused and no field
/// taking the key.
fn arrow(app: &mut App, named: Named, held: Modifiers) {
    app.focus = Focus::Grid;
    let message = crate::focus::event_message(&Key::Named(named), held, false, true)
        .expect("the grid takes the arrow");
    let _ = crate::update::update(app, message);
}

fn shift(app: &mut App, named: Named) {
    arrow(app, named, Modifiers::SHIFT);
}

fn plain(app: &mut App, named: Named) {
    arrow(app, named, Modifiers::NONE);
}

fn titles(app: &App) -> Vec<TrackId> {
    app.selection.tracks.clone()
}

fn scenes(app: &App) -> Vec<u64> {
    app.selection.scenes.members.iter().map(|s| s.0).collect()
}

#[test]
fn shift_down_and_right_make_a_two_by_two_and_shift_up_shrinks_it_to_one_row() {
    let mut app = app(false);
    click(&mut app, NARROW, 1, Modifiers::NONE);
    shift(&mut app, Named::ArrowDown);
    assert_eq!(selected(&app), block(&[NARROW], 1..=2));
    shift(&mut app, Named::ArrowRight);
    assert_eq!(selected(&app), block(&[NARROW, PLAIN], 1..=2));
    assert_eq!(app.selection.clip, Some(sel(PLAIN, 2)), "the corner moved");
    shift(&mut app, Named::ArrowUp);
    assert_eq!(selected(&app), block(&[NARROW, PLAIN], 1..=1));
    assert_eq!(app.selection.clip, Some(sel(PLAIN, 1)));
}

#[test]
fn the_rectangle_crosses_its_anchor_and_stops_at_the_edges_of_the_clip_tracks() {
    let mut app = app(false);
    // From an empty slot, so the corner always shows where it stands.
    click(&mut app, PLAIN, 3, Modifiers::NONE);
    assert!(app.project().clip(PLAIN, 3).is_none());
    shift(&mut app, Named::ArrowLeft);
    assert_eq!(selected(&app), block(&[NARROW, PLAIN], 3..=3));
    // Left of the first track and above the first scene there is nothing to step to.
    shift(&mut app, Named::ArrowLeft);
    assert_eq!(selected(&app), block(&[NARROW, PLAIN], 3..=3));
    for _ in 0..5 {
        shift(&mut app, Named::ArrowUp);
    }
    assert_eq!(selected(&app), block(&[NARROW, PLAIN], 0..=3));
    assert_eq!(app.selection.clip, Some(sel(NARROW, 0)));
    assert_eq!(app.selection.scene, None, "never into the scene column");
    assert!(app.selection.tracks.contains(&NARROW));
    // Back across the anchor's column and row.
    for _ in 0..3 {
        shift(&mut app, Named::ArrowRight);
    }
    assert_eq!(app.selection.clip, Some(sel(WIDE, 0)));
    assert_eq!(selected(&app), block(&[PLAIN, MEMBER, WIDE], 0..=3));
    for _ in 0..9 {
        shift(&mut app, Named::ArrowDown);
    }
    assert_eq!(app.selection.clip, Some(sel(WIDE, ROWS - 1)));
    assert_eq!(selected(&app), block(&[PLAIN, MEMBER, WIDE], 3..=ROWS - 1));
    // The last track stops Shift+Right; the scene column is not a step.
    shift(&mut app, Named::ArrowRight);
    assert_eq!(app.selection.clip, Some(sel(WIDE, ROWS - 1)));
    assert_eq!(app.selection.scene, None);
}

#[test]
fn a_folded_groups_hidden_members_are_stepped_over() {
    let mut app = app(true);
    click(&mut app, PLAIN, 1, Modifiers::NONE);
    shift(&mut app, Named::ArrowRight);
    assert_eq!(app.selection.clip, Some(sel(WIDE, 1)));
    assert_eq!(selected(&app), block(&[PLAIN, WIDE], 1..=1));
}

#[test]
fn slots_picked_with_command_stay_while_shift_arrows_reshape_the_rectangle() {
    let mut app = app(false);
    click(&mut app, NARROW, 0, Modifiers::NONE);
    click(&mut app, WIDE, 4, Modifiers::COMMAND);
    shift(&mut app, Named::ArrowLeft);
    shift(&mut app, Named::ArrowUp);
    assert_eq!(
        selected(&app),
        [
            sel(NARROW, 0),
            sel(MEMBER, 3),
            sel(MEMBER, 4),
            sel(WIDE, 3),
            sel(WIDE, 4)
        ]
    );
    shift(&mut app, Named::ArrowRight);
    assert_eq!(selected(&app), [sel(NARROW, 0), sel(WIDE, 3), sel(WIDE, 4)]);
}

#[test]
fn an_arrow_without_shift_collapses_the_selection_to_the_slot_beside_the_corner() {
    let mut app = app(false);
    click(&mut app, NARROW, 1, Modifiers::NONE);
    shift(&mut app, Named::ArrowDown);
    shift(&mut app, Named::ArrowRight);
    plain(&mut app, Named::ArrowDown);
    assert_eq!(selected(&app), [sel(PLAIN, 3)]);
    // The next Shift+arrow starts from the slot the arrow reached.
    shift(&mut app, Named::ArrowUp);
    assert_eq!(selected(&app), block(&[PLAIN], 2..=3));
}

#[test]
fn shift_arrows_do_nothing_while_a_field_keeps_the_key_or_another_region_has_focus() {
    let mut app = app(false);
    click(&mut app, NARROW, 1, Modifiers::NONE);
    let down = Key::Named(Named::ArrowDown);
    assert!(crate::focus::event_message(&down, Modifiers::SHIFT, false, false).is_none());
    app.focus = Focus::Detail;
    let message = crate::focus::event_message(&down, Modifiers::SHIFT, false, true).unwrap();
    let _ = crate::update::update(&mut app, message);
    assert_eq!(selected(&app), [sel(NARROW, 1)]);
    // With Command as well, the key is not an extension.
    let both = Modifiers::SHIFT | Modifiers::COMMAND;
    assert!(crate::focus::event_message(&down, both, false, true).is_none());
}

#[test]
fn shift_left_and_right_extend_track_titles_and_stop_at_the_edges() {
    let mut app = app(true);
    let _ = crate::update::update(&mut app, Message::Grid(Action::SelectTrack(PLAIN, false)));
    shift(&mut app, Named::ArrowRight);
    assert_eq!(titles(&app), [PLAIN, GROUP]);
    shift(&mut app, Named::ArrowRight);
    assert_eq!(titles(&app), [PLAIN, GROUP, WIDE]);
    shift(&mut app, Named::ArrowRight);
    assert_eq!(
        titles(&app),
        [PLAIN, GROUP, WIDE],
        "the last title stops it"
    );
    // Back over the anchor, and left to the first track.
    for _ in 0..3 {
        shift(&mut app, Named::ArrowLeft);
    }
    assert_eq!(titles(&app), [NARROW, PLAIN]);
    shift(&mut app, Named::ArrowLeft);
    assert_eq!(titles(&app), [NARROW, PLAIN], "the first title stops it");
    // Up and Down have no use for titles: no slot is entered.
    shift(&mut app, Named::ArrowDown);
    assert_eq!(titles(&app), [NARROW, PLAIN]);
    assert_eq!(app.selection.clip, None);
    assert_eq!(app.selection.scene, None);
}

#[test]
fn shift_up_and_down_extend_scenes_across_the_anchor_and_stop_at_the_ends() {
    let mut app = app(false);
    let _ = crate::update::update(&mut app, Message::Grid(Action::SelectScene(SceneId(2))));
    shift(&mut app, Named::ArrowDown);
    shift(&mut app, Named::ArrowDown);
    assert_eq!(scenes(&app), [2, 3, 4]);
    assert_eq!(app.selection.scene, Some(SceneId(4)));
    shift(&mut app, Named::ArrowUp);
    assert_eq!(scenes(&app), [2, 3]);
    for _ in 0..3 {
        shift(&mut app, Named::ArrowUp);
    }
    assert_eq!(scenes(&app), [1, 2]);
    assert_eq!(
        app.selection.scene,
        Some(SceneId(1)),
        "the first scene stops it"
    );
    // Left and Right have no use for scenes.
    shift(&mut app, Named::ArrowRight);
    shift(&mut app, Named::ArrowLeft);
    assert_eq!(scenes(&app), [1, 2]);
    assert_eq!(app.selection.clip, None);
    // A plain arrow collapses to one scene.
    plain(&mut app, Named::ArrowDown);
    assert_eq!(scenes(&app), [2]);
}

#[test]
fn shift_arrow_with_nothing_selected_starts_at_the_first_slot_as_an_arrow_does() {
    let mut app = app(false);
    shift(&mut app, Named::ArrowDown);
    assert_eq!(selected(&app), [sel(NARROW, 0)]);
}
