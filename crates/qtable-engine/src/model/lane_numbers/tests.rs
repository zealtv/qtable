use super::*;

fn number(min: f64, max: f64, kind: ParameterKind, axis: Axis) -> LaneNumber {
    LaneNumber {
        spec: ParameterSpec {
            name: "n".into(),
            min,
            max,
            default: min,
            kind,
            unit: Unit::None,
        },
        axis,
    }
}

fn float(min: f64, max: f64) -> LaneNumber {
    number(min, max, ParameterKind::Continuous, Axis::Continuous)
}

fn int(min: f64, max: f64) -> LaneNumber {
    let step = ParameterKind::Quantised { step: 1.0 };
    number(min, max, step, Axis::Stepped)
}

fn place(time: u64, x: f64, y: f64) -> Breakpoint {
    Breakpoint::new(BeatTime(time), x).with_rest([y])
}

fn read(points: &[Breakpoint], ticks: f64) -> (f64, f64) {
    let reader = LaneReader::new(vec![float(-10.0, 10.0), float(-10.0, 10.0)], points);
    let values = reader.read(points, ticks).unwrap();
    (values[0], values[1])
}

fn near(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
}

#[test]
fn a_lane_of_one_number_reads_as_the_envelope_does_to_the_bit() {
    let envelope = |points: &[Breakpoint]| AutomationEnvelope {
        target: ArgumentRef::probe_level(TrackId(1)),
        points: points.to_vec(),
        region: None,
    };
    for points in [
        vec![],
        vec![(100, 0.3, 0.0)],
        vec![
            (10, 0.1, 0.7),
            (50, 2.9, 0.0),
            (50, 1.1, -0.4),
            (90, 0.2, 0.0),
        ],
    ] {
        let points: Vec<_> = points
            .into_iter()
            .map(|(time, value, curve)| Breakpoint::new(BeatTime(time), value).curved(curve))
            .collect();
        for axis in [Axis::Continuous, Axis::Stepped, Axis::Discrete] {
            let number = number(0.0, 3.0, ParameterKind::Continuous, axis);
            let reader = LaneReader::new(vec![number], &points);
            for half in 0..240 {
                let ticks = f64::from(half) / 2.0;
                assert_eq!(
                    reader
                        .read(&points, ticks)
                        .map(|values| values[0].to_bits()),
                    envelope(&points).value_at(ticks, axis).map(f64::to_bits),
                    "{axis:?} at {ticks}"
                );
            }
        }
    }
}

#[test]
fn corners_join_by_straight_lines_paced_alike_in_every_number() {
    let points = [place(0, 0.0, 4.0).curved(0.5), place(100, 1.0, 0.0)];
    assert_eq!(read(&points, 0.0), (0.0, 4.0));
    assert_eq!(read(&points, 50.0), (0.0625, 3.75));
    assert_eq!(read(&points, 200.0), (1.0, 0.0));
    // A jump: two points at one time.
    let jump = [
        place(0, 0.0, 0.0),
        place(100, 1.0, 1.0),
        place(100, 5.0, 1.0),
    ];
    assert_eq!(read(&jump, 99.0), (0.99, 0.99));
    assert_eq!(read(&jump, 100.0), (5.0, 1.0));
    // An Int beside a Float reads whole while the other doesn't.
    let reader = LaneReader::new(vec![int(0.0, 9.0), float(0.0, 9.0)], &points);
    assert_eq!(reader.read(&points, 100.0 * 0.5_f64.powf(0.2)), {
        let pace = (0.5_f64.powf(0.2)).powf(4.0);
        Some([1.0, 4.0 - 4.0 * pace, 0.0, 0.0])
    });
}

#[test]
fn a_smooth_point_is_passed_half_the_way_between_its_neighbours() {
    let points = [
        place(0, 0.0, 0.0),
        place(100, 1.0, 1.0).smooth(),
        place(200, 2.0, 0.0),
    ];
    // Leaving a corner along the chord and arriving by half of (2, 0):
    // y = 1 * h01 + 1 * h10 + 0 * h11 at the middle.
    assert!(near(read(&points, 50.0), (0.5, 0.625)));
    assert!(near(read(&points, 100.0), (1.0, 1.0)));
    // The curve doesn't turn at the point: the two sides move alike beside it.
    let (before, after) = (read(&points, 99.0), read(&points, 101.0));
    assert!((before.1 - after.1).abs() < 1e-3, "{before:?} {after:?}");
    // The pace moves along the same path.
    let paced = [
        points[0].clone().curved(0.5),
        points[1].clone(),
        points[2].clone(),
    ];
    let at = 100.0 * 0.5_f64.powf(0.25);
    assert!(near(read(&paced, at), (0.5, 0.625)));
}

