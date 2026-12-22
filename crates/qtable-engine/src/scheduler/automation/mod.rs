//! Runtime-only envelope values. Each lifecycle change retains its old clock and drivers
//! until every positive output delay has passed it. Frames never edit the project.
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::parameter_controls::{SendTemplate, SendValues};
use super::{Planner, Timeline, delay, marks};
use crate::clock::{InternalClock, TempoClock};
use crate::model::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutomationState {
    Following,
    Held,
    /// A hand's move took the control from its envelope. The stored value is the hand's.
    Overridden,
    /// A clip or a Triggers row wrote the control over its envelope. Nothing stored the value:
    /// only the published one carries it.
    Written,
}

impl AutomationState {
    /// Whether something took the control from its envelope, until Re-Enable Automation or the
    /// next launch.
    pub fn overridden(self) -> bool {
        matches!(self, Self::Overridden | Self::Written)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AutomationValue {
    pub field: FieldRef,
    pub value: f64,
    pub state: AutomationState,
}

#[derive(Clone)]
struct Driver {
    voice: u64,
    project: Arc<Project>,
    track: usize,
    slot: usize,
    lane: usize,
    launch: BeatTime,
    origin: BeatTime,
    continuation: Option<super::timeline::Continuation>,
    end: Option<BeatTime>,
    axis: Axis,
    /// Non-flat point pairs, indexed once per state rebuild, shared by history clones.
    changes: Arc<[usize]>,
}

impl Driver {
    fn clip(&self) -> &Clip {
        self.project.tracks[self.track]
            .clip(self.slot)
            .expect("indexed clip")
    }
    fn envelope(&self) -> &AutomationEnvelope {
        self.clip().lanes[self.lane]
            .envelope()
            .expect("indexed envelope")
    }
    fn region(&self) -> crate::model::region::Region {
        self.envelope()
            .region
            .unwrap_or_else(|| self.clip().region())
            .normalised()
    }
    fn timeline(&self) -> Timeline {
        Timeline::held(self.launch, self.origin, self.end, self.region())
            .continuing(self.continuation)
    }
    fn position(&self, ticks: f64) -> f64 {
        self.timeline().sample_position(ticks)
    }
    fn value(&self, ticks: f64) -> f64 {
        self.envelope()
            .value_at(self.position(ticks), self.axis)
            .expect("nonempty envelope")
    }
    fn outgoing_value(&self, ticks: f64) -> f64 {
        self.envelope()
            .value_at(self.timeline().outgoing_position(ticks), self.axis)
            .expect("nonempty envelope")
    }
    fn active(&self, ticks: f64) -> bool {
        ticks >= self.launch.0 as f64 && self.end.is_none_or(|end| ticks < end.0 as f64)
    }
}

/// Whether `device` on `track` stands on, as a client reads it from the published automation:
/// the value an envelope or a hand gives its Device On (`DEVICE_ON`) there, else its stored
/// switch. The one reading the engine's Monitor tap and its clients share.
pub fn device_on_in(automation: &[AutomationValue], track: TrackId, device: &Device) -> bool {
    automation
        .iter()
        .find(|value| {
            value.field.parameter.track == track
                && value.field.parameter.device == DeviceRef::Chain(device.id)
                && value.field.parameter.key.0 == DEVICE_ON
        })
        .map_or(device.active, |value| value.value >= 0.5)
}

/// The value in force for `field`, as a client reads it from the published automation: what
/// a parameter's control shows, and what Capture to Clip records. None when the set doesn't
/// hold the argument. See `in_force` for the rule.
pub fn value_in_force(
    project: &Project,
    automation: &[AutomationValue],
    field: &FieldRef,
) -> Option<f64> {
    let stored = project.field(field)?.value;
    let published = automation
        .iter()
        .find(|value| value.field == *field)
        .map(|value| (value.value, value.state));
    Some(in_force(stored, published))
}

/// The one rule for the value in force, given an argument's stored value and what the published
/// automation reports for it: the value an envelope drives it to while its clip plays, or holds
/// after the clip stopped, or one a clip or a row wrote; else the stored value. An argument a
/// hand has overridden reads as its stored value: the override sets it, and the stored value is
/// current at once, while the published one waits for the next publication. A written one stored
/// nothing, so its published value is the only one there is.
pub fn in_force(stored: f64, published: Option<(f64, AutomationState)>) -> f64 {
    match published {
        Some((
            value,
            AutomationState::Following | AutomationState::Held | AutomationState::Written,
        )) => value,
        Some((_, AutomationState::Overridden)) | None => stored,
    }
}

#[derive(Clone)]
struct Override {
    value: f64,
    state: AutomationState,
    voices: Vec<u64>,
}
#[derive(Clone, Default)]
struct Field {
    overridden: Option<Override>,
    held: Option<f64>,
    drivers: Vec<Driver>,
}
impl Field {
    fn value(&self, ticks: f64) -> Option<(f64, AutomationState)> {
        let driver = self
            .drivers
            .iter()
            .rev()
            .find(|d| d.launch.0 as f64 <= ticks);
        if let Some(overridden) = &self.overridden
            && driver.is_none_or(|d| overridden.voices.contains(&d.voice))
        {
            return Some((overridden.value, overridden.state));
        }
        match self
            .drivers
            .iter()
            .rev()
            .find(|d| d.launch.0 as f64 <= ticks)
        {
            Some(d) => Some((
                d.value(ticks),
                if d.active(ticks) {
                    AutomationState::Following
                } else {
                    AutomationState::Held
                },
            )),
            None => self.held.map(|v| (v, AutomationState::Held)),
        }
    }
}

/// A parameter with driven fields (or one an offset moves), indexed when its state is built so
/// frames needn't search.
#[derive(Clone)]
struct Driven {
    fields: Vec<FieldRef>,
    /// Complete base values and conversion metadata for this state's definition.
    template: Arc<SendTemplate>,
    base: Arc<[f64]>,
    positions: Arc<[Position]>,
}

/// One argument of an indexed parameter, in the parameter's order.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Position {
    pub key: FieldRef,
    /// Whether an envelope, a held value or an override sets it in this state.
    pub driven: bool,
    /// Its number in the write log, where a setter line may write it.
    target: Option<u32>,
}

/// What sets each argument of one parameter at one musical instant, before modulation.
pub(super) struct Setters<'a> {
    pub template: &'a SendTemplate,
    pub positions: &'a [Position],
    /// Whether any argument is driven; with none, the stored values stand and nothing is sampled.
    pub driven: bool,
}

