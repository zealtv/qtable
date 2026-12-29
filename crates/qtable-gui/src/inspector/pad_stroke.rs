//! A stroke drawn on the control at the left of a lane, in Draw Mode: the places the hand went through
//! and when. As with `pad_gesture`, nothing here draws, publishes or edits: it goes from the press
//! and the pointer to the points a release commits, one a grid step (decided 2026-12-28).
//!
//! The points are smooth: between two grid steps the hand went round, and a corner there would be the
//! grid's and not the hand's (decided 2026-12-28).
//!
//! It is laid over a time selection, from end to end at the pace it was drawn, or starts at one time
//! and takes the time the hand took. Where the clip ends first the rest is left out, and the pace of what is
//! kept stays the hand's (decided 2026-12-29).
use super::draw::OFF_CELL;
use super::point_gesture::DRAG_THRESHOLD;
use crate::control::xy_pad::Place;
use iced::Point;
use qtable_engine::edit::PointReplacement;
use qtable_engine::model::{BeatTime, Breakpoint, LaneNumbers, placed};
use std::ops::Range;
use std::time::{Duration, Instant};

/// Where in the clip a stroke goes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Laid {
    Over(Range<BeatTime>),
    /// From this time, at so many ticks a second, and no further than `end`.
    From {
        start: BeatTime,
        pace: f64,
        end: BeatTime,
    },
}

/// What a stroke writes on the lane: these points in place of those between the two times. Both ends
/// stay, so the points include what stood there.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Drawn {
    pub(crate) range: Range<BeatTime>,
    pub(crate) points: Vec<Breakpoint>,
    /// Whether the clip ended before the stroke did.
    pub(crate) cut: bool,
}

/// One press to release on the pad.
pub(crate) struct Stroke {
    laid: Laid,
    /// The grid's step in ticks.
    step: u64,
    began: Instant,
    pressed: Point,
    moved: bool,
    /// Each place the hand was at, with how long after the press.
    path: Vec<(Duration, Place)>,
}

impl Stroke {
    /// A press at `at`, which is `place` on the pad. A `grid` of 1 is Off, and draws in sixteenths.
    pub(crate) fn new(laid: Laid, grid: u64, now: Instant, (at, place): (Point, Place)) -> Self {
        Self {
            laid,
            step: if grid <= 1 { OFF_CELL } else { grid },
            began: now,
            pressed: at,
            moved: false,
            path: vec![(Duration::ZERO, place)],
        }
    }

    pub(crate) fn push(&mut self, now: Instant, (at, place): (Point, Place)) {
        self.moved |= self.pressed.distance(at) >= DRAG_THRESHOLD;
        self.path
            .push((now.saturating_duration_since(self.began), place));
    }

    /// Every place the hand went through, once it is a stroke: as far as the clip goes, and what is past
    /// its end, from the place where it ended.
    pub(crate) fn trail(&self) -> [Vec<Place>; 2] {
        if !self.moved {
            return [vec![], vec![]];
        }
        let Some(room) = self.room().filter(|_| self.cut()) else {
            return [self.path.iter().map(|(_, place)| *place).collect(), vec![]];
        };
        let past = self
            .path
            .partition_point(|(at, _)| at.as_secs_f64() <= room);
        let places = |part: &[(Duration, Place)]| part.iter().map(|p| p.1).collect::<Vec<_>>();
        let (mut kept, mut rest) = (places(&self.path[..past]), places(&self.path[past..]));
        let end = self.at(room);
        kept.push(end);
        rest.insert(0, end);
        [kept, rest]
    }

    /// How many seconds of the hand the clip has room for; None over a time selection, which takes any.
    fn room(&self) -> Option<f64> {
        match &self.laid {
            Laid::Over(_) => None,
            Laid::From { start, pace, end } => {
                Some(end.ticks().saturating_sub(start.ticks()) as f64 / pace)
            }
        }
    }

    /// Whether the clip ends before the stroke does, by a tick or more.
    pub(crate) fn cut(&self) -> bool {
        let Laid::From { pace, .. } = &self.laid else {
            return false;
        };
        self.moved
            && self
                .room()
                .is_some_and(|room| ((self.took() - room) * pace).round() >= 1.0)
    }

