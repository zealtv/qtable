//! Sequential hit cursors across the intro, repeats and a live Loop-off.
use super::*;

impl Timeline {
    fn range(
        self,
        clip: &Clip,
        order: &[usize],
        start: BeatTime,
        end: BeatTime,
    ) -> std::ops::Range<usize> {
        let low = order.partition_point(|&i| clip.events[i].position < start);
        let high = order.partition_point(|&i| clip.events[i].position < end);
        low..high.max(low)
    }
    fn first_range(self, clip: &Clip, order: &[usize]) -> std::ops::Range<usize> {
        self.range(
            clip,
            order,
            self.region.start,
            if self.region.looping {
                self.region.loop_end
            } else {
                self.region.end
            },
        )
    }
    fn repeat_range(self, clip: &Clip, order: &[usize]) -> std::ops::Range<usize> {
        self.range(
            clip,
            order,
            self.repeat_start(),
            if self.region.looping {
                self.region.loop_end
            } else {
                self.region.end
            },
        )
    }

    /// Sequential cursor → event index and musical deadline, including a distinct intro pass.
    pub fn event_at(self, clip: &Clip, order: &[usize], cursor: u64) -> Option<(usize, BeatTime)> {
        let (index, at) = self.event_from(clip, order, cursor)?;
        Some((index, at.plus(0)?))
    }

    /// As `event_at`, for a hit that may lie before the set's first beat (`Origin`).
    pub fn event_from(self, clip: &Clip, order: &[usize], cursor: u64) -> Option<(usize, Origin)> {
        if let Some(c) = self.continuation {
            let old = self.previous(c);
            let prefix = old.dispatched_events(clip, order, c.at);
            if cursor < prefix {
                return old.event_from(clip, order, cursor);
            }
            let range = self.range(clip, order, c.position, self.region.end);
            let index = *order.get(
                range
                    .start
                    .checked_add(usize::try_from(cursor - prefix).ok()?)?,
            )?;
            if clip.events[index].position >= self.region.end {
                return None;
            }
            return Some((
                index,
                c.at.later(clip.events[index].position.0 - c.position.0)?,
            ));
        }
        let first = self.first_range(clip, order);
        let (offset, pass, range) = if cursor < first.len() as u64 {
            (cursor, 0, first)
        } else {
            let repeat = self.repeat_range(clip, order);
            let count = repeat.len() as u64;
            let remaining = cursor - first.len() as u64;
            let pass = remaining.checked_div(count)?.checked_add(1)?;
            if !self.region.looping && pass >= self.passes {
                return None;
            }
            (remaining % count, pass, repeat)
        };
        let index = order[range.start + offset as usize];
        let elapsed = self.region.elapsed_at(clip.events[index].position, pass)?;
        Some((index, self.origin.later(elapsed)?))
    }
    pub fn event_limit(self, clip: &Clip, order: &[usize]) -> u64 {
        if let Some(c) = self.continuation {
            return self
                .previous(c)
                .dispatched_events(clip, order, c.at)
                .saturating_add(self.range(clip, order, c.position, self.region.end).len() as u64);
        }
        (self.first_range(clip, order).len() as u64).saturating_add(
            (self.repeat_range(clip, order).len() as u64)
                .saturating_mul(self.passes.saturating_sub(1)),
        )
    }
    /// Sum per-hit message weights before a sequential cursor without walking missed loops.
    pub fn weight_before(
        self,
        clip: &Clip,
        order: &[usize],
        cursor: u64,
        weight: &impl Fn(usize) -> u64,
    ) -> u64 {
        let sum = |range: std::ops::Range<usize>, count: u64| {
            order[range]
                .iter()
                .take(usize::try_from(count).unwrap_or(usize::MAX))
                .map(|&i| weight(i))
                .sum::<u64>()
        };
        if let Some(c) = self.continuation {
            let old = self.previous(c);
            let prefix = old.dispatched_events(clip, order, c.at);
            if cursor <= prefix {
                return old.weight_before(clip, order, cursor, weight);
            }
            return old
                .weight_before(clip, order, prefix, weight)
                .saturating_add(sum(
                    self.range(clip, order, c.position, self.region.end),
                    cursor - prefix,
                ));
        }
        let first = self.first_range(clip, order);
        if cursor <= first.len() as u64 {
            return sum(first, cursor);
        }
        let first_count = first.len() as u64;
        let repeat = self.repeat_range(clip, order);
        let count = repeat.len() as u64;
        let remaining = cursor - first_count;
        let cycles = remaining.checked_div(count).unwrap_or(0);
        let tail = remaining.checked_rem(count).unwrap_or(0);
        sum(first, first_count)
            .saturating_add(sum(repeat.clone(), count).saturating_mul(cycles))
            .saturating_add(sum(repeat, tail))
    }

    /// Hits strictly before `beat` have gone; boundary hits remain pending.
    pub fn dispatched_events(self, clip: &Clip, order: &[usize], beat: impl Into<Origin>) -> u64 {
        let beat = beat.into();
        if let Some(c) = self.continuation {
            let old = self.previous(c);
            if c.at > beat {
                return old.dispatched_events(clip, order, beat);
            }
            let position = c
                .position
                .0
                .saturating_add(beat.since(c.at))
                .min(self.region.end.0);
            return old.dispatched_events(clip, order, c.at).saturating_add(
                self.range(clip, order, c.position, BeatTime(position))
                    .len() as u64,
            );
        }
        self.dispatched_after(clip, order, beat.since(self.origin))
    }

    fn dispatched_after(self, clip: &Clip, order: &[usize], elapsed: u64) -> u64 {
        let pass = self.pass_after(elapsed);
        if !self.region.looping && pass >= self.passes {
            return self.event_limit(clip, order);
        }
        let first = self.first_range(clip, order);
        let repeat = self.repeat_range(clip, order);
        let position = self.region.position_after(elapsed, self.passes);
        let range = if pass == 0 {
            first.clone()
        } else {
            repeat.clone()
        };
        let before = order[range].partition_point(|&i| clip.events[i].position.0 < position) as u64;
        if pass == 0 {
            before
        } else {
            (first.len() as u64)
                .saturating_add((pass - 1).saturating_mul(repeat.len() as u64))
                .saturating_add(before)
        }
    }
}