/// The stored value of an argument where `sample` sends nothing because no state reaches back to
/// the instant or nothing indexes the parameter: the stage then sends the stored value, through
/// the flow with no offset.
pub(super) struct Stored {
    pub value: f64,
    pub spec: ParameterSpec,
    pub enumerated: bool,
}

#[derive(Clone)]
struct State {
    project: Arc<Project>,
    at: Instant,
    clock: InternalClock,
    fields: HashMap<FieldRef, Arc<Field>>,
    parameters: HashMap<ParameterRef, Arc<Driven>>,
    /// The Device On parameters among `parameters` (`DEVICE_ON`), found by device without
    /// building a key: almost always none or a few.
    switches: Arc<[ParameterRef]>,
    /// The first write in the log this state doesn't hold.
    folded: u64,
}
impl State {
    fn held_value(&self, field: &FieldRef, at: Instant) -> Option<f64> {
        let ticks = self.clock.fractional_ticks_at(at)?;
        let field = self.fields.get(field)?;
        if let Some((value, state)) = field.value(ticks)
            && field.overridden.is_some()
            && state != AutomationState::Following
        {
            return Some(value);
        }
        field
            .drivers
            .iter()
            .rev()
            .find(|driver| driver.launch.0 as f64 <= ticks)
            .map(|driver| driver.outgoing_value(ticks))
            .or(field.held)
    }
    fn value(&self, field: &FieldRef, at: Instant) -> Option<(f64, AutomationState)> {
        self.fields
            .get(field)?
            .value(self.clock.fractional_ticks_at(at)?)
    }
}

