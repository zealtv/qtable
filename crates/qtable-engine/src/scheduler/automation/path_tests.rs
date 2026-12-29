//! One lane that drives several arguments: a pad's path through X and Y.
use super::super::cluster_sim::{MS, Sim, US, within};
use super::super::parameter_controls::SendValue;
use super::super::{PlannedAction, SchedulerCommand};
use super::*;

const BEAT: u64 = TICKS_PER_BEAT;

fn argument(field: &str) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(DeviceId(1)),
        parameter: ParameterKey("place".into()),
        field: FieldKey(field.into()),
    }
}

fn place(time: u64, x: f64, y: f64) -> Breakpoint {
    Breakpoint::new(BeatTime(time), x).with_rest([y])
}

fn lane(field: &str, points: Vec<Breakpoint>) -> Lane {
    Lane::Envelope(AutomationEnvelope {
        region: None,
        target: argument(field),
        points,
    })
}

/// The base project with a `/place` of X, Y (each 0 to 10) and Size, an XY on the first two, and
/// `lanes` in its clip, one beat long.
fn project(joint: JointLane, lanes: Vec<Lane>) -> Project {
    let mut project = super::super::tests::project(0.0, true);
    let device = project.tracks[0].devices[0].id;
    let mut fields = ["x", "y", "size"].map(|key| {
        let mut field = FieldDef::new(FieldKey(key.into()), FieldType::Float, true);
        field.range = Some([0.0, 10.0]);
        field
    });
    fields[0].joint = Some(JointControl {
        lane: joint,
        ..JointControl::new(JointKind::Xy, 2)
    });
    let surface = project.definition_of_mut(device).unwrap();
    surface.parameters.push(ParameterDef {
        key: EntryKey("place".into()),
        name: String::new(),
        path: OscAddress::Relative("/place".into()),
        fields: fields.into(),
        send_mode: SendMode::Continuous,
        description: String::new(),
        source: None,
    });
    project.seed_values();
    let clip = project.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.events.clear();
    clip.lanes = lanes;
    project.validate().unwrap();
    project
}

fn path(points: Vec<Breakpoint>) -> Project {
    project(JointLane::One, vec![lane("x", points)])
}

struct Playing {
    planner: Planner,
    clock: InternalClock,
    automation: Automation,
    start: Instant,
}

fn play(project: Project) -> Playing {
    let mut planner = Planner::new(project, Duration::ZERO).unwrap();
    let mut clock = InternalClock::default();
    let start = Instant::now();
    let mut automation = Automation::default();
    planner.launch(TrackId(1), 0, &mut clock, start).unwrap();
    automation.sync(&planner, &clock, start);
    Playing {
        planner,
        clock,
        automation,
        start,
    }
}

impl Playing {
    fn field(field: &str) -> FieldRef {
        argument(field).on(TrackId(1))
    }

    /// The message `/place` sends `ms` after the launch.
    fn sent(&self, ms: u64) -> [f32; 3] {
        let target = Self::field("x").parameter;
        let sent = self.automation.sample(&target, self.start + MS(ms), 0.0);
        let sent = sent.expect("driven");
        assert_eq!(sent.0.len(), 3, "a whole message");
        [0, 1, 2].map(|i| match &sent.0[i] {
            SendValue::Float(value) => *value,
            other => panic!("{other:?}"),
        })
    }

    fn next(&self, ms: u64) -> Option<Duration> {
        let target = Self::field("x").parameter;
        self.automation
            .next_frame(&target, self.start + MS(ms), 0.0)
            .map(|at| at - self.start)
    }

    /// A hand's move of `fields`, as a value command makes it.
    fn hand(&mut self, ms: u64, fields: &[(&str, f64)]) {
        let mut project = (*self.planner.project).clone();
        let values = fields
            .iter()
            .map(|(field, value)| (FieldKey((*field).into()), *value))
            .collect();
        let target = Self::field("x").parameter;
        project.set_parameter_values(&target, values).unwrap();
        self.planner.project = Arc::new(project);
        let moved: Vec<_> = fields.iter().map(|(field, _)| Self::field(field)).collect();
        let at = self.start + MS(ms);
        self.automation
            .update_parameters(&self.planner.project, at, &moved);
    }

    fn state(&self, field: &str, ms: u64) -> Option<AutomationState> {
        let values = self.automation.values(self.start + MS(ms));
        let value = values.iter().find(|v| v.field == Self::field(field));
        value.map(|value| value.state)
    }
}

