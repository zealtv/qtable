//! The lane of a span under a hand, through the canvas into the app: an end by its dot or its line, both by
//! the band between, and low never above high.
use super::several_numbers::Hand;
use super::*;
use crate::drafts::ClipField;
use crate::inspector::event_editor;
use crate::inspector::lane_kind::tests::{at, opening, place, spanned};

/// The band goes by the number after the last line's.
const BAND: usize = 2;

fn on(points: Vec<Breakpoint>) -> Hand {
    Hand::on_lane(spanned(mixed_project(), points), place("x"))
}

fn hand() -> Hand {
    on(opening())
}

/// The middle of the band at `ticks`.
fn band(hand: &Hand, ticks: u64) -> (f32, f32) {
    let [low, high] = [0, 1].map(|number| hand.on(number, ticks));
    (low.0, (low.1 + high.1) / 2.0)
}

/// How far on the plot `value` of the range is.
fn far(hand: &Hand, value: f64) -> f32 {
    hand.row(0).plot.height * (value / 100.0) as f32
}

fn near(points: &[Breakpoint], expected: &[Breakpoint]) {
    assert_eq!(points.len(), expected.len(), "{points:?}");
    for (point, expected) in points.iter().zip(expected) {
        assert_eq!(point.time, expected.time);
        for number in 0..2 {
            let by = point.number(number) - expected.number(number);
            assert!(by.abs() < 0.5, "{point:?} for {expected:?}");
        }
    }
}

fn ordered(points: &[Breakpoint]) {
    assert!(
        points.iter().all(|p| p.number(0) <= p.number(1)),
        "{points:?}"
    );
}

#[test]
fn both_ends_share_one_row_and_its_scale_with_the_band_between() {
    let hand = hand();
    let lane = hand.lane();
    let layout = lane.layout(bounds().size());
    assert!(layout.shared() && layout.picture.is_some());
    assert_eq!(hand.row(0).plot, hand.row(1).plot);
    assert!(hand.row(BAND).is_band() && !hand.row(1).is_band());
    let at = |at: (f32, f32)| lane.under(bounds().size(), Point::new(at.0, at.1));
    assert_eq!(at(hand.on(0, 480)), (0, Hit::Segment(0)));
    assert_eq!(at(hand.on(1, 480)), (1, Hit::Segment(0)));
    assert_eq!(at(band(&hand, 480)), (BAND, Hit::Segment(0)));
    assert_eq!(at(hand.on(1, 960)), (1, Hit::Point(1)));
    let above = hand.on(1, 480);
    assert_eq!(at((above.0, above.1 - 40.0)).1, Hit::Empty);
}

#[test]
fn a_dot_moves_its_own_end_and_stops_at_the_other() {
    for (number, by, stop) in [(0, 20.0, 80.0), (1, -20.0, 30.0)] {
        let mut hand = hand();
        let from = hand.on(number, 960);
        let up = far(&hand, by);
        let after = hand.once(|hand| hand.drag(from, (0.0, -up)));
        let mut expected = opening();
        *expected[1].number_mut(number) += by;
        near(&after, &expected);

        let mut hand = on(opening());
        let all = far(&hand, by * 5.0);
        let after = hand.once(|hand| hand.drag(from, (0.0, -all)));
        assert_eq!(after[1].number(number), stop);
        assert_eq!(after[1].number(1 - number), stop);
        ordered(&after);
    }
}

#[test]
fn a_dot_dragged_sideways_moves_both_ends_in_time() {
    let mut hand = hand();
    let from = hand.on(1, 960);
    let to = hand.row(0).x(BeatTime(1200));
    let after = hand.once(|hand| hand.drag(from, (to - from.0, 0.0)));
    let mut expected = opening();
    expected[1].time = BeatTime(1200);
    assert_eq!(after, expected);
}

#[test]
fn a_line_moves_its_end_of_two_points_and_stops_at_the_other_line() {
    let mut hand = hand();
    // Just under the line: a press on it adds a point.
    let line = hand.on(0, 480);
    let from = (line.0, line.1 + 3.0);
    let up = far(&hand, 10.0);
    let after = hand.once(|hand| hand.drag(from, (0.0, -up)));
    let mut expected = opening();
    for point in &mut expected[..2] {
        *point.number_mut(0) += 10.0;
    }
    near(&after, &expected);

    // The first point's ends are 20 apart, the second's 50: the nearer pair stops both.
    let mut hand = on(opening());
    let all = far(&hand, 60.0);
    let after = hand.once(|hand| hand.drag(from, (0.0, -all)));
    for point in &mut expected[..2] {
        *point.number_mut(0) += 10.0;
    }
    near(&after, &expected);
    ordered(&after);
}

