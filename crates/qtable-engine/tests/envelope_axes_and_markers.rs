//! Envelopes on a set with mixed event and envelope lanes on a Surface's arguments: each lane reads
//! its axis from its argument's control, and clip and envelope markers round-trip, with a bad
//! region refused. The set was first written by the format-8 writer; its file keeps that name.
use qtable_engine::{file, model::*};
use std::{fs, path::PathBuf};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v8-envelopes.ron")
}

#[test]
fn an_envelope_lane_takes_its_axis_from_its_arguments_control() {
    let project = file::load(fixture()).unwrap();
    project.validate().unwrap();
    let track = &project.tracks[1];
    let clip = track.slots[0].clip.as_ref().unwrap();
    let surface = track.devices[0].surface_view(&project.definitions).unwrap();
    let fields = &surface.parameters()[0].fields;
    let axes: Vec<_> = clip
        .lanes
        .iter()
        .filter_map(Lane::envelope)
        .map(|e| {
            let field = fields.iter().find(|f| f.key == e.target.field).unwrap();
            (
                field.control,
                track.argument_axis(&project.definitions, &e.target),
            )
        })
        .collect();
    // A Toggle's and an Enum's values are discrete; an Int on a Number Box steps.
    assert_eq!(
        axes,
        [
            (Control::Toggle, Some(Axis::Discrete)),
            (Control::Enum, Some(Axis::Discrete)),
            (Control::NumberBox, Some(Axis::Stepped)),
        ]
    );
}

#[test]
fn clip_and_envelope_markers_round_trip_and_a_bad_region_is_refused() {
    use qtable_engine::model::region::Region;
    let mut project = file::load(fixture()).unwrap();
    let clip = project.tracks[1].slots[0].clip.as_mut().unwrap();
    clip.start = BeatTime(480);
    clip.end = BeatTime(960);
    clip.loop_start = BeatTime(240);
    clip.loop_end = BeatTime(720);
    assert_eq!(clip.length(), BeatTime(480));
    clip.events[1].position = BeatTime(8 * 960);
    let Lane::Envelope(envelope) = &mut clip.lanes[2] else {
        unreachable!()
    };
    envelope.region = Some(Region {
        start: BeatTime(120),
        end: BeatTime(600),
        loop_start: BeatTime(240),
        loop_end: BeatTime(480),
        looping: false,
    });
    // Existing envelope points beyond both sets of markers are retained too.
    project.validate().unwrap();
    let path = std::env::temp_dir().join(format!("qtable-v9-regions-{}.ron", std::process::id()));
    file::save(&path, &project).unwrap();
    assert_eq!(file::load(&path).unwrap(), project);
    let mut invalid = project.clone();
    let Lane::Envelope(envelope) = &mut invalid.tracks[1].slots[0].clip.as_mut().unwrap().lanes[2]
    else {
        unreachable!()
    };
    envelope.region.as_mut().unwrap().loop_end = BeatTime(240);
    assert!(invalid.validate().is_err());
    assert!(file::save(&path, &invalid).is_err());
    // A rejected save leaves the valid file intact.
    assert_eq!(file::load(&path).unwrap(), project);
    fs::remove_file(path).unwrap();
}
