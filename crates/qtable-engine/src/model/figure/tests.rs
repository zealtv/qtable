use super::*;
use crate::model::{Axis, LaneReader, ParameterKind, ParameterSpec, Unit};

fn axis(min: f64, max: f64, kind: ParameterKind) -> LaneNumber {
    LaneNumber {
        spec: ParameterSpec {
            name: "".into(),
            min,
            max,
            default: min,
            kind,
            unit: Unit::None,
        },
        axis: Axis::Continuous,
    }
}

fn axes() -> Vec<LaneNumber> {
    vec![
        axis(-1.0, 1.0, ParameterKind::Continuous),
        axis(-1.0, 1.0, ParameterKind::Continuous),
    ]
}

/// The most that a figure played over `span` strays from `truth`, in parts of the radius.
fn strays(figure: Figure, span: u64, truth: impl Fn([f64; 2], f64) -> f64) -> f64 {
    let points = figure_points(figure, span, &axes());
    let reader = LaneReader::new(axes(), &points);
    (0..=span)
        .map(|tick| {
            let at = reader.read(&points, tick as f64).unwrap();
            truth([at[0], at[1]], tick as f64 / span as f64)
        })
        .fold(0.0, f64::max)
}

#[test]
fn a_circle_stays_within_a_hundredth_of_its_radius_and_goes_round_evenly() {
    let points = figure_points(Figure::Circle, 3840, &axes());
    assert_eq!(points.len(), 9, "eight points a turn, and the end");
    assert!(points.iter().all(|p| *p == p.clone().smooth()));
    let off = strays(Figure::Circle, 3840, |[x, y], _| (x.hypot(y) - 1.0).abs());
    assert!((0.008..0.01).contains(&off), "{off}");
    // By the right, and at each moment where an even turn would be.
    let late = strays(Figure::Circle, 3840, |[x, y], part| {
        (x - (TAU * part).sin()).hypot(y - (TAU * part).cos())
    });
    assert!(late < 0.02, "{late}");
}

#[test]
fn a_figure_of_eight_stays_within_a_hundredth_and_crosses_itself_in_the_middle() {
    let points = figure_points(Figure::Eight, 3840, &axes());
    let off = strays(Figure::Eight, 3840, |[x, y], part| {
        let turn = TAU * part;
        (x - (2.0 * turn).sin()).hypot(y - turn.cos())
    });
    assert!(off < 0.02, "{off}");
    for point in [&points[4], &points[12]] {
        assert!(point.numbers().all(|n| n.abs() < 1e-9), "{point:?}");
    }
}

#[test]
fn every_figure_fills_its_ranges_and_keeps_to_their_steps() {
    let steps = vec![
        axis(0.0, 7.0, ParameterKind::Quantised { step: 1.0 }),
        axis(20.0, 20_000.0, ParameterKind::Continuous),
    ];
    for figure in Figure::ALL {
        for span in [MIN_SHAPE_SPAN, 240, 3841] {
            let points = figure_points(figure, span, &steps);
            assert_eq!(points.first().unwrap().time, BeatTime(0));
            assert_eq!(points.last().unwrap().time, BeatTime(span));
            assert!(points.windows(2).all(|w| w[0].time < w[1].time));
            for (number, axis) in steps.iter().enumerate() {
                let of = |p: &Breakpoint| p.number(number);
                let least = points.iter().map(of).fold(f64::INFINITY, f64::min);
                let most = points.iter().map(of).fold(f64::NEG_INFINITY, f64::max);
                assert_eq!((least, most), (axis.spec.min, axis.spec.max), "{figure:?}");
                assert!(points.iter().all(|p| axis.spec.check(of(p)) == Ok(of(p))));
            }
        }
        assert!(figure_points(figure, MIN_SHAPE_SPAN - 1, &steps).is_empty());
    }
    let round = figure_points(Figure::Circle, 960, &steps);
    let numbers = |p: &Breakpoint| p.numbers().collect::<Vec<_>>();
    assert_eq!(numbers(&round[0]), numbers(&round[8]), "it closes");
}
