//! Content markers shared by clips and unlinked envelope lanes, and the one mapping from
//! elapsed time to content position that the scheduler and the GUI both draw on.
use super::*;
use std::ops::{Add, Rem, Sub};

/// A count of ticks, exact (`u64`, the scheduler's beats) or fractional (`f64`, sampling and
/// drawing). The mapping below is written once over both.
pub trait Ticks:
    Copy + PartialOrd + Add<Output = Self> + Sub<Output = Self> + Rem<Output = Self>
{
    fn from_ticks(ticks: u64) -> Self;
}
impl Ticks for u64 {
    fn from_ticks(ticks: u64) -> Self {
        ticks
    }
}
impl Ticks for f64 {
    fn from_ticks(ticks: u64) -> Self {
        ticks as f64
    }
}

/// Where a run's elapsed time falls: in the first pass from Start (the intro, which for a
/// looped clip runs to the loop end), or `within` a later repeat of the loop brace
/// (the whole clip, with Loop off).
enum Located<T> {
    First(T),
    Repeat(T),
}

/// Live's start/end markers and independent loop brace, in content beats.
/// Kept in this module to distinguish it from the Session column `model::Region`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub start: BeatTime,
    pub end: BeatTime,
    pub loop_start: BeatTime,
    pub loop_end: BeatTime,
    pub looping: bool,
}
impl Region {
    /// Live accepts Start beyond the loop brace and wraps it by whole loop lengths.
    /// Invalid loop intervals stay unchanged and are rejected by validation.
    pub fn normalised(mut self) -> Self {
        if self.looping && self.start >= self.loop_end && self.loop_start < self.loop_end {
            self.start = BeatTime(
                self.loop_start.0
                    + (self.start.0 - self.loop_start.0) % (self.loop_end.0 - self.loop_start.0),
            );
        }
        self
    }

    pub fn length(self) -> BeatTime {
        if self.looping {
            BeatTime(self.loop_end.0.saturating_sub(self.loop_start.0))
        } else {
            BeatTime(self.end.0.saturating_sub(self.start.0))
        }
    }

    /// Content ticks of the first pass: from Start to the loop end (or End with Loop off).
    pub fn first_length(self) -> u64 {
        self.limit().0.saturating_sub(self.start.0)
    }

    /// The content position later passes begin at: the loop start, or Start with Loop off.
    pub fn repeat_start(self) -> BeatTime {
        if self.looping {
            self.loop_start
        } else {
            self.start
        }
    }

    /// The content position a pass ends at: the loop end, or End with Loop off.
    pub fn limit(self) -> BeatTime {
        if self.looping {
            self.loop_end
        } else {
            self.end
        }
    }

    /// Ticks in each repeat pass; the same as [`Region::length`], as a plain count.
    pub fn period(self) -> u64 {
        self.length().0
    }

    fn locate<T: Ticks>(self, elapsed: T) -> Located<T> {
        let first = T::from_ticks(self.first_length());
        if elapsed < first {
            Located::First(elapsed)
        } else {
            let period = T::from_ticks(self.period());
            // With no intro (Start on the repeat start) the first pass is a whole period, so
            // `elapsed % period` is the same value without the subtraction, which a fractional
            // run far past 2^53 ticks would otherwise round differently.
            Located::Repeat(if self.start == self.repeat_start() {
                elapsed % period
            } else {
                (elapsed - first) % period
            })
        }
    }

    /// The content position played `elapsed` after the run's origin (a launch from Start),
    /// for a normalised, valid region: the intro from Start, then repeats of the loop brace
    /// (or of Start..End, with Loop off). A one-shot plays `passes` passes, then **holds at
    /// End**; Loop on never holds. An empty period stays at Start. Each pass boundary reads
    /// as the start of the pass that begins there.
    pub fn position_after<T: Ticks>(self, elapsed: T, passes: u64) -> T {
        if self.period() == 0 {
            return T::from_ticks(self.start.0);
        }
        if !self.looping && elapsed >= T::from_ticks(self.period().saturating_mul(passes)) {
            return T::from_ticks(self.end.0);
        }
        match self.locate(elapsed) {
            Located::First(offset) => T::from_ticks(self.start.0) + offset,
            Located::Repeat(within) => T::from_ticks(self.repeat_start().0) + within,
        }
    }

    /// As [`Region::position_after`] for sampling a curve, without the hold at End (the
    /// caller bounds the run). With `closing`, a repeat boundary reads as the end of the pass
    /// that closes there (the loop end, or End), not the start of the next: the value a jump
    /// leaves from, or where a stopped run rests.
    pub fn sample_after<T: Ticks>(self, elapsed: T, closing: bool) -> T {
        if self.period() == 0 {
            return T::from_ticks(self.start.0);
        }
        match self.locate(elapsed) {
            Located::First(offset) => T::from_ticks(self.start.0) + offset,
            Located::Repeat(within) if closing && within == T::from_ticks(0) => {
                T::from_ticks(self.limit().0)
            }
            Located::Repeat(within) => T::from_ticks(self.repeat_start().0) + within,
        }
    }

