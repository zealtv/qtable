//! What a kind of control brings to its lane: the picture at the left of the rows, the rows' names
//! and inks, and the words of the choice each point has. The lane's frame is the same for every
//! kind and asks here for these, so a new kind adds a file and no gesture.
use crate::control::Theme;
use crate::control::pixels::Frame;
use crate::control::xy_pad::Room;
use crate::info::Id;
use iced::{Color, Rectangle};
use qtable_engine::model::{Figure, JointKind, LaneNumbers, MAX_LANE_NUMBERS, Way};

mod colour;
mod span;
#[cfg(test)]
pub(crate) mod tests;
mod xy;

/// What a point holds, each number as a fraction of its range, in the lane's order.
pub(crate) type Parts = [f64; MAX_LANE_NUMBERS];

pub(crate) trait LaneKind {
    /// The name beside each number's row.
    fn rows(&self) -> &'static [&'static str];

    /// Whether the lane is a strip of colour over its rows, with the app's own picker beside it.
    fn painted(&self) -> bool {
        false
    }

    /// Whether its two numbers share one row and one scale however high the lane is, with a band between
    /// their lines that a hand takes both by.
    fn banded(&self) -> bool {
        false
    }

    /// The line of `number` where all of them share one row, `ink` being the lane's own.
    fn shared_ink(&self, theme: &Theme, number: usize, ink: Color) -> Color;

    /// The ground of the control itself, as its face draws it.
    fn ground(&self, frame: &mut Frame, theme: &Theme, bounds: Rectangle);

    /// What stands on that ground with the control at `at`.
    fn picture(&self, frame: &mut Frame, theme: &Theme, bounds: Rectangle, at: Parts);

    /// Where each point of the lane has its place on the control that fills `bounds`, so that the
    /// lane is a path there and a hand can take a point by it; None where a point has no place.
    fn room(&self, bounds: Rectangle) -> Option<Room>;

    /// The lane small enough for a header: `runs` are its stretches between jumps, in order.
    fn thumbnail(
        &self,
        frame: &mut Frame,
        theme: &Theme,
        bounds: Rectangle,
        runs: &[Vec<Parts>],
        ink: Color,
    );

    /// The field for how the lane goes through a point, and its word for each way; None where the
    /// kind offers one way only.
    fn choice(&self) -> Option<Choice>;

    /// Insert Shape's heading for each row, since a shape goes to the row last pressed; empty where the
    /// plain one will do.
    fn shape_headings(&self) -> &'static [&'static str] {
        &[]
    }

    /// The figures Insert Shape has for whole points; None where a point has no place.
    fn figures(&self) -> Option<&'static Figures> {
        None
    }
}

/// What Insert Shape offers on a lane whose points are places: figures for all the numbers, over the
/// shapes that go to one row.
pub(crate) struct Figures {
    pub(crate) all: &'static [Figure],
    pub(crate) heading: &'static str,
}

/// A point's choice among its kind's ways through it.
#[derive(Clone, Copy)]
pub(crate) struct Choice {
    pub(crate) label: &'static str,
    pub(crate) help: Id,
    pub(crate) word: fn(Way) -> &'static str,
}

/// `numbers`, one of the lane's points, as fractions of their ranges.
pub(crate) fn parts(lane: &LaneNumbers, numbers: &[f64]) -> Parts {
    let mut parts = Parts::default();
    for ((part, number), value) in parts.iter_mut().zip(&lane.numbers).zip(numbers) {
        let (min, span) = (number.spec.min, number.spec.max - number.spec.min);
        *part = if span > 0.0 {
            ((value - min) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
    }
    parts
}

pub(crate) fn of(kind: JointKind) -> &'static dyn LaneKind {
    match kind {
        JointKind::Xy => &xy::Xy,
        JointKind::Colour(_) => &colour::Colour,
        JointKind::Span => &span::Span,
    }
}
