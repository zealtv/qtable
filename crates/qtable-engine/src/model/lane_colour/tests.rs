use super::*;

/// A colour's lane whose arguments are `count` Floats from 0 to 1, or Ints to 255.
fn lane(model: ColourModel, count: usize, kind: FieldType) -> LaneNumbers {
    let arguments = ["r", "g", "b", "a"].iter().take(count).map(|key| {
        let max = if kind == FieldType::Int { 255.0 } else { 1.0 };
        let field = FieldDef {
            range: Some([0.0, max]),
            ..FieldDef::new(FieldKey((*key).into()), kind, true)
        };
        let argument = ArgumentRef {
            device: DeviceRef::Chain(DeviceId(1)),
            parameter: ParameterKey("glow".into()),
            field: field.key.clone(),
        };
        let held = LaneNumber {
            spec: field.spec(),
            axis: field.axis(),
        };
        (argument, held)
    });
    let control = ColourControl {
        model,
        ..ColourControl::new(ColourSize::Swatch)
    };
    LaneNumbers::new(Some(JointKind::Colour(control)), arguments)
}

fn rgb() -> LaneNumbers {
    lane(ColourModel::Rgb, 3, FieldType::Float)
}

fn hsv() -> LaneNumbers {
    lane(ColourModel::Hsv, 3, FieldType::Float)
}

fn point(time: u64, numbers: [f64; 4], way: Way) -> Breakpoint {
    Breakpoint {
        way,
        ..Breakpoint::new(BeatTime(time), numbers[0]).with_rest(&numbers[1..])
    }
}

const RED: [f64; 4] = [0.0, 1.0, 1.0, 1.0];
const GREEN: [f64; 4] = [120.0, 1.0, 1.0, 1.0];
const BLUE: [f64; 4] = [240.0, 1.0, 1.0, 1.0];
const GREY: [f64; 4] = [0.0, 0.0, 0.5, 1.0];

/// What `lane` sends `part` of the way from `a` to `b`, 1000 ticks apart.
fn sent(lane: &LaneNumbers, (a, b, way): ([f64; 4], [f64; 4], Way), part: f64) -> Vec<f64> {
    let points = [point(0, a, way), point(1000, b, Way::Plain)];
    lane.check(&points).unwrap();
    let values = lane.reader(&points).sent(&points, part * 1000.0).unwrap();
    values[..lane.arguments.len()].into()
}

#[track_caller]
fn near(found: &[f64], expected: &[f64], by: f64) {
    assert_eq!(found.len(), expected.len());
    let close = found.iter().zip(expected).all(|(a, b)| (a - b).abs() <= by);
    assert!(close, "{found:?} isn't {expected:?}");
}

#[test]
fn a_point_holds_the_colour_whatever_is_sent() {
    for model in ColourModel::ALL {
        for count in [3, 4] {
            for kind in [FieldType::Float, FieldType::Int] {
                let lane = lane(*model, count, kind);
                assert_eq!(lane.numbers.len(), 4);
                assert_eq!(lane.held().len(), count);
            }
        }
    }
    let orange = [32.0, 1.0, 1.0, 0.5];
    near(&rgb().values_of(&orange), &[1.0, 32.0 / 60.0, 0.0], 1e-12);
    near(&hsv().values_of(&orange), &[32.0 / 360.0, 1.0, 1.0], 1e-12);
    let ints = lane(ColourModel::Rgb, 4, FieldType::Int);
    assert_eq!(ints.values_of(&orange), [255.0, 136.0, 0.0, 128.0]);
}

/// The middle of red to green and of green to blue, worked out apart from this code with the matrices
/// of CSS Color 4.
#[test]
fn direct_blends_in_oklab_and_is_held_to_what_a_screen_shows() {
    near(
        &sent(&rgb(), (RED, GREEN, Way::Plain), 0.5),
        &[0.81630, 0.66036, 0.00177],
        2e-4,
    );
    let middle = sent(&rgb(), (GREEN, BLUE, Way::Plain), 0.5);
    near(&middle, &[0.00000, 0.66550, 0.74798], 2e-4);
    assert_eq!(middle[0], 0.0, "red would be under nothing");
}

