//! Duplicate copies clips straight down their own tracks and replaces what is below them. Scenes
//! are added at the end only when a copy runs past the last one (decided 2026-12-16).
use super::{ProjectEdit, apply_inner, paste_clip};
use crate::model::{ModelError, Project, TrackId};

fn err(message: &str) -> ModelError {
    ModelError(message.to_owned())
}

/// One clip is a block of one: it is copied into the slot below, replacing the clip there. Live
/// 12 replaced what was below a copied 2 by 2 block on 2026-12-16 and added no scene; the same
/// rule covers one clip, which Live wasn't seen duplicating onto an occupied slot. The scene
/// at the bottom is added as Live 12 did on 2026-10-11.
pub(super) fn apply(project: &mut Project, track: TrackId, slot: usize) -> Result<(), ModelError> {
    apply_many(project, &[(track, slot)], 1)
}

/// Copies each clip of `clips` `rows` scenes down its own track (fresh ids, " copy" after the
/// name), replacing what is there, after appending the scenes the lowest copy needs. Every source
/// is read before any slot changes, so a copy may land on a source. Refused, with nothing
/// changed, if the list is empty, `rows` is 0, a slot is listed twice or a source names no clip.
pub(super) fn apply_many(
    project: &mut Project,
    clips: &[(TrackId, usize)],
    rows: usize,
) -> Result<(), ModelError> {
    if clips.is_empty() {
        return Err(err("no clips to duplicate"));
    }
    if rows == 0 {
        return Err(err("duplicate must move down at least one scene"));
    }
    let mut copies = Vec::with_capacity(clips.len());
    for (i, &(track, slot)) in clips.iter().enumerate() {
        if clips[..i].contains(&(track, slot)) {
            return Err(err("a slot is listed twice"));
        }
        // Read only: a track detaches from the undo history's copy on any `&mut`.
        let clip = project
            .track(track)
            .ok_or_else(|| err("unknown track"))?
            .clip_slot(slot)
            .ok_or_else(|| err("slot index out of range"))?
            .clip
            .clone()
            .ok_or_else(|| err("source slot is empty"))?;
        let dest = slot
            .checked_add(rows)
            .ok_or_else(|| err("slot index out of range"))?;
        copies.push((track, dest, clip));
    }
    let needed = copies
        .iter()
        .map(|(_, dest, _)| dest + 1)
        .max()
        .unwrap_or(0);
    while project.scenes.len() < needed {
        apply_inner(
            project,
            ProjectEdit::AddScene {
                at: project.scenes.len(),
                name: format!("Scene {}", project.scenes.len() + 1),
            },
        )?;
    }
    for (track, dest, clip) in copies {
        paste_clip(project, track, dest, clip, " copy")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::edit::{ProjectEdit, apply};
    use crate::model::{
        BeatTime, Clip, ClipId, FollowAction, LaunchQuantisation, OscAddress, OscArgument, Project,
        SceneId, Slot, Track, TrackId,
    };

    fn project() -> Project {
        let mut p = Project::default();
        p.tracks
            .push(Track::new(TrackId(1), "Source track", p.scenes.len()));
        p.tracks
            .push(Track::new(TrackId(2), "Other track", p.scenes.len()));
        for at in p.scenes.len()..3 {
            apply(
                &mut p,
                ProjectEdit::AddScene {
                    at,
                    name: format!("S{at}"),
                },
            )
            .unwrap();
        }
        let mut source = Clip::new(
            ClipId(1),
            "Source",
            BeatTime(3840),
            crate::model::LIVE_CLIP_PALETTE[0],
        )
        .unwrap();
        source.looping = false;
        source.quantisation = LaunchQuantisation::None;
        source.follow_actions.actions.enabled = true;
        source.follow_actions.actions.action_a = FollowAction::Jump(p.scenes[2].id);
        let arguments = vec![OscArgument::Int(42), OscArgument::String("Intro".into())];
        let cue = OscAddress::Relative("/cue".into());
        source
            .events
            .push(p.hit(TrackId(1), BeatTime(960), cue, arguments).unwrap());
        p.tracks[0].slots[0].clip = Some(source);
        p
    }

    #[test]
    fn empty_next_slot_keeps_scene_structure_and_slot_flags() {
        let mut p = project();
        p.tracks[0].slots[1].has_stop_button = false;
        p.tracks[1].slots[1].clip = Some(
            Clip::new(
                ClipId(2),
                "Other",
                BeatTime(3840),
                crate::model::LIVE_CLIP_PALETTE[0],
            )
            .unwrap(),
        );
        let before = p.clone();
        apply(
            &mut p,
            ProjectEdit::DuplicateClip {
                track: TrackId(1),
                slot: 0,
            },
        )
        .unwrap();
        assert_eq!(p.scenes, before.scenes);
        assert_eq!(p.tracks[1], before.tracks[1]);
        assert_eq!(p.tracks[0].slots[0], before.tracks[0].slots[0]);
        assert_eq!(p.tracks[0].slots[2], before.tracks[0].slots[2]);
        assert!(!p.tracks[0].slots[1].has_stop_button);
        assert_copy(&p, 0, 1);
    }

    #[test]
    fn occupied_next_slot_is_replaced_and_no_scene_is_inserted() {
        let mut p = project();
        p.tracks[0].slots[1].clip = Some(
            Clip::new(
                ClipId(2),
                "Occupied",
                BeatTime(7680),
                crate::model::LIVE_CLIP_PALETTE[0],
            )
            .unwrap(),
        );
        p.tracks[1].slots[1].clip = Some(
            Clip::new(
                ClipId(3),
                "Other",
                BeatTime(3840),
                crate::model::LIVE_CLIP_PALETTE[0],
            )
            .unwrap(),
        );
        p.tracks[0].slots[1].has_stop_button = false;
        p.tracks[1].slots[2].has_stop_button = false;
        let before = p.clone();
        apply(
            &mut p,
            ProjectEdit::DuplicateClip {
                track: TrackId(1),
                slot: 0,
            },
        )
        .unwrap();
        assert_eq!(p.scenes, before.scenes);
        assert_eq!(p.tracks[1], before.tracks[1]);
        assert_eq!(p.tracks[0].slots[0], before.tracks[0].slots[0]);
        assert_eq!(p.tracks[0].slots[2], before.tracks[0].slots[2]);
        assert!(!p.tracks[0].slots[1].has_stop_button);
        assert_copy(&p, 0, 1);
        p.validate().unwrap();
    }

    #[test]
    fn bottom_slot_appends_a_scene_with_aligned_empty_slots_on_other_tracks() {
        let mut p = project();
        p.tracks[0].slots.swap(0, 2);
        let before = p.clone();
        apply(
            &mut p,
            ProjectEdit::DuplicateClip {
                track: TrackId(1),
                slot: 2,
            },
        )
        .unwrap();
        assert_eq!(&p.scenes[..3], &before.scenes);
        assert_eq!(p.scenes[3].id, SceneId(4));
        for (track, old) in p.tracks.iter().zip(&before.tracks) {
            assert_eq!(track.slots.len(), 4);
            assert_eq!(&track.slots[..3], &old.slots);
        }
        assert_eq!(p.tracks[1].slots[3], Slot::default());
        assert_copy(&p, 2, 3);
        p.validate().unwrap();
    }

    #[test]
    fn invalid_source_does_not_add_scenes_or_change_slots() {
        let mut p = project();
        let before = p.clone();
        for (track, slot) in [(TrackId(1), 2), (TrackId(1), usize::MAX), (TrackId(99), 0)] {
            assert!(apply(&mut p, ProjectEdit::DuplicateClip { track, slot }).is_err());
            assert_eq!(p, before);
        }
    }

    fn assert_copy(p: &Project, source: usize, dest: usize) {
        let source = p.tracks[0].slots[source].clip.as_ref().unwrap();
        let copy = p.tracks[0].slots[dest].clip.as_ref().unwrap();
        assert_ne!(copy.id, source.id);
        let mut expected = source.clone();
        expected.id = copy.id;
        expected.name.push_str(" copy");
        assert_eq!(*copy, expected);
    }
}
