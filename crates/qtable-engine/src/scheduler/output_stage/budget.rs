use std::cmp::Reverse;
use std::time::{Duration, Instant};

use crate::generator::StreamId;

pub(crate) struct TokenBucket {
    rate: f64,
    frame_rate: f64,
    capacity: f64,
    tokens: f64,
    updated_at: Instant,
}

impl TokenBucket {
    pub(crate) fn new(messages_per_second: u32, frame_rate: f64, now: Instant) -> Self {
        assert!(messages_per_second > 0);
        assert!(frame_rate.is_finite() && (1.0..=60.0).contains(&frame_rate));
        let rate = f64::from(messages_per_second);
        // A fractional capacity below one could never admit a message.
        let capacity = (2.0 * rate / frame_rate).max(1.0);
        Self {
            rate,
            frame_rate,
            capacity,
            tokens: capacity,
            updated_at: now,
        }
    }

    /// The Frame Rate that sized the capacity.
    pub(crate) fn frame_rate(&self) -> f64 {
        self.frame_rate
    }

    pub(crate) fn refill(&mut self, now: Instant) {
        let Some(elapsed) = now.checked_duration_since(self.updated_at) else {
            return;
        };
        self.tokens = (self.tokens + elapsed.as_secs_f64() * self.rate).min(self.capacity);
        self.updated_at = now;
    }

    /// Events are sent even in debt; each takes a token, with debt capped at the capacity.
    pub(crate) fn event(&mut self, now: Instant) {
        self.refill(now);
        self.tokens = (self.tokens - 1.0).max(-self.capacity);
    }

    /// A generator tick's values to this output, all or none: take `count` tokens if
    /// the bucket, refilled at `now`, holds them all; otherwise take none, and the tick's values are
    /// skipped here. Never takes the bucket into debt, so a stream cannot starve the output's
    /// parameter changes.
    pub(crate) fn try_take(&mut self, count: u32, now: Instant) -> bool {
        self.refill(now);
        if count == 0 {
            return true;
        }
        let count = f64::from(count);
        if self.tokens < count {
            return false;
        }
        self.tokens -= count;
        true
    }

    fn take(&mut self) -> bool {
        if self.tokens < 1.0 {
            return false;
        }
        self.tokens -= 1.0;
        true
    }
}

/// A stream with no tick for this long has none to come, as far as `StreamTicks` can tell.
const STREAM_RESTS: Duration = Duration::from_secs(1);
/// How much sooner than the last ones came a tick may: a stream's packets wait for hits and frames.
const STREAM_EARLY: Duration = Duration::from_millis(5);

/// What the streams to one output will ask of its bucket next. A tick's values go all together or not
/// at all, so what a processor says of its own must not nibble at what the next one needs (decided
/// 2026-12-29).
#[derive(Debug, Default)]
pub(crate) struct StreamTicks(Vec<StreamTick>);

#[derive(Debug)]
struct StreamTick {
    stream: StreamId,
    /// The tokens its last tick asked for: the next is taken to need as many.
    needs: u32,
    /// The hits it has sent since it last asked, which take a token each. A tick's Ends and Starts go
    /// ahead of its values.
    hits: u32,
    at: Instant,
    /// The time from the tick before it; None where that isn't known.
    every: Option<Duration>,
}

impl StreamTick {
    /// When the next one may come, at the soonest.
    fn next(&self) -> Instant {
        let every = self.every.unwrap_or_default();
        self.at + every.saturating_sub(STREAM_EARLY)
    }

    fn rests(&self, now: Instant) -> bool {
        let wait = self.every.map_or(STREAM_RESTS, |every| 2 * every);
        now.saturating_duration_since(self.at) > wait
    }
}

impl StreamTicks {
    fn of(&mut self, stream: StreamId, now: Instant) -> &mut StreamTick {
        let held = self.0.iter().position(|tick| tick.stream == stream);
        let index = held.unwrap_or_else(|| {
            self.0.push(StreamTick {
                stream,
                needs: 0,
                hits: 0,
                at: now,
                every: None,
            });
            self.0.len() - 1
        });
        &mut self.0[index]
    }

    /// `stream` asks for a tick's `values` at `now`.
    pub(crate) fn asked(&mut self, stream: StreamId, values: u32, now: Instant) {
        let tick = self.of(stream, now);
        let since = now.saturating_duration_since(tick.at);
        // Ticks closer than this are one that asked twice, or the first, after its hits.
        let steady = STREAM_EARLY..=STREAM_RESTS;
        tick.every = Some(since).filter(|since| steady.contains(since));
        (tick.needs, tick.hits, tick.at) = (values + tick.hits, 0, now);
    }

    /// `stream` sent a hit at `now`.
    pub(crate) fn hit(&mut self, stream: StreamId, now: Instant) {
        self.of(stream, now).hits += 1;
    }

