//! Hits that write: one planned `Run` per voice per beat that has one. It goes through every line of
//! the beat that writes or reads, lanes top first and then line by line, and fixes what each line
//! reads for the sends to come (`carry.rs`). It has no output, so one write serves every output, none, or a muted track. The worker
//! carries it out once, on the beat (`Worker::run_setters`); the look-ahead only moves past it.
//!
//! A voice keeps its place as the last beat it ran, not as a count, so an edit to its hits can't
//! run a beat twice. Late runs are never skipped: each goes, in order, stamped with its beat.
//!
//! Where no hit of a voice writes, its `Runs` is empty and `next_run` returns at once: a set
//! without setters plans, stores and looks up nothing.
use super::packets::PlannedHit;
use super::references::{self, ReferenceRead, skipped};
use super::values::Values;
use super::*;
use crate::model::{
    Clip, Device, DeviceId, Draw, Event, HitRef, Lane, MessageBlock, MessageLine, ResolvedRead,
    ResolvedVariable, Track, lane_hash,
};

#[cfg(test)]
thread_local! {
    /// How many times this thread looked for a voice's next run past the empty check.
    pub(super) static LOOKUPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A voice's hits that write, and how far it has run them.
#[derive(Clone, Default)]
pub(super) struct Runs {
    /// Their indices, in the voice's playback order.
    order: Vec<usize>,
    /// The last beat run, or the one before the launch; None at the set's first beat.
    ran: Option<BeatTime>,
    /// Whether a clip on its track writes and an output there sends early: decided at each launch and
    /// edit (`Planner::mark_early`), so a set without both does nothing for it at a hit.
    pub(super) early: bool,
}

impl Runs {
    /// The runs of a voice launching at `launch`, whose hits play in `order`.
    pub fn new(
        planner: &Planner,
        track: TrackId,
        clip: &Clip,
        order: &[usize],
        launch: BeatTime,
    ) -> Self {
        Self {
            order: writing(planner.project.track(track), clip, order),
            ran: launch.0.checked_sub(1).map(BeatTime),
            early: false,
        }
    }

    /// The hits that write, in the voice's playback order.
    pub(super) fn order(&self) -> &[usize] {
        &self.order
    }

    /// The first beat not yet run, `now` at the earliest: what was due before an edit went before it.
    pub(super) fn ran_by(&self, now: BeatTime) -> BeatTime {
        let next = self.ran.map(|ran| BeatTime(ran.0.saturating_add(1)));
        next.map_or(now, |next| next.max(now))
    }

    /// Whether the hits of `beat` that write have run; true where none writes.
    pub(super) fn has_run(&self, beat: BeatTime) -> bool {
        self.order.is_empty() || self.ran >= Some(beat)
    }

    /// Take the hits of the clip at another speed. `last` gives the beat on which the last hit that
    /// ran falls now, from their order; none before `now` runs any more.
    pub(super) fn rescale(
        &mut self,
        (track, clip, order): (Option<&Track>, &Clip, &[usize]),
        last: impl FnOnce(&[usize]) -> Option<BeatTime>,
        now: BeatTime,
    ) {
        if self.order.is_empty() {
            return;
        }
        self.order = writing(track, clip, order);
        self.ran = last(&self.order).max(now.0.checked_sub(1).map(BeatTime));
    }

    /// Take the hits of an edited clip. Where `passed` is given (the hits, or which of them write,
    /// changed) no beat before it runs any more: what was due by the edit went before it, so a
    /// hit an edit puts there is one the playhead has passed.
    fn rebuild(&mut self, order: Vec<usize>, passed: Option<BeatTime>) {
        self.order = order;
        let passed = passed.and_then(|beat| beat.0.checked_sub(1)).map(BeatTime);
        self.ran = self.ran.max(passed);
    }
}

/// The indices in `order` of the hits that write: those on a message lane, or a Triggers row of
/// `track`, whose block holds a setter. Allocates nothing where the clip hits none.
fn writing(track: Option<&Track>, clip: &Clip, order: &[usize]) -> Vec<usize> {
    let Some(track) = track.filter(|track| {
        let lanes = clip.lanes.iter().filter_map(Lane::message);
        let rows = track.devices.iter().filter_map(Device::triggers);
        lanes.map(|lane| &lane.block).any(MessageBlock::writes)
            || rows
                .flat_map(|list| &list.entries)
                .any(|row| row.block.writes())
    }) else {
        return Vec::new();
    };
    // Each lane's block is looked up once, however many hits it has.
    let mut last: Option<(&HitRef, bool)> = None;
    let writes = |i: &usize| {
        let lane = &clip.events[*i].definition;
        if let Some((_, writes)) = last.filter(|(seen, _)| *seen == lane) {
            return writes;
        }
        let writes = track
            .hit_lines(clip, lane)
            .is_some_and(MessageBlock::writes);
        last = Some((lane, writes));
        writes
    };
    order.iter().copied().filter(writes).collect()
}

/// One hit of a run: the lane or row whose lines it runs, the device whose Device On it asks, and
/// the draw its lines and its sends share.
#[derive(Clone, Debug)]
pub struct RunHit {
    pub(super) lane: HitRef,
    /// How many hits of its lane come before it on the beat.
    pub(super) turn: usize,
    pub(super) switch: Option<DeviceId>,
    pub(super) draw: Draw,
    /// Its lines that write or read, top to bottom, each with its place in the block.
    lines: Vec<(usize, RunLine)>,
    /// Where its first read stands among the run's.
    pub(super) first_read: usize,
}

#[derive(Clone, Debug)]
enum RunLine {
    Write,
    /// The controls a message reads, or the path variables a Surface's hit takes its address from.
    Read(Vec<ReferenceRead>),
}

impl RunHit {
    /// Each read of its lines, in the order the run makes them, with its line.
    pub(super) fn reads(&self) -> impl Iterator<Item = (usize, &ReferenceRead)> {
        self.lines.iter().flat_map(|(line, what)| {
            let reads = match what {
                RunLine::Write => &[][..],
                RunLine::Read(reads) => reads,
            };
            reads.iter().map(move |read| (*line, read))
        })
    }
}

/// A line that wrote nothing: its voice's hit, its place in the block, and the report.
pub(super) type Unwritten = (u64, HitRef, usize, SkippedSend);

impl Planner {
    /// The next beat of `voice` with a hit that writes, on whatever outputs the track has. Its hits
    /// are left out: `run_hits` gives them once the run is the voice's next event.
    pub(super) fn next_run(&self, voice: &Voice, clock: &impl TempoClock) -> Option<DueEvent> {
        if voice.runs.order.is_empty() {
            return None;
        }
        #[cfg(test)]
        LOOKUPS.set(LOOKUPS.get() + 1);
        let clip = self.project.clip(voice.track, voice.slot)?;
        let beat = self.next_run_beat(voice, clip, voice.runs.ran)?;
        let at = self
            .run_deadlines
            .get(&(voice.id, beat))
            .copied()
            .or_else(|| clock.instant_at(beat))?;
        Some(DueEvent {
            at,
            action: PlannedAction::Run {
                hits: Arc::default(),
            },
            voice: voice.id,
            cursor: beat.0,
        })
    }

    /// Note which voices play on a track where a clip writes and an output sends early.
    pub(super) fn mark_early(&mut self) {
        // Most sets hold no setter, and are done here.
        if self.voices.iter().all(|voice| voice.runs.order.is_empty()) {
            for voice in &mut self.voices {
                voice.runs.early = false;
            }
            return;
        }
        for at in 0..self.voices.len() {
            let track = self.voices[at].track;
            let mut playing = self.voices.iter().filter(|voice| voice.track == track);
            let early = playing.any(|voice| !voice.runs.order.is_empty())
                && self
                    .project
                    .sending_outputs(track)
                    .any(|output| self.project.send_delay_ms(track, output.id) < 0.0);
            self.voices[at].runs.early = early;
        }
    }

    /// The runs of `track`'s clips still to come up to `beat`, in order: each with its voice, its
    /// beat and its instant. None where one has no instant.
    pub(super) fn runs_until(
        &self,
        track: TrackId,
        beat: BeatTime,
        clock: &impl TempoClock,
    ) -> Option<Vec<(&Voice, BeatTime, Instant)>> {
        let mut runs = Vec::new();
        for voice in self.voices.iter().filter(|voice| voice.track == track) {
            let Some(clip) = self.project.clip(voice.track, voice.slot) else {
                continue;
            };
            let mut ran = voice.runs.ran;
            while let Some(next) = self
                .next_run_beat(voice, clip, ran)
                .filter(|next| *next <= beat)
            {
                let kept = self.run_deadlines.get(&(voice.id, next)).copied();
                runs.push((voice, next, kept.or_else(|| clock.instant_at(next))?));
                ran = Some(next);
            }
        }
        runs.sort_by_key(|&(voice, beat, at)| (at, beat, voice.id));
        Some(runs)
    }

    /// The hits of the run of `voice` at `beat`: those that write, and those that read what one may
    /// have written. None where every hit that writes is passed over by its chance.
    pub(super) fn run_hits(
        &self,
        voice: &Voice,
        beat: BeatTime,
        clock: &impl TempoClock,
    ) -> Arc<[RunHit]> {
        let (hits, writes) = self.beat_hits(voice, beat, clock);
        if writes { hits.into() } else { Arc::default() }
    }

    /// The hits of `voice` at `beat` that write or read, and whether any writes.
    pub(super) fn beat_hits(
        &self,
        voice: &Voice,
        beat: BeatTime,
        clock: &impl TempoClock,
    ) -> (Vec<RunHit>, bool) {
        let Some((track, clip)) = self
            .project
            .track(voice.track)
            .and_then(|track| Some((track, track.clip(voice.slot)?)))
        else {
            return (Vec::new(), false);
        };
        let timeline = voice.timeline(clip);
        let (mut hits, mut first_read, mut writes) = (Vec::<RunHit>::new(), 0, false);
        let mut seen: Vec<usize> = Vec::new();
        let first = timeline.dispatched_events(clip, &voice.order, beat);
        for place in (first..)
            .map_while(|cursor| voice.place(clip, timeline, cursor))
            .take_while(|place| place.beat == beat)
        {
            let hit = PlannedHit {
                voice,
                clip,
                timeline,
                place,
            };
            let event = hit.event();
            let lane = &event.definition;
            // Counted whether they play or not, as a send counts them.
            let same = |&before: &usize| clip.events[before].definition == *lane;
            let turn = seen.iter().copied().filter(|before| same(before)).count();
            seen.push(place.index);
            let lines = self.run_lines_of(track, clip, event);
            if lines.is_empty() {
                continue;
            }
            // A hit its chance passes over writes nothing, as it sends nothing: the draw is the one
            // its sends make. The beat is still run, so the voice moves on.
            let draw = self.draw_of(&hit, clock);
            if !draw.fires(event.chance, lane) {
                continue;
            }
            writes |= lines.iter().any(|(_, line)| matches!(line, RunLine::Write));
            let hit = RunHit {
                lane: lane.clone(),
                turn,
                switch: lane.event().map(|event| event.device),
                draw,
                lines,
                first_read,
            };
            first_read += hit.reads().count();
            hits.push(hit);
        }
        (hits, writes)
    }

    /// The lines of `event`'s hit that write or read.
    fn run_lines_of(&self, track: &Track, clip: &Clip, event: &Event) -> Vec<(usize, RunLine)> {
        let definitions = &self.project.definitions;
        if let Some(block) = track.hit_lines(clip, &event.definition) {
            return block
                .lines
                .iter()
                .enumerate()
                .filter_map(|(at, line)| match line {
                    MessageLine::Setter(_) => Some((at, RunLine::Write)),
                    MessageLine::Message(message) => {
                        let reads = references::reads_of(definitions, track, at, message);
                        (!reads.is_empty()).then_some((at, RunLine::Read(reads)))
                    }
                    MessageLine::Comment(_) => None,
                })
                .collect();
        }
        let Some(surface) = event
            .definition
            .event()
            .and_then(|event| track.surface_view(definitions, event.device))
        else {
            return Vec::new();
        };
        let reads: Vec<_> = surface
            .variables()
            .iter()
            .filter(|variable| !event.variables.contains_key(&variable.key))
            .map(|variable| {
                let read = ResolvedRead::Variable(ResolvedVariable { surface, variable });
                ReferenceRead::of(track, &read, 0, 0)
            })
            .collect();
        if reads.is_empty() {
            return Vec::new();
        }
        vec![(0, RunLine::Read(reads))]
    }

    /// The first beat of `voice` with a hit that writes after `ran`, before its end.
    fn next_run_beat(&self, voice: &Voice, clip: &Clip, ran: Option<BeatTime>) -> Option<BeatTime> {
        let timeline = voice.timeline(clip);
        let order = &voice.runs.order;
        let cursor = ran.map_or(0, |ran| {
            timeline.dispatched_events(clip, order, BeatTime(ran.0.saturating_add(1)))
        });
        let (_, beat) = timeline.event_at(clip, order, cursor)?;
        let stop = self.stops.get(&voice.track).map(|stop| stop.beat);
        let over = voice.cutoff.into_iter().chain(stop).any(|end| beat >= end);
        (!over).then_some(beat)
    }

    /// Whether `voice` has run its last beat, so it may be let go.
    pub(super) fn runs_finished(&self, voice: &Voice) -> bool {
        voice.runs.order.is_empty()
            || self
                .project
                .clip(voice.track, voice.slot)
                .is_none_or(|clip| self.next_run_beat(voice, clip, voice.runs.ran).is_none())
    }

    /// Note that `voice` ran `beat`. Nothing is written here: the look-ahead comes this way too.
    pub(super) fn consume_run(&mut self, voice: u64, beat: BeatTime) {
        self.run_deadlines.remove(&(voice, beat));
        if let Some(voice) = self.voices.iter_mut().find(|v| v.id == voice) {
            voice.runs.ran = voice.runs.ran.max(Some(beat));
            if !voice.kept.is_empty()
                && let Some(clip) = self.project.clip(voice.track, voice.slot)
            {
                voice.forget_kept(clip);
            }
        }
    }

    /// Bring `voice`'s runs to `clip` as edited, `beat` the first the edit still finds ahead;
    /// `retimed` where its hits moved. `track` is the edited one, which holds the rows' lines: the
    /// planner's own project is still the one before.
    pub(super) fn rebuild_runs(
        &mut self,
        voice: &mut Voice,
        track: Option<&Track>,
        clip: &Clip,
        retimed: bool,
        beat: BeatTime,
    ) {
        let order = writing(track, clip, &voice.order);
        if order.is_empty() && voice.runs.order.is_empty() {
            return;
        }
        let same = !retimed && {
            let (mut old, mut new) = (voice.runs.order.clone(), order.clone());
            old.sort_unstable();
            new.sort_unstable();
            old == new
        };
        if !same {
            self.run_deadlines.retain(|(id, _), _| *id != voice.id);
        }
        voice.runs.rebuild(order, (!same).then_some(beat));
    }

    /// Carry out a due run at the beat `at`: the lines of each hit, top lane first, each reading what
    /// the ones above it wrote. A setter writes, where its hit's device is on; a message's reads go
    /// into `numbers`, one for each. A track that is muted, or routed nowhere, writes all the same.
    /// Gives the lines that wrote nothing and haven't been reported in this launch of the clip; `failed`
    /// takes the place among `hits` of each that has such a line, reported or not.
    pub(super) fn run_lines(
        &self,
        voice: u64,
        hits: &[RunHit],
        values: &mut Values,
        at: Instant,
        numbers: &mut Vec<Option<f64>>,
        failed: &mut Vec<usize>,
    ) -> Vec<Unwritten> {
        let mut unwritten = Vec::new();
        let Some((voice, track, clip)) = self.voices.iter().find(|v| v.id == voice).and_then(|v| {
            Some((
                v,
                self.project.track(v.track)?,
                self.project.clip(v.track, v.slot)?,
            ))
        }) else {
            return unwritten;
        };
        let on = (&*self.project, track);
        for (index, hit) in hits.iter().enumerate() {
            let plays = hit
                .switch
                .is_none_or(|device| values.device_on(track.id, device, at, 0.0));
            let block = track.hit_lines(clip, &hit.lane);
            for (line, what) in &hit.lines {
                let line = *line;
                if let RunLine::Read(reads) = what {
                    // A late line reads where the writes above it stand.
                    let at = values.write_instant(at);
                    numbers.extend(reads.iter().map(|read| read.number(values, at)));
                    continue;
                }
                let setter = block.and_then(|block| block.setter(line));
                let Some(setter) = setter.filter(|_| plays) else {
                    continue;
                };
                if setters::run(on, setter, &hit.draw, values, at) {
                    continue;
                }
                failed.push(index);
                if voice
                    .reported_skip
                    .contains(&(lane_hash(&hit.lane), line + 1))
                {
                    continue;
                }
                let (part, why) = setters::unwritten(on, setter, &hit.draw, values, at);
                let report = skipped(track, (clip, &hit.lane), (line, &setter.text()), part, why);
                unwritten.push((voice.id, hit.lane.clone(), line, report));
            }
        }
        unwritten
    }

    /// Note that `line` of the lane was reported, for the rest of this launch. False where it had
    /// been: two hits on one beat may both have met it.
    pub(super) fn note_unwritten(&mut self, voice: u64, lane: &HitRef, line: usize) -> bool {
        let key = (lane_hash(lane), line + 1);
        self.voices
            .iter_mut()
            .find(|v| v.id == voice)
            .is_some_and(|voice| {
                let first = !voice.reported_skip.contains(&key);
                if first {
                    voice.reported_skip.push(key);
                }
                first
            })
    }
}

#[cfg(test)]
pub(super) mod tests;
