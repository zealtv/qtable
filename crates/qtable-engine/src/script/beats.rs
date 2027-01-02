//! Exact lengths of time in beats, and the one place they become the engine's ticks.
//!
//! A row divides its beats by whatever it holds: seven in four, a third of a fifth. Kept as
//! fractions, a hit on the thousandth pass falls where the first one says it does; rounded to ticks
//! on the way, it would drift.
use crate::model::{BeatTime, TICKS_PER_BEAT};

/// The most a number typed for a length or a share may be, above or below its line.
const MAX_TYPED: u128 = 1_000_000;
/// The finest part of a pass a row may cut: past this nothing of it could be heard apart, and the
/// sums below keep well inside 128 bits.
const FINEST: u128 = 1 << 32;
/// Passes counted at most: a thousand years of the shortest row there is.
const MAX_PASS: u128 = 1 << 50;

/// An exact number of 0 or more, in its lowest terms: beats, or a share of something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Beats {
    over: u64,
    under: u64,
}

fn common(mut a: u128, mut b: u128) -> u128 {
    while b > 0 {
        (a, b) = (b, a % b);
    }
    a.max(1)
}

impl Beats {
    pub(crate) const ZERO: Self = Self { over: 0, under: 1 };
    pub(crate) const ONE: Self = Self { over: 1, under: 1 };

    /// `over / under`; None where that is no number, or finer than [`FINEST`] allows.
    fn new(over: u128, under: u128) -> Option<Self> {
        if under == 0 {
            return None;
        }
        let common = common(over, under);
        let (over, under) = (over / common, under / common);
        (under <= FINEST && over <= FINEST * MAX_TYPED).then_some(Self {
            over: over as u64,
            under: under as u64,
        })
    }

    pub(crate) fn whole(count: u64) -> Option<Self> {
        Self::new(u128::from(count), 1)
    }

    /// A length the engine holds in ticks: a bar.
    pub(crate) fn from_ticks(ticks: BeatTime) -> Option<Self> {
        let length = Self::new(u128::from(ticks.0), u128::from(TICKS_PER_BEAT))?;
        (u128::from(length.over) <= MAX_TYPED).then_some(length)
    }

    /// The top and the bottom of the fraction.
    #[cfg(test)]
    pub(crate) fn parts(self) -> (u64, u64) {
        (self.over, self.under)
    }

    pub(crate) fn as_f64(self) -> f64 {
        self.over as f64 / self.under as f64
    }

    pub(crate) fn add(self, other: Self) -> Option<Self> {
        let (a, b) = (u128::from(self.under), u128::from(other.under));
        Self::new(
            u128::from(self.over) * b + u128::from(other.over) * a,
            a * b,
        )
    }

    /// What is left of `self` past `other`; zero where nothing is.
    pub(crate) fn past(self, other: Self) -> Option<Self> {
        let (a, b) = (u128::from(self.under), u128::from(other.under));
        let over = (u128::from(self.over) * b).saturating_sub(u128::from(other.over) * a);
        Self::new(over, a * b)
    }

    /// Some beats times a share of them.
    pub(crate) fn times(self, share: Self) -> Option<Self> {
        Self::new(
            u128::from(self.over) * u128::from(share.over),
            u128::from(self.under) * u128::from(share.under),
        )
    }

    pub(crate) fn split(self, count: u64) -> Option<Self> {
        Self::new(
            u128::from(self.over),
            u128::from(self.under) * u128::from(count),
        )
    }
}

impl PartialOrd for Beats {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Beats {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let left = u128::from(self.over) * u128::from(other.under);
        left.cmp(&(u128::from(other.over) * u128::from(self.under)))
    }
}

/// A number typed for a length or a share.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Typed {
    Number(Beats),
    /// A number, but past what a row may use.
    TooFine,
    /// No number at all.
    Other,
}

/// Read `8`, `5/4` or `2.5`, exactly.
pub(crate) fn typed(text: &str) -> Typed {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|c| c.is_ascii_digit());
    let (whole, part, under) = if let Some((over, under)) = text.split_once('/') {
        (over, "", Some(under))
    } else if let Some((whole, part)) = text.split_once('.') {
        if !digits(part) {
            return Typed::Other;
        }
        (whole, part, None)
    } else {
        (text, "", None)
    };
    if !digits(whole) || under.is_some_and(|under| !digits(under)) {
        return Typed::Other;
    }
    let part = part.trim_end_matches('0');
    let number = |text: &str| text.trim_start_matches('0').parse::<u128>().unwrap_or(0);
    // Counted before it is read, so no run of digits is too long to hold.
    let long = |text: &str| text.trim_start_matches('0').len() > 12;
    if long(whole) || part.len() > 6 || under.is_some_and(long) {
        return Typed::TooFine;
    }
    let scale = 10u128.pow(part.len() as u32);
    let under = under.map_or(scale, number);
    if under == 0 {
        return Typed::Other;
    }
    match Beats::new(number(whole) * scale + number(part), under) {
        Some(read) if u128::from(read.over) <= MAX_TYPED && u128::from(read.under) <= MAX_TYPED => {
            Typed::Number(read)
        }
        _ => Typed::TooFine,
    }
}

