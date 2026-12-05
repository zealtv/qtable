//! The random source a host lends each stream. It belongs to the host, not the generator, so a
//! scripted port draws the very same numbers by calling the same function rather than
//! reimplementing 64-bit integer arithmetic.
//!
//! The algorithm is **SplitMix64** (Steele, Lea and Flood, "Fast Splittable Pseudorandom Number
//! Generators", OOPSLA 2014), and it is frozen: the same seed must give the same stream in every
//! build, on every platform, for as long as sets and recorded streams rely on it. Changing it
//! changes every seeded stream. Each draw adds the golden-gamma increment `0x9E3779B97F4A7C15` to
//! the state and mixes the result with the multipliers `0xBF58476D1CE4E5B9` and
//! `0x94D049BB133111EB` (shifts 30, 27, 31). A float in `[0, 1)` takes the top 53 bits of one
//! draw, divided by 2^53, so it is exact in an `f64`.

/// One stream's seeded random source (SplitMix64).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Random {
    state: u64,
}

impl Random {
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// The next number in `[0, 1)`.
    pub fn next_f64(&mut self) -> f64 {
        const SCALE: f64 = 1.0 / (1u64 << 53) as f64;
        (self.next_u64() >> 11) as f64 * SCALE
    }
}