// The clip is a beat long: 500 ms at 120 BPM.

#[test]
fn one_lane_sends_both_numbers_in_one_message_and_leaves_the_rest_alone() {
    let playing = play(path(vec![
        place(0, 0.0, 10.0),
        place(BEAT / 2, 5.0, 10.0),
        place(BEAT / 2, 8.0, 2.0),
        place(BEAT, 8.0, 4.0),
    ]));
    assert_eq!(playing.sent(0), [0.0, 10.0, 0.0]);
    assert_eq!(playing.sent(125), [2.5, 10.0, 0.0]);
    assert_eq!(playing.sent(250), [8.0, 2.0, 0.0]);
    assert_eq!(playing.sent(375), [8.0, 3.0, 0.0]);
    for field in ["x", "y"] {
        assert_eq!(playing.state(field, 125), Some(AutomationState::Following));
    }
    assert_eq!(playing.state("size", 125), None);
}

#[test]
fn a_message_reads_the_lane_once_however_many_numbers_it_takes() {
    let playing = play(path(vec![place(0, 0.0, 10.0), place(BEAT, 5.0, 0.0)]));
    LANE_READS.set(0);
    playing.sent(125);
    assert_eq!(LANE_READS.get(), 1);
}

#[test]
fn a_path_of_corners_plays_as_two_lanes_with_the_same_points_do() {
    let points = [
        (0, 1.0, 9.0, 0.5),
        (BEAT / 4, 7.0, 9.0, 0.0),
        (BEAT / 2, 2.0, 3.0, -0.7),
        (BEAT / 2, 2.0, 8.0, 0.2),
        (BEAT, 6.0, 0.0, 0.0),
    ];
    let one = path(
        points
            .iter()
            .map(|&(time, x, y, curve)| place(time, x, y).curved(curve))
            .collect(),
    );
    let each = |number: fn(&(u64, f64, f64, f32)) -> f64| {
        points
            .iter()
            .map(|point| Breakpoint::new(BeatTime(point.0), number(point)).curved(point.3))
            .collect()
    };
    let lanes = vec![lane("x", each(|p| p.1)), lane("y", each(|p| p.2))];
    let two = project(JointLane::Each, lanes);
    let (one, two) = (play(one), play(two));
    for ms in 0..1200 {
        assert_eq!(one.sent(ms), two.sent(ms), "{ms} ms");
        assert_eq!(one.next(ms), two.next(ms), "{ms} ms");
    }
    assert_eq!(jumps(&one, 12), jumps(&two, 12));
}

#[test]
fn only_the_number_that_jumps_names_its_argument() {
    let playing = play(path(vec![
        place(0, 0.0, 1.0),
        place(BEAT / 2, 0.0, 1.0),
        place(BEAT / 2, 0.0, 6.0),
        place(BEAT, 0.0, 1.0),
    ]));
    let mut planner = playing.planner.clone();
    let mut named = Vec::new();
    for _ in 0..3 {
        let event = planner.next_jump(&planner.voices[0], &playing.clock);
        let event = event.unwrap();
        if let PlannedAction::Automate { fields, .. } = &event.action {
            let fields: Vec<_> = fields.iter().map(|field| field.field.0.clone()).collect();
            named.push((event.at - playing.start, fields));
        }
        planner.consume(&event);
    }
    // The launch sends both; the jump at half a beat is Y's alone, and nothing jumps at the wrap.
    assert_eq!(
        named,
        [
            (MS(0), vec!["x".to_owned(), "y".into()]),
            (MS(250), vec!["y".into()]),
            (MS(750), vec!["y".into()]),
        ]
    );
}

#[test]
fn a_hand_on_one_number_leaves_the_other_following_and_on_both_takes_both() {
    let line = || path(vec![place(0, 0.0, 10.0), place(BEAT, 10.0, 0.0)]);
    let mut playing = play(line());
    playing.hand(100, &[("x", 3.0)]);
    assert_eq!(playing.sent(250), [3.0, 5.0, 0.0]);
    assert_eq!(playing.state("x", 250), Some(AutomationState::Overridden));
    assert_eq!(playing.state("y", 250), Some(AutomationState::Following));
    assert!(playing.next(250).is_some(), "Y still moves");
    // A hand on the pad names both, even the one it left where it was.
    playing.hand(300, &[("x", 3.0), ("y", 4.0)]);
    assert_eq!(playing.sent(400), [3.0, 4.0, 0.0]);
    assert_eq!(playing.next(400), None, "nothing is left to move");
    // Each number says where the clip's own path has gone on to.
    let clip = |field: &str| {
        let values = playing.automation.values(playing.start + MS(400));
        let value = values.iter().find(|v| v.field == Playing::field(field));
        value.and_then(|value| value.clip)
    };
    assert_eq!((clip("x"), clip("y")), (Some(8.0), Some(2.0)));
    let at = playing.start + MS(420);
    playing.automation.control(at, &[], Some(&None));
    assert_eq!(playing.sent(450), [9.0, 1.0, 0.0]);
}

