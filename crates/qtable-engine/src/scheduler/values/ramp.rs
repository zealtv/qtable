//! A test-only offset contributor: a straight ramp on each chosen argument, holding its start
//! value before and its end value after. A ramp from a value to itself is a constant offset.
use std::time::{Duration, Instant};

use super::Offset;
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

    pub fn segment(&self, field: &FieldRef) -> Option<&Segment> {
        let index = self.fields.iter().position(|f| f == field)?;
        Some(&self.segments[index])
    }
}

impl Offset for Ramp {
    fn fields(&self) -> &[FieldRef] {
        &self.fields
    }

    fn at(&self, field: &FieldRef, at: Instant) -> f64 {
        self.segment(field).map_or(0.0, |segment| segment.at(at))
    }

    fn next_change(&self, field: &FieldRef, from: Instant) -> Option<Instant> {
        self.segment(field)?.next_change(from)
    }
}
