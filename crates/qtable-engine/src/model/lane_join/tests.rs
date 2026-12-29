use super::super::region::Region;
use super::*;

fn number(range: [f64; 2], kind: FieldType) -> LaneNumber {
    let field = FieldDef {
        range: Some(range),
        ..FieldDef::new(FieldKey("n".into()), kind, true)
    };
    LaneNumber {
        spec: field.spec(),
        axis: field.axis(),
    }
}

fn place(numbers: [LaneNumber; 2]) -> LaneNumbers {
    LaneNumbers {
        kind: Some(JointKind::Xy),
        numbers: numbers.into(),
        arguments: Vec::new(),
        colour: None,
    }
}

/// X from 0 to 10, Y from -1 to 1.
fn floats() -> LaneNumbers {
    place([
        number([0.0, 10.0], FieldType::Float),
        number([-1.0, 1.0], FieldType::Float),
    ])
}

fn line(points: &[(u64, f64, f32)]) -> Vec<Breakpoint> {
    points
        .iter()
        .map(|&(time, value, curve)| Breakpoint::new(BeatTime(time), value).curved(curve))
        .collect()
}

/// The furthest each joined number is from its own lane over `ticks`, as a share of its range.
fn furthest(
    lane: &LaneNumbers,
    joined: &[Breakpoint],
    lines: &[Vec<Breakpoint>],
    ticks: std::ops::Range<u64>,
) -> Vec<f64> {
    lane.check(joined).unwrap();
    AutomationEnvelope::validate_points(joined).unwrap();
    let whole = LaneReader::new(lane.numbers.clone(), joined);
    lane.numbers
        .iter()
        .zip(lines)
        .enumerate()
        .map(|(i, (number, line))| {
            let own = LaneReader::new(vec![number.clone()], line);
            let range = number.spec.max - number.spec.min;
            ticks
                .clone()
                .map(|tick| {
                    let (a, b) = (
                        whole.read(joined, tick as f64).unwrap()[i],
                        own.read(line, tick as f64).unwrap()[0],
                    );
                    (a - b).abs() / range
                })
                .fold(0.0, f64::max)
        })
        .collect()
}

#[test]
fn straight_lanes_join_exactly_with_a_point_wherever_either_has_one() {
    let lines = [
        line(&[
            (0, 0.0, 0.0),
            (480, 10.0, 0.0),
            (480, 4.0, 0.0),
            (960, 8.0, 0.0),
        ]),
        line(&[(120, 1.0, 0.0), (720, -1.0, 0.0)]),
    ];
    let joined = floats().join(&lines, |_| 0);
    let times: Vec<_> = joined.iter().map(|p| p.time.ticks()).collect();
    assert_eq!(times, [0, 120, 480, 480, 720, 960]);
    for off in furthest(&floats(), &joined, &lines, 0..1100) {
        assert!(off < 1e-9, "{off}");
    }
}

#[test]
fn lanes_bent_alike_need_no_point_between_theirs() {
    let lines = [
        line(&[(0, 0.0, 0.6), (960, 10.0, 0.0)]),
        line(&[(0, 1.0, 0.6), (960, -1.0, 0.0)]),
    ];
    let joined = floats().join(&lines, |_| 0);
    assert_eq!(joined.len(), 2);
    assert_eq!(joined[0].curve, 0.6);
    // Nor does a bent line beside one that stands still.
    let still = [lines[0].clone(), line(&[(0, 0.5, -0.9)])];
    assert_eq!(floats().join(&still, |_| 0).len(), 2);
}

#[test]
fn lanes_bent_differently_get_points_that_keep_each_within_three_hundredths() {
    let bends = [-1.0, -0.7, -0.3, 0.0, 0.2, 0.5, 1.0];
    for x in bends {
        for y in bends {
            let lines = [
                line(&[(0, 0.0, x), (3840, 10.0, 0.0)]),
                line(&[(0, 1.0, y), (3840, -1.0, 0.0)]),
            ];
            let joined = floats().join(&lines, |_| 0);
            let off = furthest(&floats(), &joined, &lines, 0..3841);
            assert!(off.iter().all(|off| *off <= 0.031), "{x} {y}: {off:?}");
            assert!(joined.len() <= 9, "{x} {y}: {} points", joined.len());
            // One curve for both would have been far off.
            if (x - y).abs() > 0.4 {
                assert!(joined.len() > 2, "{x} {y}");
            }
        }
    }
}

#[test]
fn a_bent_line_cut_by_the_others_points_stays_as_near() {
    for curve in [-1.0, -0.8, 0.8, 1.0] {
        for cut in [10, 60, 480, 900, 950] {
            let lines = [
                line(&[(0, 0.0, curve), (960, 10.0, 0.0)]),
                line(&[(0, 0.5, 0.0), (cut, 0.5, 0.0), (960, 0.5, 0.0)]),
            ];
            let joined = floats().join(&lines, |_| 0);
            let off = furthest(&floats(), &joined, &lines, 0..961);
            assert!(off[0] <= 0.031, "{curve} cut at {cut}: {off:?}");
        }
    }
}

