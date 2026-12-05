//! Run time: the time a stream's gate has been open since its generator was seeded. It only moves
//! forwards, never jumps, and stands still while the gate is closed (transport stopped, the
//! track's valve closed, the device off). It is not the transport's beat, which restarts at every
//! Play, and it is never saved.
use std::time::{Duration, Instant};

/// A point in a stream's run time, in whole nanoseconds since its generator was seeded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RunTime(pub u64);

impl RunTime {
    pub const ZERO: Self = Self(0);

    /// `duration` after seeding, saturating at the largest run time.
    pub fn from_duration(duration: Duration) -> Self {
        Self(u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX))
    }

    pub fn as_duration(self) -> Duration {
        Duration::from_nanos(self.0)
    }

    pub fn as_secs_f64(self) -> f64 {
        self.as_duration().as_secs_f64()
    }

    /// `self` moved on by `duration`, saturating.
    pub fn after(self, duration: Duration) -> Self {
        Self(self.0.saturating_add(Self::from_duration(duration).0))
    }

    /// How far `self` lies after `earlier`; zero if it does not.
    pub fn since(self, earlier: Self) -> Duration {
        Duration::from_nanos(self.0.saturating_sub(earlier.0))
    }
}

/// The span of run time one tick covers: half-open, `(from, to]`. Everything a tick emits falls
/// due at `to`. Tick 0 covers the empty window `(0, 0]`: what a generator emits as it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    /// The tick's number, counting from 0 at seeding.
    pub index: u64,
    pub from: RunTime,
    pub to: RunTime,
}

impl Window {
    /// The window's length: `to − from`.
    pub fn span(&self) -> Duration {
        self.to.since(self.from)
    }
}

/// A stream's run time against the wall clock: it stands at `base` while the gate is closed and
/// reads `base + (now − anchor)` while open. It reads no clock itself; every instant is the
/// caller's (a command's effective instant, or the time a pass looks).
///
/// Transitions are expected in time order. One given an instant before the latest transition is
/// taken at that transition's instant, so a late-arriving transition never counts time twice or
/// runs the clock backwards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunClock {
    base: RunTime,
    anchor: Option<Instant>,
    /// The latest transition's instant.
    since: Option<Instant>,
}

impl RunClock {
    /// A freshly seeded clock: closed, at zero.
    pub const fn new() -> Self {
        Self {
            base: RunTime::ZERO,
            anchor: None,
            since: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.anchor.is_some()
    }

    /// Open the gate at `at`. Opening an open clock changes nothing.
    pub fn open(&mut self, at: Instant) {
        if self.is_open() {
            return;
        }
        let at = self.in_order(at);
        self.anchor = Some(at);
        self.since = Some(at);
    }

    /// Close the gate at `at`: run time stands where it had reached. Closing a closed clock
    /// changes nothing.
    pub fn close(&mut self, at: Instant) {
        if !self.is_open() {
            return;
        }
        let at = self.in_order(at);
        self.base = self.read(at);
        self.anchor = None;
        self.since = Some(at);
    }

    /// Run time at wall instant `now`. While closed it is where the gate closed; while open, an
    /// instant before the opening reads the opening's run time.
    pub fn read(&self, now: Instant) -> RunTime {
        match self.anchor {
            Some(anchor) => self.base.after(now.saturating_duration_since(anchor)),
            None => self.base,
        }
    }

    /// The wall instant at which run time reaches `run`, or None while closed (it will not
    /// advance until the gate opens). A run time already passed by the opening maps to the
    /// opening's instant.
    pub fn instant_of(&self, run: RunTime) -> Option<Instant> {
        let anchor = self.anchor?;
        anchor.checked_add(run.since(self.base))
    }

    fn in_order(&self, at: Instant) -> Instant {
        self.since.map_or(at, |since| at.max(since))
    }
}
