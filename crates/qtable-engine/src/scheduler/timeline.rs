//! Musical time ↔ content coordinates. No clocks, output delays or project mutation.
pub(super) use crate::model::region::Region;
use crate::model::{BeatTime, Clip};

impl Region {
    pub(super) fn of(clip: &Clip) -> Self {
        clip.region().normalised()
    }
}

/// The beat a run of content counts from. It may lie before the set's first beat: a clip at half
/// speed has played twice the beats since its launch (`Voice::keep_place`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd)]
pub(super) struct Origin(i128);

impl From<BeatTime> for Origin {
    fn from(beat: BeatTime) -> Self {
        Self(i128::from(beat.0))
    }
}

impl PartialEq<BeatTime> for Origin {
    fn eq(&self, beat: &BeatTime) -> bool {
        *self == Self::from(*beat)
    }
}

impl Origin {
    /// The origin of a run that has played `played` ticks by `beat`.
    pub fn before(beat: BeatTime, played: u64) -> Self {
        Self(i128::from(beat.0) - i128::from(played))
    }
    /// Ticks from here to `beat`; none for a beat before it.
    pub fn until(self, beat: BeatTime) -> u64 {
        Self::from(beat).since(self)
    }
    /// Ticks from `earlier` to here; none if it comes after.
    pub fn since(self, earlier: Self) -> u64 {
        u64::try_from((self.0 - earlier.0).max(0)).unwrap_or(u64::MAX)
    }
    /// `ticks` after this. None past the last beat there is.
    pub fn later(self, ticks: u64) -> Option<Self> {
        let at = self.0 + i128::from(ticks);
        (at <= i128::from(u64::MAX)).then_some(Self(at))
    }
    /// The beat `ticks` after this. None before the set's first beat, nor past the last there is.
    pub fn plus(self, ticks: u64) -> Option<BeatTime> {
        let beat = self.0 + i128::from(ticks);
        u64::try_from(beat).ok().map(BeatTime)
    }
    /// This as a beat that wraps round where it lies before the set's first, for a count that wraps back.
    pub fn wrapped(self) -> BeatTime {
        BeatTime(self.0 as u64)
    }
    pub fn is_after(self, beat: BeatTime) -> bool {
        self > Self::from(beat)
    }
    /// This as a beat, the set's first where it lies before that.
    pub fn beat(self) -> BeatTime {
        BeatTime(u64::try_from(self.0).unwrap_or(0))
    }
    fn ticks(self) -> f64 {
        self.0 as f64
    }
}

/// A Loop-off keeps the preceding stream for delayed sends, then runs linearly to End.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Continuation {
    pub at: Origin,
    pub position: BeatTime,
    pub previous: Region,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Timeline {
    launch: BeatTime,
    origin: Origin,
    passes: u64,
    cutoff: Option<BeatTime>,
    region: Region,
    end: Option<BeatTime>,
    continuation: Option<Continuation>,
}

impl Timeline {
    pub fn new(
        launch: BeatTime,
        origin: impl Into<Origin>,
        passes: u64,
        cutoff: Option<BeatTime>,
        region: Region,
    ) -> Self {
        let mut timeline = Self {
            launch,
            origin: origin.into(),
            passes,
            cutoff,
            region,
            end: cutoff,
            continuation: None,
        };
        timeline.refresh_end();
        timeline
    }

    pub fn continuing(mut self, continuation: Option<Continuation>) -> Self {
        self.continuation = continuation;
        if continuation.is_some() {
            self.refresh_end();
        }
        self
    }

    fn refresh_end(&mut self) {
        self.end = self
            .cutoff
            .into_iter()
            .chain((!self.region.looping).then(|| self.pass_end()).flatten())
            .min();
    }

    /// Historical envelope drivers already know their effective end, including queued stops.
    pub fn held(
        launch: BeatTime,
        origin: impl Into<Origin>,
        end: Option<BeatTime>,
        region: Region,
    ) -> Self {
        Self {
            launch,
            origin: origin.into(),
            passes: 1,
            cutoff: end,
            region,
            end,
            continuation: None,
        }
    }

