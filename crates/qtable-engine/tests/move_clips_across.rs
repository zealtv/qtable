//! Several clips moved or copied across tracks and scenes as one step, as a selection dragged
//! across the grid moves (decided 2026-12-16): each clip lands on its own destination,
//! replacing what is there, slots passed over and stop flags stay, a clip that changes track
//! brings what it plays, and a refused move changes nothing.
use qtable_engine::{
    edit::{ClipMove, ProjectEdit, apply},
    engine::{Command, Engine},
    model::*,
};

const ROWS: usize = 5;
const T: [TrackId; 4] = [TrackId(1), TrackId(2), TrackId(3), TrackId(4)];
const GROUP: TrackId = TrackId(9);

fn clip(id: u64, name: &str) -> Clip {
    Clip::new(ClipId(id), name, BeatTime(1920), LIVE_CLIP_PALETTE[0]).unwrap()
}

/// Four tracks of five scenes: T1 holds A, B on rows 0 and 1; T2 holds C on row 0 and Z on
/// row 1; T3 holds X on row 1 and Y on row 3; T4 is empty, with row 2's stop button off.
fn project() -> Project {
    let mut tracks = Vec::new();
    for (id, names) in [
        (T[0], ["A", "B", "", "", ""]),
        (T[1], ["C", "Z", "", "", ""]),
        (T[2], ["", "X", "", "Y", ""]),
        (T[3], ["", "", "", "", ""]),
    ] {
        let mut track = Track::new(id, format!("T{}", id.0), ROWS);
        for (slot, name) in names.into_iter().enumerate() {
            if !name.is_empty() {
                track.slots[slot].clip = Some(clip(id.0 * 10 + slot as u64, name));
            }
        }
        tracks.push(track);
    }
    tracks[3].slots[2].has_stop_button = false;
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

fn names(p: &Project, track: TrackId) -> Vec<String> {
    p.track(track)
        .unwrap()
        .slots
        .iter()
        .map(|s| s.clip.as_ref().map_or("-".into(), |c| c.name.clone()))
        .collect()
}

/// A, B and C, two tracks right and one scene down.
fn block_moves() -> Vec<ClipMove> {
    vec![
        ((T[0], 0), (T[2], 1)),
        ((T[0], 1), (T[2], 2)),
        ((T[1], 0), (T[3], 1)),
    ]
}

#[test]
fn three_clips_in_two_tracks_move_two_tracks_right_and_a_scene_down_as_one_step() {
    let p = project();
    let ids: Vec<_> = [(T[0], 0), (T[0], 1), (T[1], 0)]
        .iter()
        .map(|&(t, s)| p.clip(t, s).unwrap().id)
        .collect();
    let mut engine = Engine::new(p.clone()).unwrap();
    engine
        .execute(Command::Edit(ProjectEdit::MoveClipsAcross {
            moves: block_moves(),
            copy: false,
        }))
        .unwrap();
    let q = engine.project();
    assert_eq!(names(q, T[0]), ["-", "-", "-", "-", "-"]);
    // Z, passed over, stays; X, in the way, is replaced; Y stays.
    assert_eq!(names(q, T[1]), ["-", "Z", "-", "-", "-"]);
    assert_eq!(names(q, T[2]), ["-", "A", "B", "Y", "-"]);
    assert_eq!(names(q, T[3]), ["-", "C", "-", "-", "-"]);
    // A move keeps each clip's id; every slot keeps its stop flag.
    let moved: Vec<_> = [(T[2], 1), (T[2], 2), (T[3], 1)]
        .iter()
        .map(|&(t, s)| q.clip(t, s).unwrap().id)
        .collect();
    assert_eq!(moved, ids);
    assert!(!q.clip_slot(T[3], 2).unwrap().has_stop_button);
    assert_eq!(q.scenes.len(), ROWS, "no scene added");
    assert_eq!(engine.undo_label(), Some("Move Clips"));
    engine.execute(Command::Undo).unwrap();
    assert_eq!(*engine.project(), p, "one undo restores everything");
}

#[test]
fn a_copy_leaves_the_sources_and_gives_the_copies_fresh_ids() {
    let mut p = project();
    apply(
        &mut p,
        ProjectEdit::MoveClipsAcross {
            moves: block_moves(),
            copy: true,
        },
    )
    .unwrap();
    assert_eq!(names(&p, T[0]), ["A", "B", "-", "-", "-"]);
    assert_eq!(names(&p, T[1]), ["C", "Z", "-", "-", "-"]);
    assert_eq!(names(&p, T[2]), ["-", "A", "B", "Y", "-"]);
    assert_eq!(names(&p, T[3]), ["-", "C", "-", "-", "-"]);
    assert_ne!(p.clip(T[2], 1).unwrap().id, p.clip(T[0], 0).unwrap().id);
    let label = ProjectEdit::MoveClipsAcross {
        moves: block_moves(),
        copy: true,
    }
    .label();
    assert_eq!(label, "Copy Clips");
}

#[test]
fn clips_may_land_on_one_anothers_old_slots() {
    let mut p = project();
    // A and B one scene down in T1: B's old slot takes A.
    apply(
        &mut p,
        ProjectEdit::MoveClipsAcross {
            moves: vec![((T[0], 0), (T[0], 1)), ((T[0], 1), (T[0], 2))],
            copy: false,
        },
    )
    .unwrap();
    assert_eq!(names(&p, T[0]), ["-", "A", "B", "-", "-"]);
}

#[test]
fn a_move_past_the_scenes_onto_a_group_twice_or_from_an_empty_slot_is_refused_and_changes_nothing()
{
    let mut p = project();
    p.insert_group(Track::new_group(GROUP, "G", ROWS), &[T[3]]);
    let before = p.clone();
    for moves in [
        Vec::new(),
        vec![((T[0], 0), (T[2], ROWS))],
        vec![((T[0], 0), (GROUP, 1))],
        vec![((T[0], 0), (TrackId(42), 1))],
        vec![((T[0], 0), (T[2], 0)), ((T[0], 1), (T[2], 0))],
        vec![((T[0], 0), (T[2], 0)), ((T[0], 0), (T[2], 2))],
        vec![((T[0], 0), (T[2], 0)), ((T[0], 2), (T[2], 2))],
    ] {
        let mut engine = Engine::new(before.clone()).unwrap();
        let refused = engine.execute(Command::Edit(ProjectEdit::MoveClipsAcross {
            moves: moves.clone(),
            copy: false,
        }));
        assert!(refused.is_err(), "{moves:?}");
        assert_eq!(*engine.project(), before);
        assert_eq!(engine.undo_label(), None);
    }
}

#[test]
fn clips_playing_a_surface_moved_onto_a_track_without_one_add_its_definition_once() {
    let mut p = project();
    let cue = OscAddress::Relative("/cue".into());
    // T1's A and B each play /cue (i) on T1's Surface; T3 has no devices at all.
    for (slot, value) in [(0, 1), (1, 2)] {
        let hit = p
            .hit(
                T[0],
                BeatTime(0),
                cue.clone(),
                vec![OscArgument::Int(value)],
            )
            .unwrap();
        p.track_mut(T[0]).unwrap().slots[slot]
            .clip
            .as_mut()
            .unwrap()
            .events
            .push(hit);
    }
    p.validate().unwrap();
    assert!(p.track(T[2]).unwrap().devices.is_empty());
    let mut engine = Engine::new(p).unwrap();
    let report = engine
        .execute(Command::Edit(ProjectEdit::MoveClipsAcross {
            moves: vec![((T[0], 0), (T[2], 0)), ((T[0], 1), (T[2], 2))],
            copy: false,
        }))
        .unwrap();
    let p = engine.project();
    let right = p.track(T[2]).unwrap();
    let events: Vec<_> = right
        .surfaces(&p.definitions)
        .flat_map(|t| t.events())
        .map(|e| e.path.clone())
        .collect();
    assert_eq!(
        events,
        std::slice::from_ref(&cue),
        "the definition arrived once"
    );
    let here = right.find_event(&p.definitions, &cue).unwrap();
    for slot in [0, 2] {
        assert_eq!(right.clip(slot).unwrap().events[0].definition, here);
    }
    assert_eq!(report.adopted_lanes, 2, "the clips' reports are summed");
}

#[test]
fn a_move_that_lands_every_clip_on_itself_changes_nothing_and_makes_no_undo_step() {
    // Accepted, as a no-op drag back onto its start; the engine records no step for a set
    // the edit left equal (decided 2026-12-21, after a review asked whether to refuse it).
    let p = project();
    let mut engine = Engine::new(p.clone()).unwrap();
    for copy in [false, true] {
        let report = engine
            .execute(Command::Edit(ProjectEdit::MoveClipsAcross {
                moves: vec![((T[0], 0), (T[0], 0)), ((T[1], 0), (T[1], 0))],
                copy,
            }))
            .unwrap();
        assert!(report.is_empty());
        assert_eq!(*engine.project(), p);
        assert_eq!(engine.undo_label(), None, "copy {copy}");
    }
}
