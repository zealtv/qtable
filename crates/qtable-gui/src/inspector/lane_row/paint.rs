//! What both clip editor views draw of a lane whose points hold several numbers: a stem for each
//! point, down through all its rows, and all the lines in one row where they share it.
use crate::control::Theme;
use crate::control::pixels::Frame;
use crate::control::theme::faded;
use crate::inspector::lane_kind;
use crate::inspector::lane_model::EnvelopeRow;
use crate::inspector::point_gesture::{Hit, Lane};
use crate::style::detail;
use iced::widget::canvas::{Path, Stroke, Text};
use iced::{Color, Point, Size};
use qtable_engine::model::Breakpoint;

/// The rectangle a stem is taken by, over the rows.
pub(crate) const CAP: Size = Size::new(5.0, 7.0);
/// How much of the lane's ink the band between a span's lines has.
const BAND: f32 = 0.22;
/// How much of the lane's ink a stem keeps.
const STEM: f32 = 1.0 / 3.0;
/// The letters of the numbers that share a row: from its corner, and from one to the next.
const LETTER_INSET: f32 = 3.0;
const LETTER_STEP: f32 = 9.0;

/// The stems of `points` from `top` to `foot`, the `chosen` ones lit; with `caps`, each has its
/// own standing on `top`.
pub(crate) fn stems(
    frame: &mut Frame,
    theme: &Theme,
    lane: &Lane,
    points: &[Breakpoint],
    (ink, chosen): (Color, &[usize]),
    (top, foot): (f32, f32),
    caps: bool,
) {
    let stem = |frame: &mut Frame, point: &Breakpoint, line: Color, cap: Color, width: f32| {
        let x = lane.x(point.time);
        frame.rule(Point::new(x, top), Point::new(x, foot), line, width);
        if caps {
            let at = Point::new(x - CAP.width / 2.0, top - CAP.height);
            frame.fill_rectangle(at, CAP, cap);
        }
    };
    for (index, point) in points.iter().enumerate() {
        if !chosen.contains(&index) {
            stem(frame, point, faded(ink, STEM), ink, 1.0);
        }
    }
    // The chosen ones last, so that one of two at the same time shows.
    for point in chosen.iter().filter_map(|index| points.get(*index)) {
        let lit = theme.selection_ink;
        stem(frame, point, lit, lit, theme.selected_line());
    }
}

/// The `area` between a span's two lines, whose ink is `ink`.
pub(crate) fn band(frame: &mut Frame, area: &Path, ink: Color) {
    frame.fill(area, faded(ink, BAND));
}

/// Every number's line in the one row `lanes` share, the first on top, with their letters, or over the
/// band between them.
pub(crate) fn shared(
    frame: &mut Frame,
    theme: &Theme,
    row: &EnvelopeRow,
    lanes: &[Lane],
    points: &[Breakpoint],
    (ink, width): (Color, f32),
) {
    let Some(kind) = row.row.lane.kind.map(lane_kind::of) else {
        return;
    };
    if let Some(lane) = lanes.first().filter(|_| kind.banded()) {
        band(frame, &row.band(points, lane), ink);
    }
    for (number, lane) in lanes.iter().enumerate().rev() {
        let span = (0.0, lane.length().ticks() as f64);
        frame.stroke(
            &row.on(number).polyline(points, lane, None, span),
            Stroke::default()
                .with_color(kind.shared_ink(theme, number, ink))
                .with_width(width),
        );
    }
    let Some(plot) = lanes.first().map(|lane| lane.plot) else {
        return;
    };
    if kind.banded() {
        // Low lies under high: no letters are needed to tell them.
        return;
    }
    for (number, name) in kind.rows().iter().enumerate() {
        frame.fill_text(Text {
            content: (*name).into(),
            position: Point::new(
                plot.left + LETTER_INSET + LETTER_STEP * number as f32,
                plot.top,
            ),
            color: kind.shared_ink(theme, number, ink),
            size: iced::Pixels(detail::TEXT_SIZE as f32),
            font: crate::style::VALUE_FONT,
            ..Default::default()
        });
    }
}

/// The number among those sharing a row whose line `at` is on, and what is there. In a span's band, away
/// from its points and lines, the number after the last: the band moves both.
pub(crate) fn nearest(lanes: &[Lane], at: Point) -> (usize, Hit) {
    let hits = lanes.iter().map(|lane| {
        let hit = lane.hit(at);
        let away = lane
            .line_at(lane.ticks_at(at.x))
            .map_or(f32::INFINITY, |value| (lane.y(value) - at.y).abs());
        let rank = match hit {
            Hit::Point(_) => 0,
            Hit::Segment(_) | Hit::Line | Hit::Lead | Hit::Tail => 1,
            Hit::Step => 2,
            Hit::Empty => 3,
        };
        (hit, rank, away)
    });
    let (number, hit) = hits
        .enumerate()
        .min_by(|(_, a), (_, b)| a.1.cmp(&b.1).then(a.2.total_cmp(&b.2)))
        .map_or((0, Hit::Empty), |(number, (hit, ..))| (number, hit));
    let Some(first) = lanes.first().filter(|lane| lane.row().banded()) else {
        return (number, hit);
    };
    match (hit, first.band_at(at)) {
        (Hit::Point(_), _) | (_, None) => (met(lanes, at, hit).unwrap_or(number), hit),
        (_, Some(part)) => (lanes.len(), part),
    }
}

/// Which end of a span `at` takes where the two stand together: the one on its side, unless the range
/// ends there and that one could go nowhere.
fn met(lanes: &[Lane], at: Point, hit: Hit) -> Option<usize> {
    let [low, high] = lanes else {
        return None;
    };
    let value = |lane: &Lane| match hit {
        Hit::Point(index) => Some(lane.number(&lane.points()[index])),
        Hit::Segment(_) | Hit::Line => lane.line_at(lane.ticks_at(at.x)),
        Hit::Step | Hit::Empty | Hit::Lead | Hit::Tail => None,
    };
    let (from, to) = (value(low)?, value(high)?);
    if (low.y(from) - high.y(to)).abs() >= 1.0 {
        return None;
    }
    Some(if to >= high.max {
        0
    } else if from <= low.min {
        1
    } else {
        usize::from(at.y < low.y(from))
    })
}

/// The number whose line a stroke that starts at `at` draws: in a band the nearer.
pub(crate) fn drawn(lanes: &[Lane], at: Point, number: usize) -> usize {
    if number < lanes.len() {
        return number;
    }
    let away = |lane: &Lane| {
        let value = lane.line_at(lane.ticks_at(at.x));
        value.map_or(f32::INFINITY, |value| (lane.y(value) - at.y).abs())
    };
    let nearest = (0..lanes.len()).min_by(|a, b| away(&lanes[*a]).total_cmp(&away(&lanes[*b])));
    nearest.unwrap_or(0)
}