    fn first_length(self) -> u64 {
        self.region.first_length()
    }
    fn repeat_start(self) -> BeatTime {
        self.region.repeat_start()
    }
    fn period(self) -> u64 {
        self.region.period()
    }

    fn previous(self, c: Continuation) -> Self {
        Self::new(
            self.launch,
            self.origin,
            self.passes,
            self.cutoff,
            c.previous,
        )
    }

    /// End of the requested passes, independently of Loop and an earlier cutoff. One before the set's
    /// first beat counts as there.
    pub fn pass_end(self) -> Option<BeatTime> {
        let end = match self.continuation {
            Some(c) => c.at.later(self.region.end.0.saturating_sub(c.position.0)),
            None => self.origin.later(self.passes_length()?),
        };
        end.map(Origin::beat)
    }

    /// Ticks in the requested passes.
    fn passes_length(self) -> Option<u64> {
        let repeats = self.passes.checked_sub(1)?.checked_mul(self.period())?;
        self.first_length().checked_add(repeats)
    }

    /// Ticks played by `ticks`, held to `end` already. An end before the first beat holds here.
    fn played(self, ticks: f64) -> f64 {
        let played = (ticks - self.origin.ticks()).max(0.0);
        if self.region.looping || self.origin.0 >= 0 {
            return played;
        }
        let length = self.passes_length();
        length.map_or(played, |length| played.min(length as f64))
    }
    pub fn end(self) -> Option<BeatTime> {
        self.end
    }
    pub fn elapsed(self, beat: BeatTime) -> u64 {
        self.origin.until(beat)
    }

    pub fn pass_at(self, beat: BeatTime) -> u64 {
        self.pass_after(self.elapsed(beat))
    }

    fn pass_after(self, elapsed: u64) -> u64 {
        if elapsed < self.first_length() || self.period() == 0 {
            0
        } else {
            1 + (elapsed - self.first_length()) / self.period()
        }
    }

    pub fn time_at(self, position: BeatTime, pass: u64) -> Option<BeatTime> {
        self.origin.plus(self.region.elapsed_at(position, pass)?)
    }

    pub fn fractional_pass(self, ticks: f64) -> f64 {
        let elapsed = (ticks - self.origin.ticks()).max(0.0);
        if elapsed < self.first_length() as f64 {
            0.0
        } else {
            1.0 + ((elapsed - self.first_length() as f64) / self.period() as f64).floor()
        }
    }
    pub fn fractional_time_at(self, position: BeatTime, pass: f64) -> f64 {
        if let Some(c) = self.continuation {
            return c.at.ticks() + position.0 as f64 - c.position.0 as f64;
        }
        if pass == 0.0 {
            self.origin.ticks() + position.0 as f64 - self.region.start.0 as f64
        } else {
            self.origin.ticks()
                + self.first_length() as f64
                + (pass - 1.0) * self.period() as f64
                + position.0 as f64
                - self.repeat_start().0 as f64
        }
    }

    /// Active content bounds of a pass, also used to clip the indexed envelope wake search.
    pub fn content_bounds(self, pass: f64) -> (BeatTime, BeatTime) {
        if let Some(c) = self.continuation {
            return (c.position, self.region.end);
        }
        (
            if pass == 0.0 {
                self.region.start
            } else {
                self.repeat_start()
            },
            if self.region.looping {
                self.region.loop_end
            } else {
                self.region.end
            },
        )
    }

    pub fn next_wrap_after(self, beat: BeatTime) -> Option<BeatTime> {
        if let Some(c) = self.continuation {
            return self
                .previous(c)
                .next_wrap_after(beat)
                .filter(|at| c.at.is_after(*at));
        }
        self.time_at(self.repeat_start(), self.pass_at(beat).checked_add(1)?)
    }

