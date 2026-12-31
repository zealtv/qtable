use super::*;
use SpeedChange::{Double, Half};

/// A bar with Start at 0, Loop on.
fn clip() -> Clip {
    Clip::new(ClipId(1), "Clip", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap()
}

fn target() -> ArgumentRef {
    ArgumentRef::probe_level(TrackId(1))
}

fn message(key: &str) -> MessageKey {
    MessageKey(key.into())
}

fn hit(time: u64, key: &str) -> Event {
    Event {
        position: BeatTime(time),
        definition: HitRef::Message(message(key)),
        arguments: vec![],
        variables: Default::default(),
        chance: Chance::ALWAYS,
    }
}

fn envelope(points: Vec<Breakpoint>, region: Option<Region>) -> Lane {
    Lane::Envelope(AutomationEnvelope {
        target: target(),
        points,
        region,
    })
}

fn line(times: &[u64]) -> Vec<Breakpoint> {
    let point = |(i, time): (usize, &u64)| Breakpoint::new(BeatTime(*time), i as f64);
    times.iter().enumerate().map(point).collect()
}

fn markers(start: u64, end: u64, loop_start: u64, loop_end: u64) -> Region {
    Region {
        start: BeatTime(start),
        end: BeatTime(end),
        loop_start: BeatTime(loop_start),
        loop_end: BeatTime(loop_end),
        looping: true,
    }
}

fn mark(clip: &mut Clip, region: Region) {
    clip.start = region.start;
    clip.end = region.end;
    clip.loop_start = region.loop_start;
    clip.loop_end = region.loop_end;
}

fn positions(clip: &Clip) -> Vec<u64> {
    clip.events.iter().map(|hit| hit.position.0).collect()
}

fn times(clip: &Clip) -> Vec<Vec<u64>> {
    let lanes = clip.lanes.iter().filter_map(Lane::envelope);
    lanes
        .map(|lane| lane.points.iter().map(|point| point.time.0).collect())
        .collect()
}

/// A clip with a value of its own in every field, a lane of each kind, and markers off zero. `by`
/// multiplies its times.
fn full(by: u64) -> Clip {
    let mut clip = clip();
    mark(&mut clip, markers(240 * by, 3840 * by, 960 * by, 2880 * by));
    clip.legato = true;
    clip.active = false;
    clip.quantisation = LaunchQuantisation::None;
    clip.follow_actions = ClipFollowActions {
        actions: FollowActions {
            enabled: true,
            action_a: FollowAction::Next,
            ..FollowActions::default()
        },
        linked: false,
        multiplier: FollowMultiplier::new(3, 2).unwrap(),
        time: BeatTime(960),
    };
    let event = EventRef {
        device: DeviceId(1),
        key: EntryKey("kick".into()),
    };
    let block = MessageBlock::parse("/a {clip.beat}").unwrap();
    clip.lanes = vec![
        Lane::Events(EventLane {
            definition: event.clone(),
        }),
        Lane::Message(MessageLane {
            key: message("m1"),
            block,
        }),
        envelope(
            vec![
                Breakpoint::new(BeatTime(0), 0.5).curved(0.3),
                Breakpoint::new(BeatTime(480 * by), 1.0)
                    .with_rest([0.25])
                    .smooth(),
            ],
            None,
        ),
        envelope(
            line(&[0, 720 * by, 720 * by, 5000 * by]),
            Some(markers(120 * by, 1440 * by, 360 * by, 1080 * by)),
        ),
    ];
    clip.events = vec![
        Event {
            definition: event.into(),
            arguments: vec![OscArgument::Int(3)],
            chance: Chance::new(40).unwrap(),
            ..hit(960 * by, "")
        },
        hit(1200 * by, "m1"),
        // Past the end, where Set Length leaves it.
        hit(9600 * by, "m1"),
    ];
    clip
}

#[test]
fn every_time_scales_and_nothing_else_changes() {
    let none = Rounded::default();
    assert_eq!(full(1).at_speed(Half), Ok((full(2), none)));
    assert_eq!(full(2).at_speed(Double), Ok((full(1), none)));
}

#[test]
fn half_speed_then_double_speed_gives_back_every_tick() {
    let mut before = clip();
    before.events = vec![hit(7, "m1"), hit(3, "m1"), hit(3, "m2")];
    // Markers and points on odd ticks, some a tick apart.
    let own = Some(markers(1, 11, 3, 8));
    mark(&mut before, markers(5, 3841, 77, 961));
    before.lanes = vec![
        envelope(line(&[1, 2, 3, 3, 101]), None),
        envelope(line(&[9]), own),
    ];
    let (half, rounded) = before.at_speed(Half).unwrap();
    assert_eq!(rounded, Rounded::default());
    assert_eq!(half.at_speed(Double), Ok((before, Rounded::default())));
}

#[test]
fn double_speed_rounds_odd_hits_and_points_down_and_counts_them() {
    let mut before = clip();
    before.events = vec![hit(0, "m1"), hit(961, "m1"), hit(3839, "m1")];
    before.lanes = vec![
        envelope(line(&[0, 480, 3839]), None),
        envelope(line(&[241, 241, 960]), Some(markers(0, 960, 0, 960))),
    ];
    let (double, rounded) = before.at_speed(Double).unwrap();
    assert_eq!(rounded, Rounded { hits: 2, points: 3 });
    // The last ones stay inside the loop, which now ends at 1920.
    assert_eq!(positions(&double), [0, 480, 1919]);
    assert_eq!(times(&double), [vec![0, 240, 1919], vec![120, 120, 480]]);
    // Back again, an even tick is where it was and an odd one a tick early.
    let (back, _) = double.at_speed(Half).unwrap();
    assert_eq!(positions(&back), [0, 960, 3838]);
    assert_eq!(times(&back), [vec![0, 480, 3838], vec![240, 240, 960]]);
}

#[test]
fn a_bar_halves_eight_times_and_its_rounding_never_builds_up() {
    let start: Vec<u64> = vec![0, 961, 1919, 2047, 3839];
    let mut clip = clip();
    clip.events = start.iter().map(|&time| hit(time, "m1")).collect();
    for presses in 1..=8 {
        clip = clip.at_speed(Double).unwrap().0;
        let once: Vec<u64> = start.iter().map(|time| time >> presses).collect();
        assert_eq!(positions(&clip), once, "{presses} presses");
    }
    assert_eq!(clip.loop_end, BeatTime(15));
    let ninth = clip.at_speed(Double).unwrap_err();
    assert_eq!(
        ninth,
        SpeedRefusal::Marker {
            marker: Marker::End,
            lane: None
        }
    );
}

#[test]
fn a_marker_on_an_odd_tick_is_refused_by_name() {
    let odd = [
        (Marker::Start, markers(1, 960, 0, 480)),
        (Marker::End, markers(0, 961, 0, 480)),
        (Marker::LoopStart, markers(0, 960, 1, 480)),
        (Marker::LoopEnd, markers(0, 960, 0, 481)),
    ];
    for (marker, region) in odd {
        let mut own = clip();
        mark(&mut own, region);
        // Loop off keeps its brace, which would come back wrong.
        own.looping = false;
        let refused = own.at_speed(Double).unwrap_err();
        assert_eq!(refused, SpeedRefusal::Marker { marker, lane: None });

        let mut unlinked = clip();
        unlinked.lanes = vec![envelope(vec![], Some(region))];
        let refused = unlinked.at_speed(Double).unwrap_err();
        let lane = Some(target());
        assert_eq!(refused, SpeedRefusal::Marker { marker, lane });
    }
}

#[test]
fn points_that_would_meet_are_refused_and_a_jump_stays_one() {
    let double = |times: &[u64]| {
        let mut clip = clip();
        clip.lanes = vec![envelope(line(times), None)];
        clip.at_speed(Double)
    };
    let met = || SpeedRefusal::Points { lane: target() };
    assert_eq!(double(&[0, 100, 101]).unwrap_err(), met());
    // A jump and a point beside it would make three on one tick.
    assert_eq!(double(&[100, 101, 101]).unwrap_err(), met());
    assert_eq!(double(&[100, 100, 101]).unwrap_err(), met());
    // A tick apart the other way round, they stay apart.
    assert_eq!(times(&double(&[101, 102]).unwrap().0), [[50, 51]]);
    assert_eq!(times(&double(&[101, 101, 104]).unwrap().0), [[50, 50, 52]]);
}

#[test]
fn hits_that_meet_stay_and_play_in_the_order_they_did() {
    let mut before = clip();
    // Stored out of time order, as a hit dragged past another is.
    before.events = vec![hit(101, "late"), hit(100, "early"), hit(100, "second")];
    let (double, rounded) = before.at_speed(Double).unwrap();
    assert_eq!(rounded, Rounded { hits: 1, points: 0 });
    assert_eq!(positions(&double), [50, 50, 50]);
    let played: Vec<_> = double.events.iter().map(|hit| &hit.definition).collect();
    let expected = ["early", "second", "late"].map(|key| HitRef::Message(message(key)));
    assert_eq!(played, expected.iter().collect::<Vec<_>>());
    // With none to meet, the stored order is left alone.
    let (half, _) = before.at_speed(Half).unwrap();
    assert_eq!(positions(&half), [202, 200, 200]);
}

#[test]
fn a_smooth_path_and_its_curves_keep_their_shape() {
    let number = || LaneNumber {
        spec: ParameterSpec {
            name: "n".into(),
            min: -10.0,
            max: 10.0,
            default: 0.0,
            kind: ParameterKind::Continuous,
            unit: Unit::None,
        },
        axis: Axis::Continuous,
    };
    let place = |time, x, y| Breakpoint::new(BeatTime(time), x).with_rest([y]);
    // Uneven stretches, a bent one, a jump, and a corner among smooth points.
    let path = vec![
        place(0, 0.0, 4.0).smooth(),
        place(240, 3.0, 0.0).smooth().curved(0.6),
        place(1200, 0.0, -4.0).smooth(),
        place(1200, 1.0, -3.0).smooth(),
        place(1440, -3.0, 0.0).smooth().curved(-0.4),
        place(2000, -1.0, 2.0),
        place(3840, 0.0, 4.0).smooth(),
    ];
    let mut before = clip();
    before.lanes = vec![envelope(path.clone(), None)];
    let read = |points: &[Breakpoint], ticks: f64| {
        let reader = LaneReader::new(vec![number(), number()], points);
        reader.read(points, ticks).unwrap().map(f64::to_bits)
    };
    for (change, factor) in [(Half, 2.0), (Double, 0.5)] {
        let (scaled, _) = before.at_speed(change).unwrap();
        let points = &scaled.lanes[0].envelope().unwrap().points;
        for step in 0..=7700 {
            let ticks = f64::from(step) / 2.0;
            assert_eq!(
                read(points, ticks * factor),
                read(&path, ticks),
                "{change:?} at {ticks}"
            );
        }
    }
}

#[test]
fn half_speed_stops_before_a_time_the_file_could_not_give_back() {
    let stored = |time: BeatTime| {
        let text = ron::to_string(&time).unwrap();
        ron::from_str::<BeatTime>(&text).unwrap()
    };
    let mut clip = clip();
    clip.events = vec![hit(3839, "m1"), hit(1, "m1")];
    let mut presses = 0;
    let refused = loop {
        match clip.at_speed(Half) {
            Ok((next, _)) => clip = next,
            Err(refused) => break refused,
        }
        presses += 1;
        assert_eq!(stored(clip.events[0].position), clip.events[0].position);
        assert_eq!(stored(clip.end), clip.end);
    };
    assert_eq!((refused, presses), (SpeedRefusal::OutOfRange, 31));
    // No time overflows on the way to the refusal.
    clip.events = vec![hit(u64::MAX, "m1")];
    assert_eq!(clip.at_speed(Half).unwrap_err(), SpeedRefusal::OutOfRange);
}

#[test]
fn a_scale_of_any_ratio_keeps_its_point_and_rounds_down_on_both_sides() {
    let scale = Scale {
        about: BeatTime(960),
        numerator: 2,
        denominator: 3,
    };
    let to = |time| {
        scale
            .time(BeatTime(time))
            .map(|(time, down)| (time.0, down))
    };
    assert_eq!(to(960), Ok((960, false)));
    assert_eq!(to(1260), Ok((1160, false)));
    assert_eq!(to(1261), Ok((1160, true)));
    assert_eq!(to(660), Ok((760, false)));
    // 299 before the point: two thirds of that is 199 and a third.
    assert_eq!(to(661), Ok((760, true)));
    // What would fall before beat 0 has no time.
    let wider = Scale {
        numerator: 2,
        denominator: 1,
        ..scale
    };
    assert_eq!(wider.time(BeatTime(479)), Err(SpeedRefusal::OutOfRange));
}
