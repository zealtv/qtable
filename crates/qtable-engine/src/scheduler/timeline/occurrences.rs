//! Exact discontinuity deadlines and arithmetic catch-up.
use super::*;

impl Timeline {
    /// Occurrences include endpoints for envelope jumps; hits use the stricter event ranges below.
    pub fn occurrence_at_or_after(self, position: BeatTime, from: BeatTime) -> Option<BeatTime> {
        if let Some(c) = self.continuation {
            let prior = self
                .previous(c)
                .occurrence_at_or_after(position, from)
                .filter(|at| c.at.is_after(*at));
            let linear = position
                .0
                .checked_sub(c.position.0)
                .and_then(|offset| c.at.plus(offset))
                .filter(|at| *at >= from && position <= self.region.end);
            return prior.into_iter().chain(linear).min();
        }
        let endpoint = if self.region.looping {
            self.region.loop_end
        } else {
            self.region.end
        };
        let first = (position >= self.region.start && position <= endpoint)
            .then(|| self.time_at(position, 0))
            .flatten()
            .filter(|at| *at >= from);
        let repeat = if position >= self.repeat_start() && position <= endpoint && self.period() > 0
        {
            self.first_repeat(position).and_then(|at| {
                let pass = at.until(from).div_ceil(self.period());
                at.plus(pass.checked_mul(self.period())?)
            })
        } else {
            None
        };
        first.into_iter().chain(repeat).min()
    }

    /// A point at Position can be crossed in the intro, but subsequent arrivals are wrap jumps.
    pub fn jump_at_or_after(self, position: BeatTime, from: BeatTime) -> Option<BeatTime> {
        if let Some(c) = self.continuation {
            let prior = self
                .previous(c)
                .jump_at_or_after(position, from)
                .filter(|at| c.at.is_after(*at));
            let linear = position
                .0
                .checked_sub(c.position.0)
                .and_then(|offset| c.at.plus(offset))
                .filter(|at| *at >= from && position <= self.region.end);
            return prior.into_iter().chain(linear).min();
        }
        if self.region.looping && position >= self.region.loop_end {
            return None;
        }
        if !self.region.looping {
            return self
                .time_at(position, 0)
                .filter(|at| *at >= from && position <= self.region.end);
        }
        if position == self.region.loop_start {
            return self.time_at(position, 0).filter(|at| *at >= from);
        }
        self.occurrence_at_or_after(position, from)
    }

    pub fn jump_occurrences(self, position: BeatTime, from: BeatTime, until: BeatTime) -> u64 {
        if let Some(c) = self.continuation {
            let prior = self
                .previous(c)
                .jump_occurrences(position, from, until.min(c.at.beat()));
            let linear = position
                .0
                .checked_sub(c.position.0)
                .and_then(|offset| c.at.plus(offset))
                .is_some_and(|at| at >= from && at < until && position <= self.region.end);
            return prior + u64::from(linear);
        }
        if self.region.looping && position >= self.region.loop_end {
            return 0;
        }
        if !self.region.looping {
            return u64::from(
                self.time_at(position, 0)
                    .is_some_and(|at| at >= from && at < until && position <= self.region.end),
            );
        }
        if position == self.region.loop_start {
            return u64::from(
                self.time_at(position, 0)
                    .is_some_and(|at| at >= from && at < until),
            );
        }
        self.occurrences(position, from, until)
    }

    /// Count occurrences without enumerating missed loops.
    pub fn occurrences(self, position: BeatTime, from: BeatTime, until: BeatTime) -> u64 {
        if until <= from {
            return 0;
        }
        if let Some(c) = self.continuation {
            let prior = self
                .previous(c)
                .occurrences(position, from, until.min(c.at.beat()));
            let linear = position
                .0
                .checked_sub(c.position.0)
                .and_then(|offset| c.at.plus(offset))
                .is_some_and(|at| at >= from && at < until && position <= self.region.end);
            return prior.saturating_add(u64::from(linear));
        }
        let endpoint = if self.region.looping {
            self.region.loop_end
        } else {
            self.region.end
        };
        if position > endpoint {
            return 0;
        }
        let first = self
            .time_at(position, 0)
            .is_some_and(|at| at >= from && at < until);
        let repeats = self
            .first_repeat(position)
            .map_or(0, |first| self.repeats(first, from, until));
        u64::from(first).saturating_add(repeats)
    }

    /// Where `position` first plays in a repeat of the loop, which may lie before the set's first beat.
    fn first_repeat(self, position: BeatTime) -> Option<Origin> {
        self.origin.later(self.region.elapsed_at(position, 1)?)
    }

    /// How many of the beats a period apart from `first` on fall from `from` up to `until`.
    fn repeats(self, first: Origin, from: BeatTime, until: BeatTime) -> u64 {
        let reach = first.until(until);
        if self.period() == 0 || reach == 0 {
            return 0;
        }
        let low = first.until(from).div_ceil(self.period());
        let high = (reach - 1) / self.period();
        if high >= low { high - low + 1 } else { 0 }
    }

    pub fn wraps(self, from: BeatTime, until: BeatTime) -> u64 {
        if let Some(c) = self.continuation {
            return self.previous(c).wraps(from, until.min(c.at.beat()));
        }
        if until <= from || self.period() == 0 {
            return 0;
        }
        self.first_repeat(self.repeat_start())
            .map_or(0, |first| self.repeats(first, from, until))
    }
}