#[test]
fn a_line_that_writes_one_number_takes_it_alone() {
    let mut playing = play(path(vec![place(0, 0.0, 10.0), place(BEAT, 10.0, 0.0)]));
    playing
        .automation
        .set_targets(&vec![Playing::field("y")].into());
    let at = playing.start + MS(50);
    playing
        .automation
        .sync(&playing.planner, &playing.clock, at);
    let written = playing
        .automation
        .write(&Playing::field("y"), 7.0, playing.start + MS(100));
    assert!(written);
    assert_eq!(playing.sent(250), [5.0, 7.0, 0.0]);
    assert_eq!(playing.state("y", 250), Some(AutomationState::Written));
    assert_eq!(playing.state("x", 250), Some(AutomationState::Following));
}

#[test]
fn a_smooth_path_asks_for_frames_where_a_number_swings_and_none_through_a_hold() {
    // Y has the same value at both ends of the middle stretch and swings above it between.
    let mut arc = play(path(vec![
        place(0, 0.0, 0.0),
        place(BEAT / 4, 2.0, 5.0).smooth(),
        place(BEAT / 2, 4.0, 5.0).smooth(),
        place(BEAT * 3 / 4, 6.0, 0.0),
        place(BEAT, 6.0, 0.0),
    ]));
    assert!(arc.sent(187)[1] > 5.5, "{:?}", arc.sent(187));
    // Past the path's end it holds until the loop comes round.
    assert_eq!(arc.next(400), Some(MS(500)));
    arc.hand(10, &[("x", 1.0)]);
    let next = arc.next(180).unwrap();
    assert!(next <= US(180_100), "Y alone still asks: {next:?}");
}

#[test]
fn a_number_that_stands_still_asks_for_nothing_and_the_moving_one_still_does() {
    let rise = play(path(vec![
        place(0, 4.0, 0.0),
        place(BEAT / 2, 4.0, 10.0),
        place(BEAT, 4.0, 10.0),
    ]));
    let next = rise.next(100).unwrap();
    assert!(next <= US(100_100), "{next:?}");
    assert_eq!(rise.next(300), Some(MS(500)));
}

#[test]
fn a_stopped_path_holds_both_numbers_where_it_stopped() {
    let mut playing = play(path(vec![place(0, 0.0, 10.0), place(BEAT, 10.0, 0.0)]));
    let stop = playing.start + MS(250);
    playing.planner.stop_transport(&playing.clock, stop);
    playing.clock.stop(stop);
    playing
        .automation
        .sync(&playing.planner, &playing.clock, stop);
    assert_eq!(playing.sent(900), [5.0, 5.0, 0.0]);
    assert_eq!(playing.state("y", 900), Some(AutomationState::Held));
}

/// A jump goes at its own instant between the output's frames, in one message, and still goes
/// where a hand has taken the first of the numbers that jump.
#[test]
fn a_jump_leaves_once_at_its_instant_with_or_without_a_hand_on_x() {
    for hand in [false, true] {
        let mut project = path(vec![
            place(0, 1.0, 1.0),
            place(BEAT / 4, 1.0, 1.0),
            place(BEAT / 4, 6.0, 7.0),
            place(BEAT, 6.0, 7.0),
        ]);
        project.outputs[0].output.as_mut().unwrap().stage.frame_rate = 30.0;
        let mut sim = Sim::new(project, MS(20), Duration::ZERO).launched();
        if hand {
            sim.run_until(sim.start + MS(60));
            let mut moved = (*sim.planner.project).clone();
            let field = Playing::field("x");
            moved
                .set_parameter_values(&field.parameter, vec![(field.field.clone(), 3.0)])
                .unwrap();
            let edit = crate::ingress::ValueEdit::for_test(moved, vec![field]);
            sim.send(SchedulerCommand::UpdateParameters(edit));
        }
        // Between the 30 Hz frame ticks.
        sim.run_until(sim.start + MS(200));
        let jumps: Vec<_> = sim
            .frames
            .iter()
            .filter(|frame| frame.profile.jump.is_some() && frame.tick > sim.start + MS(70))
            .collect();
        assert_eq!(jumps.len(), 1, "hand {hand}: {jumps:?}");
        assert!(within(jumps[0].tick, sim.start + MS(125), US(1)));
    }
}

