//! Merging a project's controls into one stage's slots. A stage holds each strip's slots as one
//! run, in the order of the project's strips. A strip whose controls didn't change keeps its run
//! untouched, prepared samples and all; a changed strip's run is merged again from its controls,
//! each slot keeping its history where its parameter stays.
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::time::Instant;

use super::slot::Slot;
use super::stage::Stage;
use crate::model::{ParameterRef, TrackId};
use crate::scheduler::parameter_controls::{Control, Controls, SourceControls};

/// What the merge does with one strip's run.
struct Step<'a> {
    source: &'a SourceControls,
    /// Its slots now, if this stage holds any.
    old: Option<Range<usize>>,
    /// Kept as it is: the strip is clean and its run is the length its controls want.
    keep: bool,
}

impl Stage {
    /// Merge `controls` into this stage's slots. Strips in `clean` have the controls their runs
    /// were merged from. `quiet` slots owe no send (a set opening).
    pub(super) fn merge(
        &mut self,
        controls: &Controls,
        clean: &HashSet<TrackId>,
        now: Instant,
        quiet: bool,
    ) {
        let runs = runs(&self.slots);
        let mut steps = Vec::with_capacity(controls.sources().len());
        // Whether every run stays where it is, at its length: then a changed run is merged in
        // place, and the index needs no change while its parameters stay in their places.
        let mut in_place = true;
        let mut position = 0;
        for source in controls.sources() {
            let wanted = mine(source, self.output).count();
            let old = runs.get(&source.track).cloned();
            if wanted == 0 && old.is_none() {
                continue;
            }
            let keep =
                clean.contains(&source.track) && old.as_ref().is_some_and(|r| r.len() == wanted);
            in_place &= old
                .as_ref()
                .is_some_and(|r| r.start == position && r.len() == wanted);
            position += wanted;
            steps.push(Step { source, old, keep });
        }
        in_place &= position == self.slots.len();
        if in_place
            && steps
                .iter()
                .filter(|step| !step.keep)
                .all(|step| self.same_places(step))
        {
            for step in steps.iter().filter(|step| !step.keep) {
                let range = step.old.clone().expect("an in-place run is held");
                for ((_, slot), control) in self.slots[range]
                    .iter_mut()
                    .zip(mine(step.source, self.output))
                {
                    merge_into(slot, control, now);
                }
            }
            return;
        }
        let mut old: Vec<Option<(ParameterRef, Slot)>> = std::mem::take(&mut self.slots)
            .into_iter()
            .map(Some)
            .collect();
        let mut slots = Vec::with_capacity(position);
        for step in &steps {
            let held = step
                .old
                .clone()
                .into_iter()
                .flatten()
                .filter_map(|index| old[index].take());
            if step.keep {
                slots.extend(held);
                continue;
            }
            let mut held: HashMap<ParameterRef, Slot> = held.collect();
            for control in mine(step.source, self.output) {
                let slot = match held.remove(&control.target) {
                    Some(mut slot) => {
                        merge_into(&mut slot, control, now);
                        slot
                    }
                    None => fresh(control, now, quiet),
                };
                slots.push((control.target.clone(), slot));
            }
        }
        self.slots = slots;
        self.slot_index = self
            .slots
            .iter()
            .enumerate()
            .map(|(index, (target, _))| (target.clone(), index))
            .collect();
    }

    /// Whether a changed run's controls name the parameters its slots hold, in the same places.
    fn same_places(&self, step: &Step) -> bool {
        step.old.clone().is_some_and(|range| {
            self.slots[range]
                .iter()
                .zip(mine(step.source, self.output))
                .all(|((target, _), control)| *target == control.target)
        })
    }
}

/// Each strip's run of slots: a strip's slots sit together, in its controls' order.
fn runs(slots: &[(ParameterRef, Slot)]) -> HashMap<TrackId, Range<usize>> {
    let mut runs: HashMap<TrackId, Range<usize>> = HashMap::new();
    let mut start = 0;
    for index in 1..=slots.len() {
        if index == slots.len() || slots[index].0.track != slots[start].0.track {
            runs.insert(slots[start].0.track, start..index);
            start = index;
        }
    }
    runs
}

/// The strip's controls that send to this stage's output.
fn mine(source: &SourceControls, output: TrackId) -> impl Iterator<Item = &Control> + Clone {
    source
        .controls
        .iter()
        .filter(move |control| control.output == output)
}

/// A held slot takes its control's settings and value; a new address sends the value again.
/// Under a variable path the address compared holds the braces, so a change of the variable
/// sends nothing, while a typed path edit still does. A rename of a variable rewrites the braces
/// but moves no address (the places stay the same), so it sends nothing either.
fn merge_into(slot: &mut Slot, control: &Control, now: Instant) {
    #[cfg(test)]
    super::merged::slot();
    slot.settings = control.settings.clone();
    let moved = slot.address != control.address && !slot.same_places(control.variables.as_deref());
    slot.set_variables(control.variables.clone());
    if slot.address != control.address {
        slot.address = control.address.clone();
    }
    slot.edit(control.send.clone(), now);
    if moved {
        slot.resend(now);
    }
    slot.source = Some(control.source);
    // Its delay and what it holds may be others now, whatever moves it.
    slot.forget_sample();
}

/// A slot for a parameter this stage didn't hold.
fn fresh(control: &Control, now: Instant, quiet: bool) -> Slot {
    #[cfg(test)]
    super::merged::slot();
    let (address, send, settings) = (
        control.address.clone(),
        control.send.clone(),
        control.settings.clone(),
    );
    let mut slot = if quiet {
        Slot::quiet(address, send, settings, now)
    } else {
        Slot::new(address, send, settings, now)
    };
    slot.source = Some(control.source);
    slot.set_variables(control.variables.clone());
    slot
}
