//! What Raster and scope reads from the engine: for each strip, the sends of the last 2 s with
//! their age as of the tick that read them, so the box can draw time across its width
//! (`control::meter_raster`).
//!
//! The engine lists a strip's addresses sorted (`StripMeter::bands`, then "other"), and each
//! mark names its row among them, so the rows stand in the same order as Address bands. This
//! module only turns marks into what the box draws:
//!
//! - an event, or a parameter with no number, is a tick;
//! - a parameter's first number is a trace. Numbers have no common scale (a fader runs 0 to 1, a
//!   MIDI value 0 to 127, a frequency thousands), so each row scales to the range its address has
//!   shown: the lowest and highest value seen since the row last went quiet for the whole window.
//!   The range only widens while the row sends, so a trace holds its place as the window scrolls,
//!   a ramp reads as a ramp, and a value that never changes stands mid-row. One stray huge value
//!   flattens the rest until the row goes quiet.
//!
//! A strip with nothing in the window has no raster: its box stays empty, and nothing moves, so
//! the tick may slow (`animating`).
//!
//! GUI session state; nothing here is saved.
use crate::control::meter_raster::{MarkLook, Raster, RasterMark, WINDOW};
use qtable_engine::meter::{Mark, Meters, StripMeter};
use qtable_engine::model::TrackId;
use qtable_engine::sent::MessageKind;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

/// How far past `WINDOW` a mark may be at the tick that reads it. The engine cut the window a
/// moment before, so a mark a little older slides off the left edge rather than vanishing.
const SLACK: f32 = 0.25;

/// The lowest and highest value a row has shown.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Range {
    low: f32,
    high: f32,
}

impl Range {
    fn of(value: f32) -> Self {
        Self {
            low: value,
            high: value,
        }
    }

    fn widen(&mut self, value: f32) {
        self.low = self.low.min(value);
        self.high = self.high.max(value);
    }

    /// Where `value` stands in the range, 0 (the lowest) to 1 (the highest); mid-row while the
    /// range has no width.
    fn position(self, value: f32) -> f32 {
        let span = self.high - self.low;
        if span <= f32::EPSILON * self.high.abs().max(self.low.abs()).max(1.0) {
            return 0.5;
        }
        ((value - self.low) / span).clamp(0.0, 1.0)
    }
}

/// A mark's number, if it draws as a trace: a parameter whose first number is finite.
fn number(mark: &Mark) -> Option<f32> {
    (mark.kind == MessageKind::Parameter)
        .then_some(mark.value)
        .flatten()
        .filter(|value| value.is_finite())
}

fn age(at: Instant, now: Instant) -> f32 {
    now.saturating_duration_since(at).as_secs_f32()
}

/// Every strip's raster, rebuilt once per tick from the snapshot's meters.
#[derive(Debug, Default)]
pub(crate) struct Rasters {
    strips: HashMap<TrackId, Raster>,
    /// Each row's range by address ("" is the folded "other"), per strip.
    ranges: HashMap<TrackId, HashMap<Arc<str>, Range>>,
}

impl Rasters {
    /// Read the snapshot's marks at `now`.
    pub(crate) fn update(&mut self, meters: &Meters, now: Instant) {
        let mut previous = std::mem::take(&mut self.ranges);
        self.strips.clear();
        for meter in &meters.strips {
            if meter.marks.is_empty() {
                continue;
            }
            let ranges = previous.remove(&meter.strip).unwrap_or_default();
            let (raster, ranges) = Self::read(meter, ranges, now);
            if !raster.marks.is_empty() {
                self.strips.insert(meter.strip, raster);
                self.ranges.insert(meter.strip, ranges);
            }
        }
    }

    /// One strip's raster, and the ranges its rows now hold.
    fn read(
        meter: &StripMeter,
        mut ranges: HashMap<Arc<str>, Range>,
        now: Instant,
    ) -> (Raster, HashMap<Arc<str>, Range>) {
        let rows = meter.bands.len() + usize::from(meter.other.is_some());
        let row_of = |mark: &Mark| mark.row.min(rows.saturating_sub(1));
        let address = |row: usize| -> Arc<str> {
            meter
                .bands
                .get(row)
                .map_or_else(|| "".into(), |band| Arc::clone(&band.address))
        };
        let fresh = |mark: &&Mark| age(mark.at, now) <= WINDOW + SLACK;
        // A row that sent nothing in the window starts its range again: what is left is the rows
        // that have a number in view.
        let mut seen: HashMap<Arc<str>, Range> = HashMap::new();
        for mark in meter.marks.iter().filter(fresh) {
            if let Some(value) = number(mark) {
                let key = address(row_of(mark));
                match seen.get_mut(&key) {
                    Some(range) => range.widen(value),
                    None => {
                        let mut range = ranges.remove(&key).unwrap_or_else(|| Range::of(value));
                        range.widen(value);
                        seen.insert(key, range);
                    }
                }
            }
        }
        let marks = meter
            .marks
            .iter()
            .filter(fresh)
            .map(|mark| {
                let row = row_of(mark);
                let look = match number(mark) {
                    Some(value) => MarkLook::Trace(seen[&address(row)].position(value)),
                    None => MarkLook::Tick,
                };
                RasterMark {
                    age: age(mark.at, now),
                    row,
                    look,
                }
            })
            .collect();
        (Raster::new(rows, meter.other.is_some(), marks), seen)
    }

    /// A new project, or a new engine: whatever was drawn so far is history.
    pub(crate) fn reset(&mut self) {
        self.strips.clear();
        self.ranges.clear();
    }

    /// What to draw for a strip: its rows and marks, or an empty raster while nothing is in the
    /// window.
    pub(crate) fn raster(&self, strip: TrackId) -> Raster {
        self.strips
            .get(&strip)
            .cloned()
            .unwrap_or_else(|| Raster::new(0, false, Vec::new()))
    }

    /// Whether anything is in the window: the tick runs at its fast rate until the last mark
    /// has gone, and a set that is still costs nothing.
    pub(crate) fn animating(&self) -> bool {
        !self.strips.is_empty()
    }

    /// Replace a strip's raster, for a capture that holds a picture.
    #[cfg(any(test, feature = "dev-hooks"))]
    pub(crate) fn hold(&mut self, strip: TrackId, raster: Raster) {
        self.strips.insert(strip, raster);
    }
}

#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) mod capture;
#[cfg(test)]
mod tests;