/// A lane that comes apart while it plays goes on where it was: one that held its place through
/// Loop turned off keeps that for each argument, though only one of them had a lane before.
#[test]
fn a_lane_that_comes_apart_goes_on_in_its_own_phase() {
    let region = |looping| {
        Some(region::Region {
            start: BeatTime(0),
            end: BeatTime(BEAT),
            loop_start: BeatTime(0),
            loop_end: BeatTime(BEAT / 2),
            looping,
        })
    };
    let whole = |looping| {
        let mut project = path(vec![place(0, 0.0, 10.0), place(BEAT, 10.0, 0.0)]);
        let clip = project.tracks[0].slots[0].clip.as_mut().unwrap();
        let Lane::Envelope(envelope) = &mut clip.lanes[0] else {
            unreachable!()
        };
        envelope.region = region(looping);
        project
    };
    let mut playing = play(whole(true));
    // Half a beat is 250 ms, so 350 ms is 100 ms into the second pass.
    let at = playing.start + MS(350);
    let update = |playing: &mut Playing, project: Project, at| {
        playing
            .planner
            .update_project(project, &playing.clock, at)
            .unwrap();
        playing
            .automation
            .sync(&playing.planner, &playing.clock, at);
    };
    update(&mut playing, whole(false), at);
    let before = playing.sent(400);
    assert_eq!(before, [3.0, 7.0, 0.0], "on from 100 ms, not from 350");
    let apart = converted(whole(false), None);
    let at = playing.start + MS(360);
    update(&mut playing, apart, at);
    assert_eq!(playing.sent(400), before);
}

/// A lane that joins while it plays goes on in the phase of the lane its loop came from: X's, or Y's
/// where X has no lane or one with no points.
#[test]
fn a_lane_that_joins_goes_on_in_the_phase_of_the_lane_its_loop_came_from() {
    let ramp = |from: f64, to: f64| {
        vec![
            Breakpoint::new(BeatTime(0), from),
            Breakpoint::new(BeatTime(BEAT), to),
        ]
    };
    for (case, x) in [
        ("both", Some(ramp(0.0, 10.0))),
        ("no X", None),
        ("an empty X", Some(vec![])),
    ] {
        // Y's own loop, and X's where it has points; an empty X follows the clip.
        let each = |looping| {
            let own = Some(region::Region {
                start: BeatTime(0),
                end: BeatTime(BEAT),
                loop_start: BeatTime(0),
                loop_end: BeatTime(BEAT / 2),
                looping,
            });
            let lanes = [("x", x.clone()), ("y", Some(ramp(10.0, 0.0)))];
            let lanes = lanes.into_iter().filter_map(|(field, points)| {
                let points = points?;
                Some(Lane::Envelope(AutomationEnvelope {
                    region: own.filter(|_| !points.is_empty()),
                    target: argument(field),
                    points,
                }))
            });
            project(JointLane::Each, lanes.collect())
        };
        let mut playing = play(each(true));
        // 350 ms is 100 ms into the loop's second pass, where turning Loop off leaves the lane.
        for (ms, now) in [
            (350, each(false)),
            (360, converted(each(false), Some(JointLane::One))),
        ] {
            let at = playing.start + MS(ms);
            playing
                .planner
                .update_project(now, &playing.clock, at)
                .unwrap();
            playing
                .automation
                .sync(&playing.planner, &playing.clock, at);
            let x = if case == "both" { 3.0 } else { 0.0 };
            assert_eq!(playing.sent(400), [x, 7.0, 0.0], "{case}, after {ms} ms");
        }
    }
}

/// `project` once its control on `place` is `joint`, its clips' lanes with it.
fn converted(mut project: Project, joint: Option<JointLane>) -> Project {
    let device = project.tracks[0].devices[0].id;
    let definition = project.definition_of(device).unwrap();
    let place = definition.parameters.last().unwrap();
    let kind = (place.fields[0].joint.as_ref()).map_or(JointKind::Xy, |joint| joint.kind);
    let definition = definition.id;
    let edit = crate::edit::DefinitionEdit::SetFieldJoint {
        entry: EntryKey("place".into()),
        field: FieldKey("x".into()),
        joint: joint.map(|lane| JointControl {
            lane,
            ..JointControl::new(kind, 2)
        }),
    };
    let edit = crate::edit::ProjectEdit::EditDefinition { definition, edit };
    crate::edit::apply(&mut project, edit).unwrap();
    project
}