#[test]
fn the_band_moves_both_ends_of_two_points_and_keeps_every_width() {
    // Up by 10, and then as far as the higher point has room, which is 20.
    for (by, moved) in [(10.0, 10.0), (70.0, 20.0), (-60.0, -20.0)] {
        let mut hand = hand();
        let from = band(&hand, 480);
        let up = far(&hand, by);
        let after = hand.once(|hand| hand.drag(from, (0.0, -up)));
        let mut expected = opening();
        for point in &mut expected[..2] {
            for number in 0..2 {
                *point.number_mut(number) += moved;
            }
        }
        near(&after, &expected);
        for (point, before) in after.iter().zip(opening()) {
            let width = |p: &Breakpoint| p.number(1) - p.number(0);
            assert!((width(point) - width(&before)).abs() < 1e-9);
        }
    }
}

#[test]
fn a_drag_of_the_band_reads_both_ends() {
    let mut hand = hand();
    let lane = hand.lane();
    let from = band(&hand, 480);
    let row = hand.row(BAND);
    let Some(Readout::Ends([low, high])) = row.hover(Point::new(from.0, from.1)) else {
        panic!("the band reads both");
    };
    assert!((low - 25.0).abs() < 0.5 && (high - 60.0).abs() < 0.5);
    assert_eq!(
        lane.readout(BAND, Readout::Ends([25.0, 60.0])),
        "25.00 60.00"
    );
    hand.event(&press(), from);
    let to = (from.0, from.1 - far(&hand, 10.0));
    hand.event(&motion(to), to);
    assert_eq!(
        hand.points(),
        opening(),
        "nothing is written before the release"
    );
}

#[test]
fn a_click_in_the_band_adds_no_point_and_one_on_a_line_adds_both_ends() {
    let mut hand = hand();
    let revision = hand.app.project_revision();
    hand.click(band(&hand, 480));
    assert_eq!(hand.app.project_revision(), revision);
    assert_eq!(hand.points(), opening());
    let line = hand.on(1, 480);
    let after = hand.once(|hand| hand.click(line));
    let mut expected = opening();
    expected.insert(1, at(480, [25.0, 60.0]));
    near(&after, &expected);
}

#[test]
fn alt_in_the_band_bends_both_lines() {
    let mut hand = hand();
    hand.app.clip_view.editor.alt_down = true;
    let from = band(&hand, 480);
    let after = hand.once(|hand| hand.drag(from, (0.0, -30.0)));
    assert!(after[0].curve != 0.0);
    let mut expected = opening();
    expected[0].curve = after[0].curve;
    assert_eq!(after, expected);
}

#[test]
fn where_the_ends_meet_the_hand_takes_the_one_on_its_side() {
    let hand = hand();
    let lane = hand.lane();
    let (x, y) = hand.on(0, 2880);
    let under = |by: f32| lane.under(bounds().size(), Point::new(x, y + by)).0;
    assert_eq!([under(-2.0), under(2.0)], [1, 0]);
    // At a limit only the other one can go anywhere.
    for (limit, free) in [(100.0, 0), (0.0, 1)] {
        let hand = on(vec![at(0, [limit; 2]), at(1920, [limit; 2])]);
        let (x, y) = hand.on(0, 1920);
        for by in [-2.0, 2.0] {
            let at = Point::new(x, y + by);
            assert_eq!(hand.lane().under(bounds().size(), at).0, free);
        }
    }
}

#[test]
fn a_typed_end_stops_at_the_other() {
    let mut hand = hand();
    let typed = |hand: &mut Hand, number, text: &str| {
        if hand.lane().point.is_none() {
            hand.click(hand.on(1, 960));
        }
        let field = ClipField::PointValue(number);
        hand.once(|hand| event_editor::commit_text(&mut hand.app, TrackId(1), 0, field, text))[1]
            .clone()
    };
    assert_eq!(typed(&mut hand, 0, "95"), at(960, [80.0, 80.0]));
    assert_eq!(typed(&mut hand, 0, "35"), at(960, [35.0, 80.0]));
    assert_eq!(typed(&mut hand, 1, "5"), at(960, [35.0, 35.0]));
}

/// Chooses the time from `from` to `to`, by a drag over the empty space at the plot's foot.
fn choose(hand: &mut Hand, from: u64, to: u64) {
    let row = hand.row(0);
    let start = (row.x(BeatTime(from)), row.y(2.0));
    hand.drag(start, (row.x(BeatTime(to)) - start.0, 0.0));
    assert!(hand.app.clip_view.editor.content.is_some());
}

