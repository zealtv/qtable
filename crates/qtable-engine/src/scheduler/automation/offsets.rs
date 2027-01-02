//! What modulators add to a parameter's setters.
//!
//! A contributor (`Offset`) has rows, each naming the one argument it moves. A sync looks every row up
//! once and keeps it with the argument (`Driven::rows`), so a frame, a wake and a read look nothing up.
//! A row on an argument that takes no modulation (`ParameterInfo::takes_modulation`) is left out there,
//! and nothing after that asks again.
//!
//! The rows belong to the `State` a sync builds, as the drivers and the clock do. So an output with a
//! delay goes on hearing the modulation of its own time after an edit, a tempo change or a stop, and
//! another thread may read a published state ahead of time.
//!
//! **What a contributor reads** beside the instant comes with the question (`When`), from the same state:
//! the clock, the launches on its track, where a wave that counts seconds has got to, and its own
//! parameters, as a lane, a hand or a setter line has them at that instant. So a hand on a Depth needs no
//! sync to be heard, and nothing is added up from one frame to the next.
//!
//! **Nothing moves while the transport is stopped.** A sync that finds the clock stopped keeps, with each row
//! that was there when it stopped, the offset it gave then (`Row::held`), and that is what it adds until
//! Play. A row that is new since, or was off, adds nothing (decided 2026-12-31), as every row does
//! before the transport has run, so a set opens silently.
//!
//! **What a modulator lets go of returns to what sets it.** Its strip may not have been touched, and
//! nothing else would say its value again, so the next states go on sampling it for a while (`LetGo`).
use std::ops::Range;

use super::*;

/// A source of modulation offsets, in control units. Each is a function of the instant it is asked
/// about and of what stands then, so that every output, whatever its delay, sends the same modulated
/// stream shifted in time, and a generator reading ahead gets the number a send will have.
pub(in crate::scheduler) trait Offset: Send + Sync {
    /// The argument each row moves. Two rows, of one contributor or of two, may move the same one:
    /// their offsets add.
    fn rows(&self) -> &[FieldRef];
    /// What it is called through every edit that leaves it there: its device.
    fn name(&self) -> u64 {
        0
    }
    /// And what a row of its is called.
    fn row_name(&self, row: usize) -> u32 {
        row as u32
    }
    /// The parameters `When::input` reads, each of one argument.
    fn reads(&self) -> &[ParameterRef] {
        &[]
    }
    /// Which of `reads` the row numbered `row` depends on, by their numbers: those that all rows share, and
    /// its own. Planning a frame looks at these alone, so that many rows don't each look at the others'.
    fn row_reads(&self, _row: usize) -> [Range<usize>; 2] {
        [0..self.reads().len(), 0..0]
    }
    /// The track whose launches it counts from, if it does.
    fn counts_launches_of(&self) -> Option<TrackId> {
        None
    }
    /// The turns a second its place in seconds runs at (`When::turns`), as the set stores them; None for one
    /// that keeps no such place.
    fn turns_a_second(&self, _: &Project) -> Option<f64> {
        None
    }
    /// Whether it is on. One that is off adds nothing, and one that was off while the transport was
    /// stopped adds nothing until Play.
    fn on(&self, _: &When) -> bool {
        true
    }
    /// How many turns its wave has made, whether it is on or not; None for one that shows no wave.
    fn turns(&self, _: &When) -> Option<f64> {
        None
    }
    /// The offset of the row numbered `row` at `when`. One that isn't finite adds nothing.
    fn at(&self, row: usize, when: &When) -> f64;
    /// How that row's offset goes on from `from`, while what it reads stays as it is.
    fn motion(&self, row: usize, from: &When) -> Motion;
    /// The lowest and the highest offset of that row from `from` to `to`, which is no later than its
    /// motion's `until`: anything at all, for one that doesn't say.
    fn between(&self, _row: usize, _from: &When, _to: Instant) -> [f64; 2] {
        [f64::NEG_INFINITY, f64::INFINITY]
    }
}

/// How an offset goes on from an instant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::scheduler) struct Motion {
    /// Whether it moves from here on. One that doesn't stays where it is until `until`.
    pub moving: bool,
    /// The first instant after this one at which it may jump, set off or stop. None where it never does.
    pub until: Option<Instant>,
}

impl Motion {
    pub const STILL: Self = Self {
        moving: false,
        until: None,
    };
    #[cfg(any(test, feature = "dev-hooks"))]
    pub const MOVING: Self = Self {
        moving: true,
        until: None,
    };
}

