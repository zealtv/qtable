//! Paste of a copied block, through the grid's own keys and the slot's right-click menu: its
//! top-left on the selection's top-left, columns on the next visible clip tracks, its clips
//! replacing what they land on and its empty slots see-through, as Live 12 pasted on 2026-12-16;
//! scenes added past the last one, a block wider than the tracks to the right refused, one undo
//! step, and the pasted clips selected (decided 2026-12-16).
use super::block_clipboard_tests::{column, command, menu};
use super::block_selection_tests::*;
use super::*;
use crate::app::App;
use iced::keyboard::Modifiers;
use qtable_engine::engine::Engine;
use qtable_engine::model::{BeatTime, ClipId, LIVE_CLIP_PALETTE, OscAddress, OscArgument, Project};

/// The block-selection fixture with its diagonal clips cleared and `clips` put in instead, as
/// (track, row, name).
pub(super) fn with(folded: bool, clips: &[(TrackId, usize, &str)]) -> App {
    App::new(
        Engine::new(placed(folded, clips)).unwrap(),
        "120".into(),
        None,
    )
}

fn placed(folded: bool, clips: &[(TrackId, usize, &str)]) -> Project {
    let mut project = project(folded);
    for track in [NARROW, PLAIN, MEMBER, WIDE] {
        for slot in &mut project.track_mut(track).unwrap().slots {
            slot.clip = None;
        }
    }
    for (i, &(track, row, name)) in clips.iter().enumerate() {
        let clip = Clip::new(
            ClipId(200 + i as u64),
            name,
            BeatTime(960),
            LIVE_CLIP_PALETTE[0],
        );
        project.track_mut(track).unwrap().slots[row].clip = Some(clip.unwrap());
    }
    project
}

/// Live's shape from 2026-12-16: A, B down the left column's top two rows and C, D down the
/// right column's bottom two, the other four slots empty, in NARROW and PLAIN.
pub(super) const LIVE: [(TrackId, usize, &str); 4] = [
    (NARROW, 0, "A"),
    (NARROW, 1, "B"),
    (PLAIN, 2, "C"),
    (PLAIN, 3, "D"),
];

/// Selects the 2 by 4 rectangle of NARROW and PLAIN over rows 0 to 3, and copies it.
fn copy_live_block(app: &mut App) {
    click(app, NARROW, 0, Modifiers::NONE);
    click(app, PLAIN, 3, Modifiers::SHIFT);
    command(app, "c");
}

pub(super) fn status(app: &App) -> String {
    app.status.message().unwrap_or_default().to_owned()
}

#[test]
fn a_block_lands_with_its_spacing_replaces_clips_under_its_clips_and_leaves_those_under_its_gaps() {
    // X sits under one of the block's empty slots, Z under one of its clips.
    let mut clips = LIVE.to_vec();
    clips.extend([(MEMBER, 1, "X"), (MEMBER, 3, "Z")]);
    let mut app = with(false, &clips);
    copy_live_block(&mut app);
    let before = app.project().clone();
    let revision = app.project_revision();
    // Top-left on PLAIN's scene 2: the second column goes to MEMBER, stepping over the group's
    // own column between them.
    click(&mut app, PLAIN, 1, Modifiers::NONE);
    command(&mut app, "v");
    assert_eq!(column(&app, NARROW), ["A", "B", "-", "-", "-"]);
    // C under the block's A, B is replaced; D, under one of its empty slots, stays.
    assert_eq!(column(&app, PLAIN), ["-", "A", "B", "D", "-"]);
    // X stays under an empty slot; Z is replaced by C.
    assert_eq!(column(&app, MEMBER), ["-", "X", "-", "C", "D"]);
    assert_eq!(column(&app, WIDE), ["-"; ROWS]);
    assert_eq!(app.project().scenes.len(), ROWS, "no scene added");
    assert_eq!(app.project_revision(), revision + 1, "one edit");
    assert_eq!(app.engine.undo_label(), Some("Paste Clips"));
    assert_eq!(status(&app), "Pasted 4 clips, replaced 2");
    // The pasted clips are selected, and the Detail View stays on the slot pasted at.
    assert_eq!(
        selected(&app),
        [sel(PLAIN, 1), sel(PLAIN, 2), sel(MEMBER, 3), sel(MEMBER, 4)]
    );
    assert_eq!(app.selection.clip, Some(sel(PLAIN, 1)));
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(*app.project(), before, "one undo restores what it replaced");
}