#[test]
fn rgb_puts_each_channel_on_a_line() {
    near(
        &sent(&rgb(), (RED, GREEN, Way::Rgb), 0.25),
        &[0.75, 0.25, 0.0],
        1e-12,
    );
    near(
        &sent(&rgb(), (GREY, BLUE, Way::Rgb), 0.5),
        &[0.25, 0.25, 0.75],
        1e-12,
    );
}

#[test]
fn the_wheel_goes_the_way_it_is_told() {
    let hue = |a: f64, b: f64, way, part| {
        let at = |hue| [hue, 1.0, 1.0, 1.0];
        sent(&hsv(), (at(a), at(b), way), part)[0] * 360.0
    };
    // Red to green through yellow, or through blue.
    near(
        &sent(&rgb(), (RED, GREEN, Way::WheelShort), 0.5),
        &[1.0, 1.0, 0.0],
        1e-9,
    );
    near(
        &sent(&rgb(), (RED, GREEN, Way::WheelLong), 0.5),
        &[0.0, 0.0, 1.0],
        1e-9,
    );
    // 350 to 10 the short way is 20 degrees of travel, through 0.
    for (part, expected) in [(0.25, 355.0), (0.75, 5.0)] {
        near(
            &[hue(350.0, 10.0, Way::WheelShort, part)],
            &[expected],
            1e-9,
        );
        near(
            &[hue(10.0, 350.0, Way::WheelShort, 1.0 - part)],
            &[expected],
            1e-9,
        );
    }
    let top = hue(350.0, 10.0, Way::WheelShort, 0.5);
    assert!(top.min(360.0 - top) < 1e-9, "{top}");
    near(&[hue(350.0, 10.0, Way::WheelLong, 0.5)], &[180.0], 1e-9);
    // The same hue twice is a whole turn the long way and none the short way.
    near(&[hue(90.0, 90.0, Way::WheelLong, 0.25)], &[180.0], 1e-9);
    near(&[hue(90.0, 90.0, Way::WheelShort, 0.25)], &[90.0], 1e-9);
    // From 360 down to 0 is a turn the other way.
    near(&[hue(360.0, 0.0, Way::WheelLong, 0.25)], &[270.0], 1e-9);
}

#[test]
fn grey_and_black_lend_no_hue() {
    let red_over = |values: &[f64]| values[0] - values[1].max(values[2]);
    for way in [Way::Plain, Way::Rgb, Way::WheelShort, Way::WheelLong] {
        for grey in [GREY, [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]] {
            for step in 0..=100 {
                let part = f64::from(step) / 100.0;
                for fade in [(grey, BLUE, way), (BLUE, grey, way)] {
                    let values = sent(&rgb(), fade, part);
                    assert!(red_over(&values) < 1e-6, "{fade:?} at {part}: {values:?}");
                }
            }
        }
    }
    // It is blue all the way, only paler.
    let middle = sent(&hsv(), (GREY, BLUE, Way::WheelShort), 0.5);
    near(&middle, &[240.0 / 360.0, 0.5, 0.75], 1e-9);
}

#[test]
fn a_clear_end_doesnt_tint_the_middle() {
    let clear_green = [120.0, 1.0, 1.0, 0.0];
    let alpha = lane(ColourModel::Rgb, 4, FieldType::Float);
    for way in [Way::Plain, Way::Rgb] {
        let middle = sent(&alpha, (RED, clear_green, way), 0.5);
        near(&middle, &[1.0, 0.0, 0.0, 0.5], 1e-6);
    }
    // With no alpha argument the point's alpha counts for nothing.
    let middle = sent(&rgb(), (RED, clear_green, Way::Rgb), 0.5);
    near(&middle, &[0.5, 0.5, 0.0], 1e-12);
    // Two clear ends have no weight to share.
    let clear_red = [0.0, 1.0, 1.0, 0.0];
    let middle = sent(&alpha, (clear_red, clear_green, Way::Rgb), 0.5);
    near(&middle, &[0.5, 0.5, 0.0, 0.0], 1e-12);
}

