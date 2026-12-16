//! The Clip Activator in the set file and its edit: a clip's `active` field arrived in format 25,
//! defaults to on, and is written only while off.
use qtable_engine::edit::{self, ProjectEdit};
use qtable_engine::file;
use qtable_engine::model::*;
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "qtable-activator-{name}-{}.ron",
        std::process::id()
    ))
}

fn actives(project: &Project) -> Vec<bool> {
    project.tracks[0]
        .slots
        .iter()
        .map(|slot| slot.clip.as_ref().unwrap().active)
        .collect()
}

#[test]
fn a_deactivated_clip_loads_and_saves_as_written() {
    let path = fixture("v25-clip-activator.ron");
    let project = file::load(&path).unwrap();
    assert_eq!(actives(&project), [true, false, true]);
    let saved = scratch("saved");
    file::save(&saved, &project).unwrap();
    let written = std::fs::read_to_string(&saved).unwrap();
    let _ = std::fs::remove_file(&saved);
    // Byte for byte: `active: false` on the clip that is off, and nothing on the others.
    assert_eq!(written, std::fs::read_to_string(&path).unwrap());
}

#[test]
fn a_format_24_set_cannot_name_the_activator() {
    let path = fixture("format-24/messages.ron");
    let text = std::fs::read_to_string(path).unwrap();
    let anchor = "looping: false,";
    assert!(text.contains(anchor));
    let planted = scratch("planted");
    std::fs::write(
        &planted,
        text.replacen(anchor, "looping: false, active: false,", 1),
    )
    .unwrap();
    let error = file::load(&planted).expect_err("format 24 had no activator");
    let _ = std::fs::remove_file(&planted);
    assert!(error.to_string().contains("active"), "{error}");
}

#[test]
fn new_clips_come_out_active() {
    let mut project = file::load(fixture("v25-clip-activator.ron")).unwrap();
    let track = project.tracks[0].id;
    for slot in 0..3 {
        edit::apply(&mut project, ProjectEdit::DeleteClip { track, slot }).unwrap();
    }
    edit::apply(
        &mut project,
        ProjectEdit::CreateClip {
            track,
            slot: 0,
            length: BeatTime(4 * TICKS_PER_BEAT),
        },
    )
    .unwrap();
    edit::apply(
        &mut project,
        ProjectEdit::CreateMessageClip {
            track,
            slot: 1,
            text: "/cue 1".into(),
        },
    )
    .unwrap();
    assert!(project.clip(track, 0).unwrap().active);
    assert!(project.clip(track, 1).unwrap().active);
}

#[test]
fn set_clips_active_turns_several_off_and_on_and_refuses_an_empty_slot_whole() {
    let mut project = file::load(fixture("v25-clip-activator.ron")).unwrap();
    let track = project.tracks[0].id;
    edit::apply(
        &mut project,
        ProjectEdit::SetClipsActive {
            clips: vec![(track, 0), (track, 2)],
            active: false,
        },
    )
    .unwrap();
    assert_eq!(actives(&project), [false, false, false]);
    edit::apply(
        &mut project,
        ProjectEdit::SetClipsActive {
            clips: vec![(track, 1)],
            active: true,
        },
    )
    .unwrap();
    assert_eq!(actives(&project), [false, true, false]);
    let before = project.clone();
    edit::apply(&mut project, ProjectEdit::DeleteClip { track, slot: 2 }).unwrap();
    let after_delete = project.clone();
    assert!(
        edit::apply(
            &mut project,
            ProjectEdit::SetClipsActive {
                clips: vec![(track, 0), (track, 2)],
                active: true,
            },
        )
        .is_err()
    );
    assert!(
        edit::apply(
            &mut project,
            ProjectEdit::SetClipsActive {
                clips: vec![],
                active: true,
            },
        )
        .is_err()
    );
    assert_eq!(project, after_delete);
    assert_ne!(project, before);
}
