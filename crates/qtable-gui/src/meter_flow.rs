//! What Peak and flow reads from the engine: a strip's message count, differenced once per tick
//! into a rate, and the three marks the box draws from it (mockup V1, accepted 2026-12-01):
//!
//! - **flow**, the bright bar: the average rate over about a second (an exponential average,
//!   time constant `TAU`);
//! - **column**, the dim column: jumps to a message's rate on every message and falls back
//!   slowly (`FALL` seconds for the whole scale), never below the flow;
//! - **hold**, the peak line: the column's highest recent mark, held `HOLD` seconds, then
//!   falling quickly onto the column.
//!
//! All three are positions on the box's log scale (`control::meter::position`), 0 to 1. The
//! ballistics step in seconds, not in frames, so a slow tick draws what a fast one would, and a
//! test can run a minute in a loop.
use crate::control::meter::{Marks, position};
use qtable_engine::meter::Meters;
use qtable_engine::model::TrackId;
use std::collections::HashMap;
use std::time::Instant;

/// Seconds the bar averages over (the mockup's slow reading).
const TAU: f32 = 0.8;
/// Seconds for the column to fall the whole scale.
const FALL: f32 = 1.3;
/// Seconds the peak line holds before it falls.
const HOLD: f32 = 1.5;
/// Seconds for the released peak line to fall the whole scale.
const HOLD_FALL: f32 = 0.4;
/// A message is a hit of this many messages per second over one frame. The frame is the tick
/// (33 ms while anything moves), kept between 1/60 and 1/30 s so a hit reads the same height
/// whatever interval the tick had: one message is about 30 a second, as the mockup's frame
/// made it about 60.
const FRAME_MIN: f32 = 1.0 / 60.0;
const FRAME_MAX: f32 = 1.0 / 30.0;

/// How many of the `delta` messages a count rose by since the last read, `dt` seconds ago, to
/// draw as sent in that interval. The engine says how many went in the last second (`recent`):
/// a rise within that is what it looks like, a first message or a rush. A rise past it can't be
/// all new: the strip or band was first met with its history, or members moved into it (a track
/// into a group, an address folded into "other"). Only its share of the interval at its recent
/// rate is drawn then, so history never reads as a burst.
pub(crate) fn drawn_since(delta: u64, recent: u64, dt: f32) -> u64 {
    if delta <= recent {
        return delta;
    }
    let share = (recent as f32 * dt.max(0.0)).ceil() as u64;
    share.min(delta)
}

/// One strip's marks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Flow {
    /// Messages per second, averaged over about a second.
    rate: f32,
    column: f32,
    hold: f32,
    /// Seconds since the hold last rose or was reached.
    held_for: f32,
    /// The count when last read.
    seen: u64,
}

impl Flow {
    /// Advance `dt` seconds in which `messages` were sent.
    pub(crate) fn step(&mut self, dt: f32, messages: u64) {
        let dt = dt.max(1e-3);
        let hits = messages as f32;
        let a = 1.0 - (-dt / TAU).exp();
        self.rate += (hits / dt - self.rate) * a;
        if self.rate < 0.02 {
            self.rate = 0.0;
        }
        // The column falls over the interval first, then a hit lifts it: a message reads its full
        // height on arrival, whatever the interval was.
        self.column = (self.column - dt / FALL).max(0.0);
        if messages > 0 {
            let frame = dt.clamp(FRAME_MIN, FRAME_MAX);
            self.column = self.column.max(position(hits / frame));
        }
        self.column = self.column.max(position(self.rate));
        if self.column >= self.hold {
            self.hold = self.column;
            self.held_for = 0.0;
        } else {
            self.held_for += dt;
            if self.held_for > HOLD {
                self.hold = self.column.max(self.hold - dt / HOLD_FALL);
            }
        }
    }

    /// The marks to draw: positions on the log scale, 0 to 1, and no budget (the strip adds it).
    pub(crate) fn marks(&self) -> Marks {
        Marks {
            flow: position(self.rate),
            column: self.column,
            hold: self.hold,
            budget: None,
        }
    }

    /// Nothing is drawn and nothing will move until a message arrives.
    pub(crate) fn still(&self) -> bool {
        let marks = self.marks();
        marks.flow == 0.0 && marks.column == 0.0 && marks.hold == 0.0
    }
}

