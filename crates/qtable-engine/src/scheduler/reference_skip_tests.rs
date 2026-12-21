//! What a skipped hit's report says: the parameter missing, or, when it is there but the
//! reference still names nothing, the resolver's own reason.
use super::reference_cost_tests::project;
use super::references::{self, Refers};
use crate::model::*;

/// The report a hit of the clip's lane `/event 0.0 {reference} 3000` carries, on the cost
/// tests' track (a Target with `opacity`), with a second Target sharing its definition when
/// `twice`.
fn skipped(reference: &str, twice: bool) -> String {
    let (mut p, device) = project(false);
    let track = &mut p[TrackId(1)];
    if twice {
        let mut second = track.device(device).unwrap().clone();
        second.id = DeviceId(99);
        track.devices.push(second);
    }
    let clip = track.slots[0].clip.as_mut().unwrap();
    let lane = MessageKey("m1".into());
    let message =
        MessageLane::parse(lane.clone(), &format!("/event 0.0 {{{reference}}} 3000")).unwrap();
    let arguments = message.arguments.clone();
    for l in &mut clip.lanes {
        if let Lane::Message(m) = l {
            *m = message.clone();
        }
    }
    let track = &p[TrackId(1)];
    let clip = track.slots[0].clip.as_ref().unwrap();
    match references::refers(&p, track, clip, &lane, &arguments) {
        Some(Refers::Dangling(skipped)) => skipped.text(),
        other => panic!("{reference}: {other:?}"),
    }
}

#[test]
fn a_skipped_hit_says_why_its_reference_names_nothing() {
    assert_eq!(
        skipped("target.gone", false),
        "Clip 'Layer' skipped /event: no target.gone on this track"
    );
    assert_eq!(
        skipped("target.opacity", true),
        "Clip 'Layer' skipped /event: two Targets on this track have a parameter 'opacity'"
    );
    assert_eq!(
        skipped("target.opacity.y", false),
        "Clip 'Layer' skipped /event: no argument 'y' on opacity: target.opacity.f1"
    );
}
