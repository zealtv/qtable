//! What can go wrong with a generator, and the counts its host keeps. The emitter cuts the four
//! kinds a generator can cause by what it emits; the host adds the rest as it runs one. None of
//! them can hurt the scheduler: each is counted, and a host reports the first of each kind per
//! device per session.

/// One kind of generator fault.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fault {
    /// `render` panicked; the generator is not called again until its device is edited or the
    /// set reloaded.
    Panicked,
    /// `render` took longer than its period; the next window stretches over the gap.
    Overrun,
    /// A message past [`MAX_MESSAGES`](super::MAX_MESSAGES) in one tick, dropped.
    Flood,
    /// A message with more than [`MAX_ARGS`](super::MAX_ARGS) arguments, dropped.
    TooManyArgs,
    /// A message naming an output the device does not declare, dropped.
    UndeclaredOutput,
    /// A message holding a non-finite float, dropped.
    NonFinite,
    /// The queue towards the scheduler was full: the block's values were dropped and its events
    /// carried into the next block.
    QueueFull,
}

impl Fault {
    pub const ALL: [Fault; 7] = [
        Self::Panicked,
        Self::Overrun,
        Self::Flood,
        Self::TooManyArgs,
        Self::UndeclaredOutput,
        Self::NonFinite,
        Self::QueueFull,
    ];

    fn index(self) -> usize {
        self as usize
    }
}

/// A count of each kind of fault.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Faults {
    counts: [u32; Fault::ALL.len()],
}

impl Faults {
    pub fn add(&mut self, fault: Fault) {
        let count = &mut self.counts[fault.index()];
        *count = count.saturating_add(1);
    }

    pub fn count(&self, fault: Fault) -> u32 {
        self.counts[fault.index()]
    }

    /// Every fault counted, of any kind.
    pub fn total(&self) -> u32 {
        self.counts.iter().fold(0, |sum, n| sum.saturating_add(*n))
    }

    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }

    /// Add another set of counts to these.
    pub fn merge(&mut self, other: &Faults) {
        for (count, more) in self.counts.iter_mut().zip(other.counts) {
            *count = count.saturating_add(more);
        }
    }
}