/// The first `count` jumps a launch plans: when each goes and the arguments it names.
fn jumps(playing: &Playing, count: usize) -> Vec<(Duration, Vec<FieldRef>)> {
    let mut planner = playing.planner.clone();
    let mut found = Vec::new();
    for _ in 0..count {
        let event = planner.next_jump(&planner.voices[0], &playing.clock);
        let event = event.expect("the clip loops");
        let PlannedAction::Automate { fields, .. } = &event.action else {
            panic!("a jump")
        };
        found.push((event.at - playing.start, fields.clone()));
        planner.consume(&event);
    }
    found
}

/// How far `b`'s messages are from `a`'s at most, over two passes, as a share of X and Y's range.
fn apart(a: &Playing, b: &Playing) -> f32 {
    let mut worst: f32 = 0.0;
    for ms in 0..1000 {
        for (a, b) in a.sent(ms).into_iter().zip(b.sent(ms)) {
            worst = worst.max((a - b).abs() / 10.0);
        }
    }
    worst
}

/// A set whose lanes joined, or came apart, sends what it did: the same jumps at the same instants,
/// and between them messages as near as the conversion promises.
#[test]
fn a_converted_set_plays_as_it_did_message_by_message() {
    // SplitMix64, as the value seam's cases use.
    let mut state = 7_u64;
    let mut next = |below: u64| {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % below
    };
    for case in 0..60 {
        let bent = case % 2 == 1;
        let mut points = || {
            let mut times: Vec<_> = (0..2 + next(5)).map(|_| next(17) * 60).collect();
            times.sort();
            // At most two at a time.
            let mut kept: Vec<u64> = Vec::new();
            for time in times {
                if kept.iter().filter(|t| **t == time).count() < 2 {
                    kept.push(time);
                }
            }
            kept.into_iter()
                .map(|time| {
                    let curve = if bent {
                        next(17) as f32 / 8.0 - 1.0
                    } else {
                        0.0
                    };
                    Breakpoint::new(BeatTime(time), next(101) as f64 / 10.0).curved(curve)
                })
                .collect::<Vec<_>>()
        };
        let lanes = vec![lane("x", points()), lane("y", points())];
        let two = project(JointLane::Each, lanes);
        let one = converted(two.clone(), Some(JointLane::One));
        let again = converted(one.clone(), None);
        let [two, one, again] = [two, one, again].map(play);
        let worst = apart(&two, &one);
        let allowed = if bent { 0.031 } else { 1e-5 };
        assert!(worst <= allowed, "case {case}, joined: {worst}");
        let worst = apart(&one, &again);
        assert!(worst <= 1e-5, "case {case}, split again: {worst}");
        assert_eq!(jumps(&two, 12), jumps(&one, 12), "case {case}");
        assert_eq!(jumps(&one, 12), jumps(&again, 12), "case {case}");
    }
}

/// `/place` with X and Y as a span's low and high, stored at `values`, and `lanes` in its clip.
fn window(joint: JointLane, values: [f64; 2], lanes: Vec<Lane>) -> Project {
    let mut project = project(JointLane::Each, Vec::new());
    let device = project.tracks[0].devices[0].id;
    let surface = project.definition_of_mut(device).unwrap();
    let place = surface.parameters.last_mut().unwrap();
    place.fields[0].joint = Some(JointControl {
        lane: joint,
        ..JointControl::new(JointKind::Span, 2)
    });
    let target = Playing::field("x").parameter;
    let ends = ["x", "y"].map(|key| FieldKey(key.into()));
    let values = ends.into_iter().zip(values).collect();
    project.set_parameter_values(&target, values).unwrap();
    project.tracks[0].slots[0].clip.as_mut().unwrap().lanes = lanes;
    project.validate().unwrap();
    project
}

fn rise(from: f64, to: f64) -> Vec<Breakpoint> {
    vec![
        Breakpoint::new(BeatTime(0), from),
        Breakpoint::new(BeatTime(BEAT), to),
    ]
}