/// Traffic a capture holds a strip at, run through the real ballistics (`Flow::simulated`), so
/// a captured meter shows what the meter does and not a drawn picture of it. Illustrative, not
/// measured traffic.
#[cfg(any(test, feature = "dev-hooks"))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pattern {
    /// This many messages a second, steadily: a stream.
    Stream(f32),
    /// This many separate hits a second, caught 0.3 s after the last (or, for hits closer than
    /// that, 60% of the way to the next).
    Hits(f32),
}

#[cfg(any(test, feature = "dev-hooks"))]
impl Flow {
    /// A flow after `pattern` has run for a few seconds at the 30 ms tick.
    pub(crate) fn simulated(pattern: Pattern) -> Self {
        const STEP: f32 = 1.0 / 30.0;
        let (rate, hits) = match pattern {
            Pattern::Stream(rate) => (rate, false),
            Pattern::Hits(rate) => (rate, true),
        };
        let mut flow = Self::default();
        let (mut owed, mut since_hit, mut elapsed) = (0.0_f32, 0.0_f32, 0.0_f32);
        let caught = (0.6 / rate.max(f32::EPSILON)).min(0.3);
        // Hits faster than a tick never leave a gap to catch the meter in: stop at 8 s then.
        while elapsed < 4.0 || (hits && since_hit < caught && elapsed < 8.0) {
            owed += rate * STEP;
            let sent = owed.floor();
            owed -= sent;
            since_hit = if sent > 0.0 { 0.0 } else { since_hit + STEP };
            flow.step(STEP, sent as u64);
            elapsed += STEP;
        }
        flow
    }
}

/// Every strip's marks, advanced once per tick from the snapshot's meters. GUI session state;
/// nothing here is saved.
#[derive(Debug, Default)]
pub(crate) struct Flows {
    strips: HashMap<TrackId, Flow>,
    at: Option<Instant>,
}

impl Flows {
    /// Read the snapshot's counts at `now`: each strip steps by the messages sent since the last
    /// read, and a strip with none decays.
    pub(crate) fn update(&mut self, meters: &Meters, now: Instant) {
        let dt = self
            .at
            .map_or(0.0, |at| now.saturating_duration_since(at).as_secs_f32());
        self.at = Some(now);
        let mut sent: HashMap<TrackId, u64> = HashMap::new();
        for meter in &meters.strips {
            let total = meter.events + meter.parameters;
            // A strip this read hasn't met starts at zero: what it has sent is a burst only as
            // far as the engine says it was sent just now (`drawn_since`).
            let flow = self.strips.entry(meter.strip).or_default();
            let delta = total.saturating_sub(flow.seen);
            sent.insert(meter.strip, drawn_since(delta, meter.recent, dt));
            flow.seen = total;
        }
        if dt > 0.0 {
            for (strip, flow) in &mut self.strips {
                flow.step(dt, sent.get(strip).copied().unwrap_or(0));
            }
        } else {
            // The first read, or a second at the same instant, has no interval: what arrived
            // waits for the next one.
            for (strip, flow) in &mut self.strips {
                flow.seen -= sent.get(strip).copied().unwrap_or(0);
            }
        }
    }

    /// A new project, or a new engine: whatever was sent so far is history.
    pub(crate) fn reset(&mut self, meters: &Meters) {
        self.strips = meters
            .strips
            .iter()
            .map(|meter| {
                (
                    meter.strip,
                    Flow {
                        seen: meter.events + meter.parameters,
                        ..Flow::default()
                    },
                )
            })
            .collect();
        self.at = None;
    }

    pub(crate) fn marks(&self, strip: TrackId) -> Marks {
        self.strips
            .get(&strip)
            .map_or_else(Marks::default, Flow::marks)
    }

    /// Whether any meter is moving: the tick runs at its fast rate until every one is still.
    pub(crate) fn animating(&self) -> bool {
        self.strips.values().any(|flow| !flow.still())
    }

    /// Replace a strip's marks, for a capture that holds a picture.
    #[cfg(any(test, feature = "dev-hooks"))]
    pub(crate) fn hold(&mut self, strip: TrackId, flow: Flow) {
        self.strips.insert(strip, flow);
    }
}

#[cfg(test)]
mod tests;
