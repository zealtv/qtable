//! A generator's picture of its own state, for a display beside its device: where its points are,
//! as of its newest tick. Not part of a [`Block`](super::Block): what a generator sends, and so
//! every golden stream, is the same whether anything looks at it or not.
use crate::model::MAX_POINTS;

/// One point as a view shows it, in the device's units: the same numbers its messages carry.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewPoint {
    pub x: f32,
    pub y: f32,
    pub size: f32,
}

/// The points a generator shows after one tick: up to [`MAX_POINTS`] of them, and the tick's
/// number. A fixed-size value (about 780 bytes) with no heap, so the host copies it without
/// allocating.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointsView {
    tick: u64,
    len: usize,
    points: [ViewPoint; MAX_POINTS],
}

impl Default for PointsView {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl PointsView {
    /// No points, at tick 0.
    pub const EMPTY: Self = Self {
        tick: 0,
        len: 0,
        points: [ViewPoint {
            x: 0.0,
            y: 0.0,
            size: 0.0,
        }; MAX_POINTS],
    };

    /// Empty it, for the view after tick `tick`. The host does this before asking a generator.
    pub fn clear(&mut self, tick: u64) {
        self.tick = tick;
        self.len = 0;
    }

    /// Add a point. Returns false, adding nothing, once it holds [`MAX_POINTS`].
    pub fn push(&mut self, point: ViewPoint) -> bool {
        let Some(slot) = self.points.get_mut(self.len) else {
            return false;
        };
        *slot = point;
        self.len += 1;
        true
    }

    /// The tick it shows: the window index of the render it follows.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn points(&self) -> &[ViewPoint] {
        &self.points[..self.len]
    }
}
