//! The set's modulators as the value seam asks about them (`Offset`): today, its LFOs.
//!
//! A sync takes one contributor from each LFO, whether it moves anything or not. It holds what only an edit
//! changes: which track it is on, what it keeps time with, and its rows. All else, its wave, its rate, its Phase,
//! each Depth and whether it is on, it reads at the instant it is asked about (`When::input`), so a hand and a lane
//! are heard at once and an output with a delay hears them in its own time.
//!
//! **Where the wave stands** is a count of turns, worked out from the instant alone:
//!
//! - in Clip time, the beats since the last launch on its track, or since Play before there has been one. A
//!   clip that stops leaves it running;
//! - in Set time, the beats since the bars were first counted, as every launch grid counts them;
//! - in Free time, the seconds since Play. There alone the rate's past counts, or turning it would throw the
//!   wave to another place, so the state keeps where it had got to (`When::turns`).
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::automation::{Motion, Offset, When};
use crate::model::*;

/// Its own parameters, in the order `Offset::reads` lists them; its rows' Depths follow.
const ON: usize = 0;
const WAVE: usize = 1;
const RATE: usize = 2;
const PHASE: usize = 3;
const DEPTHS: usize = 4;

/// One LFO, with the rows of it that are on.
#[derive(Debug, PartialEq)]
pub(super) struct Lfo {
    track: TrackId,
    device: DeviceId,
    sync: LfoSync,
    rows: Vec<ModulationRow>,
    /// What each of `rows` moves.
    targets: Vec<FieldRef>,
    reads: Vec<ParameterRef>,
}

impl Lfo {
    /// A row on a modulator's own number moves nothing. An LFO with no row that moves is asked about all
    /// the same: its wave runs on where its face shows it, and a row it is given later joins that wave.
    fn new(project: &Project, track: TrackId, device: &Device) -> Option<Self> {
        let DeviceKind::Lfo(lfo) = &device.kind else {
            return None;
        };
        let moves = |row: &&ModulationRow| {
            let ParameterRef { track, device, .. } = &row.target.parameter;
            let DeviceRef::Chain(device) = device;
            let holder = project
                .track(*track)
                .and_then(|track| track.device(*device));
            row.on && holder.is_some_and(|d| d.kind.capabilities().role != DeviceRole::Modulator)
        };
        // Its Depth is a parameter, read where it is asked for.
        let bare = |row: &ModulationRow| ModulationRow {
            depth: 0.0,
            ..row.clone()
        };
        let rows: Vec<_> = lfo.rows.iter().filter(moves).map(bare).collect();
        let own = [
            DEVICE_ON,
            LfoParameter::Wave.key(),
            LfoParameter::Rate.key(),
            LfoParameter::Phase.key(),
        ];
        let keys = own.map(|key| ParameterKey(key.into())).into_iter();
        let depths = rows.iter().map(ModulationRow::depth_key);
        let reads = keys.chain(depths).map(|key| ParameterRef {
            track,
            device: DeviceRef::Chain(device.id),
            key,
        });
        Some(Self {
            track,
            device: device.id,
            sync: lfo.sync,
            reads: reads.collect(),
            targets: rows.iter().map(|row| row.target.clone()).collect(),
            rows,
        })
    }

    fn wave(&self, when: &When) -> LfoWave {
        LfoWave::at_index(when.input(WAVE))
    }

    /// Where the wave stands at `when`.
    fn place(&self, when: &When) -> Place {
        let phase = when.input(PHASE) / 360.0;
        if self.sync == LfoSync::Free {
            let (turns, rate) = when.turns();
            return Place {
                turns: turns + phase,
                pace: Pace::Seconds(rate),
            };
        }
        let meter = when.meter();
        let start = match self.sync {
            LfoSync::Clip => when.launch(self.track),
            _ => meter.origin,
        };
        let rate = LfoRate::at_index(when.input(RATE));
        let turn = rate.length(meter.signature).ticks() as f64;
        Place {
            turns: (when.ticks - start.ticks() as f64) / turn + phase,
            pace: Pace::Ticks(turn),
        }
    }
}

/// How many turns a wave has made, and how fast it makes them.
#[derive(Clone, Copy)]
struct Place {
    turns: f64,
    pace: Pace,
}

#[derive(Clone, Copy)]
enum Pace {
    /// So many ticks to a turn.
    Ticks(f64),
    /// So many turns a second.
    Seconds(f64),
}

impl Place {
    /// The turns made by `to`, going on from `from` as it goes there.
    fn turns_at(&self, from: &When, to: Instant) -> Option<f64> {
        Some(match self.pace {
            Pace::Ticks(turn) => self.turns + (from.ticks_at(to)? - from.ticks) / turn,
            Pace::Seconds(rate) => {
                self.turns + to.saturating_duration_since(from.at).as_secs_f64() * rate
            }
        })
    }