    /// The time the hand took.
    fn took(&self) -> f64 {
        self.path.last().map_or(0.0, |(at, _)| at.as_secs_f64())
    }

    /// What the stroke covers: nothing until it is one, since a click is not.
    fn span(&self) -> Option<Range<BeatTime>> {
        let range = match &self.laid {
            Laid::Over(range) => range.clone(),
            Laid::From { start, pace, end } => {
                let ticks = (self.took() * pace).round() as u64;
                let to = start.ticks().saturating_add(ticks).min(end.ticks());
                *start..BeatTime(to)
            }
        };
        (self.moved && range.start < range.end).then_some(range)
    }

    /// Where the hand was `seconds` after the press, on a straight way between two samples.
    fn at(&self, seconds: f64) -> Place {
        let after = self
            .path
            .partition_point(|(at, _)| at.as_secs_f64() <= seconds);
        let (from, a) = self.path[after.saturating_sub(1)];
        let Some((to, b)) = self.path.get(after) else {
            return a;
        };
        let (from, to) = (from.as_secs_f64(), to.as_secs_f64());
        let part = ((seconds - from) / (to - from)).clamp(0.0, 1.0);
        std::array::from_fn(|axis| a[axis] + (b[axis] - a[axis]) * part)
    }

    /// The points drawn, one a grid step from the start and one at the end, on `lane`: smooth ones. A step
    /// less than half a step before the end is left out: a smooth path would swing past the end there
    /// and come back.
    fn points(&self, lane: &LaneNumbers, span: &Range<BeatTime>) -> Vec<Breakpoint> {
        let (start, end) = (span.start.ticks(), span.end.ticks());
        let seconds = |tick: u64| match &self.laid {
            Laid::Over(_) => self.took() * (tick - start) as f64 / (end - start) as f64,
            Laid::From { pace, .. } => (tick - start) as f64 / pace,
        };
        let mut ticks: Vec<_> = (start..end).step_by(self.step as usize).collect();
        if ticks.len() > 1
            && ticks
                .last()
                .is_some_and(|last| (end - last) * 2 < self.step)
        {
            ticks.pop();
        }
        ticks.push(end);
        ticks
            .into_iter()
            .map(|tick| placed(BeatTime(tick), self.at(seconds(tick)), &lane.numbers).smooth())
            .collect()
    }

    /// What a release would write on `lane`, which holds `points`; None for a click.
    pub(crate) fn drawn(&self, lane: &LaneNumbers, points: &[Breakpoint]) -> Option<Drawn> {
        let span = self.span()?;
        let mut incoming = self.points(lane, &span);
        meet(lane, points, &mut incoming, span.start);
        lane.reader(points)
            .seam(points, &mut incoming, span.clone(), true);
        Some(Drawn {
            range: span.start..BeatTime(span.end.ticks() + 1),
            points: incoming,
            cut: self.cut(),
        })
    }
}

impl Drawn {
    /// `points` of `lane` with this written on them, as the edit does it.
    pub(crate) fn on(&self, lane: &LaneNumbers, points: &[Breakpoint]) -> Vec<Breakpoint> {
        let mut written = points.to_vec();
        let drawn = self.points.iter().cloned();
        PointReplacement::KeepEdges.replace_points(&mut written, &self.range, drawn);
        lane.reader(points)
            .keep_bends(points, &mut written, &self.range);
        written
    }
}

/// Where the first of `incoming` lands on the very place the lane has at `start`, the two become one
/// point. It goes on as the lane's own did there, so that the way up to it stays as it was; the last
/// one does so already.
pub(crate) fn meet(
    lane: &LaneNumbers,
    points: &[Breakpoint],
    incoming: &mut [Breakpoint],
    start: BeatTime,
) {
    if let Some(first) = incoming.first_mut()
        && let Some(there) = lane.reader(points).edge(points, start)
        && there.arriving.numbers().eq(first.numbers())
    {
        first.way = there.arriving.way;
    }
}

#[cfg(test)]
mod tests;
