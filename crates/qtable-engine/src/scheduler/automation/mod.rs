//! Runtime-only envelope values. Each lifecycle change retains its old clock and drivers
//! until every positive output delay has passed it. Frames never edit the project.
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::changed::Changed;
use super::modulation::Modulators;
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
    /// While something overrides the control, where its clip's envelope has gone on to, if it plays.
    pub clip: Option<f64>,
}

/// One envelope lane as a playing voice reads it, shared by the arguments it drives.
struct LaneDriver {
    voice: u64,
    project: Arc<Project>,
    track: usize,
    slot: usize,
    lane: usize,
    launch: BeatTime,
    origin: super::timeline::Origin,
    continuation: Option<super::timeline::Continuation>,
    end: Option<BeatTime>,
    /// The lane's points made ready to read, once per state rebuild.
    reader: LaneReader,
    /// The point pairs each argument moves between, indexed once per state rebuild.
    changes: Vec<Box<[usize]>>,
    /// Whether each argument jumps where a loop goes back: it reads differently at its two markers.
    wraps: [bool; MAX_LANE_NUMBERS],
}

/// An argument's hold on the lane that drives it: a lane of several numbers drives an argument
/// with each. Histories share the lane.
#[derive(Clone)]
struct Driver {
    lane: Arc<LaneDriver>,
    /// The argument's place among those the lane drives.
    number: usize,
}

impl std::ops::Deref for Driver {
    type Target = LaneDriver;
    fn deref(&self) -> &LaneDriver {
        &self.lane
    }
}

/// The lane last read at one instant and what it sent, so that the next argument it drives takes
/// its value without reading it again.
type LastRead<'a> = Option<(&'a LaneDriver, [f64; MAX_LANE_NUMBERS])>;

impl LaneDriver {
    /// As it was when the driver was built. A state that keeps the driver has seen that the lane, the
    /// region and the argument are the same since; what else the clip holds may not be.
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
    /// What each argument is sent at the content position `position`.
    fn read(&self, position: f64) -> [f64; MAX_LANE_NUMBERS] {
        #[cfg(test)]
        LANE_READS.with(|reads| reads.set(reads.get() + 1));
        self.reader
            .sent(&self.envelope().points, position)
            .expect("nonempty envelope")
    }
    fn active(&self, ticks: f64) -> bool {
        ticks >= self.launch.0 as f64 && self.end.is_none_or(|end| ticks < end.0 as f64)
    }
}

#[cfg(test)]
thread_local! {
    static LANE_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Driver {
    fn axis(&self) -> Axis {
        self.reader.held()[self.number].axis
    }
    /// The argument's number at `ticks`, from `last` where that holds this lane then.
    fn value<'a>(&'a self, ticks: f64, last: &mut LastRead<'a>) -> f64 {
        let lane = &*self.lane;
        let values = match last {
            Some((read, values)) if std::ptr::eq(*read, lane) => *values,
            _ => lane.read(lane.position(ticks)),
        };
        *last = Some((lane, values));
        values[self.number]
    }
    fn outgoing_value(&self, ticks: f64) -> f64 {
        self.read(self.timeline().outgoing_position(ticks))[self.number]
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
    /// The clips' scripts that set it; none on most.
    scripts: Vec<Scripted>,
}
impl Field {
    fn value(&self, ticks: f64) -> Option<(f64, AutomationState)> {
        self.value_after(ticks, &mut None)
    }
    /// `value`, where `last` is the lane another argument read at `ticks`.
    fn value_after<'a>(
        &'a self,
        ticks: f64,
        last: &mut LastRead<'a>,
    ) -> Option<(f64, AutomationState)> {
        if !self.scripts.is_empty() {
            return self.standing_scripted(None, |_| None, ticks, last);
        }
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
        match driver {
            Some(d) => Some((
                d.value(ticks, last),
                if d.active(ticks) {
                    AutomationState::Following
                } else {
                    AutomationState::Held
                },
            )),
            None => self.held.map(|v| (v, AutomationState::Held)),
        }
    }

    /// Whether a hand's own value is what stands at `ticks`, with a clip playing under it or not.
    fn by_hand(&self, ticks: f64) -> bool {
        let voice = self.owned_by(ticks);
        self.overridden.as_ref().is_some_and(|by| {
            by.state != AutomationState::Written
                && voice.is_none_or(|voice| by.voices.contains(&voice))
        })
    }
}

