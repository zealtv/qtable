use super::*;

const WELL: Rectangle = Rectangle {
    x: 0.0,
    y: 0.0,
    width: 102.0,
    height: 20.0,
};

/// The well is 100 px inside its frame, so an end at 0.3 stands at 31.
#[test]
fn a_press_takes_an_end_in_reach_and_the_bar_between() {
    let ends = [0.3, 0.7];
    for (x, taken) in [
        (2.0, Grip::Low),
        (31.0, Grip::Low),
        (37.0, Grip::Low),
        (38.0, Grip::Slide),
        (64.0, Grip::Slide),
        (65.0, Grip::High),
        (100.0, Grip::High),
    ] {
        assert_eq!(grip(WELL, ends, x), taken, "at {x}");
    }
    // Under 12 px of bar the reaches meet, and the nearer end takes the press.
    for (x, taken) in [(35.0, Grip::Low), (37.0, Grip::High)] {
        assert_eq!(grip(WELL, [0.3, 0.41], x), taken, "at {x}");
    }
    // Together, from either side, also at the limits.
    for at in [0.0, 0.3, 1.0] {
        let x = 1.0 + 100.0 * at as f32;
        assert_eq!(grip(WELL, [at; 2], x - 0.5), Grip::Low);
        assert_eq!(grip(WELL, [at; 2], x + 0.5), Grip::High);
    }
}

#[test]
fn the_figures_stand_outside_their_ends_and_stop_where_there_is_no_room() {
    let place = |ends| figures(WELL, ends, [24.0; 2], 36.0).map(|figure| figure.area.x.round());
    assert_eq!(place([0.4, 0.6]), [41.0 - 1.0 - 24.0, 61.0 + 1.0]);
    // At the well's edges, on the bar.
    assert_eq!(place([0.0, 1.0]), [1.0, 77.0]);
    assert_eq!(place([0.1, 0.9]), [1.0, 77.0]);
    // A narrow window at a limit has the other figure beside the room of the first.
    assert_eq!(place([0.0, 0.05]), [1.0, 37.0]);
    assert_eq!(place([0.95, 1.0]), [41.0, 77.0]);
}

/// Wherever the ends are, both figures stand on the control and off each other, and a small move of an end
/// moves neither by more.
#[test]
fn both_figures_always_show_and_neither_jumps() {
    for (widths, most) in [([24.0, 24.0], 36.0), ([50.0, 31.0], 50.0)] {
        let place = |low: i32, high: i32| {
            let ends = [low, high].map(|end| f64::from(end) / 200.0);
            figures(WELL, ends, widths, most).map(|figure| figure.area.x)
        };
        for low in 0..=200 {
            for high in low..=200 {
                let [first, second] = place(low, high);
                assert!(first >= 1.0 && first + widths[0] <= second + 0.01);
                assert!(second + widths[1] <= 101.01, "{low} {high}");
                for (to_low, to_high) in [(low + 1, high), (low, high + 1), (low + 1, high + 1)] {
                    if to_low > to_high || to_high > 200 {
                        continue;
                    }
                    let [near, far] = place(to_low, to_high);
                    let moved = (near - first).abs().max((far - second).abs());
                    assert!(moved <= 0.51, "{low} {high}: {moved}");
                }
            }
        }
    }
}

/// Two long numbers share the well: decimals go first, by how many digits there are and not by which.
#[test]
fn a_figure_too_long_for_its_half_loses_decimals_and_only_then_its_end() {
    assert_eq!(fitted("0.4831", 40.0), "0.4831");
    let decimals = |text: &str| fitted(text, 45.0).split_once('.').map(|(_, d)| d.len());
    assert!(decimals("18888.8888") < Some(4));
    assert_eq!(decimals("18888.8888"), decimals("11111.1111"));
    assert!(fitted("-123456789", 45.0).ends_with(ELLIPSIS));
    assert_eq!(most(WELL, 80.0), 50.0);
}

#[test]
fn the_thirds_fill_the_control_but_for_the_lines_between() {
    let [low, slide, high] = thirds(Size::new(98.0, 20.0));
    assert_eq!((low.x, low.width), (0.0, 32.0));
    assert_eq!((slide.x, slide.width), (33.0, 32.0));
    assert_eq!((high.x, high.width), (66.0, 32.0));
}

/// A number box over one figure leaves the other where it was: with the ends together at the top, low's
/// stands clear of high's.
#[test]
fn a_figure_under_a_box_keeps_its_room() {
    let span = |drawn| Span {
        ends: [1.0; 2],
        nudge: Nudge::NORMALIZED,
        clip: None,
        figures: ["1.00", "1.00"].map(Into::into),
        drawn,
        room: 36.0,
    };
    let places = span([true; 2]).figure_places(WELL);
    assert_eq!(span([true, false]).figure_places(WELL), places);
    let [low, high] = places;
    assert!(low.area.x + low.area.width <= high.area.x);
    let over = high.area.center();
    assert_eq!(span([true; 2]).figure_at(WELL, over), Some(1));
    assert_eq!(span([true, false]).figure_at(WELL, over), None);
}

/// Each character takes the ink of what it stands on, and one over an end that of the well.
#[test]
fn a_figure_over_an_end_is_inked_by_what_is_under_it() {
    let text = || "0.4831".to_owned();
    let whole = width_kept("0.4831", face());
    let over = |bar: [f32; 2]| inked(text(), 10.0, bar);
    assert_eq!(over([0.0, 90.0]), [(text(), 10.0, true)]);
    assert_eq!(over([50.0, 90.0]), [(text(), 10.0, false)]);
    let cut = 10.0 + width_kept("0.4", face()) - 1.0;
    let parts = over([cut, 90.0]);
    let place = 10.0 + width_kept("0.4", face());
    assert_eq!(
        parts,
        [("0.4".into(), 10.0, false), ("831".into(), place, true)]
    );
    let ink = |bar| over(bar).iter().map(|part| part.2).collect::<Vec<_>>();
    assert_eq!(ink([0.0, 10.0 + whole - 1.0]), [true, false]);
}
