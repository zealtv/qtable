//! A contributor for tests and timing runs (`dev-hooks`), in place of a modulator: a sine on each
//! argument, in musical time, each a little behind the one before, so that every value of every frame
//! is a new one. It ships in no release build.
use std::f64::consts::TAU;
use std::sync::Arc;

use super::{Motion, Offset, When};
use crate::model::{BeatTime, FieldRef, TICKS_PER_BEAT};

/// One turn: two bars of 4/4, as long as the lanes the timing runs compare it with.
const CYCLE: BeatTime = BeatTime(8 * TICKS_PER_BEAT);

#[derive(Debug)]
pub(in crate::scheduler) struct Sway {
    fields: Vec<FieldRef>,
    depth: f64,
}

impl Sway {
    /// Moves each of `fields` as far as `depth` either way.
    pub fn new(fields: Vec<FieldRef>, depth: f64) -> Self {
        Self { fields, depth }
    }

    /// The one contributor of a set in which nothing else moves anything.
    pub fn alone(self) -> Arc<[Arc<dyn Offset>]> {
        Arc::new([Arc::new(self)])
    }
}

impl Offset for Sway {
    fn rows(&self) -> &[FieldRef] {
        &self.fields
    }

    fn at(&self, row: usize, when: &When) -> f64 {
        let turn = when.ticks / CYCLE.0 as f64 + row as f64 / self.fields.len() as f64;
        self.depth * (turn * TAU).sin()
    }

    fn motion(&self, _: usize, _: &When) -> Motion {
        Motion::MOVING
    }
}