    /// How many of `bucket`'s tokens at `now` no stream's next tick will miss, given what the bucket
    /// takes in until each is due. A tick larger than the bucket never goes, and is left out.
    pub(crate) fn spare(&mut self, bucket: &mut TokenBucket, now: Instant) -> f64 {
        bucket.refill(now);
        self.0.retain(|tick| !tick.rests(now));
        self.0.sort_by_key(StreamTick::next);
        let (mut needed, mut spare) = (0.0, bucket.tokens);
        for tick in &self.0 {
            let needs = f64::from(tick.needs);
            if needs <= bucket.capacity {
                needed += needs;
                let until = tick.next().saturating_duration_since(now);
                spare = spare.min(bucket.tokens + until.as_secs_f64() * bucket.rate - needed);
            }
        }
        spare
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Class {
    Change,
    Repeat,
}

/// The caller supplies a stable (parameter, output) ordering key and retains
/// each slot's accumulator across frames, including skipped repeats.
pub(crate) struct Candidate<K> {
    pub(crate) key: K,
    pub(crate) class: Class,
    pub(crate) accumulator: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Selection {
    pub(crate) chosen: Vec<usize>,
    pub(crate) deferred: Vec<usize>,
    pub(crate) skipped: Vec<usize>,
}

/// Select one frame in priority order. Refill the bucket at the frame time first.
/// Returned indices refer to `candidates`; only chosen accumulators reset.
pub(crate) fn select<K: Ord>(
    candidates: &mut [Candidate<K>],
    mut tokens: Option<&mut TokenBucket>,
) -> Selection {
    for candidate in candidates.iter_mut() {
        candidate.accumulator = candidate.accumulator.saturating_add(1);
    }
    let mut order: Vec<_> = (0..candidates.len()).collect();
    order.sort_by_key(|&index| {
        let candidate = &candidates[index];
        (
            candidate.class,
            Reverse(candidate.accumulator),
            &candidate.key,
        )
    });
    let mut selection = Selection {
        chosen: Vec::new(),
        deferred: Vec::new(),
        skipped: Vec::new(),
    };
    for index in order {
        let candidate = &mut candidates[index];
        if tokens.as_mut().is_none_or(|bucket| bucket.take()) {
            selection.chosen.push(index);
            candidate.accumulator = 0;
        } else {
            match candidate.class {
                Class::Change => selection.deferred.push(index),
                Class::Repeat => selection.skipped.push(index),
            }
        }
    }
    selection
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn candidate(key: u32, class: Class, accumulator: u64) -> Candidate<u32> {
        Candidate {
            key,
            class,
            accumulator,
        }
    }

    #[test]
    fn events_create_debt_and_parameters_wait_for_recovery() {
        let now = Instant::now();
        let mut bucket = TokenBucket::new(30, 30.0, now);
        for _ in 0..4 {
            bucket.event(now);
        }
        assert_eq!(bucket.tokens, -2.0);
        let mut candidates = [candidate(0, Class::Change, 0)];
        bucket.refill(now + Duration::from_millis(34));
        assert_eq!(select(&mut candidates, Some(&mut bucket)).deferred, [0]);
        bucket.refill(now + Duration::from_millis(100));
        assert_eq!(select(&mut candidates, Some(&mut bucket)).chosen, [0]);
    }

    #[test]
    fn a_long_event_burst_does_not_extend_parameter_recovery() {
        let now = Instant::now();
        for (budget, recovery) in [(30, 4.0 / 30.0), (10, 0.2)] {
            let mut bucket = TokenBucket::new(budget, 30.0, now);
            for _ in 0..1000 {
                bucket.event(now);
            }
            assert_eq!(bucket.tokens, -bucket.capacity);
            let mut candidates = [candidate(0, Class::Change, 0)];
            bucket.refill(now + Duration::from_secs_f64(recovery));
            assert_eq!(select(&mut candidates, Some(&mut bucket)).chosen, [0]);
        }
    }

    #[test]
    fn changes_precede_repeats_then_age_then_stable_key() {
        let mut candidates = [
            candidate(1, Class::Repeat, 100),
            candidate(2, Class::Change, 0),
            candidate(3, Class::Change, 4),
            candidate(0, Class::Change, 0),
        ];
        let mut bucket = TokenBucket::new(30, 30.0, Instant::now());
        let selection = select(&mut candidates, Some(&mut bucket));
        assert_eq!(selection.chosen, [2, 3]);
        assert_eq!(selection.deferred, [1]);
        assert_eq!(selection.skipped, [0]);
        assert_eq!(candidates[0].accumulator, 101);
        assert_eq!(candidates[1].accumulator, 1);
        assert_eq!(candidates[2].accumulator, 0);
    }

    #[test]
    fn ten_busy_slots_each_send_within_four_frames() {
        let now = Instant::now();
        let mut bucket = TokenBucket::new(90, 60.0, now);
        let mut candidates: Vec<_> = (0..10)
            .map(|key| candidate(key, Class::Change, 0))
            .collect();
        let mut seen = [false; 10];
        for frame in 0..4 {
            bucket.refill(now + Duration::from_millis(frame * 34));
            let selected = select(&mut candidates, Some(&mut bucket));
            assert_eq!(selected.chosen.len(), 3);
            for index in selected.chosen {
                seen[index] = true;
            }
        }
        assert!(seen.into_iter().all(|sent| sent));
    }

    #[test]
    fn stable_order_does_not_depend_on_input_order() {
        for keys in [[3, 1, 2, 0], [0, 2, 1, 3], [2, 3, 0, 1]] {
            let mut candidates = keys.map(|key| candidate(key, Class::Change, 0));
            let selection = select(&mut candidates, None);
            let chosen: Vec<_> = selection
                .chosen
                .iter()
                .map(|&i| candidates[i].key)
                .collect();
            assert_eq!(chosen, [0, 1, 2, 3]);
            assert!(selection.deferred.is_empty());
            assert!(selection.skipped.is_empty());
        }
    }

    #[test]
    fn refill_caps_bursts_and_ignores_backwards_time() {
        let now = Instant::now();
        let mut bucket = TokenBucket::new(100, 20.0, now);
        bucket.event(now);
        bucket.refill(now - Duration::from_secs(1));
        assert_eq!(bucket.tokens, 9.0);
        bucket.refill(now + Duration::from_secs(100));
        assert_eq!(bucket.tokens, 10.0);
        let mut candidates: Vec<_> = (0..20)
            .map(|key| candidate(key, Class::Repeat, 0))
            .collect();
        let selected = select(&mut candidates, Some(&mut bucket));
        assert_eq!(selected.chosen.len(), 10);
        assert_eq!(selected.skipped.len(), 10);
    }

    #[test]
    fn try_take_takes_all_or_nothing_and_never_goes_into_debt() {
        let now = Instant::now();
        let mut bucket = TokenBucket::new(60, 30.0, now);
        assert_eq!(bucket.tokens, 4.0);
        assert!(!bucket.try_take(5, now), "more than the bucket holds");
        assert_eq!(bucket.tokens, 4.0, "a refusal takes nothing");
        assert!(bucket.try_take(3, now));
        assert_eq!(bucket.tokens, 1.0);
        assert!(!bucket.try_take(2, now));
        assert_eq!(bucket.tokens, 1.0);
        // It refills first: 50 ms at 60 a second is three more.
        assert!(bucket.try_take(4, now + Duration::from_millis(50)));
        assert_eq!(bucket.tokens, 0.0);
        bucket.event(now + Duration::from_millis(50));
        assert!(!bucket.try_take(1, now + Duration::from_millis(50)));
        assert!(bucket.try_take(0, now + Duration::from_millis(50)));
    }

    #[test]
    fn low_budget_can_eventually_send_one_message() {
        let now = Instant::now();
        let mut bucket = TokenBucket::new(10, 60.0, now);
        assert!(bucket.take());
        bucket.refill(now + Duration::from_millis(50));
        assert!(!bucket.take());
        bucket.refill(now + Duration::from_millis(100));
        assert!(bucket.take());
    }

    fn stream(id: u64) -> StreamId {
        StreamId {
            track: crate::model::TrackId(1),
            device: crate::model::DeviceId(id),
        }
    }

    #[test]
    fn what_a_streams_next_tick_needs_is_not_spare() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        // 100 tokens when full, one a millisecond.
        let bucket = || TokenBucket::new(1000, 20.0, start);
        let mut ticks = StreamTicks::default();
        assert_eq!(ticks.spare(&mut bucket(), start), 100.0);
        // Not knowing when the next one comes, it may be now.
        ticks.asked(stream(1), 64, at(0));
        assert_eq!(ticks.spare(&mut bucket(), at(0)), 36.0);
        // Every 50 ms: what comes in until 5 ms before counts too.
        ticks.asked(stream(1), 64, at(50));
        assert_eq!(ticks.spare(&mut bucket(), at(50)).round(), 81.0);
        assert_eq!(ticks.spare(&mut bucket(), at(75)).round(), 56.0);
        assert_eq!(ticks.spare(&mut bucket(), at(95)).round(), 36.0);
        // A second stream needs its own, and one that the bucket never holds needs nothing.
        ticks.asked(stream(2), 30, at(95));
        ticks.asked(stream(3), 101, at(95));
        assert_eq!(ticks.spare(&mut bucket(), at(95)).round(), 6.0);
        // Its hits need theirs.
        let mut hits = StreamTicks::default();
        for tick in [0, 50] {
            hits.hit(stream(1), at(tick));
            hits.asked(stream(1), 64, at(tick));
            assert_eq!(
                hits.spare(&mut bucket(), at(tick)).round(),
                [35.0, 80.0][tick as usize / 50]
            );
        }
        assert_eq!(hits.spare(&mut bucket(), at(95)).round(), 35.0);
        // One that has stopped is forgotten: the first after twice its time, the others in a second.
        assert_eq!(ticks.spare(&mut bucket(), at(151)).round(), 70.0);
        assert_eq!(ticks.spare(&mut bucket(), at(1096)), 100.0);
    }
}