    pub fn position_at(self, beat: BeatTime) -> BeatTime {
        let beat = self.cutoff.map_or(beat, |end| beat.min(end));
        if let Some(c) = self.continuation {
            if c.at.is_after(beat) {
                return self.previous(c).position_at(beat);
            }
            return BeatTime(
                c.position
                    .0
                    .saturating_add(c.at.until(beat))
                    .min(self.region.end.0.max(c.position.0)),
            );
        }
        BeatTime(self.region.position_after(self.elapsed(beat), self.passes))
    }

    /// How far through the current pass the clip has played, from 0.0 to 1.0.
    /// The first pass runs from Start to the loop end (or End with Loop off), so an
    /// intro before the loop brace counts as its own pass; later passes run over the
    /// loop brace. Independent of where the brace sits.
    pub fn pass_progress(self, beat: BeatTime) -> f64 {
        let beat = self.cutoff.map_or(beat, |end| beat.min(end));
        if let Some(c) = self.continuation {
            if c.at.is_after(beat) {
                return self.previous(c).pass_progress(beat);
            }
            let length = self.region.end.0.saturating_sub(c.position.0);
            let played = c.at.until(beat);
            return fraction(played, length);
        }
        let (first, period) = (self.first_length(), self.period());
        if period == 0 {
            return 0.0;
        }
        let elapsed = self.elapsed(beat);
        if !self.region.looping && elapsed >= period.saturating_mul(self.passes) {
            1.0
        } else if elapsed < first {
            fraction(elapsed, first)
        } else {
            fraction((elapsed - first) % period, period)
        }
    }

    pub fn sample_position(self, ticks: f64) -> f64 {
        let ticks = self.end.map_or(ticks, |end| ticks.min(end.0 as f64));
        if let Some(c) = self.continuation {
            if ticks < c.at.ticks() {
                return self.previous(c).sample_position(ticks);
            }
            return (c.position.0 as f64 + ticks - c.at.ticks())
                .min(self.region.end.0.max(c.position.0) as f64);
        }
        let ended = self.end.is_some_and(|end| ticks >= end.0 as f64);
        self.region.sample_after(self.played(ticks), ended)
    }
    pub fn outgoing_position(self, ticks: f64) -> f64 {
        let ticks = self.end.map_or(ticks, |end| ticks.min(end.0 as f64));
        if self.continuation.is_some() {
            return self.sample_position(ticks);
        }
        self.region.sample_after(self.played(ticks), true)
    }

    /// Keep elapsed take-over time; discard only whole destination loops after its first pass.
    pub fn legato_origin(self, source_origin: Origin) -> Origin {
        let elapsed = source_origin.until(self.launch);
        let elapsed = if self.region.looping && elapsed >= self.first_length() {
            self.first_length() + (elapsed - self.first_length()) % self.period()
        } else {
            elapsed
        };
        // For the default region an exact wrap can use launch itself (the old origin rule).
        let elapsed = if self.region.start == self.region.loop_start && self.region.looping {
            elapsed % self.period()
        } else {
            elapsed
        };
        Origin::before(self.launch, elapsed)
    }
    pub fn linked_duration(self, numerator: u64, denominator: u64) -> Option<u64> {
        if self.continuation.is_some() {
            return Some(self.pass_end()?.0.saturating_sub(self.launch.0));
        }
        if !self.region.looping {
            return Some(self.region.end.0 - self.region.start.0);
        }
        let first = self.first_length();
        if numerator <= denominator {
            first.checked_mul(numerator).map(|v| v / denominator)
        } else {
            first.checked_add(self.period().checked_mul(numerator - denominator)? / denominator)
        }
    }
}

mod events;
mod occurrences;

/// `part` of `whole`, held to 0..=1; an empty `whole` counts as complete.
fn fraction(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        1.0
    } else {
        (part as f64 / whole as f64).min(1.0)
    }
}

#[cfg(test)]
mod tests;
