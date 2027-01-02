//! The log of what setter lines wrote. A write is something a clip plays, not an edit: it never
//! reaches the project, so undo and save can't see it. It is stamped with its hit's musical
//! instant, so an output with a delay hears it that much later, as it hears an envelope.
//!
//! One rule decides every read at an instant: the newest write at or before it stands, unless an
//! envelope launched after the write or a newer `State` has taken the write in. Every new `State`
//! (a sync, a hand's move, Re-Enable Automation) first folds in the writes up to its instant, as
//! a hand's move would stand: held where nothing drives the control, an override where an
//! envelope does. What comes after it then finds an ordinary field, whatever wrote it.
//!
//! A clip's script writes here too, but as automation and not as a hand (`scripted.rs`).
use super::log::Write;
use super::*;

/// How long before the longest output delay a superseded write is kept, for a frame or a send
/// that goes late and reads the instant it was due.
const LATE: Duration = Duration::from_secs(1);

impl Field {
    /// Whether an envelope that has launched by `ticks` launched after `written`, both in ticks.
    pub(super) fn launched_since(&self, written: f64, ticks: f64) -> bool {
        self.drivers
            .iter()
            .any(|driver| driver.launch.0 as f64 > written && driver.launch.0 as f64 <= ticks)
    }

    /// What stands at `ticks`: `write` (the newest by then), else the field without it. Where a script sets
    /// it, only the state is sure: the log may hold a newer set.
    pub(super) fn standing(
        field: Option<&Self>,
        write: Option<&Write>,
        ticks: f64,
    ) -> Option<(f64, AutomationState)> {
        match write {
            _ if field.is_some_and(|field| !field.scripts.is_empty()) => {
                field?.standing_scripted(write, |_| None, ticks, &mut None)
            }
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
            self.log.set_targets(Arc::clone(targets));
            return;
        }
        // The states and writes at hand know their controls by number, so those stay.
        let mut all = self.log.targets().to_vec();
        for target in targets.iter() {
            if !all.contains(target) {
                all.push(target.clone());
            }
        }
        self.log.set_targets(all.into());
    }

    /// Where the log ends now, for `written_since`.
    pub fn write_mark(&self) -> u64 {
        self.log.next()
    }

    #[cfg(test)]
    pub fn write_log_len(&self) -> usize {
        self.log.len()
    }

    /// How many writes the next one copies.
    #[cfg(test)]
    pub fn write_log_copied(&self) -> usize {
        self.log.copied()
    }

    /// Each control written since `mark`, with the stamp of its last write.
    pub fn written_since(&self, mark: u64) -> impl Iterator<Item = (&FieldRef, Instant)> {
        let new = self.log.since(mark);
        let last = |write: &&Write| {
            let mut later = self.log.since(write.seq + 1);
            later.all(|later| later.target != write.target)
        };
        new.filter(last)
            .map(|write| (&self.log.targets()[write.target as usize], write.at))
    }

    /// Write `value` to `target` at the musical instant `at`, clamped to its range. Stamps never
    /// go backwards, so a late write lands after what already stands. Returns whether it landed:
    /// not for a control no sync has indexed as a target, nor for a value its spec refuses.
    pub fn write(&mut self, target: &FieldRef, value: f64, at: Instant) -> bool {
        self.write_by(None, target, value, at)
    }

    /// `write`, by `by`'s script: one that a lane keeps from its control, or that doesn't set it, is no
    /// caller of this (`script_hold`).
    pub fn write_by(
        &mut self,
        by: Option<u64>,
        target: &FieldRef,
        value: f64,
        at: Instant,
    ) -> bool {
        let Some(write) = self.prepared(by, target, value, at) else {
            return false;
        };
        // Every read from here on finds a newer write once one is older than the longest delay.
        let settled = write.at.checked_sub(self.history_delay + LATE);
        self.log.push(write, settled);
        true
    }

    /// The stamp of a write at `at`: stamps never go backwards, past the newest write or state.
    pub fn write_instant(&self, at: Instant) -> Instant {
        let write = self.log.last().map(|write| write.at);
        let state = self.history.last().map(|state| state.at);
        write.into_iter().chain(state).fold(at, Instant::max)
    }

    fn prepared(
        &self,
        by: Option<u64>,
        target: &FieldRef,
        value: f64,
        at: Instant,
    ) -> Option<Write> {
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
        let over = || {
            let before = self.log.newest(number, None, state.folded, at);
            over(state.fields.get(target).map(|f| &**f), before, ticks)
        };
        Some(Write {
            at,
            ticks,
            target: number,
            value,
            state: by.map_or_else(over, |_| AutomationState::Following),
            by,
            seq: self.log.next(),
        })
    }

    /// `state` with the writes up to `at` folded in; `state` itself where it lacks none.
    pub(super) fn folded(&self, state: &Arc<State>, at: Instant) -> Arc<State> {
        let folded = self.log.folded_by(state.folded, at);
        if folded == state.folded {
            return Arc::clone(state);
        }
        let mut state = (**state).clone();
        for (number, key) in self.log.targets().iter().enumerate() {
            let number = number as u32;
            self.fold_sets(&mut state, number, key, at);
            let Some(write) = self.log.newest(number, None, state.folded, at) else {
                continue;
            };
            let field =
                Arc::make_mut((Arc::make_mut(&mut state.fields).entry(key.clone())).or_default());
            let voices = field.voices_by(write.ticks);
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

    /// `folded`, for what the scripts set of `key`, control `number`.
    fn fold_sets(&self, state: &mut State, number: u32, key: &FieldRef, at: Instant) {
        let Some(field) = state.fields.get(key).filter(|f| !f.scripts.is_empty()) else {
            return;
        };
        let scripts = field.scripts.iter();
        let said: Vec<_> = scripts
            .map(|script| self.said(number, script, state.folded, at))
            .collect();
        if said.iter().all(Option::is_none) {
            return;
        }
        if let Some(field) = Arc::make_mut(&mut state.fields).get_mut(key) {
            for (script, said) in Arc::make_mut(field).scripts.iter_mut().zip(said) {
                script.value = said.or(script.value);
            }
        }
    }

    /// A command keeps its arrival time while the hits due go first, so a new state can stand
    /// before the last writes. They stay in the log, over what the command left.
    pub(super) fn restate(&mut self) {
        let Some(state) = self.history.last() else {
            return;
        };
        let targets = Arc::clone(self.log.shared_targets());
        self.log.restate(state.folded, |before, write| {
            let field = state.fields.get(&targets[write.target as usize]);
            let same = |w: &&Write| w.target == write.target && w.by.is_none();
            let previous = before.iter().rfind(same);
            if let Some(ticks) = state.clock.fractional_ticks_at(write.at) {
                write.ticks = ticks;
            }
            if write.by.is_none() {
                write.state = over(field.map(|f| &**f), previous, write.ticks);
            }
        });
    }
}

/// How a write stands over what stood before it at `ticks`: a hand's own rule.
fn over(field: Option<&Field>, before: Option<&Write>, ticks: f64) -> AutomationState {
    match Field::standing(field, before, ticks) {
        Some((_, state)) if state != AutomationState::Held => AutomationState::Written,
        _ => AutomationState::Held,
    }
}
