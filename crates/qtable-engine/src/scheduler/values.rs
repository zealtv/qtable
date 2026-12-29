//! The value seam: the one type the output stages pull parameter values through.
//!
//! `Values` answers four reads for the stages (`sample`, `next_frame`, `follows`, `values`) and one
//! for code off the scheduler thread (`read`). Two kinds of contributor feed it. The envelope
//! index (`Automation`) gives each argument's **setter**: the newest of a setter line's write and
//! the override if a hand has taken the argument, else the live envelope's value, else the held
//! value, else the stored value. An
//! `Offset` contributor gives **offsets**: modulation in control units, added to the setter
//! before the one clamp in `parameter_value_flow`, so that
//!
//! > effective = clamp to the spec(setter + Σ offsets), then mapping, then conversion.
//!
//! A hand on a control therefore replaces the envelope (Live's rule) but never the modulation,
//! which keeps moving around whatever the setter gives, and an offset can never push a value out
//! of its range. `values` (what `Snapshot.automation` publishes) stays the setter's, so a control
//! does not wobble under modulation. As of 2026-12-03 nothing
//! ships an offset yet: only tests install one, and with none every read is exactly the envelope
//! index's.
//!
//! A published `Values` is immutable and shared by `Arc` (the stages hold one each, and a change
//! makes a new one), and it is `Send + Sync`, so another thread can `read` from a snapshot of it.
use std::sync::Arc;
use std::time::Instant;

use super::automation::{Automation, AutomationValue};
use super::parameter_controls::SendValues;
use super::{Planner, delay};
use crate::clock::InternalClock;
use crate::model::{FieldDef, FieldRef, ParameterRef, Project, effective_value};

/// A source of modulation offsets. Each is a function of the musical instant (the send time less
/// the output's delay, as envelopes are sampled), so every output, whatever its delay, sends the
/// same modulated stream shifted in time.
pub(super) trait Offset: Send + Sync {
    /// The arguments this contributor moves. Their parameters are sampled on every frame they
    /// ask for, whether or not an envelope drives them.
    fn fields(&self) -> &[FieldRef];
    /// The offset on `field` at the musical instant `at`, in control units; 0.0 where it has none.
    fn at(&self, field: &FieldRef, at: Instant) -> f64;
    /// The first musical instant at or after `from` at which `field`'s offset may change: `from`
    /// itself while it is moving, None while it holds from `from` on.
    fn next_change(&self, field: &FieldRef, from: Instant) -> Option<Instant>;
}

/// A stored value `Values::read_recalled` looked up, and the project it read it from.
type Remembered = (Arc<Project>, Option<f64>);

/// What `Values::read_recalled` remembers between reads: each field's stored value, with the
/// project it came from, which it holds so the project can't be freed and another take its place.
#[derive(Default)]
pub(super) struct Recall {
    stored: Vec<Option<Remembered>>,
}

#[derive(Clone, Default)]
pub(super) struct Values {
    envelopes: Automation,
    offsets: Option<Arc<dyn Offset>>,
}

/// The generator thread will read a published snapshot while the scheduler builds the next one.
const _: () = {
    const fn shared_across_threads<T: Send + Sync>() {}
    shared_across_threads::<Values>();
    shared_across_threads::<Arc<Values>>();
};

impl Values {
    /// Install the offset contributor. Its parameters are indexed from the next sync on.
    #[cfg(test)]
    pub fn set_offsets(&mut self, offsets: Arc<dyn Offset>) {
        let mut parameters: Vec<ParameterRef> = Vec::new();
        for field in offsets.fields() {
            if !parameters.contains(&field.parameter) {
                parameters.push(field.parameter.clone());
            }
        }
        self.envelopes.index_also(parameters.into());
        self.offsets = Some(offsets);
    }

    /// The instant the oldest retained state took effect.
    pub fn anchor(&self) -> Option<Instant> {
        self.envelopes.anchor()
    }