    /// The instant at which it has made `turns` more.
    fn after(&self, from: &When, turns: f64) -> Option<Instant> {
        match self.pace {
            Pace::Ticks(turn) => from.instant_between(from.ticks + turns * turn),
            Pace::Seconds(rate) => {
                let wait = Duration::try_from_secs_f64(turns / rate).ok()?;
                from.at.checked_add(wait + Duration::from_nanos(1))
            }
        }
    }
}

impl Offset for Lfo {
    fn rows(&self) -> &[FieldRef] {
        &self.targets
    }

    fn name(&self) -> u64 {
        self.device.0
    }

    fn row_name(&self, row: usize) -> u32 {
        self.rows[row].id
    }

    fn reads(&self) -> &[ParameterRef] {
        &self.reads
    }

    fn row_reads(&self, row: usize) -> [Range<usize>; 2] {
        [0..DEPTHS, DEPTHS + row..DEPTHS + row + 1]
    }

    fn counts_launches_of(&self) -> Option<TrackId> {
        (self.sync == LfoSync::Clip).then_some(self.track)
    }

    fn turns_a_second(&self, project: &Project) -> Option<f64> {
        // Kept in every Sync, so that Free counts from Play whenever it is chosen.
        match &project.track(self.track)?.device(self.device)?.kind {
            DeviceKind::Lfo(lfo) => Some(lfo.free_rate),
            _ => None,
        }
    }

    fn turns(&self, when: &When) -> Option<f64> {
        Some(self.place(when).turns)
    }

    fn on(&self, when: &When) -> bool {
        when.input(ON) >= 0.5
    }

    fn at(&self, row: usize, when: &When) -> f64 {
        if !self.on(when) {
            return 0.0;
        }
        let way = self.wave(when).way(self.place(when).turns);
        self.rows[row].offset(when.input(DEPTHS + row), way)
    }

    fn motion(&self, row: usize, from: &When) -> Motion {
        // Another state of any of these comes with a lane or an edit, which the seam looks out for.
        if !self.on(from) || still(from.input(DEPTHS + row)) {
            return Motion::STILL;
        }
        let (wave, place) = (self.wave(from), self.place(from));
        let edge = wave.to_next_edge(place.turns);
        let launch = self
            .counts_launches_of()
            .and_then(|track| from.next_launch(track));
        let bars = match self.sync {
            LfoSync::Free => None,
            LfoSync::Clip | LfoSync::Set => from.next_clock_change(),
        };
        let edge = edge.and_then(|turns| place.after(from, turns));
        Motion {
            moving: !wave.holds(),
            until: edge.into_iter().chain(launch).chain(bars).min(),
        }
    }

    fn between(&self, row: usize, from: &When, to: Instant) -> [f64; 2] {
        if !self.on(from) {
            return [0.0; 2];
        }
        let place = self.place(from);
        let Some(end) = place.turns_at(from, to) else {
            return [f64::NEG_INFINITY, f64::INFINITY];
        };
        let depth = from.input(DEPTHS + row);
        let ways = self.wave(from).ways_between(place.turns, end);
        // The bend rises all the way, so the ends of the travel are the ends of the offset.
        let [a, b] = ways.map(|way| self.rows[row].offset(depth, way));
        [a.min(b), a.max(b)]
    }
}

/// Whether a Depth moves nothing; one that can't be read doesn't either.
fn still(depth: f64) -> bool {
    depth == 0.0 || !depth.is_finite()
}

/// The set's modulators as the last sync found them, so that the next can tell whether any changed.
#[derive(Clone, Default)]
pub(super) struct Modulators {
    lfos: Vec<Arc<Lfo>>,
    /// What tests and measurements move beside them.
    installed: Arc<[Arc<dyn Offset>]>,
    all: Arc<[Arc<dyn Offset>]>,
}

impl Modulators {
    #[cfg(any(test, feature = "dev-hooks"))]
    pub fn install(&mut self, installed: Arc<[Arc<dyn Offset>]>) {
        self.installed = installed;
        self.gather();
    }

    /// Every contributor, the same `Arc` while each is as it was.
    pub fn all(&self) -> &Arc<[Arc<dyn Offset>]> {
        &self.all
    }

    pub fn take(&mut self, project: &Project) {
        let old = &self.lfos;
        let taken: Vec<_> = (project.modulators())
            .filter_map(|(track, device)| Lfo::new(project, track.id, device))
            .map(|lfo| match old.iter().find(|old| ***old == lfo) {
                Some(old) => Arc::clone(old),
                None => Arc::new(lfo),
            })
            .collect();
        let same = |(a, b): (&Arc<Lfo>, &Arc<Lfo>)| Arc::ptr_eq(a, b);
        if taken.len() == old.len() && taken.iter().zip(old).all(same) {
            return;
        }
        self.lfos = taken;
        self.gather();
    }

    fn gather(&mut self) {
        let lfos = self
            .lfos
            .iter()
            .map(|lfo| Arc::clone(lfo) as Arc<dyn Offset>);
        self.all = lfos.chain(self.installed.iter().cloned()).collect();
    }
}

#[cfg(test)]
mod tests;
