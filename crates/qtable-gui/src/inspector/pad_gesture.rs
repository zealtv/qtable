//! A hand on the points of a lane where they stand on the control itself, X across and Y up. It moves
//! places and never times. As with `point_gesture`, nothing here draws, publishes or edits: it goes
//! from the places at the press and the pointer to a preview, which is the list a release commits.
//!
//! One point moves from where it is by as much as the pointer does. Several move as one figure, held to
//! the ranges as a whole so that it keeps its shape there, or are stretched by a handle of the box
//! around them, away from the side across from it (decided 2026-12-28).
//!
//! An end of a path that comes close to the other end takes the very place that one has, since a smooth path
//! closes only there and no hand finds it. It takes hold where the two dots touch (2026-12-29). Pulled
//! away it lets go, and ⌘ leaves it free, as it does the grid (decided 2026-12-28).
use super::point_gesture::{DRAG_THRESHOLD, Keys};
use crate::control::xy_pad::Place;
use crate::control::xy_path::touching;
use iced::{Point, Size};
use qtable_engine::model::{Breakpoint, LaneNumber};

/// Shift's share of the pointer's way, as on the pad of a face.
const FINE: f64 = 0.25;
/// The least part of a range a stretched figure keeps, so that it can be stretched back.
const LEAST: f64 = 0.01;
/// How near a press must land to a point on the pad to take it.
pub(crate) const REACH: f32 = 6.0;

/// Which side of the box a handle holds on each axis: -1 the lower, 1 the higher, 0 neither.
pub(crate) type Side = [i8; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Grip {
    Move,
    Stretch(Side),
}

pub(crate) struct Hand {
    pub(crate) chosen: Vec<usize>,
    pub(crate) grip: Grip,
    base: Vec<Breakpoint>,
    now: Vec<Breakpoint>,
    pressed: Point,
    pointer: Point,
    /// The room the ranges fill, at the press.
    room: Size,
    /// How far the hand has gone, in parts of the ranges.
    gone: Place,
    moved: bool,
    /// The other end of the path, where the one point it moves is an end.
    across: Option<usize>,
    /// Whether the two ends are held together now.
    closed: bool,
}

/// The other end of the path that the point at `index` begins or ends. A jump parts a lane into paths, as
/// it does for a smooth one that closes. One of two points has none: together they would be no path.
fn across(points: &[Breakpoint], index: usize) -> Option<usize> {
    let mut start = 0;
    for path in points.chunk_by(|a, b| a.time != b.time) {
        let end = start + path.len() - 1;
        if index <= end {
            return match index {
                _ if path.len() < 3 => None,
                _ if index == start => Some(end),
                _ if index == end => Some(start),
                _ => None,
            };
        }
        start = end + 1;
    }
    None
}

/// Where a point stands, each number a part of its range.
pub(crate) fn place(numbers: &[LaneNumber], point: &Breakpoint) -> Place {
    std::array::from_fn(|axis| {
        let spec = &numbers[axis].spec;
        (point.number(axis) - spec.min) / (spec.max - spec.min)
    })
}

/// The least and the most of each axis over the points `chosen`.
pub(crate) fn reach(numbers: &[LaneNumber], points: &[Breakpoint], chosen: &[usize]) -> [Place; 2] {
    let places = chosen.iter().filter_map(|index| points.get(*index));
    places.map(|point| place(numbers, point)).fold(
        [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]],
        |[least, most], at| {
            [
                std::array::from_fn(|axis| least[axis].min(at[axis])),
                std::array::from_fn(|axis| most[axis].max(at[axis])),
            ]
        },
    )
}

/// `point` set to `at` on the axes that take part, each number held to its range and its steps.
fn set(numbers: &[LaneNumber], point: &mut Breakpoint, at: [Option<f64>; 2]) {
    for (axis, part) in at.into_iter().enumerate() {
        let Some(part) = part else {
            continue;
        };
        let spec = &numbers[axis].spec;
        let value = if part >= 1.0 {
            spec.max
        } else {
            spec.min + part.max(0.0) * (spec.max - spec.min)
        };
        if let Ok(value) = spec.check(value) {
            *point.number_mut(axis) = value;
        }
    }
}

/// `points` with the places of `chosen` moved by `by` as one figure.
pub(crate) fn moved(
    numbers: &[LaneNumber],
    points: &[Breakpoint],
    chosen: &[usize],
    by: Place,
) -> Vec<Breakpoint> {
    let mut points = points.to_vec();
    for index in chosen {
        let Some(point) = points.get_mut(*index) else {
            continue;
        };
        let at = place(numbers, point);
        let to = |axis: usize| (by[axis] != 0.0).then(|| at[axis] + by[axis]);
        set(numbers, point, [to(0), to(1)]);
    }
    points
}