#[test]
fn a_hold_never_moves_whatever_its_points_say() {
    let points = [
        place(0, 0.0, 0.0).smooth(),
        place(100, 1.0, 2.0).smooth(),
        place(200, 1.0, 2.0).smooth(),
        place(300, 3.0, 0.0).smooth(),
    ];
    for ticks in 100..=200 {
        assert_eq!(read(&points, f64::from(ticks)), (1.0, 2.0), "{ticks}");
    }
    // Beside the hold a smooth point is a corner.
    assert!(near(read(&points, 50.0), (0.5, 1.0)));
}

#[test]
fn a_jump_cuts_a_smooth_path() {
    let points = [
        place(0, 0.0, 0.0).smooth(),
        place(100, 1.0, 2.0).smooth(),
        place(100, 5.0, 5.0).smooth(),
        place(200, 6.0, 0.0).smooth(),
    ];
    assert!(near(read(&points, 50.0), (0.5, 1.0)));
    assert!(near(read(&points, 150.0), (5.5, 2.5)));
}

/// A circle of radius 1, closed, in `points` smooth points.
fn circle(points: u64) -> Vec<Breakpoint> {
    (0..=points)
        .map(|i| {
            let turn = (i % points) as f64 / points as f64 * std::f64::consts::TAU;
            place(i * 100, turn.cos(), turn.sin()).smooth()
        })
        .collect()
}

#[test]
fn eight_smooth_points_make_a_circle_with_no_corner_where_it_closes() {
    let circle = circle(8);
    for ticks in 0..=800 {
        let (x, y) = read(&circle, f64::from(ticks));
        assert!((x.hypot(y) - 1.0).abs() < 0.011, "{ticks}: {}", x.hypot(y));
    }
    // It leaves and comes back straight up, where an open run would cut the corner.
    let (leaving, arriving) = (read(&circle, 1.0), read(&circle, 799.0));
    assert!((leaving.0 - 1.0).abs() < 1e-4 && (arriving.0 - 1.0).abs() < 1e-4);
}

#[test]
fn a_number_moves_where_its_ends_differ_or_a_smooth_path_swings() {
    let reader = |points: &[Breakpoint]| {
        LaneReader::new(vec![float(-10.0, 10.0), float(-10.0, 10.0)], points)
    };
    let corners = [
        place(0, 0.0, 0.0),
        place(100, 1.0, 0.0),
        place(100, 1.0, 5.0),
    ];
    let moves = |points: &[Breakpoint]| -> Vec<[bool; 2]> {
        let reader = reader(points);
        (0..points.len() - 1)
            .map(|left| [0, 1].map(|number| reader.moves(points, left, number)))
            .collect()
    };
    assert_eq!(moves(&corners), [[true, false], [false, true]]);
    // Over the top of an arc Y ends where it began, and swings between.
    let arc = [
        place(0, 0.0, 0.0),
        place(100, 1.0, 1.0).smooth(),
        place(200, 2.0, 1.0).smooth(),
        place(300, 3.0, 0.0),
    ];
    assert_eq!(moves(&arc), [[true, true]; 3]);
    assert!(read(&arc, 150.0).1 > 1.1);
}

#[test]
fn a_smooth_path_is_held_to_its_arguments_ranges() {
    let points = [
        place(0, 0.0, 0.0),
        place(100, 1.0, 1.0).smooth(),
        place(200, 2.0, 1.0).smooth(),
        place(300, 3.0, 0.0),
    ];
    let reader = LaneReader::new(vec![float(0.0, 3.0), float(0.0, 1.0)], &points);
    let highest = (0..=300)
        .map(|ticks| reader.read(&points, f64::from(ticks)).unwrap()[1])
        .fold(0.0, f64::max);
    assert_eq!(highest, 1.0);
}

#[test]
fn a_point_of_three_or_four_numbers_reads_them_all() {
    let points = [
        Breakpoint::new(BeatTime(0), 0.0).with_rest([1.0, 2.0, 3.0]),
        Breakpoint::new(BeatTime(100), 1.0).with_rest([1.0, 0.0, 7.0]),
    ];
    let reader = LaneReader::new(vec![float(0.0, 9.0); 4], &points);
    assert_eq!(reader.read(&points, 50.0), Some([0.5, 1.0, 1.0, 5.0]));
}

#[test]
fn an_end_of_a_span_has_room_as_far_as_the_other_and_every_other_number_its_whole_range() {
    let lane = |kind| LaneNumbers {
        kind,
        numbers: vec![float(-10.0, 10.0), float(-10.0, 10.0)],
        arguments: Vec::new(),
        colour: None,
    };
    let point = place(0, -2.0, 5.0);
    let span = lane(Some(JointKind::Span));
    assert_eq!(span.room(&point, 0), [-10.0, 5.0]);
    assert_eq!(span.room(&point, 1), [-2.0, 10.0]);
    for kind in [None, Some(JointKind::Xy)] {
        let own = lane(kind);
        assert_eq!([0, 1].map(|n| own.room(&point, n)), [[-10.0, 10.0]; 2]);
    }
}