/// A musical instant (a send's time less its output's delay), as a contributor is asked about it.
#[derive(Clone, Copy)]
pub(in crate::scheduler) struct When<'a> {
    pub at: Instant,
    /// `at` on the clock in force then, fractions of a tick included.
    pub ticks: f64,
    automation: &'a Automation,
    state: &'a State,
    contributor: usize,
}

impl When<'_> {
    /// Where the parameter numbered `number` of what the contributor `reads` stands: what sets it, since
    /// no modulator moves another. Not a number where it is gone.
    pub fn input(&self, number: usize) -> f64 {
        let inputs = self.state.inputs.get(self.contributor);
        let Some(Some(indexed)) = inputs.and_then(|inputs| inputs.get(number)) else {
            return f64::NAN;
        };
        // Nearly always nothing but the stored value sets it.
        if self.automation.log.is_empty() && !indexed.positions[0].driven {
            return indexed.base[0];
        }
        let mut values = [0.0; FieldDef::MAX_ARGUMENTS];
        let setters = (self.automation).setters_of(self.state, indexed, self.at, &mut values);
        setters.map_or(f64::NAN, |_| values[0])
    }

    /// The bars at this instant.
    pub fn meter(&self) -> Meter {
        self.state.clock.meter_at(BeatTime(self.ticks as u64))
    }

    pub fn ticks_at(&self, at: Instant) -> Option<f64> {
        self.state.clock.fractional_ticks_at(at)
    }

    pub fn instant_of(&self, beat: BeatTime) -> Option<Instant> {
        self.state.clock.instant_at(beat)
    }

    /// The instant of a place between two ticks; of the tick itself where it is a hair from one.
    pub fn instant_between(&self, ticks: f64) -> Option<Instant> {
        const HAIR: f64 = 1e-6;
        if (ticks - ticks.round()).abs() < HAIR {
            return self.instant_of(BeatTime(ticks.round() as u64));
        }
        let tick = ticks as u64;
        let (from, to) = (
            self.instant_of(BeatTime(tick))?,
            self.instant_of(BeatTime(tick + 1))?,
        );
        let part = to.saturating_duration_since(from).mul_f64(ticks.fract());
        // Past it, not a rounding short of it.
        Some(from + part + Duration::from_nanos(1))
    }

    /// The last launch on `track` by now, or Play where there has been none.
    pub fn launch(&self, track: TrackId) -> BeatTime {
        self.state.launches.last(track, self.ticks)
    }

    pub fn next_launch(&self, track: TrackId) -> Option<Instant> {
        self.instant_of(self.state.launches.next(track, self.ticks)?)
    }

    /// When a scene next changes the tempo or the signature.
    pub fn next_clock_change(&self) -> Option<Instant> {
        self.state.clock.next_change_after(self.at)
    }

    /// The turns a contributor that `turns_a_second` has made since Play, and how many it makes a second.
    pub fn turns(&self) -> (f64, f64) {
        let run = self.state.runs.get(self.contributor).copied().flatten();
        run.map_or((0.0, 0.0), |run| (run.at(self.at), run.rate))
    }
}

/// A place that runs on in seconds, whatever the tempo. Its rate changes only by an edit, which starts
/// the next stretch from where the last one had got to: so the place is never lost, and still depends on
/// nothing but the instant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Run {
    since: Instant,
    turns: f64,
    rate: f64,
}

impl Run {
    fn at(&self, at: Instant) -> f64 {
        let seconds = match at.checked_duration_since(self.since) {
            Some(after) => after.as_secs_f64(),
            None => -(self.since - at).as_secs_f64(),
        };
        self.turns + seconds * self.rate
    }
}

/// The launches on each track that a contributor counts from: the last one so far, and those still to
/// come, which are known ahead of their beat. So a wave starts again at the launch, to the instant.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Launches(Vec<(TrackId, Vec<BeatTime>)>);

