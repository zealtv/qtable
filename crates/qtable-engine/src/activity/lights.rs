//! What the rows of one clip's script have just sent, for a client that lights its text as it plays.
//!
//! The scheduler sets each hit down in a ring of atomics, in a handful of stores: it takes no lock, asks for
//! no memory and reads no clock. It never waits for a client and never looks whether there is one that
//! reads; one that falls behind loses the oldest. Nothing is set down but for the clip that is watched
//! ([`Lights::watch`]), and for any other, or with none, the whole cost is one load.
use crate::model::ClipId;
use crate::source::KeyId;
use std::sync::atomic::{AtomicU64, Ordering, fence};
use std::time::{Duration, Instant};

/// The hits the ring holds: four times the most a text may send on one beat (`script::BURST`).
const PLACES: usize = 1024;

/// A hit of a script's row whose messages went to one output, or that set a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptHit {
    pub clip: ClipId,
    /// The text it is of (`KeyId::of` the clip's script): an edit may have come in since, or wait.
    pub text: KeyId,
    /// The row's line and which of its marks it was, as `script::Program::mark` takes them.
    pub line: u16,
    pub mark: u16,
    /// Which lines of the row sent a message, the first in the lowest bit: as `script::Program::message`
    /// counts them. None did where it only set a control.
    pub sent: u16,
    /// Whether this is the hit itself, not a later step of its ramp.
    pub begins: bool,
    /// When it was due there, the output's delay in it.
    pub at: Instant,
}

/// One place of the ring. `turn` is odd while the rest is written, and then says which hit it holds.
#[derive(Debug, Default)]
struct Place {
    turn: AtomicU64,
    words: [AtomicU64; 4],
}

#[derive(Debug)]
pub(crate) struct Lights {
    /// The id of the clip that is watched, and one; 0 for none.
    watched: AtomicU64,
    /// How many hits were ever set down. Only the scheduler's thread writes it.
    count: AtomicU64,
    /// How many of them the client was told of, or won't be.
    told: AtomicU64,
    places: Box<[Place]>,
    /// What the hits' instants are counted from.
    born: Instant,
}

impl Default for Lights {
    fn default() -> Self {
        Self {
            watched: AtomicU64::new(0),
            count: AtomicU64::new(0),
            told: AtomicU64::new(0),
            places: (0..PLACES).map(|_| Place::default()).collect(),
            born: Instant::now(),
        }
    }
}

impl Lights {
    /// Have the hits of `clip` set down from now on, and no other's.
    pub(crate) fn watch(&self, clip: Option<ClipId>) {
        let clip = clip.map_or(0, |clip| clip.0.wrapping_add(1));
        if self.watched.swap(clip, Ordering::Relaxed) != clip {
            self.told
                .store(self.count.load(Ordering::Relaxed), Ordering::Relaxed);
        }
    }

    /// Whether the hits of `clip` are wanted: one load.
    #[inline]
    pub(crate) fn watches(&self, clip: ClipId) -> bool {
        self.watched.load(Ordering::Relaxed) == clip.0.wrapping_add(1)
    }

    /// Set `hit` down over the oldest. Only the scheduler's thread calls it.
    pub(crate) fn hit(&self, hit: &ScriptHit) {
        let number = self.count.load(Ordering::Relaxed);
        let place = &self.places[number as usize % PLACES];
        let since = hit.at.saturating_duration_since(self.born).as_nanos();
        let mark = u64::from(hit.line) << 48
            | u64::from(hit.mark) << 32
            | u64::from(hit.sent) << 16
            | u64::from(hit.begins);
        place.turn.store(number * 2 + 1, Ordering::Relaxed);
        fence(Ordering::Release);
        let words = [hit.clip.0, hit.text.0, mark, since as u64];
        for (to, word) in place.words.iter().zip(words) {
            to.store(word, Ordering::Relaxed);
        }
        place.turn.store(number * 2 + 2, Ordering::Release);
        self.count.store(number + 1, Ordering::Release);
    }

    /// The hits since the last call, the oldest first, for the one client that asks. Those the ring has lost
    /// are left out, and one of the clip watched before, which was on its way as another took its place.
    pub(crate) fn hits(&self) -> Vec<ScriptHit> {
        let count = self.count.load(Ordering::Acquire);
        let told = self.told.swap(count, Ordering::Relaxed);
        let from = told.max(count.saturating_sub(PLACES as u64));
        (from..count)
            .filter_map(|number| self.read(number))
            .filter(|hit| self.watches(hit.clip))
            .collect()
    }

