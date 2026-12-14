//! Several clips of one track moved or copied together: spacing kept, occupied destinations
//! replaced, clips passed over left alone, and one undo step for the whole move (Live's
//! behaviour for a multi-clip drag within a track, decided 2026-12-10).
use qtable_engine::{
    edit::{ProjectEdit, apply},
    engine::{Command, Engine},
    model::*,
};

fn project() -> Project {
    let mut track = Track::new(TrackId(1), "T1", 6);
    for (slot, name) in [(0, "A"), (1, "B"), (3, "C"), (4, "X"), (5, "Y")] {
        let clip = Clip::new(
            ClipId(10 + slot as u64),
            name,
            BeatTime(1920),
            LIVE_CLIP_PALETTE[0],
        );
        track.slots[slot].clip = Some(clip.unwrap());
    }
    track.slots[1].has_stop_button = false;
    Project {
        scenes: (1..=6)
            .map(|id| Scene {
                id: SceneId(id),
                name: format!("S{id}"),
                follow_actions: Default::default(),
                tempo: None,
                time_signature: None,
            })
            .collect(),
        tracks: vec![track],
        ..Project::default()
    }
}

/// Each slot's clip name, or "-" for an empty slot.
fn names(p: &Project) -> Vec<String> {
    p.tracks[0]
        .slots
        .iter()
        .map(|s| s.clip.as_ref().map_or("-".into(), |c| c.name.clone()))
        .collect()
}

fn ids(p: &Project) -> Vec<Option<ClipId>> {
    p.tracks[0]
        .slots
        .iter()
        .map(|s| s.clip.as_ref().map(|c| c.id))
        .collect()
}

fn move_down_two(copy: bool) -> ProjectEdit {
    ProjectEdit::MoveClips {
        track: TrackId(1),
        slots: vec![0, 1, 3],
        offset: 2,
        copy,
    }
}

#[test]
fn moving_keeps_spacing_replaces_destinations_and_leaves_passed_clips() {
    let mut p = project();
    let before = ids(&p);
    apply(&mut p, move_down_two(false)).unwrap();
    // A and B land on 2 and 3, C replaces Y on 5; X on 4 is passed over and stays.
    assert_eq!(names(&p), ["-", "-", "A", "B", "X", "C"]);
    // Clips keep their identity (a playing clip's voice follows it), and every slot its stop flag.
    assert_eq!(ids(&p)[2..4], [before[0], before[1]]);
    assert_eq!(ids(&p)[5], before[3]);
    let flags: Vec<_> = p.tracks[0]
        .slots
        .iter()
        .map(|s| s.has_stop_button)
        .collect();
    assert_eq!(flags, [true, false, true, true, true, true]);
}

#[test]
fn moving_up_onto_its_own_old_slots_reads_every_source_first() {
    let mut p = project();
    apply(
        &mut p,
        ProjectEdit::MoveClips {
            track: TrackId(1),
            slots: vec![1, 3, 4],
            offset: -1,
            copy: false,
        },
    )
    .unwrap();
    assert_eq!(names(&p), ["B", "-", "C", "X", "-", "Y"]);
}

#[test]
fn copying_keeps_the_sources_and_gives_the_copies_fresh_ids() {
    let mut p = project();
    let before = ids(&p);
    apply(&mut p, move_down_two(true)).unwrap();
    assert_eq!(names(&p), ["A", "B", "A", "B", "X", "C"]);
    let after = ids(&p);
    assert_eq!(after[..2], before[..2]);
    for copy in [after[2], after[3], after[5]] {
        assert!(!before.contains(&copy), "{copy:?} is not fresh");
    }
}

#[test]
fn a_move_past_the_scenes_or_from_an_empty_slot_is_refused_and_changes_nothing() {
    for edit in [
        ProjectEdit::MoveClips {
            track: TrackId(1),
            slots: vec![0, 3],
            offset: 3,
            copy: false,
        },
        ProjectEdit::MoveClips {
            track: TrackId(1),
            slots: vec![0, 1],
            offset: -1,
            copy: false,
        },
        ProjectEdit::MoveClips {
            track: TrackId(1),
            slots: vec![0, 2],
            offset: 1,
            copy: false,
        },
        ProjectEdit::MoveClips {
            track: TrackId(1),
            slots: vec![0, 0],
            offset: 1,
            copy: false,
        },
        ProjectEdit::MoveClips {
            track: TrackId(1),
            slots: vec![],
            offset: 1,
            copy: false,
        },
    ] {
        let mut p = project();
        assert!(apply(&mut p, edit.clone()).is_err(), "{edit:?}");
        assert_eq!(names(&p), names(&project()), "{edit:?}");
    }
}

#[test]
fn one_undo_restores_the_whole_move() {
    for copy in [false, true] {
        let mut engine = Engine::new(project()).unwrap();
        let start = names(engine.project());
        engine.execute(Command::Edit(move_down_two(copy))).unwrap();
        assert_ne!(names(engine.project()), start);
        assert_eq!(
            engine.undo_label(),
            Some(if copy { "Copy Clips" } else { "Move Clips" })
        );
        engine.execute(Command::Undo).unwrap();
        assert_eq!(names(engine.project()), start);
        assert!(!engine.can_undo(), "the move is one step");
    }
}
