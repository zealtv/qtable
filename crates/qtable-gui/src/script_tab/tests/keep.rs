//! Where an edit goes when its clip, or the set, changes under it.
use super::*;

/// A tab whose clip holds `one` and an edit, `1one`.
fn edited() -> Tab {
    let mut tab = Tab::open("one");
    tab.window.type_text("1");
    tab
}

fn is_kept(tab: &Tab) {
    assert_eq!(tab.applied(tab.clip), "one");
    assert_eq!(tab.typed(tab.clip), "1one");
    assert!(tab.edited(tab.clip));
}

/// An empty slot of the clip's track, and one of another clip track.
fn empty_slots(tab: &mut Tab) -> [(TrackId, usize); 2] {
    let at = tab.window.app.project().scenes.len();
    tab.edit(ProjectEdit::AddScene {
        at,
        name: String::new(),
    });
    let (track, _) = tab.place(tab.clip);
    let project = tab.window.app.project();
    let last = project.scenes.len() - 1;
    let other = project.clip_tracks().find(|other| other.id != track);
    let other = other.map(|other| other.id);
    let other = other.unwrap_or_else(|| {
        tab.send(Message::Edit(EditMessage::AddTrack));
        let project = tab.window.app.project();
        project.clip_tracks().last().unwrap().id
    });
    [(track, last), (other, last)]
}

#[test]
fn it_waits_in_its_clip_while_others_are_shown() {
    let mut tab = edited();
    let (track, slot) = tab.place(tab.clip);
    let events = Inspector::ChooseTab(track, slot, EditorTab::Events);
    tab.send(Message::Inspector(events));
    let [(track, slot), _] = empty_slots(&mut tab);
    tab.edit(ProjectEdit::DuplicateClip {
        track,
        slot: tab.place(tab.clip).1,
    });
    tab.send(Message::Grid(crate::grid::Action::Select(track, slot)));
    is_kept(&tab);
    tab.show(tab.clip);
    is_kept(&tab);
}

#[test]
fn a_moved_clip_takes_it_along() {
    let mut tab = edited();
    for to in empty_slots(&mut tab) {
        let from = tab.place(tab.clip);
        tab.edit(ProjectEdit::MoveClip { from, to });
        assert_eq!(tab.place(tab.clip), to);
        is_kept(&tab);
    }
}

#[test]
fn a_copy_has_the_applied_text() {
    let mut tab = edited();
    let (track, slot) = tab.place(tab.clip);
    tab.edit(ProjectEdit::DuplicateClip { track, slot });
    let project = tab.window.app.project();
    let slots = &project.track(track).unwrap().slots;
    let copies: Vec<_> = slots
        .iter()
        .filter_map(|slot| slot.clip.as_ref())
        .filter(|clip| clip.script == "one" && clip.id != tab.clip)
        .map(|clip| clip.id)
        .collect();
    assert_eq!(copies.len(), 1);
    tab.show(copies[0]);
    assert_eq!(tab.typed(copies[0]), "one");
    assert!(!tab.edited(copies[0]));
    is_kept(&tab);
}

#[test]
fn a_deleted_clip_has_it_again_when_undo_brings_the_clip_back() {
    let mut tab = edited();
    let (track, slot) = tab.place(tab.clip);
    tab.edit(ProjectEdit::DeleteClip { track, slot });
    assert!(tab.pages().page(tab.clip).is_none());
    assert_eq!(
        tab.status(),
        Some("The clip had a script edit that isn't applied: it comes back if the clip does")
    );
    for _ in 0..2 {
        tab.undo_app();
        is_kept(&tab);
        tab.redo_app();
        assert!(tab.pages().page(tab.clip).is_none());
    }
    // What is done after doesn't lose it.
    tab.edit(ProjectEdit::AddScene {
        at: 1,
        name: String::new(),
    });
    tab.undo_app();
    tab.undo_app();
    is_kept(&tab);
}

#[test]
fn a_new_clip_that_takes_the_id_of_a_deleted_one_starts_from_its_own_text() {
    let mut tab = edited();
    let clips = |tab: &Tab| -> Vec<ClipId> {
        let tracks = tab.window.app.project().tracks.iter();
        tracks
            .flat_map(|track| &track.slots)
            .filter_map(|slot| slot.clip.as_ref())
            .map(|clip| clip.id)
            .collect()
    };
    // The clip with the highest id, which is the one the next clip made takes.
    let [(track, slot), _] = empty_slots(&mut tab);
    let create = || ProjectEdit::CreateClip {
        track,
        slot,
        length: qtable_engine::model::BeatTime::from_beats(4).unwrap(),
    };
    tab.edit(create());
    let clip = clips(&tab).into_iter().max_by_key(|clip| clip.0).unwrap();
    tab.show(clip);
    tab.focus();
    tab.window.type_text("lost?");
    tab.edit(ProjectEdit::DeleteClip { track, slot });
    tab.edit(create());
    assert!(clips(&tab).contains(&clip));
    tab.show(clip);
    assert_eq!(tab.typed(clip), "");
    tab.undo_app();
    tab.undo_app();
    assert_eq!(tab.typed(clip), "lost?");
}