impl Launches {
    /// Those of `tracks` as the planner has them at `at`, which is the beat `now`, after `before`: what
    /// was known earlier in the same run of the transport. A voice may be gone while its launch still counts.
    fn of(
        tracks: impl Iterator<Item = TrackId>,
        planner: &Planner,
        before: Option<&Self>,
        now: f64,
        at: Instant,
    ) -> Self {
        let mut of = Self::default();
        for track in tracks {
            if of.on(track).is_some() {
                continue;
            }
            let been = before.and_then(|before| before.on(track)).unwrap_or(&[]);
            let mut starts: Vec<_> = (been.iter().copied())
                .filter(|start| start.0 as f64 <= now)
                .collect();
            // One that has ended may have been launched before the last Play, on beats that count no more.
            let ended = |end: Option<Instant>| end.is_some_and(|end| end <= at);
            let voices = planner.voices.iter();
            let voices = voices.filter(|v| v.track == track && !ended(v.cutoff_deadline));
            starts.extend(voices.map(|voice| voice.launch));
            starts.sort_unstable();
            starts.dedup();
            of.0.push((track, starts));
        }
        of.settled(now)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// With only the last of those that have been.
    fn settled(mut self, now: f64) -> Self {
        for (_, starts) in &mut self.0 {
            let been = starts.partition_point(|start| start.0 as f64 <= now);
            starts.drain(..been.saturating_sub(1));
        }
        self
    }

    /// Whether a launch has come or gone since these, by `now`.
    pub fn changed(&self, planner: &Planner, now: f64, at: Instant) -> bool {
        if self.0.is_empty() {
            return false;
        }
        let tracks = self.0.iter().map(|(track, _)| *track);
        Self::of(tracks, planner, Some(self), now, at) != self.clone().settled(now)
    }

    /// Whether `now`, as a sync at `at` finds them, says anything else than these do.
    pub fn differ(&self, now: &Self, clock: &InternalClock, at: Instant) -> bool {
        let ticks = clock.fractional_ticks_at(at).unwrap_or(0.0);
        self.clone().settled(ticks) != *now
    }

    fn on(&self, track: TrackId) -> Option<&[BeatTime]> {
        let mut tracks = self.0.iter();
        let (_, starts) = tracks.find(|(on, _)| *on == track)?;
        Some(starts)
    }

    fn last(&self, track: TrackId, ticks: f64) -> BeatTime {
        let starts = self.on(track).unwrap_or(&[]);
        let last = starts.iter().rfind(|start| start.0 as f64 <= ticks);
        last.copied().unwrap_or(BeatTime::ZERO)
    }

    fn next(&self, track: TrackId, ticks: f64) -> Option<BeatTime> {
        let mut starts = self.on(track)?.iter();
        starts.find(|start| start.0 as f64 > ticks).copied()
    }
}

/// What each contributor reads, by its number and theirs (`Offset::reads`), found once.
pub(super) type Inputs = Arc<[Box<[Option<Arc<Driven>>]>]>;

pub(super) fn inputs(
    contributors: &[Arc<dyn Offset>],
    parameters: &HashMap<ParameterRef, Arc<Driven>>,
) -> Inputs {
    let of = |offset: &Arc<dyn Offset>| {
        let reads = offset.reads().iter();
        reads.map(|read| parameters.get(read).cloned()).collect()
    };
    contributors.iter().map(of).collect()
}

/// One row of a contributor, on the argument at `position` of the parameter that holds it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Row {
    position: usize,
    contributor: usize,
    row: usize,
    /// What it adds while the transport is stopped.
    held: f64,
}

/// A row, whatever sync finds it: its contributor's name for it, and what it moves.
type RowName<'a> = (u64, u32, &'a FieldRef);

/// What each row adds while the transport is stopped; none that isn't here adds anything.
pub(super) type Held<'a> = HashMap<RowName<'a>, f64>;

/// What the modulators move, by the fields' own names: shared by every state and publication until
/// a sync finds another list.
#[derive(Debug, Default)]
pub(super) struct Moved {
    parameters: Vec<ParameterRef>,
    /// Each moved argument, in the order of `parameters`.
    fields: Arc<[FieldRef]>,
}

/// How long a parameter goes on being sampled after its last row went: two frames at the slowest rate
/// an output may have (`FRAME_RATE`, 1 Hz). A late output samples only the instants its own frames fall
/// on, so a state another sync replaces sooner than that could pass between two of them unheard.
const LETTING_GO: Duration = Duration::from_secs(2);

/// A parameter whose last row went at `since`.
#[derive(Clone, Debug)]
pub(super) struct LetGo {
    pub parameter: ParameterRef,
    since: Instant,
}