/// A parameter with driven fields (or one a modulator moves), indexed when its state is built so
/// frames needn't search.
#[derive(Clone)]
struct Driven {
    fields: Vec<FieldRef>,
    /// Complete base values and conversion metadata for this state's definition.
    template: Arc<SendTemplate>,
    base: Arc<[f64]>,
    positions: Arc<[Position]>,
    /// The two ends of each span among the arguments, which go out in order; almost always none.
    spans: Arc<[[usize; 2]]>,
    /// The modulators' rows on its arguments; none on most.
    rows: Box<[offsets::Row]>,
    /// Whether the last row on it has just gone, so that what sets it is said again (`LetGo`).
    let_go: bool,
}

/// One argument of an indexed parameter, in the parameter's order.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Position {
    pub key: FieldRef,
    /// Whether an envelope, a held value or an override sets it in this state.
    pub driven: bool,
    /// Whether a modulator moves it.
    pub moved: bool,
    /// Whether a clip's script sets it.
    scripted: bool,
    /// Its number in the write log, where a setter line may write it.
    target: Option<u32>,
}

/// What sets each argument of one parameter at one musical instant, before modulation.
pub(super) struct Setters<'a> {
    pub template: &'a SendTemplate,
    pub positions: &'a [Position],
    /// Whether any argument is driven; with none, and none moved, the stored values stand and
    /// nothing is sampled.
    pub driven: bool,
    state: &'a State,
    indexed: &'a Driven,
}

impl Setters<'_> {
    /// Whether anything but the stored values stands here.
    fn sampled(&self) -> bool {
        self.driven || !self.indexed.rows.is_empty() || self.indexed.let_go
    }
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
    /// Shared by the states of syncs that found nothing of theirs changed (`Automation::keeps`).
    fields: Arc<HashMap<FieldRef, Arc<Field>>>,
    /// Shared as `fields` is.
    parameters: Arc<HashMap<ParameterRef, Arc<Driven>>>,
    /// The Device On parameters among `parameters` (`DEVICE_ON`), found by device without
    /// building a key: almost always none or a few.
    switches: Arc<[ParameterRef]>,
    /// The parameters among `parameters` with a span: almost always none or a few.
    spanned: Arc<[ParameterRef]>,
    /// The first write in the log this state doesn't hold.
    folded: u64,
    /// What the numbers in `parameters` mean in the log (`Position::target`).
    targets: Arc<[FieldRef]>,
    /// The modulators the rows of `parameters` belong to.
    contributors: Arc<[Arc<dyn Offset>]>,
    /// What each of them reads, from `parameters`.
    inputs: offsets::Inputs,
    /// The launches they count from.
    launches: Arc<offsets::Launches>,
    /// Where each that counts seconds has got to.
    runs: Arc<[Option<offsets::Run>]>,
    /// While the transport is stopped, where each one's wave stood when it stopped.
    waves: Arc<[Option<f64>]>,
    /// When the transport last started, while it runs.
    played: Option<Instant>,
    /// What `contributors` move.
    moved: Arc<offsets::Moved>,
    /// What modulators moved until a moment ago and move no longer.
    let_go: Box<[offsets::LetGo]>,
}
impl State {
    fn held_value(&self, field: &FieldRef, at: Instant) -> Option<f64> {
        let ticks = self.clock.fractional_ticks_at(at)?;
        let field = self.fields.get(field)?;
        if !field.scripts.is_empty() && field.untouched() {
            return None;
        }
        if !field.scripts.is_empty() && !field.in_a_lane(ticks) {
            return field.value(ticks).map(|(value, _)| value);
        }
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
        self.value_after(field, at, &mut None)
    }
    /// `value`, where `last` is the lane another argument read at `at`.
    fn value_after<'a>(
        &'a self,
        field: &FieldRef,
        at: Instant,
        last: &mut LastRead<'a>,
    ) -> Option<(f64, AutomationState)> {
        self.fields
            .get(field)?
            .value_after(self.clock.fractional_ticks_at(at)?, last)
    }
    /// What the envelope playing on `field` says at `at`, whatever overrides it.
    fn playing(&self, field: &FieldRef, at: Instant) -> Option<f64> {
        let ticks = self.clock.fractional_ticks_at(at)?;
        let drivers = &self.fields.get(field)?.drivers;
        let driver = drivers.iter().rev().find(|d| d.launch.0 as f64 <= ticks)?;
        driver.active(ticks).then(|| driver.value(ticks, &mut None))
    }
}

