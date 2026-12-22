//! What a skipped hit's report says: the parameter missing, or, when it is there but the
//! reference still names nothing, the resolver's own reason.
use super::plan_cost_tests::allocations;
use super::reference_cost_tests::project;
use super::references::{self, At, Refers, Unread};
use super::*;
use crate::model::*;

/// The report a hit of the clip's lane `/event 0.0 {reference} 3000` carries, on the cost
/// tests' track (a Surface with `opacity`), with a second Surface sharing its definition when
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
    let hit = HitRef::Message(lane);
    for l in &mut clip.lanes {
        if let Lane::Message(m) = l {
            *m = message.clone();
        }
    }
    let track = &p[TrackId(1)];
    let clip = track.slots[0].clip.as_ref().unwrap();
    let line = message.block.first_message().unwrap();
    let draw = || -> Draw { panic!("a line that names nothing draws nothing") };
    match references::refers(&p, track, (clip, &hit), (0, "/event"), line, draw) {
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
        "Clip 'Layer' skipped /event: two Surfaces on this track have a parameter 'opacity'"
    );
    assert_eq!(
        skipped("surface(\"Haze\").opacity", false),
        "Clip 'Layer' skipped /event: no Surface 'Haze' on this track"
    );
    assert_eq!(
        skipped("target.opacity.y", false),
        "Clip 'Layer' skipped /event: no argument 'y' on opacity: target.opacity.f1"
    );
}

/// The first hit of the lane typed as `text`, planned, on the cost tests' track.
fn planned(text: &str) -> (Planner, InternalClock, DueEvent) {
    let (mut p, _) = project(false);
    let clip = p[TrackId(1)].slots[0].clip.as_mut().unwrap();
    for lane in &mut clip.lanes {
        if let Lane::Message(m) = lane {
            *m = MessageLane::parse(m.key.clone(), text).unwrap();
        }
    }
    clip.events
        .retain(|event| matches!(event.definition, HitRef::Message(_)));
    let mut planner = Planner::new(p, Duration::from_millis(12)).unwrap();
    planner.launch_at(TrackId(1), 0, BeatTime::ZERO).unwrap();
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let event = planner.plan(&clock, start).remove(0);
    (planner, clock, event)
}

/// A read that gives nothing at the hit's beat is reported from the hit itself, the first time in
/// a launch: its line, its address as the plan drew it, and the read.
#[test]
fn a_read_that_gives_nothing_at_its_beat_is_reported_with_its_line_and_drawn_address() {
    let (planner, clock, event) = planned("/x 1\n/event/{pick(1..900)} 0.0 {target.opacity} 3000");
    let PlannedAction::Send {
        packet: Some(OscPacket::Bundle(bundle)),
        ..
    } = &event.action
    else {
        panic!("a block plans its lines together: {event:?}");
    };
    let OscPacket::Message(second) = &bundle.content[1] else {
        panic!("a line is a message");
    };
    let unread = Unread {
        line: 1,
        at: At::Argument(1),
    };
    let report = planner.unread_report(&clock, &event, unread).unwrap();
    assert_eq!(
        report.text(),
        format!(
            "Clip 'Layer' skipped line 2 {}: target.opacity has no value",
            second.addr
        )
    );
}

/// A skip is told once per launch and line, and one already told allocates nothing as it is met
/// again, at each hit for as long as the clip plays.
#[test]
fn a_skip_already_told_costs_no_allocation() {
    let (mut planner, _, event) = planned("/x {target.gone}\n/y {target.gone}");
    assert!(planner.note_skip(&event, 1));
    assert!(planner.note_skip(&event, 2), "each line says so once");
    let again = allocations(|| {
        assert!(!planner.note_skip(&event, 1));
        assert!(!planner.note_skip(&event, 2));
    });
    assert_eq!(again, 0);
}