#[test]
fn chosen_points_move_by_a_line_as_far_as_the_first_pair_allows_and_by_the_band_together() {
    let mut hand = hand();
    choose(&mut hand, 720, 2160);
    let from = hand.on(0, 960);
    let all = far(&hand, 90.0);
    let after = hand.once(|hand| hand.drag(from, (0.0, -all)));
    ordered(&after);
    // The second pair is 50 apart and the third 40.
    let mut expected = opening();
    for point in &mut expected[1..3] {
        *point.number_mut(0) += 40.0;
    }
    let chosen: Vec<_> = [960, 1920]
        .iter()
        .filter_map(|time| after.iter().find(|p| p.time.ticks() == *time).cloned())
        .collect();
    near(&chosen, &expected[1..3]);

    let mut hand = on(opening());
    choose(&mut hand, 720, 2160);
    let from = band(&hand, 1440);
    let up = far(&hand, 90.0);
    let after = hand.once(|hand| hand.drag(from, (0.0, -up)));
    ordered(&after);
    let chosen: Vec<_> = [960, 1920]
        .iter()
        .filter_map(|time| after.iter().find(|p| p.time.ticks() == *time).cloned())
        .collect();
    let expected = [at(960, [40.0, 90.0]), at(1920, [60.0, 100.0])];
    near(&chosen, &expected);
}

#[test]
fn a_stroke_draws_the_nearer_line_and_stops_at_the_other() {
    let mut hand = hand();
    hand.app.clip_view.editor.draw.on = true;
    let (x, y) = band(&hand, 1440);
    let (low, high) = (hand.on(0, 1440).1, hand.on(1, 1440).1);
    // From just under the middle, so nearer to low, to well above high.
    let from = (x, y + 4.0);
    assert!(low - from.1 < from.1 - high);
    let before = hand.line(1);
    let after = hand.once(|hand| hand.drag(from, (60.0, high - from.1 - 40.0)));
    ordered(&after);
    let (lows, highs) = (hand.line(0), hand.line(1));
    assert!(
        lows.iter()
            .zip(&highs)
            .all(|(low, high)| *low <= high + 1e-6)
    );
    let apart = highs.iter().zip(&before).map(|(a, b)| (a - b).abs());
    assert!(apart.fold(0.0, f64::max) < 1.5, "high stays");
}

#[test]
fn the_first_point_of_an_empty_lane_holds_both_ends() {
    let mut hand = on(vec![]);
    let row = hand.row(1);
    let held = [0, 1].map(|number| hand.row(number).line_at(0.0).unwrap());
    let after = hand.once(|hand| hand.click((row.x(BeatTime(960)), row.y(held[1]))));
    assert_eq!(after, [at(960, held)]);
}

#[test]
fn the_band_before_the_first_point_and_after_the_last_moves_that_point_and_keeps_its_width() {
    let points = vec![
        at(960, [30.0, 60.0]),
        at(1920, [20.0, 80.0]),
        at(2880, [50.0, 90.0]),
    ];
    for (ticks, index, part) in [(480, 0, Hit::Lead), (3360, 2, Hit::Tail)] {
        // Up by 5, and then as far as it has room.
        for (by, moved) in [
            (5.0, 5.0),
            (70.0, 100.0 - points[index].number(1)),
            (-90.0, -points[index].number(0)),
        ] {
            let mut hand = on(points.clone());
            let (from, up) = (band(&hand, ticks), far(&hand, by));
            let under = hand
                .lane()
                .under(bounds().size(), Point::new(from.0, from.1));
            assert_eq!(under, (BAND, part));
            let after = hand.once(|hand| hand.drag(from, (0.0, -up)));
            let mut expected = points.clone();
            for number in 0..2 {
                *expected[index].number_mut(number) += moved;
            }
            near(&after, &expected);
            let width = |p: &Breakpoint| p.number(1) - p.number(0);
            assert!((width(&after[index]) - width(&points[index])).abs() < 1e-9);
        }
        let mut hand = on(points.clone());
        let (from, row) = (band(&hand, ticks), hand.row(BAND));
        // It reads both ends, and lights up as far as the clip's own edge.
        let ends = [points[index].number(0), points[index].number(1)];
        assert_eq!(
            row.hover(Point::new(from.0, from.1)),
            Some(Readout::Ends(ends))
        );
        let lit = [(0..=0, (0.0, 960.0)), (2..=2, (2880.0, 3840.0))];
        assert_eq!(row.stretch(part), Some(lit[index / 2].clone()));
        // A click places the marker, and Alt has no curve to bend.
        let revision = hand.app.project_revision();
        hand.click(from);
        hand.app.clip_view.editor.alt_down = true;
        hand.drag(from, (0.0, -30.0));
        assert_eq!(hand.app.project_revision(), revision);
    }
    // The one point of a lane has a band on both sides.
    for ticks in [480, 3360] {
        let mut hand = on(vec![at(1920, [30.0, 60.0])]);
        let (from, up) = (band(&hand, ticks), far(&hand, 10.0));
        let after = hand.once(|hand| hand.drag(from, (0.0, -up)));
        near(&after, &[at(1920, [40.0, 70.0])]);
    }
}