#[test]
fn a_clip_undone_back_to_nothing_has_it_again_on_redo() {
    let mut tab = edited();
    let [(track, slot), _] = empty_slots(&mut tab);
    let from = tab.place(tab.clip).1;
    tab.edit(ProjectEdit::DuplicateClip { track, slot: from });
    let copy = tab
        .window
        .app
        .project()
        .clip(track, slot)
        .map(|clip| clip.id);
    let copy = copy.or_else(|| {
        let clip = tab.window.app.project().clip(track, from + 1)?;
        Some(clip.id)
    });
    let copy = copy.unwrap();
    tab.show(copy);
    tab.focus();
    tab.window.type_text("2");
    assert_eq!(tab.typed(copy), "2one");
    tab.undo_app();
    assert!(tab.pages().page(copy).is_none());
    tab.redo_app();
    assert_eq!(tab.typed(copy), "2one");
}

#[test]
fn undo_of_the_set_leaves_an_edit_and_moves_a_clean_page() {
    let mut tab = Tab::open("--one");
    tab.window.key(Key::Named(Named::End));
    tab.window.type_text("2");
    tab.apply();
    assert_eq!(tab.applied(tab.clip), "--one2");
    tab.undo_app();
    assert_eq!(tab.typed(tab.clip), "--one", "no edit: it follows");
    tab.redo_app();
    tab.window.type_text("3");
    let typed = tab.typed(tab.clip);
    tab.undo_app();
    assert_eq!(tab.applied(tab.clip), "--one");
    assert_eq!(tab.typed(tab.clip), typed, "an edit stays");
    assert!(tab.edited(tab.clip));
}

#[test]
fn several_that_go_at_once_are_counted() {
    let mut tab = edited();
    let (track, slot) = tab.place(tab.clip);
    tab.edit(ProjectEdit::DuplicateClip { track, slot });
    let project = tab.window.app.project();
    let copy = project.clip(track, slot + 1).unwrap().id;
    tab.show(copy);
    tab.focus();
    tab.window.type_text("2");
    tab.edit(ProjectEdit::DeleteClips {
        clips: vec![(track, slot), (track, slot + 1)],
        cut: false,
    });
    let said = tab.status().unwrap();
    assert!(
        said.starts_with("2 of the clips had script edits"),
        "{said}"
    );
    tab.undo_app();
    assert!(tab.edited(tab.clip) && tab.edited(copy));
}

#[test]
fn another_set_starts_with_no_pages() {
    let mut tab = edited();
    tab.window.app.reset_for_project();
    assert!(tab.pages().page(tab.clip).is_none());
}

/// A page typed in and taken back: no edit, and `1one` to redo.
fn taken_back() -> Tab {
    let mut tab = edited();
    tab.command("z");
    assert!(!tab.edited(tab.clip));
    tab
}

fn redoes(tab: &mut Tab) {
    assert_eq!(tab.typed(tab.clip), "one");
    tab.show(tab.clip);
    tab.focus();
    tab.command_shift_z();
    is_kept(tab);
}

#[test]
fn a_clip_that_goes_and_comes_back_has_what_its_text_can_redo() {
    let mut tab = taken_back();
    let (track, slot) = tab.place(tab.clip);
    tab.edit(ProjectEdit::DeleteClip { track, slot });
    assert_eq!(tab.status(), None, "no edit went with it");
    tab.undo_app();
    redoes(&mut tab);
}

#[test]
fn a_script_loaded_over_what_the_text_can_redo_shows_and_its_undo_brings_that_back() {
    let mut tab = taken_back();
    let clip = tab.clip;
    let replaced = crate::script_tab::replace(&mut tab.window.app, clip, "--preset").unwrap();
    assert!(!replaced.edit_waits, "there was no edit");
    tab.send(Message::Tick);
    assert_eq!(tab.typed(clip), "--preset");
    assert!(!tab.edited(clip));
    tab.undo_app();
    redoes(&mut tab);
}
