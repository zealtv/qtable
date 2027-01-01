//! The log of what setter lines wrote. A write is something a clip plays, not an edit: it never
//! reaches the project, so undo and save can't see it. It is stamped with its hit's musical
//! instant, so an output with a delay hears it that much later, as it hears an envelope.
//!
//! One rule decides every read at an instant: the newest write at or before it stands, unless an
//! envelope launched after the write or a newer `State` has taken the write in. Every new `State`
//! (a sync, a hand's move, Re-Enable Automation) first folds in the writes up to its instant, as
//! a hand's move would stand: held where nothing drives the control, an override where an
//! envelope does. What comes after it then finds an ordinary field, whatever wrote it.
use super::*;

/// How long before the longest output delay a superseded write is kept, for a frame or a send
/// that goes late and reads the instant it was due.
const LATE: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug)]
pub(super) struct Write {
    pub at: Instant,
    /// `at` on the clock of the state it was written over: an envelope launched at a later tick
    /// takes the control back.
    pub ticks: f64,
    target: u32,
    pub value: f64,
    /// `Written` over an envelope, else `Held`.
    pub state: AutomationState,
    /// Its place among every write there has been; a `State` names the first one it lacks.
    seq: u64,
}

#[derive(Clone, Default)]
pub(super) struct Log {
    /// What setter lines may write, by number. A number keeps its meaning while the log holds a
    /// write, so an older state reads the same control through it.
    targets: Arc<[FieldRef]>,
    /// In stamp order, and in the order they ran where stamps are equal.
    writes: Vec<Write>,
    next: u64,
}

impl Log {
    pub fn is_empty(&self) -> bool {
        self.writes.is_empty()
    }

    pub fn targets(&self) -> &[FieldRef] {
        &self.targets
    }

    /// `targets`, to hold beside numbers given in it: the same `Arc` while a number means the same.
    pub fn shared_targets(&self) -> &Arc<[FieldRef]> {
        &self.targets
    }

    /// The targets a write may stand on: none while the log is empty.
    pub fn written_targets(&self) -> &[FieldRef] {
        if self.is_empty() { &[] } else { &self.targets }
    }

    fn number(&self, field: &FieldRef) -> Option<u32> {
        self.targets
            .iter()
            .position(|target| target == field)
            .map(|number| number as u32)
    }

    /// The newest write to `target` at or before `at` that a state which has folded in the writes
    /// before `folded` still lacks.
    pub fn newest(&self, target: u32, folded: u64, at: Instant) -> Option<&Write> {
        self.writes
            .iter()
            .rev()
            .take_while(|write| write.seq >= folded)
            .find(|write| write.target == target && write.at <= at)
    }

    /// `newest`, for a control whose number isn't at hand.
    pub fn newest_of(&self, field: &FieldRef, folded: u64, at: Instant) -> Option<&Write> {
        if self.is_empty() {
            return None;
        }
        self.newest(self.number(field)?, folded, at)
    }

    /// The stamp of the first write to `target` after `at`.
    pub fn next_after(&self, target: u32, at: Instant) -> Option<Instant> {
        self.writes
            .iter()
            .find(|write| write.target == target && write.at > at)
            .map(|write| write.at)
    }

    /// The first write a state at `at` leaves out, given that it holds those before `folded`.
    fn folded_by(&self, folded: u64, at: Instant) -> u64 {
        self.writes
            .iter()
            .find(|write| write.seq >= folded && write.at > at)
            .map_or(self.next, |write| write.seq)
    }

    /// Drop the writes every retained state holds.
    pub fn forget_before(&mut self, folded: u64) {
        if self.writes.first().is_some_and(|write| write.seq < folded) {
            self.writes.retain(|write| write.seq >= folded);
        }
    }
}

impl Field {
    /// Whether an envelope that has launched by `ticks` launched after `written`, both in ticks.
    pub(super) fn launched_since(&self, written: f64, ticks: f64) -> bool {
        self.drivers
            .iter()
            .any(|driver| driver.launch.0 as f64 > written && driver.launch.0 as f64 <= ticks)
    }

    /// What stands at `ticks`: `write` (the newest by then), else the field without it.
    pub(super) fn standing(
        field: Option<&Self>,
        write: Option<&Write>,
        ticks: f64,
    ) -> Option<(f64, AutomationState)> {
        match write {
            Some(write) if !field.is_some_and(|f| f.launched_since(write.ticks, ticks)) => {
                Some((write.value, write.state))
            }
            _ => field?.value(ticks),
        }
    }
}

impl Automation {
    /// What setter lines may write from the next sync on, which indexes their parameters.
    pub fn set_targets(&mut self, targets: &Arc<[FieldRef]>) {
        if self.log.is_empty() {
            self.log.targets = Arc::clone(targets);
            return;
        }
        // The states and writes at hand know their controls by number, so those stay.
        let mut all = self.log.targets.to_vec();
        for target in targets.iter() {
            if !all.contains(target) {
                all.push(target.clone());
            }
        }
        self.log.targets = all.into();
    }

    /// Where the log ends now, for `written_since`.
    pub fn write_mark(&self) -> u64 {
        self.log.next
    }

