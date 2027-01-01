//! A test-only offset contributor: a straight ramp on each chosen argument, holding its start
//! value before and its end value after. A ramp from a value to itself is a constant offset.
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{Motion, Offset, When};
use crate::model::FieldRef;

#[derive(Clone, Copy, Debug)]
pub(in crate::scheduler) struct Segment {
    pub start: Instant,
    pub span: Duration,
    pub from: f64,
    pub to: f64,
}

impl Segment {
    pub fn constant(value: f64, start: Instant) -> Self {
        Self {
            start,
            span: Duration::ZERO,
            from: value,
            to: value,
        }
    }

    pub fn at(&self, at: Instant) -> f64 {
        let end = self.start + self.span;
        if at < self.start {
            self.from
        } else if at >= end {
            self.to
        } else {
            let done = (at - self.start).as_secs_f64() / self.span.as_secs_f64();
            self.from + (self.to - self.from) * done
        }
    }

    pub fn next_change(&self, from: Instant) -> Option<Instant> {
        let end = self.start + self.span;
        if self.from == self.to || from >= end {
            None
        } else {
            Some(from.max(self.start))
        }
    }

    /// Whether the offset moves on at `at`, so that every frame from `at` is owed. A step (zero
    /// span) never moves: before it, it asks for one frame at its instant; from it on, it holds.
    pub fn moving(&self, at: Instant) -> bool {
        self.next_change(at) == Some(at)
    }
}

#[derive(Debug, Default)]
pub(in crate::scheduler) struct Ramp {
    fields: Vec<FieldRef>,
    segments: Vec<Segment>,
}

impl Ramp {
    pub fn new(entries: impl IntoIterator<Item = (FieldRef, Segment)>) -> Self {
        let (fields, segments) = entries.into_iter().unzip();
        Self { fields, segments }
    }

    /// The one contributor of a set in which nothing else moves anything.
    pub fn alone(self) -> Arc<[Arc<dyn Offset>]> {
        Arc::new([Arc::new(self)])
    }

    /// The ramp on `field`, for a test to say what it should add.
    pub fn segment(&self, field: &FieldRef) -> Option<&Segment> {
        let index = self.fields.iter().position(|f| f == field)?;
        Some(&self.segments[index])
    }
}

/// A ramp on each argument, all of one contributor.
pub(in crate::scheduler) fn ramps(
    entries: impl IntoIterator<Item = (FieldRef, Segment)>,
) -> Arc<[Arc<dyn Offset>]> {
    Ramp::new(entries).alone()
}

impl Offset for Ramp {
    fn rows(&self) -> &[FieldRef] {
        &self.fields
    }

    fn at(&self, row: usize, when: &When) -> f64 {
        self.segments[row].at(when.at)
    }

    fn motion(&self, row: usize, from: &When) -> Motion {
        let segment = &self.segments[row];
        Motion {
            moving: segment.moving(from.at),
            until: segment.next_change(from.at).filter(|at| *at > from.at),
        }
    }
}