/// One envelope lane of a voice, as a sync turns it into a driver.
#[derive(Clone, Debug, PartialEq)]
struct Source {
    voice: u64,
    track: TrackId,
    slot: usize,
    lane: usize,
    launch: BeatTime,
    origin: BeatTime,
    continuation: Option<super::timeline::Continuation>,
    end: Option<BeatTime>,
}

impl Source {
    /// Whether this driver can still change a value at `ticks`; once its end has passed it only
    /// holds its end value, which a rebuilt state would carry as the same held value.
    fn live(&self, ticks: f64) -> bool {
        self.end.is_none_or(|end| end.0 as f64 > ticks)
    }
}

/// Every envelope lane the planner's voices drive, in voice order.
fn sources(planner: &Planner) -> Vec<Source> {
    let project = &planner.project;
    let mut sources = Vec::new();
    for voice in &planner.voices {
        let Some(clip) = project.clip(voice.track, voice.slot) else {
            continue;
        };
        for (lane, envelope) in clip.lanes.iter().enumerate() {
            if let Some(envelope) = envelope.envelope().filter(|e| !e.points.is_empty()) {
                let timeline = voice.envelope_timeline(clip, envelope);
                let end = timeline
                    .end()
                    .into_iter()
                    .chain(planner.stops.get(&voice.track).map(|stop| stop.beat))
                    .min();
                sources.push(Source {
                    voice: voice.id,
                    track: voice.track,
                    slot: voice.slot,
                    lane,
                    launch: voice.launch,
                    origin: voice.envelope_origin(envelope),
                    continuation: if envelope.region.is_some() {
                        voice.envelope_continuations.get(&envelope.target).copied()
                    } else {
                        voice.continuation
                    },
                    end,
                });
            }
        }
    }
    sources
}

#[derive(Clone, Default)]
pub(super) struct Automation {
    history: Vec<Arc<State>>,
    project: Option<Arc<Project>>,
    /// What the latest sync built its drivers from.
    sources: Vec<Source>,
    /// Recomputed on structural syncs; value edits cannot change output delays.
    history_delay: Duration,
    /// Parameters indexed whether or not anything drives them, because an offset may move them.
    also: Arc<[ParameterRef]>,
    /// What setter lines wrote, never an edit.
    log: Log,
}