    /// Whether a sync at `at` would change any value from `at` on.
    pub fn changes(&self, planner: &Planner, clock: &InternalClock, at: Instant) -> bool {
        self.envelopes.changes(planner, clock, at)
    }

    /// Rebuild at a command or voice transition, never on a frame or spin iteration.
    pub fn sync(&mut self, planner: &Planner, clock: &InternalClock, at: Instant) {
        self.envelopes.sync(planner, clock, at);
    }

    /// A value-only command: see `Automation::update_parameters`.
    pub fn update_parameters(&mut self, project: &Arc<Project>, at: Instant, manual: &[FieldRef]) {
        self.envelopes.update_parameters(project, at, manual);
    }

    /// Manual overrides and Re-Enable Automation: see `Automation::control`.
    pub fn control(
        &mut self,
        at: Instant,
        manual: &[FieldRef],
        reenable: Option<&Option<Vec<FieldRef>>>,
    ) {
        self.envelopes.control(at, manual, reenable);
    }

    /// What setter lines may write from the next sync on: see `Automation::set_targets`.
    pub fn set_targets(&mut self, targets: &Arc<[FieldRef]>) {
        self.envelopes.set_targets(targets);
    }

    /// One setter line's write at the musical instant `at`: see `Automation::write`. A later line
    /// of the same hit reads it at once.
    pub fn write(&mut self, target: &FieldRef, value: f64, at: Instant) -> bool {
        self.envelopes.write(target, value, at)
    }

    /// The instant a write at `at` is stamped with: later where something newer already stands. A
    /// line that writes reads there too, so it sees the lines above it.
    pub fn write_instant(&self, at: Instant) -> Instant {
        self.envelopes.write_instant(at)
    }

    /// `field`'s own value at the musical instant `at`, in control units, with no offset: what
    /// `x op= e` starts from. None where nothing indexes it.
    pub fn own(&self, field: &FieldRef, at: Instant) -> Option<f64> {
        let mut values = [0.0; FieldDef::MAX_ARGUMENTS];
        let setters = self.envelopes.setters(&field.parameter, at, &mut values)?;
        let index = setters.positions.iter().position(|p| p.key == *field)?;
        Some(values[index])
    }

    /// Where the write log ends now, for `written_since`.
    pub fn write_mark(&self) -> u64 {
        self.envelopes.write_mark()
    }

    #[cfg(test)]
    pub fn write_log_len(&self) -> usize {
        self.envelopes.write_log_len()
    }

    /// Each control written since `mark`, with the stamp of its last write.
    pub fn written_since(&self, mark: u64) -> impl Iterator<Item = (&FieldRef, Instant)> {
        self.envelopes.written_since(mark)
    }

    /// The setter of every driven argument at `at`, with its automation state, for the
    /// Snapshot. Offsets are left out, so a control shows what sets it, not its modulation.
    pub fn values(&self, at: Instant) -> Vec<AutomationValue> {
        self.envelopes.values(at)
    }

    /// Whether `field` follows its envelope (isn't overridden) at the output time `at`.
    pub fn follows(&self, field: &FieldRef, at: Instant, delay_ms: f64) -> bool {
        self.envelopes.follows(field, at, delay_ms)
    }

    /// The complete message `target` sends at the output time `at` through an output `delay_ms`
    /// late, or None where nothing drives or moves it (the stored value then stands).
    pub fn sample(&self, target: &ParameterRef, at: Instant, delay_ms: f64) -> Option<SendValues> {
        let Some(offsets) = &self.offsets else {
            return self.envelopes.sample(target, at, delay_ms);
        };
        let musical = delay::shift(at, -delay_ms)?;
        let mut values = [0.0; FieldDef::MAX_ARGUMENTS];
        let setters = self.envelopes.setters(target, musical, &mut values)?;
        let mut moved = [0.0; FieldDef::MAX_ARGUMENTS];
        let mut modulated = false;
        for (i, position) in setters.positions.iter().enumerate() {
            if offsets.fields().contains(&position.key) {
                moved[i] = offsets.at(&position.key, musical);
                modulated = true;
            }
        }
        if !setters.driven && !modulated {
            return None;
        }
        let len = setters.positions.len();
        setters
            .template
            .sample(values[..len].iter().copied(), moved[..len].iter().copied())
    }