/// The lists of values of the path variable `field` moves, in `before` and in `after`, where they
/// differ. None for any other argument.
fn changed_lists<'a>(
    before: &'a Project,
    after: &'a Project,
    field: &FieldRef,
) -> Option<(&'a VariableValues, &'a VariableValues)> {
    let ParameterRef { track, device, key } = &field.parameter;
    let was = before.path_values(*track, *device, key, &field.field)?;
    let now = after.path_values(*track, *device, key, &field.field)?;
    (was != now).then_some((was, now))
}

/// One envelope lane of a voice, as a sync turns it into a driver.
#[derive(Clone, Debug, PartialEq)]
struct Source {
    voice: u64,
    track: TrackId,
    slot: usize,
    lane: usize,
    launch: BeatTime,
    origin: super::timeline::Origin,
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
    /// What it gave the scripts to set.
    sets: Vec<scripted::Sets>,
    /// Recomputed on structural syncs; value edits cannot change output delays.
    history_delay: Duration,
    /// The modulators as the latest sync found them.
    modulators: Modulators,
    /// What setter lines wrote, never an edit.
    log: Log,
    /// How many syncs kept what the one before built.
    #[cfg(test)]
    pub kept: usize,
}

impl Automation {
    pub fn anchor(&self) -> Option<Instant> {
        self.history.last().map(|s| s.at)
    }