#[test]
fn whole_steps_stay_within_a_step() {
    let lane = place([
        number([0.0, 10.0], FieldType::Int),
        number([0.0, 1.0], FieldType::Float),
    ]);
    let lines = [
        line(&[(0, 0.0, 0.0), (960, 10.0, 0.0)]),
        line(&[(0, 0.0, 0.0), (333, 1.0, 0.0), (960, 0.0, 0.0)]),
    ];
    let joined = lane.join(&lines, |_| 0);
    let off = furthest(&lane, &joined, &lines, 0..961);
    assert!(off[0] <= 0.1 + 1e-9, "{off:?}");
    assert!(off[1] < 1e-9, "{off:?}");
}

#[test]
fn a_split_joined_again_gives_the_same_points() {
    let points: Vec<_> = [
        (0, 1.0, 0.5, 0.4),
        (240, 1.0, -0.5, 0.0),
        (240, 7.0, -0.5, -1.0),
        (700, 2.0, 0.25, 0.0),
        (960, 2.0, 0.25, 0.8),
    ]
    .iter()
    .map(|&(time, x, y, curve)| {
        Breakpoint::new(BeatTime(time), x)
            .with_rest([y])
            .curved(curve)
    })
    .collect();
    let lanes = floats().split(&points);
    assert!(lanes.iter().all(|lane| lane.len() == points.len()));
    let again = floats().join(&lanes, |_| 0);
    // The last point's curve and one between two equal places bend nothing, so they may go.
    let shape = |points: &[Breakpoint]| -> Vec<_> {
        points
            .iter()
            .map(|p| (p.time, p.value, p.rest.clone()))
            .collect()
    };
    assert_eq!(shape(&again), shape(&points));
    assert_eq!(again[0].curve, 0.4);
    assert_eq!(again[2].curve, -1.0);
}

#[test]
fn a_smooth_circle_splits_into_straight_lines_near_it() {
    let circle: Vec<_> = (0..=8_u64)
        .map(|i| {
            let turn = (i % 8) as f64 / 8.0 * std::f64::consts::TAU;
            Breakpoint::new(BeatTime(i * 480), 5.0 + 5.0 * turn.cos())
                .with_rest([turn.sin()])
                .smooth()
        })
        .collect();
    let lane = floats();
    let lanes = lane.split(&circle);
    assert_eq!(lanes[0].len(), 17, "each stretch halved once");
    let path = LaneReader::new(lane.numbers.clone(), &circle);
    for (i, points) in lanes.iter().enumerate() {
        let own = LaneReader::new(vec![lane.numbers[i].clone()], points);
        let range = lane.numbers[i].spec.max - lane.numbers[i].spec.min;
        for tick in 0..3841 {
            let a = path.read(&circle, tick as f64).unwrap()[i];
            let b = own.read(points, tick as f64).unwrap()[0];
            assert!((a - b).abs() / range < 0.0125, "{i} at {tick}: {a} {b}");
        }
    }
}

fn region(start: u64, end: u64, loop_start: u64, loop_end: u64, looping: bool) -> Region {
    Region {
        start: BeatTime(start),
        end: BeatTime(end),
        loop_start: BeatTime(loop_start),
        loop_end: BeatTime(loop_end),
        looping,
    }
    .normalised()
}

#[test]
fn a_lane_with_its_own_loop_is_written_out_as_one_pass_of_the_other_hears_it() {
    let points = line(&[(0, 0.0, 0.0), (480, 10.0, 0.5), (960, 5.0, 0.0)]);
    let reader = LaneReader::new(vec![number([0.0, 10.0], FieldType::Float)], &points);
    for own in [
        region(0, 960, 0, 960, true),
        region(0, 700, 0, 700, true),
        region(240, 960, 480, 960, true),
        region(600, 960, 0, 960, true),
        region(100, 800, 0, 960, false),
    ] {
        for within in [
            region(0, 3840, 0, 3840, true),
            region(960, 3840, 0, 3840, true),
            region(0, 2000, 0, 1000, false),
        ] {
            let line = reader.replayed(&points, own, within);
            AutomationEnvelope::validate_points(&line).unwrap();
            let written = LaneReader::new(reader.numbers().to_vec(), &line);
            for elapsed in (3..within.first_length().max(within.period())).step_by(7) {
                let at = within.position_after(elapsed as f64, 1);
                let heard = own.position_after(elapsed as f64, 1);
                let (a, b) = (
                    written.read(&line, at).unwrap()[0],
                    reader.read(&points, heard).unwrap()[0],
                );
                assert!(
                    (a - b).abs() < 0.3,
                    "{own:?} in {within:?} at {elapsed}: {a} {b}"
                );
            }
        }
    }
}

