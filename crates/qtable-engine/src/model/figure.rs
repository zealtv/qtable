//! Figures: the points of a move over a pad, spread over a span of ticks.
//!
//! As `shape` does for one number, this makes pure data: a client writes the points on the lane of a
//! control whose points are places.
use super::{BeatTime, Breakpoint, LaneNumber, MIN_SHAPE_SPAN};
use std::f64::consts::TAU;

/// A figure that fills both ranges, gone over once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Figure {
    /// From the top, round by the right.
    Circle,
    /// From the lower left corner to the upper right one.
    Line,
    /// Upright: from the top, by the right of the upper loop and the left of the lower one.
    Eight,
}

impl Figure {
    /// Every figure, in a menu's order.
    pub const ALL: [Figure; 3] = [Figure::Circle, Figure::Line, Figure::Eight];

    pub fn name(self) -> &'static str {
        match self {
            Figure::Circle => "Circle",
            Figure::Line => "Line",
            Figure::Eight => "Figure of Eight",
        }
    }

    /// How many stretches it is made of. Eight smooth ones a loop stay within 1 % of the radius.
    fn stretches(self) -> u64 {
        match self {
            Figure::Circle => 8,
            Figure::Line => 1,
            Figure::Eight => 16,
        }
    }

    /// The place at `part` of the way, each axis a part of its range.
    fn at(self, part: f64) -> [f64; 2] {
        let turn = TAU * part;
        let round = |x: f64, y: f64| [0.5 + 0.5 * x, 0.5 + 0.5 * y];
        match self {
            Figure::Circle => round(turn.sin(), turn.cos()),
            Figure::Line => [part, part],
            Figure::Eight => round((2.0 * turn).sin(), turn.cos()),
        }
    }
}

/// The point at `time` that stands at `place`, each axis a part of its range and held to it, on the
/// steps of each of `axes`.
pub fn placed(time: BeatTime, place: [f64; 2], axes: &[LaneNumber]) -> Breakpoint {
    let number = |axis: usize| {
        let spec = &axes[axis].spec;
        let part = place[axis].clamp(0.0, 1.0);
        // The ends exactly, whatever the arithmetic between them makes.
        let value = if part == 1.0 {
            spec.max
        } else {
            (spec.min + part * (spec.max - spec.min)).min(spec.max)
        };
        spec.check(value).unwrap_or(spec.min)
    };
    Breakpoint::new(time, number(0)).with_rest([number(1)])
}

/// The points of `figure` over `span` ticks, from time 0 to `span` inclusive, on a lane whose points
/// hold a number for each of the two `axes`. Times round to the nearest tick. Empty when `span` is
/// under [`MIN_SHAPE_SPAN`].
///
/// A round one is made of smooth points and ends where it began, so that it has no corner there. As
/// with a shape, the client joins it to what stands outside the span.
pub fn figure_points(figure: Figure, span: u64, axes: &[LaneNumber]) -> Vec<Breakpoint> {
    if span < MIN_SHAPE_SPAN || axes.len() != 2 {
        return Vec::new();
    }
    let stretches = figure.stretches();
    (0..=stretches)
        .map(|step| {
            // The end is the start itself, not a turn's rounding away from it.
            let part = match figure {
                Figure::Line => step as f64 / stretches as f64,
                Figure::Circle | Figure::Eight => (step % stretches) as f64 / stretches as f64,
            };
            let time = (step as f64 / stretches as f64 * span as f64).round();
            let point = placed(BeatTime(time as u64), figure.at(part), axes);
            match figure {
                Figure::Line => point,
                Figure::Circle | Figure::Eight => point.smooth(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