    /// Whether a sync at `at` would change any value from `at` on, as far as voices go. A
    /// command changes the clock or the project and always syncs; a consumed scene follow action
    /// that changes the tempo or signature changes the clock too, and the worker syncs for it
    /// without asking here. Otherwise a consumed event can only add, end or remove voices. A
    /// voice whose end has passed holds its end value either way. A launch counts for the modulators of its
    /// track that start again there, whether its clip has a lane or not.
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
        let live_sets = |sets: &[scripted::Sets]| -> Vec<scripted::Sets> {
            sets.iter().filter(|s| s.live(ticks)).cloned().collect()
        };
        let last = self.history.last();
        live(&self.sources) != live(&sources(planner))
            || live_sets(&self.sets) != live_sets(&scripted::sets(planner))
            || last.is_some_and(|state| state.launches.changed(planner, ticks, at))
    }
    /// Take up what a command or a voice transition changed, never on a frame or spin iteration.
    /// Returns whether it changed nothing here (`keeps`): then every value from `at` on is what it was
    /// going to be, and a sample taken before stands.
    pub fn sync(&mut self, planner: &Planner, clock: &InternalClock, at: Instant) -> bool {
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
        let changed = match &self.project {
            Some(previous) if !unchanged => Changed::between(previous, project),
            _ => Changed::default(),
        };
        let old = self.history.last().map(|state| self.folded(state, at));
        let folded = old.as_ref().map_or(self.write_mark(), |old| old.folded);
        if !unchanged {
            self.modulators.take(project);
        }
        let played = clock.is_playing().then(|| {
            // The clock forgets where beat 0 was once its tempo changes.
            let before = old.as_ref().and_then(|old| old.played);
            clock.instant_at(BeatTime::ZERO).or(before).unwrap_or(at)
        });
        // What `launches` rests on: a run of the transport begins only after a stop that was synced.
        debug_assert!(
            played.is_none()
                || (old.as_ref()).is_none_or(|old| old.played == played || old.launches.is_empty()),
            "a Play found launches of the run before it"
        );
        let launches = Self::launches(self.modulators.all(), planner, clock, old.as_deref(), at);
        let (sources, sets) = (sources(planner), scripted::sets(planner));
        let kept = old.as_ref().filter(|old| {
            self.sets == sets
                && self.keeps(old, project, clock, &sources, &changed)
                && old.played == played
                && !old.launches.differ(&launches, clock, at)
        });
        let keeps = kept.is_some();
        let state = match kept {
            Some(old) => State {
                project: Arc::clone(project),
                at,
                ..(**old).clone()
            },
            None => State {
                folded,
                runs: Self::runs(self.modulators.all(), project, old.as_deref(), played, at),
                launches: Arc::new(launches),
                played,
                ..self.built(
                    project,
                    clock,
                    at,
                    old.as_deref(),
                    (&sources, &sets),
                    unchanged,
                )
            },
        };
        let at = state.at;
        (self.sources, self.sets) = (sources, sets);
        #[cfg(test)]
        {
            self.kept += usize::from(keeps);
        }
        marks::mark("sync.built");
        // A changed definition must also invalidate past histories for removed identities. Each was
        // there at the last sync, so only a device that changed since can have lost one.
        for state in self.history.iter_mut().filter(|_| !changed.no_device()) {
            let gone =
                |key: &FieldRef| changed.parameter(&key.parameter) && project.field(key).is_none();
            if state.fields.keys().any(gone) {
                let state = Arc::make_mut(state);
                Arc::make_mut(&mut state.fields).retain(|key, _| !gone(key));
            }
        }
        marks::mark("sync.pruned");
        self.project = Some(Arc::clone(project));
        // Commands retain their arrival time while due packets go first. A command can
        // therefore supersede a state published a little later during that drain.
        let keep = self.history.partition_point(|state| state.at < at);
        self.history.truncate(keep);
        self.history.push(Arc::new(state));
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
        keeps
    }

    /// Whether what `old` holds, the last state with the writes since folded in, is what `built` would
    /// give for this sync, so that a state can share it. Each thing `built` reads is compared, and
    /// where one may differ the answer is no:
    ///
    /// - the clock, which places the envelopes and what they hold;
    /// - the voices' lanes (`sources`), with what each says and the region it loops;
    /// - the devices of everything indexed, all the lanes drive among it, and of every modulator's row,
    ///   whose argument may be new: with the same devices, every argument has its place, its range and
    ///   its stored value still;
    /// - the modulators and the setter lines' targets, which the index names by number. All that a modulator
    ///   reads is indexed as well, so its device is among those above.
    ///
    /// The launches the modulators count from, and the start of the transport's run, are compared beside this.
    ///
    /// What a modulator has just let go of is sampled for a time and then dropped, so that is built.
    fn keeps(
        &self,
        old: &State,
        project: &Project,
        clock: &InternalClock,
        sources: &[Source],
        changed: &Changed,
    ) -> bool {
        if old.clock != *clock
            || !old.let_go.is_empty()
            || !Arc::ptr_eq(&old.contributors, self.modulators.all())
            || !Arc::ptr_eq(&old.targets, self.log.shared_targets())
            || self.sources != sources
        {
            return false;
        }
        let Some(before) = &self.project else {
            return false;
        };
        let same_lane = |source: &Source| {
            let was = before.clip(source.track, source.slot);
            let is = project.clip(source.track, source.slot);
            was.zip(is).is_some_and(|(was, is)| {
                was.region() == is.region()
                    && was.lanes.get(source.lane) == is.lanes.get(source.lane)
            })
        };
        if !(sources.iter().filter(|s| changed.track(s.track))).all(same_lane) {
            return false;
        }
        if changed.no_device() {
            return true;
        }
        let mut rows = self
            .modulators
            .all()
            .iter()
            .flat_map(|offset| offset.rows());
        !old.parameters.keys().any(|key| changed.parameter(key))
            && !rows.any(|row| changed.parameter(&row.parameter))
    }

    /// The state of a sync at `at`, built anew: what the envelopes and the hands leave from `old`, a
    /// driver for each of `sources`, a hold for each script in `sets`, and an index of all they and the modulators move. It starts at
    /// `State::at`, a little before `at` where a launch does.
    fn built(
        &self,
        project: &Arc<Project>,
        clock: &InternalClock,
        at: Instant,
        old: Option<&State>,
        (sources, sets): (&[Source], &[scripted::Sets]),
        unchanged: bool,
    ) -> State {
        let mut fields: HashMap<FieldRef, Arc<Field>> = HashMap::new();
        if let Some(old) = old {
            for key in old.fields.keys() {
                let Some(current) = project.field(key) else {
                    continue;
                };
                let previous = self.project.as_ref().filter(|_| !unchanged);
                let stored = previous.and_then(|p| p.field(key)).map(|f| f.value);
                // The number of a path variable means another value once its list changes: what
                // stands follows the value, and a stored number that moved with it is no edit.
                let lists = previous.and_then(|previous| changed_lists(previous, project, key));
                let edited = lists.is_none() && stored.is_some_and(|was| was != current.value);
                let held = if edited && old.fields[key].overridden.is_none() {
                    None
                } else {
                    old.held_value(key, at).map(|v| {
                        let v = match lists {
                            // On the stored value, which an undo may have put back by itself.
                            Some((was, now))
                                if stored == Some(v) && now.contains(&was.quantise(v)) =>
                            {
                                current.value
                            }
                            Some((was, now)) => was.followed(v, now),
                            None => v,
                        };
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
                            scripts: vec![],
                        }),
                    );
                }
            }
        }
        marks::mark("sync.carried");
        for source in sources {
            let Some(envelope) = project
                .clip(source.track, source.slot)
                .and_then(|clip| clip.lanes[source.lane].envelope())
            else {
                continue;
            };
            let Some(numbers) = project
                .track(source.track)
                .and_then(|t| t.lane_numbers(&project.definitions, &envelope.target).ok())
            else {
                continue;
            };
            let reader = numbers.reader(&envelope.points);
            let region = envelope.region.unwrap_or_else(|| {
                let clip = project.clip(source.track, source.slot);
                clip.expect("found above").region()
            });
            let lane = Arc::new(LaneDriver {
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
                changes: wake::changing_segments(&reader, &envelope.points),
                wraps: wake::wraps(&reader, &envelope.points, region.normalised()),
                reader,
            });
            for (number, argument) in numbers.arguments.into_iter().enumerate() {
                let field = FieldRef {
                    parameter: ParameterRef {
                        track: source.track,
                        device: argument.device,
                        key: argument.parameter,
                    },
                    field: argument.field,
                };
                Arc::make_mut(fields.entry(field).or_default())
                    .drivers
                    .push(Driver {
                        lane: Arc::clone(&lane),
                        number,
                    });
            }
        }
        // A launch with no quantisation starts on the tick at or just before the command's
        // instant, so the state that holds its drivers starts on that tick: else the launch's
        // exact jump, due on its launch beat, reads a state from before the launch, finds no
        // driver, and a value equal to the last one sent never goes (found 2026-12-15). Only a
        // voice this sync adds can move it, and only within its launch's tick: one that has played
        // for long is new here too when its clip gains its first envelope, and that edit starts
        // now. A state an earlier command left inside the tick gives way to this one, which holds
        // its project too.
        let tick = clock.beat_at(at);
        let at = sources
            .iter()
            .filter(|source| !self.sources.iter().any(|old| old.voice == source.voice))
            .filter(|source| tick == Some(source.launch))
            .filter_map(|source| clock.instant_at(source.launch))
            .filter(|&start| start < at)
            .fold(at, Instant::min);
        for field in fields.values_mut() {
            Arc::make_mut(field).drivers.sort_by_key(|d| d.launch);
        }
        let previous = self.project.as_ref().filter(|_| !unchanged);
        scripted::hold(&mut fields, sets, (previous, project), old);
        marks::mark("sync.drivers");
        let targets: Option<HashMap<&FieldRef, u32>> =
            (!self.log.targets().is_empty()).then(|| self.log.targets().iter().zip(0..).collect());
        let contributors = Arc::clone(self.modulators.all());
        let stopped = old.filter(|_| !clock.is_playing());
        let held = stopped.map_or_else(HashMap::new, |old| self.held_from(old, at));
        let waves =
            stopped.map_or_else(Arc::default, |old| self.waves_held(&contributors, old, at));
        let rows = offsets::Rows::of(&contributors, &held);
        let mut parameters: HashMap<ParameterRef, Arc<Driven>> = HashMap::new();
        let index = |target: &ParameterRef| {
            let parameter = project.parameter(target)?;
            let rows = rows.on(target, &parameter);
            Some(Arc::new(Driven {
                fields: Vec::new(),
                template: Arc::new(SendTemplate::new(&parameter)),
                base: parameter.fields.iter().map(|f| f.value).collect(),
                spans: parameter.spans.as_slice().into(),
                positions: parameter
                    .fields
                    .iter()
                    .enumerate()
                    .map(|(position, f)| {
                        let key = FieldRef {
                            parameter: target.clone(),
                            field: f.key.clone().into_owned(),
                        };
                        Position {
                            driven: fields.contains_key(&key),
                            moved: rows.iter().any(|row| row.moves(position)),
                            scripted: fields.get(&key).is_some_and(|f| !f.scripts.is_empty()),
                            target: targets.as_ref().and_then(|t| t.get(&key).copied()),
                            key,
                        }
                    })
                    .collect(),
                rows,
                let_go: false,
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
        for target in self.log.targets().iter().map(|field| &field.parameter) {
            if !parameters.contains_key(target)
                && let Some(driven) = index(target)
            {
                parameters.insert(target.clone(), driven);
            }
        }
        for target in rows.parameters() {
            // One whose every row is refused stands as if none were there.
            if !parameters.contains_key(target)
                && let Some(driven) = index(target).filter(|driven| !driven.rows.is_empty())
            {
                parameters.insert(target.clone(), driven);
            }
        }
        for target in contributors.iter().flat_map(|offset| offset.reads()) {
            if !parameters.contains_key(target)
                && let Some(driven) = index(target)
            {
                parameters.insert(target.clone(), driven);
            }
        }
        let let_go: Box<[_]> = (old.into_iter())
            .flat_map(|old| offsets::let_go(&old.moved, &old.let_go, at))
            .filter(|gone| {
                // Its row may have come back, and its device may be gone.
                let target = &gone.parameter;
                if !parameters.contains_key(target) {
                    parameters.extend(index(target).map(|driven| (target.clone(), driven)));
                }
                let Some(driven) = parameters.get_mut(target).filter(|d| d.rows.is_empty()) else {
                    return false;
                };
                Arc::make_mut(driven).let_go = true;
                true
            })
            .collect();
        let moved = rows.moved(&parameters, old.map(|old| &old.moved));
        let switches = parameters
            .keys()
            .filter(|parameter| parameter.key.0 == DEVICE_ON)
            .cloned()
            .collect();
        let spanned = parameters
            .iter()
            .filter(|(_, driven)| !driven.spans.is_empty())
            .map(|(parameter, _)| parameter.clone())
            .collect();
        State {
            project: Arc::clone(project),
            at,
            clock: clock.clone(),
            fields: Arc::new(fields),
            inputs: offsets::inputs(&contributors, &parameters),
            parameters: Arc::new(parameters),
            switches,
            spanned,
            folded: 0,
            targets: Arc::clone(self.log.shared_targets()),
            contributors: Arc::clone(&contributors),
            launches: Arc::default(),
            runs: Arc::default(),
            waves,
            played: None,
            moved,
            let_go,
        }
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
            if state.parameters.contains_key(&key.parameter)
                && let Some(parameter) = project.parameter(&key.parameter)
                && let Some(indexed) = Arc::make_mut(&mut state.parameters).get_mut(&key.parameter)
            {
                // Every argument's: an end of a span pushes the other, which the edit doesn't name, and
                // the syncs to come may keep this index.
                Arc::make_mut(indexed).base = parameter.fields.iter().map(|f| f.value).collect();
            }
        }
        if !state.contributors.is_empty() {
            // One of them may be what a modulator reads, or the rate it counts seconds by.
            state.inputs = offsets::inputs(&state.contributors, &state.parameters);
            let played = state.played;
            state.runs = Self::runs(&state.contributors, project, Some(&state), played, at);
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
        reenable: Option<&Option<Vec<FieldRef>>>,
    ) {
        let Some(state) = self.history.last_mut() else {
            return;
        };
        let state = Arc::make_mut(state);
        let Some(ticks) = state.clock.fractional_ticks_at(at) else {
            return;
        };
        for key in manual {
            if !state.fields.contains_key(key) {
                continue;
            }
            let Some(field) = Arc::make_mut(&mut state.fields).get_mut(key) else {
                continue;
            };
            let field = Arc::make_mut(field);
            let Some(base) = state.project.field(key) else {
                continue;
            };
            for script in &mut field.scripts {
                script.base = base.value;
            }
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
                        voices: field.voices_by(ticks),
                    });
                }
                Some((_, AutomationState::Held)) => {
                    field.held = Some(base.value);
                    field.overridden = Some(Override {
                        value: base.value,
                        state: AutomationState::Held,
                        voices: field.voices_by(ticks),
                    });
                }
                _ => {}
            }
        }
        if let Some(only) = reenable {
            for (key, field) in Arc::make_mut(&mut state.fields) {
                if only.as_ref().is_none_or(|only| only.contains(key))
                    && field
                        .overridden
                        .as_ref()
                        .is_some_and(|o| o.state.overridden())
                {
                    let field = Arc::make_mut(field);
                    // With no clip playing on it the control stays where it was put. A sync that built
                    // this state has it held there already; one that kept may hold what stood before.
                    if let Some(by) = field.overridden.take() {
                        field.held = Some(by.value);
                    }
                }
            }
        }
        self.let_off();
    }

    /// Whether the states in force at the musical instants `a` and `b` hold the same: they are one, or
    /// syncs that kept lie between them.
    pub fn same_state(&self, a: Instant, b: Instant) -> bool {
        self.state(a).zip(self.state(b)).is_some_and(|(a, b)| {
            Arc::ptr_eq(&a.fields, &b.fields) && Arc::ptr_eq(&a.parameters, &b.parameters)
        })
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
        let mut values: Vec<_> = state
            .fields
            .keys()
            .chain(written)
            .filter_map(|field| {
                let (value, status) = self.standing(state, field, at)?;
                Some(AutomationValue {
                    field: field.clone(),
                    value,
                    state: status,
                    clip: status
                        .overridden()
                        .then(|| self.playing(state, field, at))
                        .flatten(),
                })
            })
            .collect();
        // The ends of a span stand as they are sent. They are gathered first, so that one pass over the
        // values sets them all, however many spans play.
        let mut ends = HashMap::new();
        for parameter in state.spanned.iter() {
            let mut sent = [0.0; FieldDef::MAX_ARGUMENTS];
            let Some(setters) = self.setters(parameter, at, &mut sent) else {
                continue;
            };
            let spans = state.parameters[parameter].spans.iter().flatten();
            ends.extend(spans.map(|&end| (&setters.positions[end].key, sent[end])));
        }
        if !ends.is_empty() {
            for value in &mut values {
                if let Some(&sent) = ends.get(&value.field) {
                    value.value = sent;
                }
            }
        }
        values
    }

    /// Puts the ends of each span of `indexed` in order, as `JointKind::order` has it: an end that a
    /// clip moves stops at one that stands, and a line's write stops at a hand's or a stored value. Only
    /// an end out of order costs more than a comparison.
    fn order_spans(&self, state: &State, indexed: &Driven, musical: Instant, values: &mut [f64]) {
        for &[low, high] in indexed.spans.iter() {
            let mut ends = [values[low], values[high]];
            let firm =
                |end: usize| self.firmness(state, &indexed.positions[[low, high][end]], musical);
            if JointKind::Span.order(&mut ends, firm) {
                [values[low], values[high]] = ends;
            }
        }
    }

    /// How firmly the argument at `position` stands at `musical`.
    fn firmness(&self, state: &State, position: &Position, musical: Instant) -> Firmness {
        const MOVED_BY_A_CLIP: Firmness = 0;
        const WRITTEN: Firmness = 1;
        const STANDS: Firmness = 2;
        let Some(ticks) = state.clock.fractional_ticks_at(musical) else {
            return STANDS;
        };
        match self.standing(state, &position.key, musical) {
            None | Some((_, AutomationState::Overridden)) => STANDS,
            Some((_, AutomationState::Written)) => WRITTEN,
            Some((_, AutomationState::Following)) => MOVED_BY_A_CLIP,
            // Once its clip has stopped a value is held, whether the clip left it there or a hand put it.
            Some((_, AutomationState::Held)) => {
                let field = state.fields.get(&position.key);
                if field.is_some_and(|field| field.by_hand(ticks)) {
                    STANDS
                } else {
                    MOVED_BY_A_CLIP
                }
            }
        }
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
        let held = state.fields.get(field).map(|f| &**f);
        if let Some(held) = held.filter(|held| !held.scripts.is_empty()) {
            let number = self.log.number(field);
            let said = |script: &Scripted| self.said(number?, script, state.folded, at);
            return held.standing_scripted(write, said, ticks, &mut None);
        }
        Field::standing(held, write, ticks)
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
        self.setters_of(state, indexed, musical, values)
    }

    /// `setters`, for a parameter `state` indexes.
    fn setters_of<'a>(
        &'a self,
        state: &'a State,
        indexed: &'a Driven,
        musical: Instant,
        values: &mut [f64; FieldDef::MAX_ARGUMENTS],
    ) -> Option<Setters<'a>> {
        let mut driven = false;
        let logged = !self.log.is_empty();
        let mut last = None;
        for (i, base) in indexed.base.iter().enumerate() {
            values[i] = *base;
            let position = &indexed.positions[i];
            let write = position
                .target
                .filter(|_| logged)
                .and_then(|target| self.log.newest(target, None, state.folded, musical));
            let set = match write {
                _ if position.scripted => self.standing(state, &position.key, musical),
                Some(write) => Field::standing(
                    state.fields.get(&position.key).map(|f| &**f),
                    Some(write),
                    state.clock.fractional_ticks_at(musical)?,
                ),
                None if position.driven => state.value_after(&position.key, musical, &mut last),
                None => None,
            };
            if let Some((value, _)) = set {
                values[i] = indexed.template.checked(i, value)?;
                driven = true;
            }
        }
        if !indexed.spans.is_empty() {
            self.order_spans(state, indexed, musical, values);
        }
        Some(Setters {
            template: &indexed.template,
            positions: &indexed.positions,
            driven,
            state,
            indexed,
        })
    }

    /// Whether Device On of `device` on `track` stands on at the musical instant `musical`: what
    /// sets it there where a state indexes it (the override, else the envelope, else the held
    /// value), else the stored switch of the project in force then. None where nothing knows the
    /// device. Allocates nothing.
    pub fn device_on(&self, track: TrackId, device: DeviceId, musical: Instant) -> Option<bool> {
        if let Some(parameter) = self.switch(track, device, musical) {
            let mut values = [0.0; FieldDef::MAX_ARGUMENTS];
            if self.setters(parameter, musical, &mut values).is_some() {
                return Some(values[0] >= 0.5);
            }
        }
        self.switch_in_project(track, device, musical)
    }

    /// The stored switch `device_on` gives, and None where a state indexes the parameter.
    pub fn stored_switch(
        &self,
        track: TrackId,
        device: DeviceId,
        musical: Instant,
    ) -> Option<bool> {
        if self.switch(track, device, musical).is_some() {
            return None;
        }
        self.switch_in_project(track, device, musical)
    }

    /// Device On of `device` where the state in force at `musical` indexes it.
    fn switch(&self, track: TrackId, device: DeviceId, musical: Instant) -> Option<&ParameterRef> {
        let mut switches = self.state(musical)?.switches.iter();
        switches.find(|p| p.track == track && p.device == DeviceRef::Chain(device))
    }

    fn switch_in_project(
        &self,
        track: TrackId,
        device: DeviceId,
        musical: Instant,
    ) -> Option<bool> {
        let state = self.state(musical);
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
        self.project_at(musical)
    }

    /// The project of the state in force at `musical`, or the latest where no state reaches back that far.
    pub fn project_at(&self, musical: Instant) -> Option<&Arc<Project>> {
        let state = self.state(musical);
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
        let standing = self.standing_at(target, musical, &mut values)?;
        if !standing.sampled() {
            return None;
        }
        let len = standing.positions.len();
        standing.template.sample(values[..len].iter().copied())
    }
}

#[cfg(test)]
mod colour_tests;
#[cfg(test)]
mod cost_tests;
mod log;
mod offsets;
#[cfg(test)]
mod path_tests;
mod scripted;
#[cfg(test)]
mod tests;
mod wake;
mod writes;
#[cfg(test)]
mod writes_tests;
use log::Log;
pub use offsets::{ModulatedValues, WavePlace};
pub(super) use offsets::{Motion, Offset, When};
pub use scripted::ScriptHold;
use scripted::Scripted;