impl Hand {
    pub(crate) fn new(
        points: &[Breakpoint],
        chosen: Vec<usize>,
        grip: Grip,
        pressed: Point,
        room: Size,
    ) -> Self {
        let across = match (grip, &chosen[..]) {
            (Grip::Move, &[index]) => across(points, index),
            _ => None,
        };
        Self {
            chosen,
            grip,
            base: points.to_vec(),
            now: points.to_vec(),
            pressed,
            pointer: pressed,
            room,
            gone: [0.0; 2],
            moved: false,
            across,
            closed: false,
        }
    }

    /// Whether the press has become a drag.
    pub(crate) fn moved(&self) -> bool {
        self.moved
    }

    /// Whether the end it moves stands on the other one, held there.
    pub(crate) fn closed(&self) -> bool {
        self.closed
    }

    /// The list a release would commit, while the gesture is a drag.
    pub(crate) fn preview(&self) -> Option<&[Breakpoint]> {
        self.moved.then_some(self.now.as_slice())
    }

    pub(crate) fn drag(&mut self, numbers: &[LaneNumber], to: Point, keys: Keys) {
        // The pace of each stretch of the way is the one it was made at, so that Shift pressed or let go
        // in the middle moves nothing.
        let pace = if keys.shift { FINE } else { 1.0 };
        let by = [
            f64::from((to.x - self.pointer.x) / self.room.width.max(1.0)) * pace,
            f64::from((self.pointer.y - to.y) / self.room.height.max(1.0)) * pace,
        ];
        self.pointer = to;
        let [least, most] = reach(numbers, &self.base, &self.chosen);
        for axis in 0..2 {
            // Held to the ranges, so that it turns round with the pointer at an edge.
            let (from, to) = match self.grip {
                Grip::Move => (-least[axis], 1.0 - most[axis]),
                Grip::Stretch(side) => match side[axis] {
                    1.. => (least[axis] + LEAST - most[axis], 1.0 - most[axis]),
                    0 => (0.0, 0.0),
                    _ => (-least[axis], most[axis] - LEAST - least[axis]),
                },
            };
            self.gone[axis] = (self.gone[axis] + by[axis]).min(to).max(from);
        }
        self.moved |= self.pressed.distance(to) >= DRAG_THRESHOLD;
        if !self.moved {
            return;
        }
        self.now = match self.grip {
            Grip::Move => moved(numbers, &self.base, &self.chosen, self.gone),
            Grip::Stretch(side) => self.stretched(numbers, side, [least, most]),
        };
        // From where the hand has the point, so that pulling away lets go.
        let other = self.across.filter(|other| {
            let to = place(numbers, &self.base[*other]);
            let off = |axis: usize, long: f32| {
                (least[axis] + self.gone[axis] - to[axis]) * f64::from(long)
            };
            // The lane's first point has the larger dot.
            let first = *other == 0 || self.chosen[0] == 0;
            !keys.command
                && off(0, self.room.width).hypot(off(1, self.room.height))
                    <= f64::from(touching(first))
        });
        self.closed = other.is_some();
        if let Some(other) = other {
            for axis in 0..2 {
                *self.now[self.chosen[0]].number_mut(axis) = self.base[other].number(axis);
            }
        }
    }

    fn stretched(
        &self,
        numbers: &[LaneNumber],
        side: Side,
        [least, most]: [Place; 2],
    ) -> Vec<Breakpoint> {
        let mut points = self.base.clone();
        for index in self.chosen.iter().copied() {
            let point = &mut points[index];
            let at = place(numbers, point);
            let to = |axis: usize| {
                let extent = most[axis] - least[axis];
                if side[axis] == 0 || extent <= 0.0 || self.gone[axis] == 0.0 {
                    return None;
                }
                let (still, now) = if side[axis] > 0 {
                    (least[axis], extent + self.gone[axis])
                } else {
                    (most[axis], extent - self.gone[axis])
                };
                Some(still + (at[axis] - still) * now / extent)
            };
            set(numbers, point, [to(0), to(1)]);
        }
        points
    }

    /// The list to commit, where the drag changed one.
    pub(crate) fn release(self) -> Option<Vec<Breakpoint>> {
        (self.moved && self.now != self.base).then_some(self.now)
    }
}