#[test]
fn from_the_slot_menu_a_block_past_the_last_scene_adds_scenes_and_its_empty_corner_moves_the_view()
{
    let mut app = with(false, &[(NARROW, 1, "B"), (PLAIN, 2, "C"), (PLAIN, 3, "D")]);
    // The rectangle's top-left slot (NARROW, scene 1) is empty.
    copy_live_block(&mut app);
    let before = app.project().clone();
    // From MEMBER's scene 4 the block's rows reach scene 7: two scenes more.
    menu(&mut app, MEMBER, 3, "Paste");
    let names = |track| -> Vec<String> {
        let p = app.project();
        (0..p.scenes.len())
            .map(|row| p.clip(track, row).map_or("-".into(), |c| c.name.clone()))
            .collect()
    };
    assert_eq!(app.project().scenes.len(), ROWS + 2);
    assert_eq!(names(MEMBER), ["-", "-", "-", "-", "B", "-", "-"]);
    assert_eq!(names(WIDE), ["-", "-", "-", "-", "-", "C", "D"]);
    assert_eq!(app.engine.undo_label(), Some("Paste Clips"));
    assert_eq!(status(&app), "Pasted 3 clips, added 2 scenes");
    // Nothing was pasted on the slot pasted at, so the view moves to the first pasted clip.
    assert_eq!(selected(&app), [sel(MEMBER, 4), sel(WIDE, 5), sel(WIDE, 6)]);
    assert_eq!(app.selection.clip, Some(sel(MEMBER, 4)));
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(*app.project(), before);
}

#[test]
fn a_block_wider_than_the_tracks_to_the_right_is_refused_and_a_folded_group_is_stepped_over() {
    let mut app = with(false, &LIVE);
    copy_live_block(&mut app);
    let before = app.project().clone();
    click(&mut app, WIDE, 0, Modifiers::NONE);
    command(&mut app, "v");
    assert_eq!(*app.project(), before, "nothing changed");
    assert_eq!(
        status(&app),
        "Paste Clips: the clips span 2 tracks, and 1 clip track stands from this one to the right"
    );
    assert!(!app.engine.can_undo());

    // With the group folded its member's column is hidden: from PLAIN the block's second column
    // lands on WIDE.
    let mut app = with(true, &LIVE);
    copy_live_block(&mut app);
    click(&mut app, PLAIN, 0, Modifiers::NONE);
    command(&mut app, "v");
    assert_eq!(column(&app, PLAIN), ["A", "B", "C", "D", "-"]);
    assert_eq!(column(&app, MEMBER), ["-"; ROWS]);
    assert_eq!(column(&app, WIDE), ["-", "-", "C", "D", "-"]);
}

#[test]
fn one_copied_clip_pasted_onto_several_selected_slots_lands_once_at_their_top_left() {
    let mut app = with(false, &[(NARROW, 0, "A")]);
    click(&mut app, NARROW, 0, Modifiers::NONE);
    command(&mut app, "c");
    // A Command-picked pair whose top-left (PLAIN, scene 2) isn't selected itself.
    click(&mut app, WIDE, 1, Modifiers::NONE);
    click(&mut app, PLAIN, 3, Modifiers::COMMAND);
    command(&mut app, "v");
    assert_eq!(column(&app, PLAIN), ["-", "A", "-", "-", "-"]);
    assert_eq!(column(&app, WIDE), ["-"; ROWS]);
    assert_eq!(app.engine.undo_label(), Some("Paste Clip"));
    assert_eq!(selected(&app), [sel(PLAIN, 1)]);
}

#[test]
fn a_column_playing_a_surface_pasted_onto_a_track_without_one_brings_the_definition_once() {
    let mut project = placed(false, &[(NARROW, 0, "A"), (NARROW, 1, "B")]);
    let cue = OscAddress::Relative("/cue".into());
    for row in [0, 1] {
        let hit = project
            .hit(NARROW, BeatTime(0), cue.clone(), vec![OscArgument::Int(1)])
            .unwrap();
        project.track_mut(NARROW).unwrap().slots[row]
            .clip
            .as_mut()
            .unwrap()
            .events
            .push(hit);
    }
    assert!(project.track(PLAIN).unwrap().devices.is_empty());
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    click(&mut app, NARROW, 0, Modifiers::NONE);
    click(&mut app, NARROW, 1, Modifiers::SHIFT);
    command(&mut app, "c");
    click(&mut app, PLAIN, 2, Modifiers::NONE);
    command(&mut app, "v");
    let p = app.project();
    let events: Vec<_> = p
        .track(PLAIN)
        .unwrap()
        .surfaces(&p.definitions)
        .flat_map(|t| t.events())
        .map(|e| e.path.clone())
        .collect();
    assert_eq!(events, [cue], "the definition arrived once");
    assert_eq!(column(&app, PLAIN), ["-", "-", "A", "B", "-"]);
    assert_eq!(status(&app), "Pasted 2 clips; Adopted 2 lane references");
}