#[test]
fn a_points_own_colour_is_sent_as_it_is_stored() {
    let stored = [123.456, 0.321, 0.654, 1.0];
    for way in [Way::Plain, Way::Rgb, Way::WheelShort, Way::WheelLong] {
        for lane in [rgb(), hsv()] {
            let own = lane.values_of(&stored);
            assert_eq!(sent(&lane, (stored, BLUE, way), 0.0), own);
            assert_eq!(sent(&lane, (BLUE, stored, way), 1.0), own);
            assert_eq!(
                sent(&lane, (BLUE, stored, way), 2.0),
                own,
                "and held after it"
            );
        }
    }
}

/// Black keeps the hue it was given, and a fade between two colours that have none sends the hue of the
/// one it leaves.
#[test]
fn hue_as_a_number_holds_where_there_is_none_to_read() {
    let (black, white) = ([200.0, 1.0, 0.0, 1.0], [90.0, 0.0, 1.0, 1.0]);
    for way in [Way::Plain, Way::Rgb, Way::WheelShort, Way::WheelLong] {
        for part in [0.0, 0.3, 0.9] {
            let hue = sent(&hsv(), (black, white, way), part)[0] * 360.0;
            near(&[hue], &[200.0], 1e-9);
        }
        near(&[sent(&hsv(), (black, white, way), 1.0)[0]], &[0.25], 1e-12);
    }
}

#[test]
fn the_points_curve_paces_every_fade() {
    let bent = |way| {
        let points = [
            point(0, RED, way).curved(0.25),
            point(1000, GREEN, Way::Plain),
        ];
        rgb().reader(&points).sent(&points, 500.0).unwrap()
    };
    // A curve of a quarter squares the time.
    for way in [Way::Plain, Way::Rgb, Way::WheelShort, Way::WheelLong] {
        near(
            &bent(way)[..3],
            &sent(&rgb(), (RED, GREEN, way), 0.25),
            1e-9,
        );
    }
}

#[test]
fn a_cut_stretch_goes_the_way_the_whole_one_did() {
    for lane in [rgb(), hsv(), lane(ColourModel::Rgb, 4, FieldType::Float)] {
        for way in [Way::Plain, Way::Rgb, Way::WheelShort, Way::WheelLong] {
            for (a, b) in [
                (RED, GREEN),
                ([350.0, 0.8, 0.9, 0.2], [10.0, 0.5, 0.4, 1.0]),
                (BLUE, BLUE),
            ] {
                let old = [point(0, a, way), point(1000, b, Way::Plain)];
                let reader = lane.reader(&old);
                for cut in [1, 300, 500, 999] {
                    let edge = reader.edge(&old, BeatTime(cut)).unwrap();
                    let mut new = vec![old[0].clone(), edge.leaving, old[1].clone()];
                    reader.keep_ways(&old, &mut new);
                    let after = lane.reader(&new);
                    for ticks in (0..=1000).step_by(50) {
                        let ticks = f64::from(ticks);
                        let was = reader.sent(&old, ticks).unwrap();
                        let now = after.sent(&new, ticks).unwrap();
                        // Hue as a number goes round: its two ends are one.
                        let apart = |i: usize| {
                            let by = (was[i] - now[i]).abs();
                            if i == 0 { by.min((1.0 - by).abs()) } else { by }
                        };
                        assert!(
                            (0..4).all(|i| apart(i) < 1e-3),
                            "{way:?} {a:?} {b:?} cut at {cut}, {ticks}: {was:?} {now:?}"
                        );
                    }
                }
                // A copy that ends inside goes that far and no further.
                let copy = reader.range(&old, &(BeatTime(200)..BeatTime(400)));
                let own = lane.reader(&copy).sent(&copy, 100.0).unwrap();
                near(&own[1..3], &reader.sent(&old, 300.0).unwrap()[1..3], 1e-3);
            }
        }
    }
}

#[test]
fn moving_the_end_of_a_long_way_round_leaves_it_long() {
    let old = [
        point(0, RED, Way::WheelLong),
        point(1000, GREEN, Way::Plain),
    ];
    let mut new = old.clone();
    new[1].time = BeatTime(400);
    rgb().reader(&old).keep_ways(&old, &mut new);
    assert_eq!(new[0].way, Way::WheelLong);
}