/// What a sync at `at` may find let go, given what the state before it moved and had let go itself.
pub(super) fn let_go(moved: &Moved, before: &[LetGo], at: Instant) -> impl Iterator<Item = LetGo> {
    let since = move |parameter: &ParameterRef| LetGo {
        parameter: parameter.clone(),
        since: at,
    };
    let recent = move |gone: &&LetGo| at.saturating_duration_since(gone.since) <= LETTING_GO;
    (moved.parameters.iter().map(since)).chain(before.iter().filter(recent).cloned())
}

/// Where every argument a modulator moves stands, for the Snapshot: a control draws this beside the
/// value that sets it, which `Snapshot.automation` or the set holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModulatedValues {
    /// The moved arguments. The same `Arc` from one publication to the next while they stay the
    /// same, so a client that wants an index of its own can keep it until this changes.
    pub fields: Arc<[FieldRef]>,
    /// Where each of `fields` stands, in control units: what sets it plus every offset, inside its
    /// range and on its step, as an output with no delay sends it.
    pub values: Vec<f64>,
}

impl ModulatedValues {
    /// Where `field` stands; None where no modulator moves it.
    pub fn get(&self, field: &FieldRef) -> Option<f64> {
        let index = self.fields.iter().position(|moved| moved == field)?;
        self.values.get(index).copied()
    }
}

/// Where a modulator's wave stands, for the Snapshot: its face draws a dot there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WavePlace {
    pub device: DeviceId,
    /// How far into its turn, from 0 up to 1, its Phase counted in.
    pub place: f64,
}

/// Every row of a set's contributors, by the parameter it moves, for one sync.
pub(super) struct Rows<'a> {
    by_parameter: HashMap<&'a ParameterRef, Vec<(&'a FieldKey, Row)>>,
    /// The parameters in the order the rows name them.
    order: Vec<&'a ParameterRef>,
}

impl<'a> Rows<'a> {
    pub fn of(contributors: &'a [Arc<dyn Offset>], held: &Held) -> Self {
        let mut rows = Self {
            by_parameter: HashMap::new(),
            order: Vec::new(),
        };
        for (contributor, offset) in contributors.iter().enumerate() {
            for (row, field) in offset.rows().iter().enumerate() {
                let named = rows.by_parameter.entry(&field.parameter).or_default();
                if named.is_empty() {
                    rows.order.push(&field.parameter);
                }
                let held = held
                    .get(&(offset.name(), offset.row_name(row), field))
                    .copied();
                named.push((
                    &field.field,
                    Row {
                        position: 0,
                        contributor,
                        row,
                        held: held.unwrap_or(0.0),
                    },
                ));
            }
        }
        rows
    }

    pub fn parameters(&self) -> impl Iterator<Item = &'a ParameterRef> + '_ {
        self.order.iter().copied()
    }

    /// The rows on `target`, which is `parameter`, that move an argument it has and may have moved.
    pub fn on(&self, target: &ParameterRef, parameter: &ParameterInfo) -> Box<[Row]> {
        let Some(named) = self.by_parameter.get(target) else {
            return Box::default();
        };
        named
            .iter()
            .filter_map(|&(key, row)| {
                let position = parameter.fields.iter().position(|f| *f.key == *key)?;
                parameter
                    .takes_modulation(&parameter.fields[position])
                    .then_some(Row { position, ..row })
            })
            .collect()
    }

    /// What they move of `parameters`: `before` where that says the same.
    pub fn moved(
        &self,
        parameters: &HashMap<ParameterRef, Arc<Driven>>,
        before: Option<&Arc<Moved>>,
    ) -> Arc<Moved> {
        let indexed = || {
            let of = |target| Some((target, parameters.get(target)?));
            let all = self.parameters().filter_map(of);
            all.filter(|(_, indexed)| !indexed.rows.is_empty())
        };
        let fields = || {
            let positions = indexed().flat_map(|(_, indexed)| indexed.positions.iter());
            positions.filter(|p| p.moved).map(|p| &p.key)
        };
        match before {
            Some(before) if before.fields.iter().eq(fields()) => Arc::clone(before),
            _ => Arc::new(Moved {
                parameters: indexed().map(|(target, _)| target.clone()).collect(),
                fields: fields().cloned().collect(),
            }),
        }
    }
}

impl Row {
    pub fn moves(&self, position: usize) -> bool {
        self.position == position
    }
}

