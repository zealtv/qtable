//! The one curve that stays nearest to parts of several bent lines at once.
//!
//! A segment is `f^k` on its way from 0 to 1, its curve giving `k`. Cut at its left it is no such
//! power any more, and two bent differently share none, so each takes the nearest there is. A
//! greater `k` lowers the whole curve between its ends. So where a curve misses by most because it
//! runs above a line, only a greater `k` can do better, and halving the range finds the best.

/// The power `curve` bends a segment by.
pub(super) fn power(curve: f32) -> f64 {
    2.0_f64.powf(4.0 * f64::from(curve))
}

/// How far along its way from 0 to 1 a line bent by `curve` stands, `way` of the way along.
pub(super) fn bend(way: f64, curve: f32) -> f64 {
    if curve == 0.0 {
        way
    } else {
        way.powf(power(curve))
    }
}

/// A part of a line: how far it rises in all, and how far it has at each of `Fit::places`.
pub(super) struct Part<const N: usize> {
    pub rise: f64,
    pub risen: [f64; N],
}

/// Parts for one curve to serve, held against it at `places`, 0 to 1 along each.
pub(super) struct Fit<'a, const N: usize> {
    pub places: &'a [f64; N],
    pub parts: Vec<Part<N>>,
}

impl<const N: usize> Fit<'_, N> {
    /// Whether some curve stays within `tolerance` of every part.
    pub fn within(&self, tolerance: f64) -> bool {
        // One that misses by more both above and below only gets worse whichever way it turns.
        let settled =
            |above: f64, below: f64| above.max(below) <= tolerance || above.min(below) > tolerance;
        self.search(settled).0 <= tolerance
    }

    /// The curve whose furthest miss is the smallest.
    pub fn nearest(&self) -> f32 {
        self.search(|_, _| false).1
    }

    /// The best curve found, after its furthest miss, once `settled` says so of a curve's misses
    /// above and below, or the range left is under a thousandth.
    fn search(&self, settled: impl Fn(f64, f64) -> bool) -> (f64, f32) {
        let (mut low, mut high) = (-1.0_f32, 1.0_f32);
        let mut best = (f64::INFINITY, 0.0);
        while high - low > 0.001 {
            let curve = (low + high) / 2.0;
            let (above, below) = self.misses(curve);
            let miss = above.max(below);
            if miss < best.0 {
                best = (miss, curve);
            }
            if settled(above, below) {
                break;
            }
            if above > below {
                low = curve;
            } else {
                high = curve;
            }
        }
        best
    }

    /// The furthest `curve` runs above any part, and below any.
    fn misses(&self, curve: f32) -> (f64, f64) {
        let power = power(curve);
        let mut furthest = (0.0_f64, 0.0_f64);
        for (i, place) in self.places.iter().enumerate() {
            let along = place.powf(power);
            for part in &self.parts {
                let miss = part.rise * along - part.risen[i];
                furthest = (furthest.0.max(miss), furthest.1.max(-miss));
            }
        }
        furthest
    }
}
