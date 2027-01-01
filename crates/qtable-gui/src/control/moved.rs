//! What a modulator shows on a control it moves (designed 2026-12-31). The control's bar, handle and number stay
//! with what sets it, a hand or a lane. The movement is drawn over them: a **band** for how far it goes, and a
//! **line** where the control stands now. On a dial and a pad the line is a dot.
//!
//! Every kind that draws them draws them from here: a slider, a span and a number box along their foot, a dial
//! round its arc, a pad about its handle. The **sine** that says something moves a control is `corner`'s.
use super::pixels::Frame;
use super::theme::faded;
use iced::widget::canvas::{Path, Stroke, path};
use iced::{Color, Point, Radians, Rectangle, Size};

/// How modulators move one number, on its control's own range: 0 at the low end, 1 at the high one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Travel {
    /// What sets the control: a hand, or a lane.
    pub hand: f64,
    /// From the lowest it is taken to the highest, cut off at the ends.
    pub band: [f64; 2],
    /// Where it stands with everything that moves it; None while the engine tells of no place.
    pub now: Option<f64>,
    /// How far apart its steps are; 0 for a number that has none.
    pub step: f64,
}

/// A travel and the ink it is drawn in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Moves {
    pub travel: Travel,
    pub ink: Color,
}

/// The band's thickness along a foot, and the line's.
const BAND: f32 = 3.0;
const LINE: f32 = 2.0;
/// The gap in the band at a step, and how far apart steps have to be for it.
const NOTCH: f32 = 1.0;
const APART: f32 = 4.0;

/// Round a dial: the band's thickness, its clearance from the arc, and the radius of the dot that rides it.
const ROUND: f32 = 2.5;
const CLEAR: f32 = 1.25;
const RIDER: f32 = 3.0;
/// How far past a dial's bounds that may reach.
pub(super) const PAST: f32 = 6.0;

/// How far from the middle of a dial, whose arc has its outer edge `radius` from there, its band reaches and the
/// dot that rides it.
pub(super) fn round(radius: f32) -> [f32; 2] {
    let middle = radius + CLEAR + ROUND / 2.0;
    [middle + ROUND / 2.0, middle + RIDER]
}

/// On a pad: how much of the ink fills the box, the dot's radius, and the ground kept clear round it.
const FILL: f32 = 0.16;
const DOT: f32 = 3.5;
const HALO: f32 = 1.0;

impl Moves {
    /// The band on a scale `length` long, parted at each step it crosses where there is room to.
    fn pieces(&self, length: f32) -> Vec<[f64; 2]> {
        let Travel { band, step, .. } = self.travel;
        let [low, high] = band;
        if high <= low {
            return Vec::new();
        }
        if step <= 0.0 || step * f64::from(length) < f64::from(APART) {
            return vec![band];
        }
        let half = f64::from(NOTCH / length) / 2.0;
        let mut pieces = Vec::new();
        let mut from = low;
        // The allowance is for ends that stand on a step but for a rounding.
        let mut at = (low / step + 1e-6).floor() + 1.0;
        while at * step < high - step * 1e-6 {
            pieces.push([from, at * step - half]);
            from = at * step + half;
            at += 1.0;
        }
        pieces.push([from, high]);
        pieces
    }

    /// The band along the foot of `scale`, which the range fills from left to right, and last the line, `tall`
    /// from the foot up.
    pub(super) fn along(&self, scale: Rectangle, tall: f32) -> Vec<Rectangle> {
        let x = |place: f64| scale.x + place as f32 * scale.width;
        let foot = scale.y + scale.height;
        let pieces = self.pieces(scale.width).into_iter();
        let mut drawn: Vec<_> = pieces
            .map(|[from, to]| {
                let at = Point::new(x(from), foot - BAND);
                Rectangle::new(at, Size::new(x(to) - x(from), BAND))
            })
            .collect();
        drawn.extend(self.travel.now.map(|now| {
            let most = scale.x + scale.width - LINE;
            let left = (x(now) - LINE / 2.0).clamp(scale.x, most.max(scale.x));
            Rectangle::new(Point::new(left, foot - tall), Size::new(LINE, tall))
        }));
        drawn
    }

    /// Both on a well whose range fills `scale`: the line is as high as that.
    pub(super) fn paint_along(&self, frame: &mut Frame, scale: Rectangle) {
        for mark in self.along(scale, scale.height) {
            frame.fill_rectangle(mark.position(), mark.size(), self.ink);
        }
    }

    /// Both round a dial whose arc has its outer edge `radius` from `center`; `angle` says where on it a place
    /// stands, in radians.
    pub(super) fn paint_round(
        &self,
        frame: &mut Frame,
        center: Point,
        radius: f32,
        angle: impl Fn(f64) -> f32,
    ) {
        let radius = radius + CLEAR + ROUND / 2.0;
        let length = (angle(1.0) - angle(0.0)) * radius;
        for [from, to] in self.pieces(length) {
            let arc = Path::new(|path| {
                path.arc(path::Arc {
                    center,
                    radius,
                    start_angle: Radians(angle(from)),
                    end_angle: Radians(angle(to)),
                });
            });
            let stroke = Stroke::default().with_color(self.ink).with_width(ROUND);
            frame.stroke(&arc, stroke);
        }
        if let Some(now) = self.travel.now {
            let (sin, cos) = angle(now).sin_cos();
            let at = Point::new(center.x + radius * cos, center.y + radius * sin);
            frame.fill(&Path::circle(at, RIDER), self.ink);
        }
    }
}

/// How a pad's two numbers are moved, X first: a box about the handle, as wide as X goes and as high as Y, and a
/// dot where the two stand now. `point` says where a place stands, and `ground` is the pad's.
pub(super) fn paint_about(
    frame: &mut Frame,
    moves: &[Option<Moves>; 2],
    handle: [f64; 2],
    ground: Color,
    point: impl Fn([f64; 2]) -> Point,
) {
    let Some(ink) = moves.iter().flatten().next().map(|moves| moves.ink) else {
        return;
    };
    let ends: [[f64; 2]; 2] =
        std::array::from_fn(|axis| moves[axis].map_or([handle[axis]; 2], |m| m.travel.band));
    let [low, high] = [0, 1].map(|end| point([ends[0][end], ends[1][end]]));
    // A larger Y is higher.
    let mut area = Rectangle::new(
        Point::new(low.x, high.y),
        Size::new(high.x - low.x, low.y - high.y),
    );
    let flat = area.width < BAND || area.height < BAND;
    if flat && area.width.max(area.height) > 0.0 {
        // One way only: a band as on a slider, about the handle.
        if area.width < area.height {
            area.x = area.center_x() - BAND / 2.0;
            area.width = BAND;
        } else {
            area.y = area.center_y() - BAND / 2.0;
            area.height = BAND;
        }
        frame.fill_rectangle(area.position(), area.size(), ink);
    } else if !flat {
        frame.fill_rectangle(area.position(), area.size(), faded(ink, FILL));
        frame.outline(area, ink, 1.0);
    }
    if moves
        .iter()
        .flatten()
        .any(|moves| moves.travel.now.is_some())
    {
        let now = |axis: usize| moves[axis].and_then(|m| m.travel.now);
        let at = point(std::array::from_fn(|axis| {
            now(axis).unwrap_or(handle[axis])
        }));
        frame.fill(&Path::circle(at, DOT + HALO), ground);
        frame.fill(&Path::circle(at, DOT), ink);
    }
}

#[cfg(test)]
mod tests;