/// Where something in a row falls: `part` of the way through pass `pass` of a row that lasts
/// `length`, counted from the launch.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Moment {
    pub(crate) pass: u64,
    pub(crate) part: Beats,
    pub(crate) length: Beats,
}

impl Moment {
    /// Beats since the launch, over their own line.
    fn beats(self) -> (u128, u128) {
        let under = u128::from(self.part.under);
        let passes = u128::from(self.pass).min(MAX_PASS) * under + u128::from(self.part.over);
        (
            passes * u128::from(self.length.over),
            under * u128::from(self.length.under),
        )
    }

    /// **The one place beats become ticks:** the nearest, a half going up.
    pub(crate) fn ticks(self) -> BeatTime {
        let (over, under) = self.beats();
        let ticks = (over * u128::from(TICKS_PER_BEAT) * 2 + under) / (under * 2);
        BeatTime(u64::try_from(ticks).unwrap_or(u64::MAX))
    }

    /// How far through its pass a row that lasts `length`, started at the same launch, stands at
    /// this moment, held against `part`: whether it has reached it.
    pub(crate) fn has_reached(self, part: Beats, length: Beats) -> bool {
        let (over, under) = self.beats();
        // Passes of that row, and what is left of the last one.
        let over = over * u128::from(length.under);
        let under = under * u128::from(length.over);
        (over % under) * u128::from(part.under) >= u128::from(part.over) * under
    }
}

/// The pass a row that lasts `length` is in at `at`.
pub(crate) fn pass_at(at: BeatTime, length: Beats) -> u64 {
    let over = u128::from(at.0) * u128::from(length.under);
    let under = u128::from(TICKS_PER_BEAT) * u128::from(length.over);
    u64::try_from((over / under.max(1)).min(MAX_PASS)).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beats(over: u128, under: u128) -> Beats {
        Beats::new(over, under).unwrap()
    }

    #[test]
    fn numbers_are_read_exactly() {
        assert_eq!(typed("8"), Typed::Number(beats(8, 1)));
        assert_eq!(typed("5/4"), Typed::Number(beats(5, 4)));
        assert_eq!(typed("10/8"), Typed::Number(beats(5, 4)));
        assert_eq!(typed("2.50"), Typed::Number(beats(5, 2)));
        assert_eq!(typed("000000000000000000001"), Typed::Number(Beats::ONE));
        assert_eq!(typed("0"), Typed::Number(Beats::ZERO));
        for other in [
            "", "four", "-1", "1/0", ".5", "5.", "1/2/3", "1.5/2", "+1", "1e3",
        ] {
            assert_eq!(typed(other), Typed::Other, "{other}");
        }
        for fine in [
            "1000001",
            "1/1000001",
            "0.1234567",
            "99999999999999999999999999",
        ] {
            assert_eq!(typed(fine), Typed::TooFine, "{fine}");
        }
    }

    #[test]
    fn a_thousandth_pass_has_not_drifted() {
        // Seven to four beats: the first mark of pass 1000 stands on beat 4000 exactly.
        let length = beats(4, 1);
        let at = |pass, n| {
            Moment {
                pass,
                part: beats(n, 7),
                length,
            }
            .ticks()
            .0
        };
        assert_eq!(at(1000, 0), 4000 * TICKS_PER_BEAT);
        assert_eq!(at(0, 1), 549); // 548.57
        assert_eq!(at(1000, 1), 4000 * TICKS_PER_BEAT + 549);
    }

    #[test]
    fn the_sums_hold_at_their_ends() {
        let finest = Beats {
            over: 2 * FINEST as u64 - 1,
            under: FINEST as u64,
        };
        let long = Beats {
            over: MAX_TYPED as u64,
            under: MAX_TYPED as u64 - 1,
        };
        let moment = Moment {
            pass: u64::MAX,
            part: finest,
            length: long,
        };
        moment.ticks();
        assert!(moment.has_reached(Beats::ZERO, long));
        moment.has_reached(
            finest,
            Beats {
                over: MAX_TYPED as u64 - 1,
                under: MAX_TYPED as u64,
            },
        );
        pass_at(BeatTime(u64::MAX), beats(1, 1_000_000));
    }
}
