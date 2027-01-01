use super::*;

fn moves(band: [f64; 2], now: Option<f64>, step: f64) -> Moves {
    let travel = Travel {
        hand: 0.5,
        band,
        now,
        step,
    };
    Moves {
        travel,
        ink: Color::WHITE,
    }
}

const WELL: Rectangle = Rectangle {
    x: 1.0,
    y: 1.0,
    width: 100.0,
    height: 18.0,
};

#[test]
fn the_band_lies_along_the_foot_and_the_line_stands_on_it() {
    let marks = moves([0.25, 0.75], Some(0.5), 0.0).along(WELL, WELL.height);
    let [band, line] = marks[..] else {
        panic!("{marks:?}")
    };
    assert_eq!((band.x, band.width), (26.0, 50.0));
    assert_eq!((band.y, band.height), (16.0, 3.0));
    assert_eq!((line.x, line.width), (50.0, 2.0));
    assert_eq!((line.y, line.height), (1.0, 18.0));
}

/// Whole at either end, where half of it would fall outside the well.
#[test]
fn the_line_stays_inside_the_well() {
    for (now, x) in [(0.0, 1.0), (1.0, 99.0)] {
        let marks = moves([0.0, 1.0], Some(now), 0.0).along(WELL, WELL.height);
        assert_eq!(marks[1].x, x);
    }
}

#[test]
fn the_band_of_a_stepped_number_is_parted_at_each_step_it_crosses() {
    let pieces = |step| moves([0.25, 0.75], None, step).along(WELL, 6.0);
    let eighths = pieces(0.125);
    let starts: Vec<_> = eighths.iter().map(|piece| piece.x).collect();
    assert_eq!(starts, [26.0, 39.0, 51.5, 64.0]);
    // Steps too close to part it leave it whole.
    assert_eq!(pieces(0.01).len(), 1);
}

#[test]
fn a_control_moved_by_nothing_has_no_band() {
    assert!(moves([0.5; 2], None, 0.0).along(WELL, 6.0).is_empty());
}
