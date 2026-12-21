//! Rename and stop buttons over several slots, each as one edit (multi-clip selection design,
//! accepted 2026-12-16): Rename gives every listed clip one name, and the stop button edit turns
//! every listed slot's button on or off.
use qtable_engine::edit::{ProjectEdit, apply};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;

/// Three clip tracks, each with a clip in its first slot and empty slots below it.
fn project_with_clips() -> Project {
    let mut p = Project {
        scenes: (1..=3)
            .map(|id| Scene {
                id: SceneId(id),
                name: "Scene".into(),
                follow_actions: Default::default(),
                tempo: None,
                time_signature: None,
            })
            .collect(),
        ..Project::default()
    };
    for _ in 0..3 {
        apply(
            &mut p,
            ProjectEdit::AddTrack {
                name: "Track".into(),
            },
        )
        .unwrap();
    }
    for id in 1..=3 {
        apply(
            &mut p,
            ProjectEdit::CreateClip {
                track: TrackId(id),
                slot: 0,
                length: BeatTime(960),
            },
        )
        .unwrap();
    }
    p
}

fn name(p: &Project, track: u64) -> &str {
    &p.clip(TrackId(track), 0).unwrap().name
}

fn stop_button(p: &Project, track: u64, slot: usize) -> bool {
    p.clip_slot(TrackId(track), slot).unwrap().has_stop_button
}

#[test]
fn renaming_several_clips_names_only_those_clips() {
    let mut p = project_with_clips();
    let untouched = name(&p, 3).to_owned();
    apply(
        &mut p,
        ProjectEdit::RenameClips {
            clips: vec![(TrackId(1), 0), (TrackId(2), 0)],
            name: "Verse".into(),
        },
    )
    .unwrap();
    assert_eq!([name(&p, 1), name(&p, 2)], ["Verse", "Verse"]);
    assert_eq!(name(&p, 3), untouched);
}

#[test]
fn renaming_clips_is_refused_whole_when_one_slot_is_empty() {
    let mut p = project_with_clips();
    let before = p.clone();
    let edit = ProjectEdit::RenameClips {
        clips: vec![(TrackId(1), 0), (TrackId(2), 1)],
        name: "Verse".into(),
    };
    assert!(apply(&mut p, edit).is_err());
    assert_eq!(p, before);
}

#[test]
fn one_undo_takes_back_a_whole_multi_rename() {
    let mut engine = Engine::new(project_with_clips()).unwrap();
    let before = engine.project().clone();
    engine
        .execute(Command::Edit(ProjectEdit::RenameClips {
            clips: vec![(TrackId(1), 0), (TrackId(2), 0), (TrackId(3), 0)],
            name: "Verse".into(),
        }))
        .unwrap();
    assert_eq!(engine.undo_label(), Some("Rename Clips"));
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &before);
}

#[test]
fn setting_several_stop_buttons_changes_only_those_slots() {
    let mut p = project_with_clips();
    apply(
        &mut p,
        ProjectEdit::SetSlotStopButtons {
            slots: vec![(TrackId(1), 1), (TrackId(2), 2)],
            enabled: false,
        },
    )
    .unwrap();
    assert!(!stop_button(&p, 1, 1));
    assert!(!stop_button(&p, 2, 2));
    assert!(stop_button(&p, 1, 2));
    assert!(stop_button(&p, 3, 1));
}

#[test]
fn setting_stop_buttons_is_refused_whole_when_one_slot_is_missing() {
    let mut p = project_with_clips();
    let before = p.clone();
    let edit = ProjectEdit::SetSlotStopButtons {
        slots: vec![(TrackId(1), 1), (TrackId(2), 999)],
        enabled: false,
    };
    assert!(apply(&mut p, edit).is_err());
    assert_eq!(p, before);
}

#[test]
fn one_undo_takes_back_several_stop_buttons() {
    let mut engine = Engine::new(project_with_clips()).unwrap();
    let before = engine.project().clone();
    engine
        .execute(Command::Edit(ProjectEdit::SetSlotStopButtons {
            slots: vec![(TrackId(1), 1), (TrackId(2), 1), (TrackId(3), 2)],
            enabled: false,
        }))
        .unwrap();
    assert_eq!(engine.undo_label(), Some("Set Stop Buttons"));
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &before);
}