    /// Ticks after the origin at which content `position` plays in `pass` (0 is the first
    /// pass from Start), the inverse of the mapping above. `None` if it does not play in that
    /// pass (before its first position) or the count overflows.
    pub fn elapsed_at(self, position: BeatTime, pass: u64) -> Option<u64> {
        if pass == 0 {
            return position.0.checked_sub(self.start.0);
        }
        self.first_length()
            .checked_add((pass - 1).checked_mul(self.period())?)?
            .checked_add(position.0.checked_sub(self.repeat_start().0)?)
    }

    pub fn validate(self) -> ModelResult {
        require(self.start < self.end, "region start must be before end")?;
        require(
            self.loop_start < self.loop_end,
            "loop start must be before loop end",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region() -> Region {
        Region {
            start: BeatTime(960),
            end: BeatTime(12 * 960),
            loop_start: BeatTime(4 * 960),
            loop_end: BeatTime(8 * 960),
            looping: true,
        }
    }

    #[test]
    fn independent_markers_derive_length_in_both_modes() {
        let mut r = region();
        r.validate().unwrap();
        assert_eq!(r.length(), BeatTime(4 * 960));
        r.looping = false;
        assert_eq!(r.length(), BeatTime(11 * 960));
        // A stored Start past the brace is valid. The later marker edit normalises it.
        r.start = BeatTime(9 * 960);
        r.looping = true;
        r.validate().unwrap();
        for looping in [false, true] {
            r.looping = looping;
            assert!(Region { start: r.end, ..r }.validate().is_err());
            assert!(
                Region {
                    start: BeatTime(r.end.0 + 1),
                    ..r
                }
                .validate()
                .is_err()
            );
            assert!(
                Region {
                    loop_start: r.loop_end,
                    ..r
                }
                .validate()
                .is_err()
            );
            assert!(
                Region {
                    loop_start: BeatTime(r.loop_end.0 + 1),
                    ..r
                }
                .validate()
                .is_err()
            );
        }
    }

    // The arithmetic as the scheduler's `Timeline` and the GUI's lane overview each wrote it
    // before the mapping moved here, frozen so the one mapping can be compared with both.
    mod frozen {
        use super::*;

        pub fn first(r: Region) -> u64 {
            (if r.looping { r.loop_end } else { r.end })
                .0
                .saturating_sub(r.start.0)
        }
        pub fn repeat_start(r: Region) -> u64 {
            if r.looping { r.loop_start.0 } else { r.start.0 }
        }
        pub fn period(r: Region) -> u64 {
            r.length().0
        }

        /// `Timeline::position_at` without cutoff or continuation.
        pub fn position_at(r: Region, elapsed: u64, passes: u64) -> u64 {
            if period(r) == 0 {
                return r.start.0;
            }
            if !r.looping && elapsed >= period(r).saturating_mul(passes) {
                r.end.0
            } else if elapsed < first(r) {
                r.start.0.saturating_add(elapsed)
            } else {
                repeat_start(r) + (elapsed - first(r)) % period(r)
            }
        }

        /// `Timeline::sample_position` once clamped to the run's end; `ended` is "ticks >= end".
        pub fn sample_position(r: Region, elapsed: f64, ended: bool) -> f64 {
            let first_length = first(r) as f64;
            if elapsed < first_length {
                return r.start.0 as f64 + elapsed;
            }
            let within = if r.start.0 == repeat_start(r) {
                elapsed % period(r) as f64
            } else {
                (elapsed - first_length) % period(r) as f64
            };
            if ended && within == 0.0 {
                if r.looping {
                    r.loop_end.0 as f64
                } else {
                    r.end.0 as f64
                }
            } else {
                repeat_start(r) as f64 + within
            }
        }

        /// `Timeline::outgoing_position` without a continuation.
        pub fn outgoing_position(r: Region, elapsed: f64, ended: bool) -> f64 {
            let within = if r.start.0 == repeat_start(r) {
                elapsed % period(r) as f64
            } else {
                (elapsed - first(r) as f64) % period(r) as f64
            };
            if elapsed > 0.0 && elapsed >= first(r) as f64 && within == 0.0 {
                if r.looping {
                    r.loop_end.0 as f64
                } else {
                    r.end.0 as f64
                }
            } else {
                sample_position(r, elapsed, ended)
            }
        }

        /// `Timeline::time_at` relative to the origin.
        pub fn time_at(r: Region, position: u64, pass: u64) -> Option<u64> {
            if pass == 0 {
                position.checked_sub(r.start.0)
            } else {
                first(r)
                    .checked_add((pass - 1).checked_mul(period(r))?)?
                    .checked_add(position.checked_sub(repeat_start(r))?)
            }
        }

        /// The GUI overview's `overview_samples` mapping for one elapsed time.
        pub fn overview_content(r: Region, elapsed: f64) -> f64 {
            let first_length = first(r) as f64;
            let period = (r.loop_end.0 - r.loop_start.0) as f64;
            if elapsed < first_length {
                r.start.0 as f64 + elapsed
            } else if r.looping {
                r.loop_start.0 as f64 + (elapsed - first_length) % period
            } else {
                r.end.0 as f64
            }
        }
    }

    struct Random(u64);
    impl Random {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
            let mut value = self.0;
            value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
            value ^ (value >> 31)
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    /// Valid, normalised regions: intros, Start inside or beyond the brace, brace past End,
    /// Loop on and off, and an empty-looking one-tick brace.
    fn random_region(random: &mut Random) -> Region {
        let loop_start = random.below(40);
        let loop_end = loop_start + 1 + random.below(60);
        let start = match random.below(4) {
            0 => loop_start,
            1 => random.below(loop_start + 1),
            2 => loop_start + random.below(loop_end - loop_start),
            _ => loop_end + random.below(100), // wrapped by normalised()
        };
        let end = start + 1 + random.below(120);
        let region = Region {
            start: BeatTime(start),
            end: BeatTime(end),
            loop_start: BeatTime(loop_start),
            loop_end: BeatTime(loop_end),
            looping: random.below(2) == 0,
        }
        .normalised();
        region.validate().unwrap();
        region
    }

    /// Probes that matter: before, on and either side of each pass boundary, and random ones.
    fn probes(r: Region, random: &mut Random) -> Vec<u64> {
        let (first, period) = (frozen::first(r), frozen::period(r));
        let mut at = vec![0, 1, first.saturating_sub(1), first, first + 1];
        for pass in 1..5 {
            let edge = first + pass * period;
            at.extend([edge - 1, edge, edge + 1]);
        }
        at.extend((0..8).map(|_| random.below(first + period * 9)));
        at
    }

    #[test]
    fn one_mapping_agrees_with_the_scheduler_and_the_overview_it_replaced() {
        let mut random = Random(7);
        for case in 0..4000 {
            let r = random_region(&mut random);
            let passes = 1 + random.below(4);
            for elapsed in probes(r, &mut random) {
                assert_eq!(
                    r.position_after(elapsed, passes),
                    frozen::position_at(r, elapsed, passes),
                    "case {case} {r:?} elapsed {elapsed} passes {passes}"
                );
                for fraction in [0.0, 0.25, 0.999] {
                    let ticks = elapsed as f64 + fraction;
                    for flag in [false, true] {
                        assert_eq!(
                            r.sample_after(ticks, flag),
                            frozen::sample_position(r, ticks, flag),
                            "case {case} {r:?} sample {ticks} ended {flag}"
                        );
                    }
                    // The old outgoing rule closes at every boundary after the intro,
                    // whatever the run's end; the old fall-through never closed on its own.
                    assert_eq!(
                        r.sample_after(ticks, true),
                        frozen::outgoing_position(r, ticks, false),
                        "case {case} {r:?} outgoing {ticks}"
                    );
                    // The overview held a one-shot at End after one pass, and never stopped.
                    assert_eq!(
                        r.position_after(ticks, 1),
                        frozen::overview_content(r, ticks),
                        "case {case} {r:?} overview {ticks}"
                    );
                }
                for pass in 0..4 {
                    assert_eq!(
                        r.elapsed_at(BeatTime(elapsed), pass),
                        frozen::time_at(r, elapsed, pass),
                        "case {case} {r:?} position {elapsed} pass {pass}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_position_maps_back_to_the_elapsed_time_that_plays_it() {
        let mut random = Random(11);
        for _ in 0..2000 {
            let r = random_region(&mut random);
            for pass in 0..4 {
                for position in [r.start.0, r.repeat_start().0, r.limit().0 - 1] {
                    if let Some(elapsed) = r.elapsed_at(BeatTime(position), pass) {
                        // A position inside the pass plays at that elapsed time, unless it
                        // lies past the pass (a skipped intro or the loop end).
                        let inside = if pass == 0 {
                            position < r.limit().0
                        } else {
                            position >= r.repeat_start().0 && position < r.limit().0
                        };
                        if inside && pass > 0 {
                            let from = r.first_length() + (pass - 1) * r.period();
                            assert!(
                                (from..from + r.period()).contains(&elapsed),
                                "{r:?} pass {pass}"
                            );
                        }
                        if inside {
                            assert_eq!(
                                r.position_after(elapsed, 99),
                                position,
                                "{r:?} pass {pass}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn unknown_region_and_clip_fields_fail_instead_of_losing_data() {
        let r = ron::to_string(&region()).unwrap();
        assert!(ron::from_str::<Region>(&r.replacen("start:", "future:1,start:", 1)).is_err());
        let clip = Clip::new(ClipId(1), "clip", BeatTime(960), LIVE_CLIP_PALETTE[0]).unwrap();
        let c = ron::to_string(&clip).unwrap();
        assert!(ron::from_str::<Clip>(&c.replacen("start:", "future:1,start:", 1)).is_err());
    }
}