#[test]
fn a_loop_far_shorter_than_the_other_stops_before_it_makes_millions_of_points() {
    let points = line(&[(0, 0.0, 0.0), (1, 10.0, 0.0)]);
    let reader = LaneReader::new(vec![number([0.0, 10.0], FieldType::Float)], &points);
    let hour = region(0, 7_000_000, 0, 7_000_000, true);
    let line = reader.replayed(&points, region(0, 1, 0, 1, true), hour);
    assert!(line.len() <= 2001, "{}", line.len());
}

#[test]
fn a_cut_holds_every_number_and_a_seam_puts_whole_points_back() {
    let points: Vec<_> = [(0, 0.0, -1.0), (960, 10.0, 1.0)]
        .iter()
        .map(|&(time, x, y)| Breakpoint::new(BeatTime(time), x).with_rest([y]))
        .collect();
    let reader = LaneReader::new(floats().numbers, &points);
    let cut = reader.edge(&points, BeatTime(480)).unwrap();
    assert_eq!(cut.arriving.numbers().collect::<Vec<_>>(), [5.0, 0.0]);
    let copied = reader.range(&points, &(BeatTime(240)..BeatTime(720)));
    let shape = |points: &[Breakpoint]| -> Vec<_> {
        points
            .iter()
            .map(|p| (p.time.ticks(), p.value, p.rest[0]))
            .collect()
    };
    assert_eq!(shape(&copied), [(0, 2.5, -0.5), (480, 7.5, 0.5)]);
    let mut landed = vec![
        Breakpoint::new(BeatTime(240), 9.0).with_rest([0.0]),
        Breakpoint::new(BeatTime(480), 9.0).with_rest([0.5]),
    ];
    reader.seam(&points, &mut landed, BeatTime(240)..BeatTime(480), true);
    assert_eq!(
        shape(&landed),
        [
            (240, 2.5, -0.5),
            (240, 9.0, 0.0),
            (480, 9.0, 0.5),
            (480, 5.0, 0.0)
        ]
    );
}

/// Four beats of a circle, a smooth place every half beat.
fn circle() -> (LaneNumbers, Vec<Breakpoint>) {
    let lane = floats();
    let points = figure_points(Figure::Circle, 3840, &lane.numbers);
    assert!(points.iter().all(|point| point.way == Way::Smooth));
    (lane, points)
}

/// `points` with `change` made to a copy of `range`, which goes back where it was as a paste does.
fn put_back(
    lane: &LaneNumbers,
    points: &[Breakpoint],
    range: std::ops::Range<u64>,
    change: impl FnOnce(&mut Vec<Breakpoint>),
) -> Vec<Breakpoint> {
    let reader = LaneReader::new(lane.numbers.clone(), points);
    let range = BeatTime(range.start)..BeatTime(range.end);
    let mut copied = reader.range(points, &range);
    for point in &mut copied {
        point.time = BeatTime(point.time.ticks() + range.start.ticks());
    }
    change(&mut copied);
    reader.seam(points, &mut copied, range.clone(), true);
    let mut written = points.to_vec();
    crate::edit::PointReplacement::KeepEdges.replace_points(
        &mut written,
        &(range.start..BeatTime(range.end.ticks() + 1)),
        copied,
    );
    written
}

#[test]
fn a_smooth_path_put_back_where_it_was_copied_stays_as_it_was() {
    let (lane, points) = circle();
    // Inside one stretch, over one place, over several, and from a place to a cut and back.
    for range in [
        1080..1320,
        1080..1700,
        700..3000,
        960..1700,
        1080..1920,
        0..3840,
    ] {
        let written = put_back(&lane, &points, range.clone(), |_| {});
        assert_eq!(written, points, "{range:?}");
    }
}

#[test]
fn a_copy_that_leaves_the_path_on_the_way_is_cut_only_at_the_other_end() {
    let (lane, points) = circle();
    // The places at 960, 1440, 1920, 2400 and 2880 lie inside, and the last of them moves.
    let written = put_back(&lane, &points, 700..3000, |copied| {
        copied[5].value += 0.25;
    });
    let times = |points: &[Breakpoint]| points.iter().map(|p| p.time.ticks()).collect::<Vec<_>>();
    assert_eq!(
        times(&written),
        [0, 480, 960, 1440, 1920, 2400, 2880, 3000, 3360, 3840]
    );
    // Up to the place two before it, where the path starts to bend towards it, nothing moved.
    let read = |points: &[Breakpoint], ticks: u64| {
        LaneReader::new(lane.numbers.clone(), points)
            .read(points, ticks as f64)
            .unwrap()
    };
    for ticks in 0..=1920 {
        assert_eq!(read(&written, ticks), read(&points, ticks), "at {ticks}");
    }
    // One that starts elsewhere jumps there.
    let written = put_back(&lane, &points, 700..3000, |copied| {
        copied[0].value += 0.25;
    });
    assert_eq!(
        times(&written),
        [0, 480, 700, 700, 960, 1440, 1920, 2400, 2880, 3360, 3840]
    );
}
