//! The synchronous driver: runs a [`Generator`] over windows of run time and a parameter timeline,
//! with no thread and no clock, and returns its blocks. It is the oracle harness: property tests
//! run generators through it, golden streams are recorded with it, and a scripted port is diffed
//! against a Rust device through it.
//!
//! It does what a live host does for one stream, minus the timing: numbers the windows, reads the
//! values in force at each window's end, lends the stream's seeded random source, clamps the
//! period `render` asks for, and stamps each block. Live play only adds *when* each render
//! happens, so the blocks a host sends for the same windows are these blocks.
use super::{
    Block, Generator, Random, RunTime, StreamId, Tick, Window, build, clamp_period, value_slots,
};
use crate::model::{DeviceKind, StreamDecl};

/// Parameter values over run time: what [`Tick::value`] reads for a window ending at `at`.
pub trait Values {
    /// Write the value of each slot in force at `at` into `out`, one per value slot.
    fn read(&self, at: RunTime, out: &mut [f64]);
}

impl<F: Fn(RunTime, &mut [f64])> Values for F {
    fn read(&self, at: RunTime, out: &mut [f64]) {
        self(at, out)
    }
}

/// A parameter timeline of steps: starting values, then changes, each in force from its instant
/// on (at or before a window's end, it reaches that window).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timeline {
    initial: Vec<f64>,
    changes: Vec<Change>,
}

/// One step of a [`Timeline`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub at: RunTime,
    pub slot: usize,
    pub value: f64,
}

impl Timeline {
    /// Values that never change.
    pub fn new(initial: Vec<f64>) -> Self {
        Self {
            initial,
            changes: Vec::new(),
        }
    }

    /// This timeline with slot `slot` changing to `value` at `at`. Changes at one instant apply in
    /// the order they were added.
    pub fn set(mut self, at: RunTime, slot: usize, value: f64) -> Self {
        let place = self.changes.partition_point(|change| change.at <= at);
        self.changes.insert(place, Change { at, slot, value });
        self
    }

    pub fn changes(&self) -> &[Change] {
        &self.changes
    }
}

impl Values for Timeline {
    fn read(&self, at: RunTime, out: &mut [f64]) {
        for (value, initial) in out.iter_mut().zip(&self.initial) {
            *value = *initial;
        }
        for change in self.changes.iter().take_while(|change| change.at <= at) {
            if let Some(value) = out.get_mut(change.slot) {
                *value = change.value;
            }
        }
    }
}

/// One stream's host, run by hand.
#[derive(Clone, Debug)]
pub struct Driver {
    stream: StreamId,
    outputs: usize,
    random: Random,
    values: Vec<f64>,
    index: u64,
    from: RunTime,
    next: RunTime,
}

impl Driver {
    /// A driver for a freshly seeded stream of `decl`, whose device has `slots` value slots.
    pub fn new(stream: StreamId, decl: &StreamDecl, slots: usize) -> Self {
        Self {
            stream,
            outputs: decl.outputs.len(),
            random: Random::new(decl.seed),
            values: vec![0.0; slots],
            index: 0,
            from: RunTime::ZERO,
            next: RunTime::ZERO,
        }
    }

    /// A driver and a fresh generator for a device kind, or None for a kind that generates nothing.
    pub fn start(stream: StreamId, kind: &DeviceKind) -> Option<(Self, Box<dyn Generator>)> {
        let decl = kind.stream()?;
        let generator = build(kind, None)?;
        Some((Self::new(stream, &decl, value_slots(kind).len()), generator))
    }

    /// When the generator asked to tick next (run time zero before the first tick).
    pub fn next(&self) -> RunTime {
        self.next
    }

    /// Render one window, from the last window's end (zero at first) to `to`. A `to` before the
    /// last window's end gives an empty window there. A live host never asks for a window longer
    /// than [`MAX_PERIOD`](super::MAX_PERIOD), and neither should a caller.
    pub fn render(
        &mut self,
        generator: &mut dyn Generator,
        to: RunTime,
        values: &dyn Values,
    ) -> Block {
        let window = Window {
            index: self.index,
            from: self.from,
            to: to.max(self.from),
        };
        values.read(window.to, &mut self.values);
        let mut tick = Tick::new(window, &self.values, &mut self.random, self.outputs);
        let period = clamp_period(generator.render(&mut tick));
        let (messages, faults) = tick.finish();
        self.index += 1;
        self.from = window.to;
        self.next = window.to.after(period);
        Block {
            stream: self.stream,
            epoch: 0,
            tick: window.index,
            at: window.to,
            next: self.next,
            messages,
            faults,
            last: false,
        }
    }

    /// Render each window ending at `ends`, in order.
    pub fn run_windows(
        &mut self,
        generator: &mut dyn Generator,
        values: &dyn Values,
        ends: impl IntoIterator<Item = RunTime>,
    ) -> Vec<Block> {
        ends.into_iter()
            .map(|to| self.render(generator, to, values))
            .collect()
    }

    /// Render at the times the generator asks for, as a host that never falls behind would, until
    /// the next tick lies after `end`.
    pub fn run_until(
        &mut self,
        generator: &mut dyn Generator,
        values: &dyn Values,
        end: RunTime,
    ) -> Vec<Block> {
        let mut blocks = Vec::new();
        while self.next <= end {
            let to = self.next;
            blocks.push(self.render(generator, to, values));
            if self.next == to {
                break; // run time saturated
            }
        }
        blocks
    }
}