#[cfg(test)]
thread_local! {
    static INPUTS_ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[cfg(test)]
impl Automation {
    /// How many inputs planning has asked about on this thread since the last call.
    pub fn take_inputs_asked() -> usize {
        INPUTS_ASKED.take()
    }
}

/// How closely a stepped number's next step is looked for, and how far ahead.
const CLOSE: Duration = Duration::from_micros(250);
const FAR: Duration = Duration::from_secs(64);

impl Automation {
    /// What moves the set's parameters, beside its own modulators, from the next sync on.
    #[cfg(any(test, feature = "dev-hooks"))]
    pub fn set_contributors(&mut self, contributors: Arc<[Arc<dyn Offset>]>) {
        self.modulators.install(contributors);
    }

    /// `state` as its contributor numbered `contributor` is asked about it at the musical instant
    /// `musical`. None before that state's clock starts.
    fn when<'a>(
        &'a self,
        state: &'a State,
        contributor: usize,
        musical: Instant,
    ) -> Option<When<'a>> {
        Some(When {
            at: musical,
            ticks: state.clock.fractional_ticks_at(musical)?,
            automation: self,
            state,
            contributor,
        })
    }

    /// What `rows` add to each argument of their parameter at `musical`.
    fn offsets(
        &self,
        state: &State,
        rows: &[Row],
        musical: Instant,
    ) -> [f64; FieldDef::MAX_ARGUMENTS] {
        let mut offsets = [0.0; FieldDef::MAX_ARGUMENTS];
        for row in rows {
            let offset = self.offset(state, row, musical);
            offsets[row.position] += offset.filter(|offset| offset.is_finite()).unwrap_or(0.0);
        }
        offsets
    }

    fn offset(&self, state: &State, row: &Row, musical: Instant) -> Option<f64> {
        if !state.clock.is_playing() {
            return Some(row.held);
        }
        let when = self.when(state, row.contributor, musical)?;
        Some(state.contributors[row.contributor].at(row.row, &when))
    }

    /// What each row of `old` holds from a stop at `at` on: what it added there, or went on holding.
    pub(super) fn held_from<'a>(&self, old: &'a State, at: Instant) -> Held<'a> {
        let at = running_until(old, at);
        let mut held = Held::new();
        for row in old.parameters.values().flat_map(|indexed| &indexed.rows) {
            let offset = self.offset(old, row, at);
            if let Some(offset) = offset.filter(|offset| offset.is_finite() && *offset != 0.0) {
                let contributor = &old.contributors[row.contributor];
                let target = &contributor.rows()[row.row];
                held.insert(
                    (contributor.name(), contributor.row_name(row.row), target),
                    offset,
                );
            }
        }
        held
    }

    /// How far into its turn the wave of the contributor numbered `contributor` stands at `at`.
    fn wave_place(&self, state: &State, contributor: usize, at: Instant) -> Option<f64> {
        if !state.clock.is_playing() {
            return state.waves.get(contributor).copied().flatten();
        }
        let when = self.when(state, contributor, at)?;
        let turns = state.contributors[contributor].turns(&when)?;
        turns.is_finite().then(|| turns.rem_euclid(1.0))
    }

    /// Where the wave of each of `contributors` stands from a stop at `at` on: where `old` had it.
    pub(super) fn waves_held(
        &self,
        contributors: &[Arc<dyn Offset>],
        old: &State,
        at: Instant,
    ) -> Arc<[Option<f64>]> {
        let at = running_until(old, at);
        let held = |offset: &Arc<dyn Offset>| {
            let same = |other: &Arc<dyn Offset>| other.name() == offset.name();
            self.wave_place(old, old.contributors.iter().position(same)?, at)
        };
        contributors.iter().map(held).collect()
    }

    /// While the transport is stopped, a contributor that is off lets go of what it held, for good: on
    /// again, it adds nothing until Play.
    pub(super) fn let_off(&mut self) {
        let Some(state) = self.history.last().filter(|s| !s.clock.is_playing()) else {
            return;
        };
        let off: Vec<bool> = (state.contributors.iter().enumerate())
            .map(|(number, offset)| {
                let when = self.when(state, number, state.at);
                when.is_some_and(|when| !offset.on(&when))
            })
            .collect();
        let holds = |indexed: &Driven| {
            let mut rows = indexed.rows.iter();
            rows.any(|row| row.held != 0.0 && off[row.contributor])
        };
        let targets: Vec<_> = (state.parameters.iter())
            .filter(|(_, indexed)| holds(indexed))
            .map(|(target, _)| target.clone())
            .collect();
        if targets.is_empty() {
            return;
        }
        let state = Arc::make_mut(self.history.last_mut().expect("found above"));
        let parameters = Arc::make_mut(&mut state.parameters);
        for target in targets {
            let indexed = Arc::make_mut(parameters.get_mut(&target).expect("found above"));
            for row in indexed.rows.iter_mut().filter(|row| off[row.contributor]) {
                row.held = 0.0;
            }
        }
    }

    /// Where each contributor that counts seconds has got to at `at`, in the run of the transport that
    /// began at `played`: at the start of it, or on from where `old` has it, by its rate in `project`.
    pub(super) fn runs(
        contributors: &[Arc<dyn Offset>],
        project: &Project,
        old: Option<&State>,
        played: Option<Instant>,
        at: Instant,
    ) -> Arc<[Option<Run>]> {
        let old = old.filter(|old| old.played == played);
        let run = |offset: &Arc<dyn Offset>| {
            let rate = offset.turns_a_second(project)?;
            let before = old.and_then(|old| {
                let same = |other: &Arc<dyn Offset>| other.name() == offset.name();
                let place = old.contributors.iter().position(same)?;
                old.runs.get(place).copied().flatten()
            });
            Some(match before {
                Some(run) if run.rate == rate => run,
                Some(run) => Run {
                    since: at,
                    turns: run.at(at),
                    rate,
                },
                None => Run {
                    since: played?,
                    turns: 0.0,
                    rate,
                },
            })
        };
        contributors.iter().map(run).collect()
    }

    /// The launches the contributors count from, at a sync at `at`. None while the transport is stopped, so those
    /// `old` holds are of this run of it: a Play comes only after a Stop, and each of the two syncs.
    pub(super) fn launches(
        contributors: &[Arc<dyn Offset>],
        planner: &Planner,
        clock: &InternalClock,
        old: Option<&State>,
        at: Instant,
    ) -> Launches {
        let Some(now) = clock.fractional_ticks_at(at).filter(|_| clock.is_playing()) else {
            return Launches::default();
        };
        let tracks = contributors.iter().filter_map(|c| c.counts_launches_of());
        Launches::of(tracks, planner, old.map(|old| &*old.launches), now, at)
    }

    /// The first musical instant at or after `musical` at which a modulator may move `indexed`: `musical`'s own
    /// while one does. A number with steps moves only from one to the next.
    pub(super) fn next_offset(
        &self,
        state: &State,
        indexed: &Driven,
        musical: Instant,
    ) -> Option<Instant> {
        if indexed.rows.is_empty() || !state.clock.is_playing() {
            return None;
        }
        // The first instant at which any row does something else than go on as it does now.
        let mut until = None::<Instant>;
        let mut moving = [false; FieldDef::MAX_ARGUMENTS];
        for row in &indexed.rows {
            let when = self.when(state, row.contributor, musical)?;
            let motion = state.contributors[row.contributor].motion(row.row, &when);
            moving[row.position] |= motion.moving;
            let inputs = &state.inputs[row.contributor];
            let reads = state.contributors[row.contributor].row_reads(row.row);
            let inputs = reads.into_iter().flat_map(|reads| &inputs[reads]);
            #[cfg(test)]
            let inputs = inputs.inspect(|_| INPUTS_ASKED.set(INPUTS_ASKED.get() + 1));
            let read = (inputs.flatten()).filter_map(|input| self.next_set(state, input, musical));
            for at in motion.until.into_iter().chain(read) {
                if at <= musical {
                    return Some(musical);
                }
                until = Some(until.map_or(at, |until| until.min(at)));
            }
        }
        if !moving.contains(&true) {
            return until;
        }
        let end = until.map_or(musical + FAR, |until| until.min(musical + FAR));
        let mut values = [0.0; FieldDef::MAX_ARGUMENTS];
        self.setters_of(state, indexed, musical, &mut values)?;
        let offsets = self.offsets(state, &indexed.rows, musical);
        let mut stays = end;
        for position in (0..indexed.base.len()).filter(|&position| moving[position]) {
            let template = &indexed.template;
            if !template.stepped(position) {
                return Some(musical);
            }
            let stands = |offset| template.effective(position, values[position], offset);
            let now = stands(offsets[position]);
            let rows = indexed.rows.iter().filter(|row| row.position == position);
            let holds = |to: Instant| {
                let mut bounds = [0.0; 2];
                for row in rows.clone() {
                    let Some(when) = self.when(state, row.contributor, musical) else {
                        return false;
                    };
                    let row = state.contributors[row.contributor].between(row.row, &when, to);
                    bounds = [bounds[0] + row[0], bounds[1] + row[1]];
                }
                // One that isn't finite says nothing about where the offset goes.
                bounds.iter().all(|bound| bound.is_finite()) && bounds.map(stands) == [now; 2]
            };
            let place = longest(musical, end, holds);
            if place <= musical {
                return Some(musical);
            }
            stays = stays.min(place);
        }
        Some(stays)
    }

    /// Where each of `target`'s arguments stands at the musical instant `musical`: what sets it
    /// (`setters`), and on one that a modulator moves, plus every offset, inside its range and on its
    /// step, with the two ends of a span in order. The one place an offset is added. Fills `values`;
    /// None as `setters` has it.
    pub fn standing_at<'a>(
        &'a self,
        target: &ParameterRef,
        musical: Instant,
        values: &mut [f64; FieldDef::MAX_ARGUMENTS],
    ) -> Option<Setters<'a>> {
        let setters = self.setters(target, musical, values)?;
        let Driven { rows, spans, .. } = setters.indexed;
        if rows.is_empty() {
            return Some(setters);
        }
        let offsets = self.offsets(setters.state, rows, musical);
        let moved = |position: usize| setters.positions[position].moved;
        for position in (0..setters.positions.len()).filter(|&p| moved(p)) {
            values[position] =
                (setters.template).effective(position, values[position], offsets[position]);
        }
        for &[low, high] in spans.iter() {
            // An end that is moved stops at one that stands; two moved past each other trade places.
            let mut ends = [values[low], values[high]];
            if JointKind::Span.order(&mut ends, |end| Firmness::from(!moved([low, high][end]))) {
                [values[low], values[high]] = ends;
            }
        }
        Some(setters)
    }

    /// Where each modulator's wave stands at the musical instant `at`. One that is new since a stop, or
    /// in a set that has not played, stands nowhere and isn't here.
    pub fn wave_places(&self, at: Instant) -> Vec<WavePlace> {
        let Some(state) = self.state(at) else {
            return Vec::new();
        };
        let numbered = state.contributors.iter().enumerate();
        numbered
            .filter_map(|(number, offset)| {
                Some(WavePlace {
                    device: DeviceId(offset.name()),
                    place: self.wave_place(state, number, at)?,
                })
            })
            .collect()
    }

    /// Where every argument a modulator moves stands at the musical instant `at`.
    pub fn modulated(&self, at: Instant) -> ModulatedValues {
        let Some(state) = self.state(at) else {
            return ModulatedValues::default();
        };
        let mut values = Vec::with_capacity(state.moved.fields.len());
        for target in &state.moved.parameters {
            let indexed = &state.parameters[target];
            let mut standing = [0.0; FieldDef::MAX_ARGUMENTS];
            if self.standing_at(target, at, &mut standing).is_none() {
                standing[..indexed.base.len()].copy_from_slice(&indexed.base);
            }
            let positions = indexed.positions.iter().zip(standing);
            values.extend(positions.filter(|(p, _)| p.moved).map(|(_, value)| value));
        }
        ModulatedValues {
            fields: Arc::clone(&state.moved.fields),
            values,
        }
    }
}

/// The instant a stop at `at` is worked out at, by the clock `old` ran on until then: the stopped one stands
/// on a whole tick.
fn running_until(old: &State, at: Instant) -> Instant {
    if old.clock.fractional_ticks_at(at).is_some() {
        at
    } else {
        old.at
    }
}

/// The last instant from `from` to `end` up to which `holds`, or a little before it: `from` where it doesn't
/// hold for long enough to tell. What holds to an instant holds to every one before it.
fn longest(from: Instant, end: Instant, holds: impl Fn(Instant) -> bool) -> Instant {
    let mut good = from;
    let mut span = 16 * CLOSE;
    let mut bad = loop {
        let to = (from + span).min(end);
        if !holds(to) {
            break to;
        }
        if to == end {
            return end;
        }
        good = to;
        span *= 4;
    };
    while bad - good > CLOSE {
        let middle = good + (bad - good) / 2;
        if holds(middle) {
            good = middle;
        } else {
            bad = middle;
        }
    }
    good
}