    /// Each argument of `parameter` as it stands at the musical instant `musical`, in control
    /// units: where a state indexes the parameter there, `values` holds what sets each argument
    /// (a write or the override, else the envelope, else the held value, else the stored base then) plus
    /// any offset, in the order of the positions returned. Where none does, the project whose
    /// stored values were in force then. A following hit reads its Surface's path variables
    /// through this when it is sent, so a hand move made after its beat doesn't reach it.
    pub(super) fn in_force<'a>(
        &'a self,
        parameter: &ParameterRef,
        musical: Instant,
        values: &mut [f64; FieldDef::MAX_ARGUMENTS],
    ) -> InForce<'a> {
        if let Some(setters) = self.envelopes.setters(parameter, musical, values) {
            if let Some(offsets) = &self.offsets {
                for (i, position) in setters.positions.iter().enumerate() {
                    if offsets.fields().contains(&position.key) {
                        values[i] += offsets.at(&position.key, musical);
                    }
                }
            }
            return InForce::Indexed(setters.positions);
        }
        match self.envelopes.stored_project(parameter, musical) {
            Some(project) => InForce::Stored(project),
            None => InForce::Unknown,
        }
    }

    /// The project in force at the musical instant `musical`.
    pub(super) fn project_at(&self, musical: Instant) -> Option<&Arc<Project>> {
        self.envelopes.project_at(musical)
    }

    /// Whether Device On of `device` on `track` stands on for a send at the output time `at`
    /// through an output `delay_ms` late: sampled at the send's beat (`at` less the delay), as a
    /// parameter's value is, so a track delay shifts the switch with what it gates. What sets it
    /// there (the override, the envelope or the held value) where automation indexes it, else the
    /// switch stored then; an instant before the clock's start reads the latest. Only a device
    /// known to be off closes the gate: one nothing knows (gone since planning, or a slot no
    /// project names) leaves the send to the rules that already decide it. Allocates nothing.
    pub fn device_on(
        &self,
        track: crate::model::TrackId,
        device: crate::model::DeviceId,
        at: Instant,
        delay_ms: f64,
    ) -> bool {
        let musical = delay::shift(at, -delay_ms).unwrap_or(at);
        self.envelopes
            .device_on(track, device, musical)
            .unwrap_or(true)
    }

    /// Whether the processor `device` on `track` acts on a message of the beat `musical`: its Device
    /// On there. One that no project in force then held is off: it wasn't in the chain yet.
    pub fn processor_on(
        &self,
        track: crate::model::TrackId,
        device: crate::model::DeviceId,
        musical: Instant,
    ) -> bool {
        self.envelopes.device_on(track, device, musical) == Some(true)
    }

    /// Device On of `device` on `track` at the beat `musical` where only a hand moves it: the switch
    /// stored then. None where a lane or a write sets it there, and where no project then held it.
    pub fn switched_by_hand(
        &self,
        track: crate::model::TrackId,
        device: crate::model::DeviceId,
        musical: Instant,
    ) -> Option<bool> {
        self.envelopes.stored_switch(track, device, musical)
    }

    /// The next output time at or after `from` that `target` needs a frame for, through an output
    /// `delay_ms` late: an envelope's next changing segment or boundary, a write, or a moving offset.
    pub fn next_frame(
        &self,
        target: &ParameterRef,
        from: Instant,
        delay_ms: f64,
    ) -> Option<Instant> {
        let envelope = self.envelopes.next_frame(target, from, delay_ms);
        let Some(offsets) = &self.offsets else {
            return envelope;
        };
        let offset = delay::shift(from, -delay_ms).and_then(|musical| {
            offsets
                .fields()
                .iter()
                .filter(|field| field.parameter == *target)
                .filter_map(|field| offsets.next_change(field, musical))
                .min()
                .and_then(|at| delay::shift(at, delay_ms))
        });
        envelope.into_iter().chain(offset).min()
    }

    /// The effective value of each of `fields` at the musical instant `at`, in control units: the
    /// number the parameter flow maps and converts when `sample` sends it (setter plus offsets,
    /// clamped), or, where `sample` sends nothing and the stage keeps the stored value, that stored
    /// value. It reads through `Automation::setters`, as `sample` does. `out` gets one entry per
    /// field: None for one that doesn't exist, or for every field of a parameter whose message
    /// `sample` drops because a value fails its spec (unreachable with finite envelope values).
    /// For readers off the scheduler thread, such as a generator reading its own parameters; an
    /// instant past the latest state reads that state. A parameter nothing indexes is looked up in
    /// the project, which allocates.
    #[cfg(test)]
    pub fn read(&self, fields: &[FieldRef], at: Instant, out: &mut Vec<Option<f64>>) {
        out.clear();
        out.extend(
            fields
                .iter()
                .map(|field| self.read_one(field, at, &mut None)),
        );
    }

    /// `read`, for a reader that reads the same fields again and again (the generator thread,
    /// every tick): `recall` remembers each stored value with the project it came from, so a field
    /// nothing indexes is looked up once per project rather than once per read, and a read
    /// allocates nothing once `recall` has seen the fields. `out` gets one entry per field.
    pub fn read_recalled(
        &self,
        fields: &[FieldRef],
        at: Instant,
        out: &mut [Option<f64>],
        recall: &mut Recall,
    ) {
        if recall.stored.len() != fields.len() {
            recall.stored.clear();
            recall.stored.resize(fields.len(), None);
        }
        for ((field, out), memo) in fields.iter().zip(out).zip(&mut recall.stored) {
            *out = self.read_one(field, at, memo);
        }
    }

    fn read_one(
        &self,
        field: &FieldRef,
        at: Instant,
        memo: &mut Option<Remembered>,
    ) -> Option<f64> {
        let mut values = [0.0; FieldDef::MAX_ARGUMENTS];
        let Some(setters) = self.envelopes.setters(&field.parameter, at, &mut values) else {
            // No state or no index: `sample` sends nothing, and the stage keeps the stored value.
            let project = self.envelopes.stored_in(field, at)?;
            if let Some((from, value)) = memo
                && Arc::ptr_eq(from, project)
            {
                return *value;
            }
            let value = self.envelopes.stored(field, at).map(|stored| {
                if stored.enumerated {
                    stored.value
                } else {
                    effective_value(&stored.spec, stored.value, 0.0)
                }
            });
            *memo = Some((Arc::clone(project), value));
            return value;
        };
        let index = setters
            .positions
            .iter()
            .position(|p| p.key.field == field.field)?;
        let key = &setters.positions[index].key;
        let offset = self
            .offsets
            .as_ref()
            .filter(|offsets| offsets.fields().contains(key))
            .map_or(0.0, |offsets| offsets.at(key, at));
        Some(setters.template.effective(index, values[index], offset))
    }
}

#[cfg(test)]
pub(super) mod ramp;
#[cfg(test)]
mod tests;

/// What `Values::in_force` found for a parameter at one musical instant.
pub(super) enum InForce<'a> {
    /// A state indexes it: the values were filled in, one per position.
    Indexed(&'a [super::automation::Position]),
    /// Nothing indexes it: its stored values in this project stand.
    Stored(&'a Arc<Project>),
    /// Indexed, but a value there failed its spec: the latest stored values stand.
    Unknown,
}
