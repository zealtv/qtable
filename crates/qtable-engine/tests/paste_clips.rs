//! Several clips pasted into slots of several tracks as one step: each replaces the clip it lands
//! on and every other slot stays as it was, as Live 12 pasted a copied block on 2026-12-16; a clip
//! that crosses tracks brings what it plays, as one pasted clip does; slots past the last scene
//! add scenes; the whole paste is one undo step, and a refused one changes nothing.
use qtable_engine::{
    edit::{Carried, PastedClip, ProjectEdit, apply},
    engine::{Command, Engine},
    model::*,
};

const ROWS: usize = 8;
const LEFT: TrackId = TrackId(1);
const RIGHT: TrackId = TrackId(2);
const GROUP: TrackId = TrackId(9);

fn clip(id: u64, name: &str) -> Clip {
    Clip::new(ClipId(id), name, BeatTime(1920), LIVE_CLIP_PALETTE[0]).unwrap()
}

/// Two tracks of eight scenes, as Live's test left them before its second paste: T1 holds A, B
/// at scenes 5 and 6 (rows 4, 5); T2 holds A, B at scenes 3 and 4 and at 7 and 8.
fn project() -> Project {
    let mut tracks = Vec::new();
    for (id, names) in [
        (LEFT, ["", "", "", "", "A", "B", "", ""]),
        (RIGHT, ["", "", "A", "B", "", "", "A", "B"]),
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

/// Each track's slots, a clip's name or "-" for an empty slot.
fn names(p: &Project, track: TrackId) -> Vec<String> {
    p.track(track)
        .unwrap()
        .slots
        .iter()
        .map(|s| s.clip.as_ref().map_or("-".into(), |c| c.name.clone()))
        .collect()
}

fn pasted(track: TrackId, slot: usize, name: &str) -> PastedClip {
    PastedClip {
        track,
        slot,
        clip: clip(900, &format!("{name}'")),
        carried: Vec::new(),
    }
}

/// Live's block: A, B down the left column's first two rows, A, B down the right column's last
/// two, the other four cells empty, pasted with its top-left on `row` of T1. The empty cells send
/// nothing.
fn live_block(row: usize) -> Vec<PastedClip> {
    vec![
        pasted(LEFT, row, "A"),
        pasted(LEFT, row + 1, "B"),
        pasted(RIGHT, row + 2, "A"),
        pasted(RIGHT, row + 3, "B"),
    ]
}

#[test]
fn a_pasted_block_replaces_only_the_clips_it_lands_on_and_its_gaps_leave_the_rest() {
    let mut p = project();
    let before = p.clone();
    apply(
        &mut p,
        ProjectEdit::PasteClips {
            clips: live_block(2),
        },
    )
    .unwrap();
    // Live 12, 2026-12-16: A/B landed at (5,3)/(5,4) and (6,5)/(6,6); the A/B already at (6,3)/(6,4)
    // and (5,5)/(5,6), under the block's empty cells, stayed.
    assert_eq!(names(&p, LEFT), ["-", "-", "A'", "B'", "A", "B", "-", "-"]);
    assert_eq!(names(&p, RIGHT), ["-", "-", "A", "B", "A'", "B'", "A", "B"]);
    assert_eq!(p.scenes, before.scenes, "no scene added");
    // Each copy got its own fresh id, as a pasted clip does.
    let mut ids: Vec<_> = p
        .tracks
        .iter()
        .flat_map(|t| t.slots.iter().filter_map(|s| s.clip.as_ref().map(|c| c.id)))
        .collect();
    let count = ids.len();
    ids.sort_by_key(|id| id.0);
    ids.dedup();
    assert_eq!(ids.len(), count);
    assert!(!ids.contains(&ClipId(900)));

    // Over occupied slots: the pasted clips replace what they land on.
    let mut p = project();
    apply(
        &mut p,
        ProjectEdit::PasteClips {
            clips: live_block(4),
        },
    )
    .unwrap();
    assert_eq!(names(&p, LEFT), ["-", "-", "-", "-", "A'", "B'", "-", "-"]);
    assert_eq!(names(&p, RIGHT), ["-", "-", "A", "B", "-", "-", "A'", "B'"]);
}

#[test]
fn a_block_past_the_last_scene_adds_scenes_to_hold_it() {
    let mut p = project();
    let before = p.clone();
    apply(
        &mut p,
        ProjectEdit::PasteClips {
            clips: live_block(6),
        },
    )
    .unwrap();
    assert_eq!(p.scenes.len(), ROWS + 2);
    assert_eq!(p.scenes[..ROWS], before.scenes[..]);
    assert_eq!(
        p.scenes[ROWS..]
            .iter()
            .map(|s| &s.name[..])
            .collect::<Vec<_>>(),
        ["Scene 9", "Scene 10"]
    );
    assert_eq!(
        names(&p, LEFT),
        ["-", "-", "-", "-", "A", "B", "A'", "B'", "-", "-"]
    );
    assert_eq!(
        names(&p, RIGHT),
        ["-", "-", "A", "B", "-", "-", "A", "B", "A'", "B'"]
    );
}

#[test]
fn one_undo_restores_everything_a_paste_replaced_and_added() {
    let mut engine = Engine::new(project()).unwrap();
    let before = engine.project().clone();
    engine
        .execute(Command::Edit(ProjectEdit::PasteClips {
            clips: live_block(6),
        }))
        .unwrap();
    assert_eq!(engine.undo_label(), Some("Paste Clips"));
    engine.execute(Command::Undo).unwrap();
    assert_eq!(*engine.project(), before);
    assert_eq!(engine.undo_label(), None, "the paste was one step");
    engine.execute(Command::Redo).unwrap();
    assert_eq!(engine.project().scenes.len(), ROWS + 2);

    // A paste of one clip names the step in the singular.
    engine
        .execute(Command::Edit(ProjectEdit::PasteClips {
            clips: vec![pasted(LEFT, 0, "C")],
        }))
        .unwrap();
    assert_eq!(engine.undo_label(), Some("Paste Clip"));
}

#[test]
fn a_paste_naming_no_clip_a_slot_twice_or_a_track_without_clips_is_refused_and_changes_nothing() {
    let mut p = project();
    p.insert_group(Track::new_group(GROUP, "G", ROWS), &[RIGHT]);
    let before = p.clone();
    // A clip playing an event T2 doesn't have, carrying nothing to adopt.
    let mut foreign = clip(901, "F");
    foreign.events.push(Event {
        position: BeatTime(0),
        definition: EventRef {
            device: DeviceId(77),
            key: EntryKey("cue".into()),
        }
        .into(),
        arguments: Vec::new(),
        variables: Default::default(),
        chance: Default::default(),
    });
    for clips in [
        Vec::new(),
        vec![pasted(LEFT, 0, "A"), pasted(LEFT, 0, "B")],
        vec![pasted(LEFT, 0, "A"), pasted(GROUP, 1, "B")],
        vec![pasted(LEFT, 0, "A"), pasted(TrackId(42), 1, "B")],
        // Adds two scenes, then fails on the last clip: nothing stays, scenes included.
        vec![
            pasted(LEFT, ROWS + 1, "A"),
            PastedClip {
                track: RIGHT,
                slot: 0,
                clip: foreign.clone(),
                carried: Vec::new(),
            },
        ],
    ] {
        let mut engine = Engine::new(before.clone()).unwrap();
        let refused = engine.execute(Command::Edit(ProjectEdit::PasteClips {
            clips: clips.clone(),
        }));
        assert!(refused.is_err(), "{clips:?}");
        assert_eq!(*engine.project(), before);
        assert_eq!(engine.undo_label(), None);
    }
}

#[test]
fn a_column_playing_a_surface_pasted_onto_a_track_without_one_adds_its_definition_once() {
    let mut p = project();
    let cue = OscAddress::Relative("/cue".into());
    // T1's A and B each play /cue (i) on T1's Surface; T2 has no devices at all.
    for (slot, value) in [(4, 1), (5, 2)] {
        let hit = p
            .hit(
                LEFT,
                BeatTime(0),
                cue.clone(),
                vec![OscArgument::Int(value)],
            )
            .unwrap();
        p.track_mut(LEFT).unwrap().slots[slot]
            .clip
            .as_mut()
            .unwrap()
            .events
            .push(hit);
    }
    p.validate().unwrap();
    assert!(p.track(RIGHT).unwrap().devices.is_empty());
    let source = p.track(LEFT).unwrap();
    let column: Vec<_> = [4, 5]
        .into_iter()
        .map(|slot| {
            let clip = source.clip(slot).unwrap().clone();
            let carried = Carried::from_clip(&p.definitions, source, &clip);
            PastedClip {
                track: RIGHT,
                slot,
                clip,
                carried,
            }
        })
        .collect();
    let mut engine = Engine::new(p).unwrap();
    let report = engine
        .execute(Command::Edit(ProjectEdit::PasteClips { clips: column }))
        .unwrap();
    let p = engine.project();
    let right = p.track(RIGHT).unwrap();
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
    for slot in [4, 5] {
        let hit = &right.clip(slot).unwrap().events[0];
        assert_eq!(hit.definition, here);
    }
    // The two clips' reports are summed: each adopted its one lane.
    assert_eq!(report.adopted_lanes, 2);
    // T1 keeps its own Surface and clips.
    assert_eq!(names(p, LEFT)[4..6], ["A", "B"]);
}
