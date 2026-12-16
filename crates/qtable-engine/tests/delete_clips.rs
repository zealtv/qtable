//! Several clips in several tracks deleted together: only the named slots empty, the slots, their
//! stop buttons and every other clip stay where they are, as Live 12 deleted a selection on
//! 2026-12-16, and the whole delete is one undo step.
use qtable_engine::{
    edit::{ProjectEdit, apply},
    engine::{Command, Engine},
    model::*,
};

const ROWS: usize = 4;

/// Two tracks of four scenes: T1 holds A, B, -, C; T2 holds -, D, E, F. T1's slot 1 has its
/// stop button removed.
fn project() -> Project {
    let mut tracks = Vec::new();
    for (id, names) in [(1, ["A", "B", "", "C"]), (2, ["", "D", "E", "F"])] {
        let mut track = Track::new(TrackId(id), format!("T{id}"), ROWS);
        for (slot, name) in names.into_iter().enumerate() {
            if !name.is_empty() {
                let clip = Clip::new(
                    ClipId(id * 10 + slot as u64),
                    name,
                    BeatTime(1920),
                    LIVE_CLIP_PALETTE[0],
                );
                track.slots[slot].clip = Some(clip.unwrap());
            }
        }
        tracks.push(track);
    }
    tracks[0].slots[1].has_stop_button = false;
    Project {
        scenes: (1..=ROWS as u64)
            .map(|id| Scene {
                id: SceneId(id),
                name: format!("S{id}"),
                follow_actions: Default::default(),
                tempo: None,
                time_signature: None,
            })
            .collect(),
        tracks,
        ..Project::default()
    }
}

/// Each track's slots, a clip's name or "-" for an empty slot.
fn names(p: &Project) -> Vec<Vec<String>> {
    p.tracks
        .iter()
        .map(|t| {
            t.slots
                .iter()
                .map(|s| s.clip.as_ref().map_or("-".into(), |c| c.name.clone()))
                .collect()
        })
        .collect()
}

/// Six clips over two tracks and three scenes: a block with one hole (T1, scene 3).
fn six() -> Vec<(TrackId, usize)> {
    vec![
        (TrackId(1), 0),
        (TrackId(1), 1),
        (TrackId(1), 3),
        (TrackId(2), 1),
        (TrackId(2), 2),
        (TrackId(2), 3),
    ]
}

#[test]
fn deleting_clips_in_two_tracks_empties_only_their_slots() {
    let mut p = project();
    apply(
        &mut p,
        ProjectEdit::DeleteClips {
            clips: vec![(TrackId(1), 1), (TrackId(2), 2), (TrackId(2), 3)],
            cut: false,
        },
    )
    .unwrap();
    assert_eq!(names(&p), [["A", "-", "-", "C"], ["-", "D", "-", "-"]]);
    // No slot or scene goes, and every slot keeps its stop button.
    assert_eq!(p.scenes.len(), ROWS);
    assert!(p.tracks.iter().all(|t| t.slots.len() == ROWS));
    assert!(!p.tracks[0].slots[1].has_stop_button);
    assert!(p.tracks[0].slots[0].has_stop_button);
}

#[test]
fn one_undo_restores_six_clips_in_two_tracks() {
    for (cut, label) in [(false, "Delete Clips"), (true, "Cut Clips")] {
        let mut engine = Engine::new(project()).unwrap();
        let start = engine.project().clone();
        engine
            .execute(Command::Edit(ProjectEdit::DeleteClips {
                clips: six(),
                cut,
            }))
            .unwrap();
        assert_eq!(names(engine.project()), [["-"; ROWS], ["-"; ROWS]]);
        assert_eq!(engine.undo_label(), Some(label));
        engine.execute(Command::Undo).unwrap();
        assert_eq!(*engine.project(), start, "the clips come back whole");
        assert!(!engine.can_undo(), "the delete is one step");
    }
}

#[test]
fn a_delete_naming_no_clip_an_empty_slot_or_a_slot_twice_is_refused_and_changes_nothing() {
    for clips in [
        vec![],
        // Scene 3 of T1 is empty: the client meant a clip there, so nothing is deleted.
        vec![(TrackId(1), 0), (TrackId(1), 2)],
        vec![(TrackId(1), 0), (TrackId(1), 0)],
        vec![(TrackId(1), 0), (TrackId(1), ROWS)],
        vec![(TrackId(1), 0), (TrackId(9), 0)],
    ] {
        let mut engine = Engine::new(project()).unwrap();
        let start = engine.project().clone();
        let edit = ProjectEdit::DeleteClips { clips, cut: false };
        assert!(
            engine.execute(Command::Edit(edit.clone())).is_err(),
            "{edit:?}"
        );
        assert_eq!(*engine.project(), start, "{edit:?}");
        assert!(!engine.can_undo(), "{edit:?}");
    }
}