impl Automation {
    /// Index these parameters at every sync from now on, driven or not.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "offset contributors arrive with the modulators")
    )]
    pub fn index_also(&mut self, parameters: Arc<[ParameterRef]>) {
        self.also = parameters;
    }

    pub fn anchor(&self) -> Option<Instant> {
        self.history.last().map(|s| s.at)
    }

    /// Whether a sync at `at` would change any value from `at` on, as far as voices go. A
    /// command changes the clock or the project and always syncs; a consumed scene follow action
    /// that changes the tempo or signature changes the clock too, and the worker syncs for it
    /// without asking here. Otherwise a consumed event can only add, end or remove voices. A
    /// voice whose end has passed holds its end value either way.
    pub fn changes(&self, planner: &Planner, clock: &InternalClock, at: Instant) -> bool {
        let (Some(project), Some(ticks)) = (&self.project, clock.fractional_ticks_at(at)) else {
            return true;
        };
        if !Arc::ptr_eq(project, &planner.project) {
            return true;
        }
        let live = |sources: &[Source]| -> Vec<Source> {
            sources.iter().filter(|s| s.live(ticks)).cloned().collect()
        };
        live(&self.sources) != live(&sources(planner))
    }
    /// Rebuild at a command or voice transition, never on a frame or spin iteration.
    pub fn sync(&mut self, planner: &Planner, clock: &InternalClock, at: Instant) {
        // After a stall that takes in a scene's tempo change, the clock has moved on to the change
        // while events from before it are still to be handled, and it places no instant before the
        // change. The last state's clock still has the change to come, so it places both sides:
        // keep it, or the next late event would find nothing to carry over.
        let before = self.history.last().map(|state| state.clock.clone());
        let clock = before
            .as_ref()
            .filter(|before| {
                clock.fractional_ticks_at(at).is_none() && before.fractional_ticks_at(at).is_some()
            })
            .unwrap_or(clock);
        // A command can overtake a late event: a hand's tempo change then leaves both clocks
        // starting after it. What the last state holds already takes in that time, so sync at its
        // instant: earlier, there would be nothing to carry over, and history would go back.
        let at = match self.history.last() {
            Some(last) if clock.fractional_ticks_at(at).is_none() => at.max(last.at),
            _ => at,
        };
        let project = &planner.project;
        // With the same project (most syncs: launches and lifecycle changes), nothing was edited,
        // no identity was removed and every parameter keeps its place.
        let unchanged = self
            .project
            .as_ref()
            .is_some_and(|previous| Arc::ptr_eq(previous, project));
        let mut fields = HashMap::new();
        let old = self.history.last().map(|state| self.folded(state, at));
        let folded = old.as_ref().map_or(self.write_mark(), |old| old.folded);
        if let Some(old) = &old {
            for key in old.fields.keys() {
                let Some(current) = project.field(key) else {
                    continue;
                };
                let edited = !unchanged
                    && self
                        .project
                        .as_ref()
                        .and_then(|p| p.field(key))
                        .is_some_and(|previous| previous.value != current.value);
                let held = if edited && old.fields[key].overridden.is_none() {
                    None
                } else {
                    old.held_value(key, at).map(|v| {
                        current
                            .spec
                            .check(v.clamp(current.spec.min, current.spec.max))
                            .unwrap_or(current.value)
                    })
                };
                if held.is_some() {
                    fields.insert(
                        key.clone(),
                        Arc::new(Field {
                            held,
                            overridden: old
                                .value(key, at)
                                .filter(|(_, state)| *state != AutomationState::Following)
                                .and_then(|_| old.fields.get(key)?.overridden.clone())
                                .map(|mut overridden| {
                                    overridden.value = held.unwrap_or(current.value);
                                    overridden
                                }),
                            drivers: vec![],
                        }),
                    );
                }
            }
        }
        marks::mark("sync.carried");
        let sources = sources(planner);
        for source in &sources {
            let Some(envelope) = project
                .clip(source.track, source.slot)
                .and_then(|clip| clip.lanes[source.lane].envelope())
            else {
                continue;
            };
            let Some(axis) = project
                .track(source.track)
                .and_then(|t| t.argument_axis(&project.definitions, &envelope.target))
            else {
                continue;
            };
            Arc::make_mut(fields.entry(envelope.target.on(source.track)).or_default())
                .drivers
                .push(Driver {
                    voice: source.voice,
                    project: Arc::clone(project),
                    track: project
                        .tracks
                        .iter()
                        .position(|t| t.id == source.track)
                        .expect("source track"),
                    slot: source.slot,
                    lane: source.lane,
                    launch: source.launch,
                    origin: source.origin,
                    continuation: source.continuation,
                    end: source.end,
                    axis,
                    changes: wake::changing_segments(&envelope.points),
                });
        }
        // A launch with no quantisation starts on the tick at or just before the command's
        // instant, so the state that holds its drivers starts on that tick: else the launch's
        // exact jump, due on its launch beat, reads a state from before the launch, finds no
        // driver, and a value equal to the last one sent never goes (found 2026-12-15). Only a
        // voice this sync adds can move it, by less than a tick; a state an earlier command
        // left inside that tick gives way to this one, which holds its project too.
        let at = sources
            .iter()
            .filter(|source| !self.sources.iter().any(|old| old.voice == source.voice))
            .filter_map(|source| clock.instant_at(source.launch))
            .filter(|&start| start < at)
            .fold(at, Instant::min);
        self.sources = sources;
        for field in fields.values_mut() {
            Arc::make_mut(field).drivers.sort_by_key(|d| d.launch);
        }
        marks::mark("sync.drivers");
        // A changed definition must also invalidate past histories for removed identities.
        for state in self.history.iter_mut().filter(|_| !unchanged) {
            if state.fields.keys().any(|key| project.field(key).is_none()) {
                Arc::make_mut(state)
                    .fields
                    .retain(|key, _| project.field(key).is_some());
            }
        }
        marks::mark("sync.pruned");
        self.project = Some(Arc::clone(project));
        // Commands retain their arrival time while due packets go first. A command can
        // therefore supersede a state published a little later during that drain.
        let keep = self.history.partition_point(|state| state.at < at);
        self.history.truncate(keep);
        let targets: Option<HashMap<&FieldRef, u32>> =
            (!self.log.targets().is_empty()).then(|| self.log.targets().iter().zip(0..).collect());
        let mut parameters: HashMap<ParameterRef, Arc<Driven>> = HashMap::new();
        let index = |target: &ParameterRef| {
            let parameter = project.parameter(target)?;
            Some(Arc::new(Driven {
                fields: Vec::new(),
                template: Arc::new(SendTemplate::new(&parameter)),
                base: parameter.fields.iter().map(|f| f.value).collect(),
                positions: parameter
                    .fields
                    .iter()
                    .map(|f| {
                        let key = FieldRef {
                            parameter: target.clone(),
                            field: f.key.clone().into_owned(),
                        };
                        Position {
                            driven: fields.contains_key(&key),
                            target: targets.as_ref().and_then(|t| t.get(&key).copied()),
                            key,
                        }
                    })
                    .collect(),
            }))
        };
        for key in fields.keys() {
            Arc::make_mut(
                parameters
                    .entry(key.parameter.clone())
                    .or_insert_with(|| index(&key.parameter).expect("indexed parameter")),
            )
            .fields
            .push(key.clone());
        }
        let written = self.log.targets().iter().map(|field| &field.parameter);
        for target in self.also.iter().chain(written) {
            if !parameters.contains_key(target)
                && let Some(driven) = index(target)
            {
                parameters.insert(target.clone(), driven);
            }
        }
        let switches = parameters
            .keys()
            .filter(|parameter| parameter.key.0 == DEVICE_ON)
            .cloned()
            .collect();
        self.history.push(Arc::new(State {
            project: Arc::clone(project),
            at,
            clock: clock.clone(),
            fields,
            parameters,
            switches,
            folded,
        }));
        self.restate();
        let largest = project
            .tracks
            .iter()
            .flat_map(|t| {
                project
                    .routed_outputs(t.id)
                    .map(move |o| project.send_delay_ms(t.id, o.id))
            })
            .fold(0.0, f64::max);
        self.history_delay = Duration::from_secs_f64(largest / 1000.0);
        self.prune(at);
    }

    fn prune(&mut self, at: Instant) {
        let oldest = at.checked_sub(self.history_delay).unwrap_or(at);
        let keep = self
            .history
            .partition_point(|s| s.at <= oldest)
            .saturating_sub(1);
        self.history.drain(..keep);
        if let Some(oldest) = self.history.first() {
            self.log.forget_before(oldest.folded);
        }
    }

    /// A value-only command retains every prepared driver, clock and conversion template.
    /// Histories share unchanged fields/parameters; only the named bases and overrides detach.
    pub fn update_parameters(&mut self, project: &Arc<Project>, at: Instant, manual: &[FieldRef]) {
        self.project = Some(Arc::clone(project));
        let Some(previous) = self.history.last() else {
            return;
        };
        let mut state = Arc::unwrap_or_clone(self.folded(previous, at));
        state.at = at;
        state.project = Arc::clone(project);
        for key in manual {
            if let Some(indexed) = state.parameters.get_mut(&key.parameter)
                && let Some(parameter) = project.parameter(&key.parameter)
                && let Some(position) = parameter.fields.iter().position(|f| *f.key == key.field)
            {
                Arc::make_mut(&mut Arc::make_mut(indexed).base)[position] =
                    parameter.fields[position].value;
            }
        }
        let keep = self.history.partition_point(|s| s.at < at);
        self.history.truncate(keep);
        self.history.push(Arc::new(state));
        self.control(at, manual, None);
        self.restate();
        self.prune(at);
    }

    /// Explicit identities preserve manual resets whose stored base did not change.
    pub fn control(
        &mut self,
        at: Instant,
        manual: &[FieldRef],
        reenable: Option<&Option<FieldRef>>,
    ) {
        let Some(state) = self.history.last_mut() else {
            return;
        };
        let state = Arc::make_mut(state);
        let Some(ticks) = state.clock.fractional_ticks_at(at) else {
            return;
        };
        for key in manual {
            let Some(field) = state.fields.get_mut(key) else {
                continue;
            };
            let field = Arc::make_mut(field);
            let Some(base) = state.project.field(key) else {
                continue;
            };
            match field.value(ticks) {
                Some((
                    _,
                    AutomationState::Following
                    | AutomationState::Overridden
                    | AutomationState::Written,
                )) => {
                    field.overridden = Some(Override {
                        value: base.value,
                        state: AutomationState::Overridden,
                        voices: field
                            .drivers
                            .iter()
                            .filter(|d| d.launch.0 as f64 <= ticks)
                            .map(|d| d.voice)
                            .collect(),
                    });
                }
                Some((_, AutomationState::Held)) => {
                    field.held = Some(base.value);
                    field.overridden = Some(Override {
                        value: base.value,
                        state: AutomationState::Held,
                        voices: field
                            .drivers
                            .iter()
                            .filter(|d| d.launch.0 as f64 <= ticks)
                            .map(|d| d.voice)
                            .collect(),
                    });
                }
                _ => {}
            }
        }
        if let Some(only) = reenable {
            for (key, field) in &mut state.fields {
                if only.as_ref().is_none_or(|only| only == key)
                    && field
                        .overridden
                        .as_ref()
                        .is_some_and(|o| o.state.overridden())
                {
                    Arc::make_mut(field).overridden = None;
                }
            }
        }
    }

    fn state(&self, at: Instant) -> Option<&State> {
        let index = self
            .history
            .partition_point(|s| s.at <= at)
            .checked_sub(1)?;
        Some(&self.history[index])
    }
    pub fn values(&self, at: Instant) -> Vec<AutomationValue> {
        let Some(state) = self.state(at) else {
            return vec![];
        };
        // A write to a control no state drives stands in the log alone.
        let written = self.log.written_targets().iter().filter(|field| {
            !state.fields.contains_key(field)
                && self.log.newest_of(field, state.folded, at).is_some()
        });
        state
            .fields
            .keys()
            .chain(written)
            .filter_map(|field| {
                let (value, status) = self.standing(state, field, at)?;
                Some(AutomationValue {
                    field: field.clone(),
                    value,
                    state: status,
                })
            })
            .collect()
    }

    pub fn follows(&self, field: &FieldRef, at: Instant, delay_ms: f64) -> bool {
        let Some(musical) = delay::shift(at, -delay_ms) else {
            return false;
        };
        let Some(state) = self.state(musical) else {
            return false;
        };
        self.standing(state, field, musical)
            .is_some_and(|(_, status)| !status.overridden())
    }

    /// What sets `field` at `at`, in `state`, the state in force then: the newest write, unless
    /// an envelope launched after it, else what the state holds.
    fn standing(
        &self,
        state: &State,
        field: &FieldRef,
        at: Instant,
    ) -> Option<(f64, AutomationState)> {
        // A set nothing writes to pays for no log: the state alone answers.
        if self.log.is_empty() {
            return state.value(field, at);
        }
        let ticks = state.clock.fractional_ticks_at(at)?;
        let write = self.log.newest_of(field, state.folded, at);
        Field::standing(state.fields.get(field).map(|f| &**f), write, ticks)
    }

    /// What sets each of `target`'s arguments at the musical instant `musical`: the newest write
    /// since the state in force, unless an envelope launched after it; else the override, else
    /// the envelope, else the held value (each checked against its spec), else the stored
    /// base. Fills `values`; None where nothing indexes `target` or a value fails its spec.
    pub fn setters<'a>(
        &'a self,
        target: &ParameterRef,
        musical: Instant,
        values: &mut [f64; FieldDef::MAX_ARGUMENTS],
    ) -> Option<Setters<'a>> {
        let state = self.state(musical)?;
        let indexed = state.parameters.get(target)?;
        let mut driven = false;
        let logged = !self.log.is_empty();
        for (i, base) in indexed.base.iter().enumerate() {
            values[i] = *base;
            let position = &indexed.positions[i];
            let write = position
                .target
                .filter(|_| logged)
                .and_then(|target| self.log.newest(target, state.folded, musical));
            let set = match write {
                Some(write) => Field::standing(
                    state.fields.get(&position.key).map(|f| &**f),
                    Some(write),
                    state.clock.fractional_ticks_at(musical)?,
                ),
                None if position.driven => state.value(&position.key, musical),
                None => None,
            };
            if let Some((value, _)) = set {
                values[i] = indexed.template.checked(i, value)?;
                driven = true;
            }
        }
        Some(Setters {
            template: &indexed.template,
            positions: &indexed.positions,
            driven,
        })
    }

    /// Whether Device On of `device` on `track` stands on at the musical instant `musical`: what
    /// sets it there where a state indexes it (the override, else the envelope, else the held
    /// value), else the stored switch of the project in force then. None where nothing knows the
    /// device. Allocates nothing.
    pub fn device_on(&self, track: TrackId, device: DeviceId, musical: Instant) -> Option<bool> {
        let state = self.state(musical);
        if let Some(parameter) = state.and_then(|state| {
            state
                .switches
                .iter()
                .find(|p| p.track == track && p.device == DeviceRef::Chain(device))
        }) {
            let mut values = [0.0; FieldDef::MAX_ARGUMENTS];
            if self.setters(parameter, musical, &mut values).is_some() {
                return Some(values[0] >= 0.5);
            }
        }
        let project = state.map(|s| &s.project).or(self.project.as_ref())?;
        Some(project.track(track)?.device(device)?.active)
    }

    /// `field`'s stored value at the musical instant `musical` where `setters` has no state or no
    /// index for its parameter: from the state in force, or the latest project where no state
    /// reaches back that far. None where the parameter is indexed there (so `setters` returned
    /// None because a value failed its spec) or the argument doesn't exist.
    pub fn stored(&self, field: &FieldRef, musical: Instant) -> Option<Stored> {
        let project = self.stored_in(field, musical)?;
        let stored = project.field(field)?;
        Some(Stored {
            value: stored.value,
            enumerated: stored.conversion().control == crate::model::Control::Enum,
            spec: stored.spec.into_owned(),
        })
    }

    /// The project `stored` reads `field`'s stored value from at `musical`, without reading it
    /// (which allocates): None where the parameter is indexed there. A reader that remembers the
    /// value it read from this project need not read it again.
    pub fn stored_in(&self, field: &FieldRef, musical: Instant) -> Option<&Arc<Project>> {
        self.stored_project(&field.parameter, musical)
    }

    /// `stored_in` for every argument of `parameter`.
    pub fn stored_project(
        &self,
        parameter: &ParameterRef,
        musical: Instant,
    ) -> Option<&Arc<Project>> {
        let state = self.state(musical);
        if state.is_some_and(|state| state.parameters.contains_key(parameter)) {
            return None;
        }
        state.map(|s| &s.project).or(self.project.as_ref())
    }

    /// The first instant the retained history covers.
    #[cfg(test)]
    pub fn retained_from(&self) -> Option<Instant> {
        self.history.first().map(|s| s.at)
    }

    /// One complete message, through the same conversion boundary as manual parameter sends.
    pub fn sample(&self, target: &ParameterRef, at: Instant, delay_ms: f64) -> Option<SendValues> {
        let musical = delay::shift(at, -delay_ms)?;
        let mut values = [0.0; FieldDef::MAX_ARGUMENTS];
        let setters = self.setters(target, musical, &mut values)?;
        if !setters.driven {
            return None;
        }
        setters.template.sample(
            values[..setters.positions.len()].iter().copied(),
            std::iter::repeat(0.0),
        )
    }
}

#[cfg(test)]
mod cost_tests;
#[cfg(test)]
mod tests;
mod wake;
mod writes;
#[cfg(test)]
mod writes_tests;
use writes::Log;
