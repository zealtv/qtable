//! The writes of a `Values`, in two parts: the last few, which each write copies, and the ones before them,
//! which the copies share. A row can set a control on every frame and a script a thousand times a second,
//! and a late output may still read any of the last second's.
use super::{AutomationState, FieldRef};
use std::sync::Arc;
use std::time::Instant;

/// How many writes a copy may copy before they go to the shared part.
const RECENT: usize = 32;

#[derive(Clone, Copy, Debug)]
pub(super) struct Write {
    pub at: Instant,
    /// `at` on the clock of the state it was written over: an envelope launched at a later tick
    /// takes the control back.
    pub ticks: f64,
    pub target: u32,
    pub value: f64,
    /// `Written` over an envelope, else `Held`. Of no account in a script's.
    pub state: AutomationState,
    /// The voice whose script set it. None for a line's, which stands as a hand's move does.
    pub by: Option<u64>,
    /// Its place among every write there has been; a `State` names the first one it lacks.
    pub seq: u64,
}

#[derive(Clone, Default)]
pub(super) struct Log {
    /// What setter lines may write, by number. A number keeps its meaning while the log holds a
    /// write, so an older state reads the same control through it.
    targets: Arc<[FieldRef]>,
    /// In stamp order, and in the order they ran where stamps are equal; `recent` after `shared`.
    shared: Arc<Vec<Write>>,
    recent: Vec<Write>,
    next: u64,
}

impl Log {
    pub fn is_empty(&self) -> bool {
        self.recent.is_empty() && self.shared.is_empty()
    }

    pub fn targets(&self) -> &[FieldRef] {
        &self.targets
    }

    /// `targets`, to hold beside numbers given in it: the same `Arc` while a number means the same.
    pub fn shared_targets(&self) -> &Arc<[FieldRef]> {
        &self.targets
    }

    pub fn set_targets(&mut self, targets: Arc<[FieldRef]>) {
        self.targets = targets;
    }

    /// The targets a write may stand on: none while the log is empty.
    pub fn written_targets(&self) -> &[FieldRef] {
        if self.is_empty() { &[] } else { &self.targets }
    }

    pub fn number(&self, field: &FieldRef) -> Option<u32> {
        self.targets
            .iter()
            .position(|target| target == field)
            .map(|number| number as u32)
    }

    /// The place the next write takes.
    pub fn next(&self) -> u64 {
        self.next
    }

    pub fn last(&self) -> Option<&Write> {
        self.recent.last().or_else(|| self.shared.last())
    }

    /// The writes at or before `at`, the newest first.
    fn back_from(&self, at: Instant) -> impl Iterator<Item = &Write> {
        let by = |writes: &[Write]| writes.partition_point(|write| write.at <= at);
        let recent = &self.recent[..by(&self.recent)];
        recent
            .iter()
            .rev()
            .chain(self.shared[..by(&self.shared)].iter().rev())
    }

    /// The writes after `at`.
    fn after(&self, at: Instant) -> impl Iterator<Item = &Write> {
        let by = |writes: &[Write]| writes.partition_point(|write| write.at <= at);
        let shared = self.shared[by(&self.shared)..].iter();
        shared.chain(&self.recent[by(&self.recent)..])
    }

    /// The newest write to `target` by `by` at or before `at` that a state which has folded in the writes
    /// before `folded` still lacks.
    pub fn newest(&self, target: u32, by: Option<u64>, folded: u64, at: Instant) -> Option<&Write> {
        self.back_from(at)
            .take_while(|write| write.seq >= folded)
            .find(|write| write.target == target && write.by == by)
    }

    /// `newest` by a line, for a control whose number isn't at hand.
    pub fn newest_of(&self, field: &FieldRef, folded: u64, at: Instant) -> Option<&Write> {
        if self.is_empty() {
            return None;
        }
        self.newest(self.number(field)?, None, folded, at)
    }

    /// The stamp of the first write to `target` after `at`.
    pub fn next_after(&self, target: u32, at: Instant) -> Option<Instant> {
        let mut after = self.after(at);
        after
            .find(|write| write.target == target)
            .map(|write| write.at)
    }

    /// The writes from place `seq` on.
    pub fn since(&self, seq: u64) -> impl DoubleEndedIterator<Item = &Write> + Clone {
        let from = |writes: &[Write]| writes.partition_point(|write| write.seq < seq);
        let shared = self.shared[from(&self.shared)..].iter();
        shared.chain(&self.recent[from(&self.recent)..])
    }

    /// The first write a state at `at` leaves out, given that it holds those before `folded`.
    pub fn folded_by(&self, folded: u64, at: Instant) -> u64 {
        let mut after = self.after(at);
        after
            .find(|write| write.seq >= folded)
            .map_or(self.next, |write| write.seq)
    }

    /// Add a write, which takes place `next`. Of those at or before `settled`, no one will ask for any but
    /// the newest to each control by each that writes it.
    pub fn push(&mut self, write: Write, settled: Option<Instant>) {
        self.next += 1;
        self.recent.push(write);
        if self.shared.is_empty() {
            settle(&mut self.recent, settled);
        }
        if self.recent.len() > RECENT {
            let mut all = Vec::with_capacity(self.shared.len() + self.recent.len());
            all.extend_from_slice(&self.shared);
            all.append(&mut self.recent);
            settle(&mut all, settled);
            if all.len() > RECENT {
                self.shared = Arc::new(all);
            } else {
                (self.shared, self.recent) = (Arc::default(), all);
            }
        }
    }

    /// Drop the writes every retained state holds.
    pub fn forget_before(&mut self, folded: u64) {
        let first = self.shared.first().or(self.recent.first());
        if first.is_none_or(|write| write.seq >= folded) {
            return;
        }
        self.recent.retain(|write| write.seq >= folded);
        let gone = self.shared.partition_point(|write| write.seq < folded);
        if gone > 0 {
            self.shared = Arc::new(self.shared[gone..].to_vec());
        }
    }

    /// Give each write from place `seq` on, the oldest first, to `change`, with those before it.
    pub fn restate(&mut self, seq: u64, mut change: impl FnMut(&[Write], &mut Write)) {
        if self.since(seq).next().is_none() {
            return;
        }
        let mut again: Vec<_> = self.since(seq).copied().collect();
        for index in 0..again.len() {
            let (before, rest) = again.split_at_mut(index);
            change(before, &mut rest[0]);
        }
        let recent = self.recent.partition_point(|write| write.seq < seq);
        self.recent.truncate(recent);
        let shared = self.shared.partition_point(|write| write.seq < seq);
        if shared < self.shared.len() {
            self.shared = Arc::new(self.shared[..shared].to_vec());
        }
        self.recent.append(&mut again);
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.shared.len() + self.recent.len()
    }

    /// How many writes the next one copies.
    #[cfg(test)]
    pub fn copied(&self) -> usize {
        self.recent.len()
    }
}

/// Drop from `writes` all that a newer one by `settled` has replaced.
fn settle(writes: &mut Vec<Write>, settled: Option<Instant>) {
    let Some(settled) = settled else {
        return;
    };
    let old = writes.partition_point(|write| write.at <= settled);
    if old < 2 {
        return;
    }
    let mut newest: Vec<(u32, Option<u64>)> = Vec::new();
    let mut keep = vec![true; old];
    for (write, keep) in writes[..old].iter().zip(&mut keep).rev() {
        let of = (write.target, write.by);
        *keep = !newest.contains(&of);
        if *keep {
            newest.push(of);
        }
    }
    let mut keep = keep.into_iter();
    writes.retain(|_| keep.next().unwrap_or(true));
}