    #[cfg(test)]
    pub fn write_log_len(&self) -> usize {
        self.log.writes.len()
    }

    /// Each control written since `mark`, with the stamp of its last write.
    pub fn written_since(&self, mark: u64) -> impl Iterator<Item = (&FieldRef, Instant)> {
        let writes = &self.log.writes;
        let new = &writes[writes.partition_point(|write| write.seq < mark)..];
        new.iter()
            .enumerate()
            .filter(|(i, write)| {
                new[i + 1..]
                    .iter()
                    .all(|later| later.target != write.target)
            })
            .map(|(_, write)| (&self.log.targets[write.target as usize], write.at))
    }

    /// Write `value` to `target` at the musical instant `at`, clamped to its range. Stamps never
    /// go backwards, so a late write lands after what already stands. Returns whether it landed:
    /// not for a control no sync has indexed as a target, nor for a value its spec refuses.
    pub fn write(&mut self, target: &FieldRef, value: f64, at: Instant) -> bool {
        let Some(write) = self.prepared(target, value, at) else {
            return false;
        };
        // Every read from here on finds a newer write once one is older than the longest delay.
        if let Some(settled) = write.at.checked_sub(self.history_delay + LATE)
            && let Some(kept) = self.log.newest(write.target, 0, settled).map(|w| w.seq)
        {
            self.log
                .writes
                .retain(|old| old.target != write.target || old.seq >= kept);
        }
        self.log.next += 1;
        self.log.writes.push(write);
        true
    }

    /// The stamp of a write at `at`: stamps never go backwards, past the newest write or state.
    pub fn write_instant(&self, at: Instant) -> Instant {
        let write = self.log.writes.last().map(|write| write.at);
        let state = self.history.last().map(|state| state.at);
        write.into_iter().chain(state).fold(at, Instant::max)
    }

    fn prepared(&self, target: &FieldRef, value: f64, at: Instant) -> Option<Write> {
        let number = self.log.number(target)?;
        let state = self.history.last()?;
        let at = self.write_instant(at);
        let indexed = state.parameters.get(&target.parameter)?;
        let index = indexed
            .positions
            .iter()
            .position(|position| position.target == Some(number))?;
        let value = indexed.template.checked(index, value)?;
        let ticks = state.clock.fractional_ticks_at(at)?;
        let before = self.log.newest(number, state.folded, at);
        Some(Write {
            at,
            ticks,
            target: number,
            value,
            state: over(state.fields.get(target).map(|f| &**f), before, ticks),
            seq: self.log.next,
        })
    }

    /// `state` with the writes up to `at` folded in; `state` itself where it lacks none.
    pub(super) fn folded(&self, state: &Arc<State>, at: Instant) -> Arc<State> {
        let folded = self.log.folded_by(state.folded, at);
        if folded == state.folded {
            return Arc::clone(state);
        }
        let mut state = (**state).clone();
        for (number, key) in self.log.targets.iter().enumerate() {
            let Some(write) = self.log.newest(number as u32, state.folded, at) else {
                continue;
            };
            let field =
                Arc::make_mut((Arc::make_mut(&mut state.fields).entry(key.clone())).or_default());
            let voices: Vec<u64> = field
                .drivers
                .iter()
                .filter(|driver| driver.launch.0 as f64 <= write.ticks)
                .map(|driver| driver.voice)
                .collect();
            if write.state == AutomationState::Held {
                field.held = Some(write.value);
            }
            field.overridden = (write.state == AutomationState::Written || !voices.is_empty())
                .then_some(Override {
                    value: write.value,
                    state: write.state,
                    voices,
                });
            if let Some(indexed) = Arc::make_mut(&mut state.parameters).get_mut(&key.parameter) {
                let indexed = Arc::make_mut(indexed);
                if !indexed.fields.contains(key) {
                    indexed.fields.push(key.clone());
                }
                for position in Arc::make_mut(&mut indexed.positions) {
                    position.driven |= position.key == *key;
                }
            }
        }
        state.inputs = offsets::inputs(&state.contributors, &state.parameters);
        state.folded = folded;
        Arc::new(state)
    }

    /// A command keeps its arrival time while the hits due go first, so a new state can stand
    /// before the last writes. They stay in the log, over what the command left.
    pub(super) fn restate(&mut self) {
        let Some(state) = self.history.last() else {
            return;
        };
        let from = self
            .log
            .writes
            .partition_point(|write| write.seq < state.folded);
        for index in from..self.log.writes.len() {
            let (before, rest) = self.log.writes.split_at_mut(index);
            let write = &mut rest[0];
            let field = state.fields.get(&self.log.targets[write.target as usize]);
            let previous = before[from..].iter().rfind(|w| w.target == write.target);
            if let Some(ticks) = state.clock.fractional_ticks_at(write.at) {
                write.ticks = ticks;
            }
            write.state = over(field.map(|f| &**f), previous, write.ticks);
        }
    }
}

/// How a write stands over what stood before it at `ticks`: a hand's own rule.
fn over(field: Option<&Field>, before: Option<&Write>, ticks: f64) -> AutomationState {
    match Field::standing(field, before, ticks) {
        Some((_, state)) if state != AutomationState::Held => AutomationState::Written,
        _ => AutomationState::Held,
    }
}