    /// Hit `number`; None where another has taken its place, or is taking it.
    fn read(&self, number: u64) -> Option<ScriptHit> {
        let place = &self.places[number as usize % PLACES];
        let whole = number * 2 + 2;
        if place.turn.load(Ordering::Acquire) != whole {
            return None;
        }
        let [clip, text, mark, since] =
            [0, 1, 2, 3].map(|word: usize| place.words[word].load(Ordering::Relaxed));
        fence(Ordering::Acquire);
        if place.turn.load(Ordering::Relaxed) != whole {
            return None;
        }
        Some(ScriptHit {
            clip: ClipId(clip),
            text: KeyId(text),
            line: (mark >> 48) as u16,
            mark: (mark >> 32) as u16,
            sent: (mark >> 16) as u16,
            begins: mark & 1 == 1,
            at: self.born + Duration::from_nanos(since),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    const CLIP: ClipId = ClipId(7);

    fn watching() -> Lights {
        let lights = Lights::default();
        lights.watch(Some(CLIP));
        lights
    }

    /// Hit `n`, each of whose words follows from it, so that one made of two shows.
    fn hit(lights: &Lights, n: u64) -> ScriptHit {
        ScriptHit {
            clip: CLIP,
            text: KeyId(n.wrapping_mul(0x9e37_79b9_7f4a_7c15)),
            line: n as u16,
            mark: (n >> 3) as u16,
            sent: (n >> 5) as u16,
            begins: n.is_multiple_of(3),
            at: lights.born + Duration::from_nanos(n * 1000),
        }
    }

    fn number(lights: &Lights, hit: &ScriptHit) -> u64 {
        (hit.at - lights.born).as_nanos() as u64 / 1000
    }

    #[test]
    fn hits_are_told_once_in_order_and_only_the_newest_are_kept() {
        let lights = watching();
        assert_eq!(lights.hits(), []);
        let all: Vec<_> = (0..3000).map(|n| hit(&lights, n)).collect();
        all[..3].iter().for_each(|hit| lights.hit(hit));
        assert_eq!(lights.hits(), all[..3]);
        assert_eq!(lights.hits(), []);
        all[3..].iter().for_each(|hit| lights.hit(hit));
        assert_eq!(lights.hits(), all[3000 - PLACES..]);
    }

    #[test]
    fn one_clip_is_watched_and_a_change_of_it_forgets_what_was_set_down() {
        let lights = Lights::default();
        assert!(!lights.watches(CLIP) && !lights.watches(ClipId(0)));
        lights.watch(Some(CLIP));
        assert!(lights.watches(CLIP) && !lights.watches(ClipId(8)));
        lights.hit(&hit(&lights, 1));
        lights.watch(Some(CLIP));
        assert_eq!(lights.hits().len(), 1);
        // Off and on again, and to another clip and back: what was set down before is never told.
        for other in [None, Some(ClipId(8))] {
            lights.hit(&hit(&lights, 2));
            lights.watch(other);
            assert!(!lights.watches(CLIP));
            // This one was on its way as the watch changed.
            lights.hit(&hit(&lights, 3));
            assert_eq!(lights.hits(), []);
            lights.hit(&hit(&lights, 4));
            lights.watch(Some(CLIP));
            assert_eq!(lights.hits(), []);
            lights.hit(&hit(&lights, 5));
            assert_eq!(lights.hits(), [hit(&lights, 5)]);
        }
    }

    #[test]
    fn a_client_that_reads_as_they_are_set_down_is_told_each_once_and_whole() {
        let (lights, over) = (watching(), AtomicBool::new(false));
        let mut told = Vec::new();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for n in 0..400_000 {
                    lights.hit(&hit(&lights, n));
                }
                over.store(true, Ordering::Release);
            });
            while !over.load(Ordering::Acquire) {
                told.extend(lights.hits());
            }
            told.extend(lights.hits());
        });
        let numbers: Vec<_> = told.iter().map(|told| number(&lights, told)).collect();
        assert!(numbers.is_sorted_by(|a, b| a < b));
        assert!(
            told.iter()
                .all(|told| *told == hit(&lights, number(&lights, told)))
        );
        assert_eq!(numbers.last(), Some(&399_999));
    }

    /// The reader keeps to the place the writer takes next, so that it is lapped as it reads: it must meet the
    /// writer there many times over, and what it does take is one whole hit, the one it asked for.
    #[test]
    fn a_reader_that_is_lapped_takes_a_whole_hit_or_none() {
        let (lights, over) = (watching(), AtomicBool::new(false));
        let (mut taken, mut refused) = (0, 0);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let begun = Instant::now();
                let mut n = 0;
                while begun.elapsed() < Duration::from_millis(400) {
                    for _ in 0..1000 {
                        lights.hit(&hit(&lights, n));
                        n += 1;
                    }
                }
                over.store(true, Ordering::Release);
            });
            while !over.load(Ordering::Acquire) {
                let count = lights.count.load(Ordering::Acquire);
                let Some(oldest) = count.checked_sub(PLACES as u64) else {
                    continue;
                };
                for asked in oldest..oldest + 4 {
                    match lights.read(asked) {
                        Some(read) => {
                            assert_eq!(read, hit(&lights, asked));
                            taken += 1;
                        }
                        None => refused += 1,
                    }
                }
            }
        });
        assert!(
            taken > 100 && refused > 100,
            "{taken} taken, {refused} refused"
        );
    }
}
