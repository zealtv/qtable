//! What Address bands reads from the engine: for each strip, one band per address, each with the
//! ballistics Peak and flow gives a whole strip (`meter_flow::Flow`, on the same log scale), and
//! a foot that stays lit for a while after a send (mockup V4, accepted 2026-12-01).
//!
//! The engine lists a strip's addresses sorted, at most `MAX_ADDRESSES`, with the rest folded
//! into one "other" band (`StripMeter::bands`, `other`). The bands stand left to right in the order
//! Score reads top to bottom (`Form::order`: colours first, switches last; decided 2026-12-29), by
//! address within a kind, and "other" at the end. This module follows each band by its address, not by
//! its place in the list, so a new address that sorts in front of it shifts it sideways without
//! disturbing its marks. A colour's band also has the colour it sent last, for its foot. A band is read like a strip: its message count,
//! differenced once per tick, steps its `Flow` in seconds, so a slow tick draws what a fast
//! one would. The foot depends only on the age of the band's last send, and falls from lit to
//! faint over `FOOT_LIT` seconds, so a rare address (a cue once every four bars) stays visible.
//!
//! GUI session state; nothing here is saved.
use crate::control::meter_bands::{BandKind, BandMark};
use crate::meter_flow::{Flow, drawn_since};
use crate::meter_kinds::Kinds;
use crate::meter_rows::Row;
use qtable_engine::meter::{Band, Meters};
use qtable_engine::model::{Project, TrackId};
use qtable_engine::sent::MessageKind;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

/// Seconds a band's foot takes to fall from lit to faint after a send.
pub(crate) const FOOT_LIT: f32 = 4.0;

/// One band's state.
#[derive(Clone, Debug)]
struct Entry {
    address: Arc<str>,
    other: bool,
    kind: MessageKind,
    flow: Flow,
    /// The band's message count when last read.
    seen: u64,
    /// 1 at a send, falling to 0 over `FOOT_LIT` seconds.
    foot: f32,
    /// What it carries; None for a band a capture holds.
    row: Option<Row>,
    /// The colour it sent last, if it carries one.
    sent: Option<[f32; 3]>,
}

impl Entry {
    fn matches(&self, band: &Band, other: bool) -> bool {
        self.other == other && (other || self.address == band.address)
    }

    fn mark(&self) -> BandMark {
        BandMark {
            kind: match (self.other, self.kind) {
                (true, _) => BandKind::Other,
                (false, MessageKind::Event) => BandKind::Event,
                (false, MessageKind::Parameter) => BandKind::Parameter,
            },
            flow: self.flow.marks().flow,
            column: self.flow.marks().column,
            foot: self.foot,
            sent: self.sent,
        }
    }

    /// Where it stands among the strip's bands.
    fn order(&self) -> (bool, u8) {
        let row = self.row.as_ref();
        (self.other, row.map_or(0, |row| row.form(false).order()))
    }

    fn still(&self) -> bool {
        self.flow.still() && self.foot <= 0.0
    }
}

/// How lit a foot is `age` seconds after a send: 1 at the send, 0 from `FOOT_LIT` on.
pub(crate) fn foot_level(age: f32) -> f32 {
    if age.is_nan() {
        return 0.0;
    }
    (1.0 - age.max(0.0) / FOOT_LIT).clamp(0.0, 1.0)
}

fn age(last_send: Instant, now: Instant) -> f32 {
    now.saturating_duration_since(last_send).as_secs_f32()
}

/// Every strip's bands, advanced once per tick from the snapshot's meters.
#[derive(Debug, Default)]
pub(crate) struct Bands {
    strips: HashMap<TrackId, Vec<Entry>>,
    at: Option<Instant>,
}

