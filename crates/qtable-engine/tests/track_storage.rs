//! Project snapshots share tracks and detach only the track a client edits.
use qtable_engine::model::*;

#[test]
fn cloning_a_project_shares_tracks_and_an_edit_detaches_only_its_track() {
    let mut project = Project::default();
    for id in 1..=2 {
        let mut track = Track::new(TrackId(id), format!("track {id}"), 1);
        track.slots[0].clip =
            Some(Clip::new(ClipId(id), "clip", BeatTime(960), LIVE_CLIP_PALETTE[0]).unwrap());
        project.tracks.push(track);
    }
    let mut candidate = project.clone();
    assert_eq!(
        project.tracks[0].slots.as_ptr(),
        candidate.tracks[0].slots.as_ptr()
    );
    assert_eq!(
        project.tracks[1].slots.as_ptr(),
        candidate.tracks[1].slots.as_ptr()
    );
    candidate.track_mut(TrackId(1)).unwrap().slots[0]
        .clip
        .as_mut()
        .unwrap()
        .name = "changed".into();
    assert_ne!(
        project.tracks[0].slots.as_ptr(),
        candidate.tracks[0].slots.as_ptr()
    );
    assert_eq!(
        project.tracks[1].slots.as_ptr(),
        candidate.tracks[1].slots.as_ptr()
    );
    assert_eq!(
        project.tracks[0].slots[0].clip.as_ref().unwrap().name,
        "clip"
    );
    assert_eq!(
        candidate.tracks[0].slots[0].clip.as_ref().unwrap().name,
        "changed"
    );
}

#[test]
fn cloned_output_and_main_destinations_detach_when_changed() {
    let mut project = Project::default();
    project
        .outputs
        .push(Track::new_output(TrackId(5), "out", "127.0.0.1", 8000));
    let mut candidate = project.clone();
    assert_eq!(
        project.outputs[0].destination().unwrap() as *const _,
        candidate.outputs[0].destination().unwrap() as *const _
    );
    assert_eq!(
        project.main.destination().unwrap() as *const _,
        candidate.main.destination().unwrap() as *const _
    );
    candidate.outputs[0].destination_mut().unwrap().port = 8001;
    candidate.main.destination_mut().unwrap().port = 9001;
    assert_eq!(project.outputs[0].destination().unwrap().port, 8000);
    assert_eq!(project.main.destination().unwrap().port, 9000);
}
