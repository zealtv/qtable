//! Several clips duplicated as one step: each copy lands the same number of scenes down its own
//! track and replaces the clip there, and every other slot stays as it was, as Live 12
//! duplicated a selected 2 by 2 block on 2026-12-16 (no scene inserted, no clip pushed down);
//! copies that run past the last scene add scenes at the end; the whole duplicate is one undo
//! step, and a refused one changes nothing.
use qtable_engine::{
    edit::{ProjectEdit, apply},
    engine::{Command, Engine},
    model::*,
};

const ROWS: usize = 8;
const LEFT: TrackId = TrackId(1);
const RIGHT: TrackId = TrackId(2);

fn clip(id: u64, name: &str) -> Clip {
    Clip::new(ClipId(id), name, BeatTime(1920), LIVE_CLIP_PALETTE[0]).unwrap()
}

/// Two tracks of eight scenes, as Live's test left them: a 2 by 2 block of A, B in scenes 3 and
/// 4 (rows 2 and 3) of both; the right track's rows 5 and 6 hold X and Y, row 7 holds Z.
fn project() -> Project {
    let mut tracks = Vec::new();
    for (id, names) in [
        (LEFT, ["", "", "A", "B", "", "", "", ""]),
        (RIGHT, ["", "", "A", "B", "", "X", "Y", "Z"]),
    ] {
        let mut track = Track::new(id, format!("T{}", id.0), ROWS);
        for (slot, name) in names.into_iter().enumerate() {
            if !name.is_empty() {
                track.slots[slot].clip = Some(clip(id.0 * 10 + slot as u64, name));
            }
        }
        tracks.push(track);
    }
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

/// A track's slots: a clip's name or "-" for an empty slot.
fn names(p: &Project, track: TrackId) -> Vec<String> {
    p.track(track)
        .unwrap()
        .slots
        .iter()
        .map(|s| s.clip.as_ref().map_or("-".into(), |c| c.name.clone()))
        .collect()
}

fn block() -> Vec<(TrackId, usize)> {
    vec![(LEFT, 2), (LEFT, 3), (RIGHT, 2), (RIGHT, 3)]
}

#[test]
fn a_block_is_copied_directly_below_itself_replacing_clips_and_inserting_no_scene() {
    let mut p = project();
    p.track_mut(RIGHT).unwrap().slots[4].has_stop_button = false;
    let before = p.clone();
    apply(
        &mut p,
        ProjectEdit::DuplicateClips {
            clips: block(),
            rows: 2,
        },
    )
    .unwrap();
    assert_eq!(p.scenes, before.scenes, "no scene inserted or added");
    // The sources stay; the copies land in rows 4 and 5 of both tracks.
    assert_eq!(
        names(&p, LEFT),
        ["-", "-", "A", "B", "A copy", "B copy", "-", "-"]
    );
    // X, under the block's copy of B, is replaced; Y and Z stay where they were.
    assert_eq!(
        names(&p, RIGHT),
        ["-", "-", "A", "B", "A copy", "B copy", "Y", "Z"]
    );
    // Nothing else of a slot changes: not the stop button, nor a source clip.
    assert!(!p.track(RIGHT).unwrap().slots[4].has_stop_button);
    for track in [LEFT, RIGHT] {
        for row in [0, 1, 2, 3, 6, 7] {
            assert_eq!(
                p.track(track).unwrap().slots[row].clip,
                before.track(track).unwrap().slots[row].clip,
                "{track:?} row {row}"
            );
        }
    }
    // Each copy is a clip of its own: a fresh id, otherwise the source's.
    let mut ids = std::collections::HashSet::new();
    for track in [LEFT, RIGHT] {
        for row in 0..ROWS {
            if let Some(c) = &p.track(track).unwrap().slots[row].clip {
                assert!(ids.insert(c.id), "{} shares an id", c.name);
            }
        }
        for (source, copy) in [(2, 4), (3, 5)] {
            let t = p.track(track).unwrap();
            let (source, copy) = (
                t.slots[source].clip.clone().unwrap(),
                t.slots[copy].clip.clone().unwrap(),
            );
            let mut expected = source.clone();
            expected.id = copy.id;
            expected.name.push_str(" copy");
            assert_eq!(copy, expected);
        }
    }
    p.validate().unwrap();
}

#[test]
fn copies_past_the_last_scene_add_scenes_at_the_end() {
    let mut p = project();
    let before = p.clone();
    // The block's rows 2 and 3 six scenes down land in rows 8 and 9: scenes 9 and 10 are wanted.
    apply(
        &mut p,
        ProjectEdit::DuplicateClips {
            clips: block(),
            rows: 6,
        },
    )
    .unwrap();
    assert_eq!(&p.scenes[..ROWS], &before.scenes);
    assert_eq!(p.scenes.len(), ROWS + 2);
    assert_eq!(
        p.scenes[ROWS..]
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        ["Scene 9", "Scene 10"]
    );
    assert_eq!(
        names(&p, LEFT),
        ["-", "-", "A", "B", "-", "-", "-", "-", "A copy", "B copy"]
    );
    assert_eq!(
        names(&p, RIGHT),
        ["-", "-", "A", "B", "-", "X", "Y", "Z", "A copy", "B copy"]
    );
    p.validate().unwrap();

    // One clip in the bottom scene: one scene, as before.
    let mut p = project();
    apply(
        &mut p,
        ProjectEdit::DuplicateClips {
            clips: vec![(RIGHT, 7)],
            rows: 1,
        },
    )
    .unwrap();
    assert_eq!(p.scenes.len(), ROWS + 1);
    assert_eq!(names(&p, RIGHT)[7..], ["Z", "Z copy"]);
    assert_eq!(names(&p, LEFT).len(), ROWS + 1);
}

#[test]
fn every_source_is_read_before_any_copy_lands() {
    // One scene down for two stacked clips: B's copy must be of B, not of A's copy that landed on it.
    let mut p = project();
    apply(
        &mut p,
        ProjectEdit::DuplicateClips {
            clips: vec![(LEFT, 3), (LEFT, 2)],
            rows: 1,
        },
    )
    .unwrap();
    assert_eq!(
        names(&p, LEFT),
        ["-", "-", "A", "A copy", "B copy", "-", "-", "-"]
    );
}

#[test]
fn one_undo_restores_everything_a_duplicate_replaced_and_added() {
    let mut engine = Engine::new(project()).unwrap();
    let before = engine.project().clone();
    engine
        .execute(Command::Edit(ProjectEdit::DuplicateClips {
            clips: block(),
            rows: 6,
        }))
        .unwrap();
    assert_eq!(engine.undo_label(), Some("Duplicate Clips"));
    engine.execute(Command::Undo).unwrap();
    assert_eq!(*engine.project(), before);
    assert_eq!(engine.undo_label(), None, "the duplicate was one step");
    engine.execute(Command::Redo).unwrap();
    assert_eq!(engine.project().scenes.len(), ROWS + 2);

    // A duplicate of one clip names the step in the singular, over a clip it replaces.
    let mut engine = Engine::new(project()).unwrap();
    let before = engine.project().clone();
    engine
        .execute(Command::Edit(ProjectEdit::DuplicateClips {
            clips: vec![(RIGHT, 3)],
            rows: 2,
        }))
        .unwrap();
    assert_eq!(engine.undo_label(), Some("Duplicate Clip"));
    assert_eq!(names(engine.project(), RIGHT)[5], "B copy");
    engine.execute(Command::Undo).unwrap();
    assert_eq!(*engine.project(), before);
}

#[test]
fn a_duplicate_naming_no_clip_a_slot_twice_or_no_scenes_down_is_refused_and_changes_nothing() {
    let mut p = project();
    let before = p.clone();
    let cases = [
        (Vec::new(), 1),
        (block(), 0),
        (vec![(LEFT, 2), (LEFT, 2)], 1),
        // A source that holds no clip, after one that would have added scenes.
        (vec![(LEFT, 3), (LEFT, 4)], 9),
        (vec![(LEFT, 2), (TrackId(42), 3)], 1),
        (vec![(LEFT, 2), (LEFT, ROWS)], 1),
        (vec![(LEFT, 2), (LEFT, usize::MAX)], 1),
        (vec![(LEFT, 2)], usize::MAX),
    ];
    for (clips, rows) in cases {
        assert!(
            apply(&mut p, ProjectEdit::DuplicateClips { clips, rows }).is_err(),
            "rows {rows}"
        );
        assert_eq!(p, before);
    }
}

#[test]
fn one_clip_duplicated_onto_an_occupied_slot_replaces_it_and_inserts_no_scene() {
    let mut p = project();
    let before = p.clone();
    apply(
        &mut p,
        ProjectEdit::DuplicateClip {
            track: RIGHT,
            slot: 5,
        },
    )
    .unwrap();
    assert_eq!(p.scenes, before.scenes);
    assert_eq!(
        names(&p, RIGHT),
        ["-", "-", "A", "B", "-", "X", "X copy", "Z"]
    );
    assert_eq!(names(&p, LEFT), names(&before, LEFT));
}