impl Bands {
    /// Read the snapshot's bands at `now`: each band steps by the messages sent since the last
    /// read, a band the engine no longer lists is forgotten, and a new one starts. `revision` is
    /// `project`'s.
    pub(crate) fn update(
        &mut self,
        project: &Project,
        revision: u64,
        meters: &Meters,
        now: Instant,
    ) {
        let dt = self.at.map_or(0.0, |at| age(at, now));
        self.at = Some(now);
        let mut previous = std::mem::take(&mut self.strips);
        let kinds = Kinds::new(project);
        for meter in &meters.strips {
            if meter.bands.is_empty() && meter.other.is_none() {
                continue;
            }
            let kind = |band: &Band| kinds.of(meter.strip, band);
            let mut old = previous.remove(&meter.strip).unwrap_or_default();
            let listed = meter
                .bands
                .iter()
                .map(|band| (band, false))
                .chain(meter.other.iter().map(|band| (band, true)));
            let mut entries: Vec<Entry> = listed
                .map(|(band, other)| {
                    let mut entry = match old.iter().position(|e| e.matches(band, other)) {
                        Some(index) => old.swap_remove(index),
                        None => Entry {
                            address: Arc::clone(&band.address),
                            other,
                            kind: band.kind,
                            flow: Flow::default(),
                            // A band this read hasn't met starts at zero: what it has sent is a
                            // burst only as far as its rate says it was sent just now.
                            seen: 0,
                            foot: 0.0,
                            row: None,
                            sent: None,
                        },
                    };
                    entry.kind = band.kind;
                    let row = Row::read(band, other, entry.row.as_ref(), revision, &kind, now);
                    entry.sent = row.colour();
                    entry.row = Some(row);
                    entry.foot = foot_level(age(band.last_send, now));
                    // Counts going backwards (members folded out of "other") are no burst, and
                    // neither is a rise past what the band sent in the last second (a band
                    // met with its history, an address folded into "other": `drawn_since`).
                    let delta = band.count.saturating_sub(entry.seen);
                    let sent = drawn_since(delta, band.rate.round() as u64, dt);
                    if dt > 0.0 {
                        entry.seen = band.count;
                        entry.flow.step(dt, sent);
                    } else {
                        // The first read has no interval: what is new waits for the next.
                        entry.seen = band.count - sent;
                    }
                    entry
                })
                .collect();
            // The sort is stable: within a kind the engine's order holds.
            entries.sort_by_key(Entry::order);
            self.strips.insert(meter.strip, entries);
        }
    }

    /// Whether a read has set the clock: false after `reset`.
    #[cfg(test)]
    pub(crate) fn tracking(&self) -> bool {
        self.at.is_some()
    }

    /// A new project, or a new engine: whatever was drawn so far is history.
    pub(crate) fn reset(&mut self) {
        self.strips.clear();
        self.at = None;
    }

    /// What to draw for a strip, left to right: its addresses in Score's order, then "other".
    pub(crate) fn marks(&self, strip: TrackId) -> Vec<BandMark> {
        self.strips.get(&strip).map_or_else(Vec::new, |entries| {
            entries.iter().map(Entry::mark).collect()
        })
    }

    /// What the `index`th band of a strip (left to right, as drawn) stands for, for its popup.
    pub(crate) fn target(
        &self,
        strip: TrackId,
        index: usize,
    ) -> Option<crate::meter_popup::Target> {
        let entry = self.strips.get(&strip)?.get(index)?;
        Some(if entry.other {
            crate::meter_popup::Target::Other
        } else {
            crate::meter_popup::Target::Address(Arc::clone(&entry.address))
        })
    }

    /// Whether any band is moving or any foot is still falling: the tick runs at its fast rate
    /// until every one is still.
    pub(crate) fn animating(&self) -> bool {
        self.strips.values().flatten().any(|entry| !entry.still())
    }

    /// Replace a strip's bands, for a capture that holds a picture. Each is run through the
    /// real ballistics (`Flow::simulated`), so the picture shows what the meter does.
    #[cfg(any(test, feature = "dev-hooks"))]
    pub(crate) fn hold(&mut self, strip: TrackId, held: Vec<Held>) {
        let entries = held
            .into_iter()
            .map(|held| Entry {
                address: held.address.into(),
                other: held.other,
                kind: held.kind,
                flow: held.pattern.map_or_else(Flow::default, Flow::simulated),
                seen: 0,
                foot: foot_level(held.age),
                row: None,
                sent: held.sent,
            })
            .collect();
        self.strips.insert(strip, entries);
    }
}

/// A band a capture holds: traffic (None for a band that has gone quiet) and how long ago it
/// last sent.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) struct Held {
    pub address: String,
    pub other: bool,
    pub kind: MessageKind,
    pub pattern: Option<crate::meter_flow::Pattern>,
    pub age: f32,
    /// The colour it sent last, for one that carries a colour.
    pub sent: Option<[f32; 3]>,
}

#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) mod capture;
#[cfg(test)]
mod tests;