/// From `ms` on, what is sent and what the clients are shown agree, and low is never above high.
fn assert_in_order(playing: &Playing, ms: u64) {
    for ms in (ms..1100).step_by(7) {
        let sent = playing.sent(ms);
        assert!(sent[0] <= sent[1], "at {ms}: {sent:?}");
        for value in playing.automation.values(playing.start + MS(ms)) {
            let at = ["x", "y"]
                .iter()
                .position(|key| value.field == Playing::field(key));
            if let Some(at) = at {
                assert!((value.value as f32 - sent[at]).abs() < 1e-6, "at {ms}");
            }
        }
    }
}

#[test]
fn an_end_a_clip_moves_stops_at_one_that_stands() {
    let low = || vec![lane("x", rise(0.0, 10.0))];
    let playing = play(window(JointLane::Each, [0.0, 5.0], low()));
    assert_in_order(&playing, 0);
    assert_eq!(playing.sent(125), [2.5, 5.0, 0.0]);
    assert_eq!(playing.sent(400), [5.0, 5.0, 0.0]);
    // A hand on high stands as the stored value does, though its own lane goes on under it.
    let both = vec![lane("x", rise(0.0, 10.0)), lane("y", rise(10.0, 10.0))];
    let mut playing = play(window(JointLane::Each, [0.0, 5.0], both));
    playing.hand(50, &[("y", 3.0)]);
    assert_in_order(&playing, 50);
    assert_eq!(playing.sent(400), [3.0, 3.0, 0.0]);
    assert_eq!(playing.state("x", 400), Some(AutomationState::Following));
}

#[test]
fn two_lanes_that_cross_send_the_band_between_them() {
    let lanes = vec![lane("x", rise(0.0, 10.0)), lane("y", rise(10.0, 0.0))];
    let playing = play(window(JointLane::Each, [0.0, 5.0], lanes));
    assert_in_order(&playing, 0);
    assert_eq!(playing.sent(125), [2.5, 7.5, 0.0]);
    assert_eq!(playing.sent(375), [2.5, 7.5, 0.0]);
}

/// The clip's end stops at the hand's, and goes on from where the clip is once the hand lets it.
#[test]
fn a_hand_on_one_end_of_a_whole_lane_holds_the_other_off() {
    let whole = vec![lane("x", vec![place(0, 0.0, 10.0), place(BEAT, 8.0, 10.0)])];
    let mut playing = play(window(JointLane::One, [0.0, 5.0], whole));
    playing.hand(50, &[("y", 4.0)]);
    assert_in_order(&playing, 50);
    assert_eq!(playing.sent(400), [4.0, 4.0, 0.0]);
    let at = playing.start + MS(420);
    playing.automation.control(at, &[], Some(&None));
    let [low, high, _] = playing.sent(450);
    assert!((low - 7.2).abs() < 1e-4 && high == 10.0, "{low} {high}");
}

#[test]
fn a_line_that_writes_one_end_stops_at_the_other_where_that_stands() {
    let lanes = vec![lane("x", rise(0.0, 0.0))];
    let mut playing = play(window(JointLane::Each, [0.0, 5.0], lanes));
    let targets = vec![Playing::field("x")];
    playing.automation.set_targets(&targets.into());
    let at = playing.start + MS(50);
    (playing.automation).sync(&playing.planner, &playing.clock, at);
    let at = playing.start + MS(100);
    let low = Playing::field("x");
    assert!(playing.automation.write(&low, 7.0, at));
    assert_eq!(playing.sent(250), [5.0, 5.0, 0.0]);
}

/// Lanes that cross send as a span what they send once they have joined.
#[test]
fn a_span_plays_joined_as_it_did_with_a_lane_each() {
    let lanes = vec![
        lane("x", rise(0.0, 10.0)),
        lane(
            "y",
            vec![
                Breakpoint::new(BeatTime(0), 9.0),
                Breakpoint::new(BeatTime(BEAT / 2), 2.0),
                Breakpoint::new(BeatTime(BEAT * 3 / 4), 10.0),
            ],
        ),
    ];
    let two = window(JointLane::Each, [0.0, 5.0], lanes);
    let one = converted(two.clone(), Some(JointLane::One));
    let again = converted(one.clone(), Some(JointLane::Each));
    let [two, one, again] = [two, one, again].map(play);
    assert_in_order(&one, 0);
    // The point where they cross is on a whole tick.
    assert!(apart(&two, &one) <= 2e-3, "{}", apart(&two, &one));
    assert!(apart(&one, &again) <= 1e-5);
}
