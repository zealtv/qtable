//! What a voice holds of its clip's script: the answers that are still to send, and how far each output
//! has sent them. They are counted apart from the clip's hits, which a script's have no place among.
use super::Playable;
use super::programs::{Read, Unread};
use super::ramps::Ramping;
use super::sets::{Part, parts};
use crate::clock::TempoClock;
use crate::model::{BeatTime, Draw, MessageBlock, TICKS_PER_BEAT, TrackId};
use crate::scheduler::timeline::Origin;
use crate::script::{Emit, Stretch};
use crate::source::KeyId;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone)]
pub(in crate::scheduler) struct VoiceScript {
    /// What plays: None where the clip's text has a mistake, or was taken away while it played.
    pub playable: Option<Arc<Playable>>,
    /// From where it plays, in ticks since the origin, and the text an edit took the place of there: it is
    /// heard until then.
    pub(super) before: (BeatTime, Option<KeyId>),
    /// An edit that waits for its beat.
    pub(super) coming: Option<Coming>,
    /// Its text was given to a clip that played with none, and nothing of it is answered yet.
    pub(super) starting: bool,
    /// What plays, where a silence ended its run: what is wrong with its controls was told of then.
    pub(super) told: Option<Arc<Playable>>,
    /// Why the text as launched plays nothing, until it is said.
    pub(super) mistake: Option<Arc<Unread>>,
    /// The beat its rows count from, fixed at the launch: before it where a Legato clip took over. The
    /// voice's own moves when the clip's speed changes, which moves the clip's hits and not the rows.
    pub origin: Origin,
    /// Its run on the scripts' thread, once begun.
    pub run: Option<u64>,
    /// The launch's keys, which the draws in its messages are made from.
    pub launch: Draw,
    /// The beat it was launched on, or came in on.
    pub(super) launched: BeatTime,
    /// The controls that what plays sets, and those an edit has lately taken from it.
    pub(super) played: Arc<[Part]>,
    /// The same with the edit that waits: what the automation goes by.
    pub sets: Arc<[Part]>,
    /// It plays no more in this launch: it failed, or gave no answer.
    pub over: bool,
    /// Ticks since the origin that its answers reach.
    answered: u64,
    /// The seconds since the origin they come to, once there is one.
    seconds: Option<f64>,
    answers: Vec<Held>,
    /// The number the next message takes.
    next: u64,
    /// The first message whose row's setters haven't run, by number.
    ran: u64,
    /// Each output's next message, by number.
    sent: Vec<(TrackId, u64)>,
    /// The lines of it said to have gone wrong: each once a launch, and again after an edit.
    said: Vec<(u16, usize)>,
    /// The controls it was said to set in vain, a lane having them.
    in_lanes: Vec<String>,
    /// The tempos the clock has forgotten, the oldest first.
    past: Vec<Past>,
    /// The ramps under way, one for each output that has sent its start.
    pub(super) ramps: Vec<Ramping>,
    /// The clock stopped: what is left goes by `past` alone, whatever the clock does next.
    stopped: bool,
}

/// What plays from `at`, ticks since the origin.
#[derive(Clone)]
pub(super) struct Coming {
    pub at: BeatTime,
    pub playable: Option<Arc<Playable>>,
}

/// An answer with something in it.
#[derive(Clone)]
pub(in crate::scheduler) struct Held {
    pub playable: Arc<Playable>,
    pub stretch: Stretch,
    first: u64,
    emits: Arc<Vec<Emit>>,
    /// Where an edit, or the clock's stop, ends the ramps in it: ticks since the origin.
    pub until: Option<BeatTime>,
}

/// A tempo the clock has left: until the beat `end`, which fell at `at`.
#[derive(Clone, Copy, Debug)]
pub(in crate::scheduler) struct Past {
    end: BeatTime,
    at: Instant,
    bpm: f64,
}

impl Past {
    /// What `clock` is about to forget, at `now`: all up to there, or up to a scene's change that has
    /// come due and isn't taken yet.
    pub fn leaving(clock: &impl TempoClock, now: Instant) -> Option<Self> {
        let beat = clock.beat_at(now)?;
        let change = clock.pending_change().map(|change| change.beat);
        let end = change.map_or(beat, |change| change.min(beat));
        Some(Self {
            end,
            at: clock.instant_at(end)?,
            bpm: clock.tempo().bpm(),
        })
    }

    fn instant(&self, beat: BeatTime) -> Option<Instant> {
        let apart = Duration::from_secs_f64(seconds(beat.0.abs_diff(self.end.0), self.bpm));
        if beat > self.end {
            self.at.checked_add(apart)
        } else {
            self.at.checked_sub(apart)
        }
    }

    /// The set's beat at `at`, a fraction of a tick lost.
    fn beat(&self, at: Instant) -> BeatTime {
        let ticks = |long: Duration| {
            (long.as_secs_f64() * self.bpm / 60.0 * TICKS_PER_BEAT as f64).round() as u64
        };
        BeatTime(match self.at.checked_duration_since(at) {
            Some(before) => self.end.0.saturating_sub(ticks(before)),
            None => self.end.0.saturating_add(ticks(at - self.at)),
        })
    }
}

fn seconds(ticks: u64, bpm: f64) -> f64 {
    ticks as f64 / TICKS_PER_BEAT as f64 * 60.0 / bpm
}

/// A ramp's turn: see `VoiceScript::turn`.
pub(super) const RAMP_TURN: Duration = Duration::from_nanos(1);

impl VoiceScript {
    /// For a launch at `launch`, counting from `origin`.
    pub fn new(playable: Option<Arc<Playable>>, origin: Origin, launch: BeatTime) -> Self {
        let played = parts(playable.as_ref(), launch);
        Self {
            launched: launch,
            sets: Arc::clone(&played),
            played,
            playable,
            before: (BeatTime(origin.until(launch)), None),
            coming: None,
            starting: false,
            told: None,
            mistake: None,
            origin,
            run: None,
            launch: Draw::default(),
            over: false,
            answered: origin.until(launch),
            seconds: None,
            answers: Vec::new(),
            next: 0,
            ran: 0,
            sent: Vec::new(),
            said: Vec::new(),
            in_lanes: Vec::new(),
            past: Vec::new(),
            ramps: Vec::new(),
            stopped: false,
        }
    }

    /// For a launch of the text that came to `read`.
    pub fn launched(read: &Read, origin: Origin, launch: BeatTime) -> Self {
        match read {
            Read::Plays(playable) => Self::new(Some(Arc::clone(playable)), origin, launch),
            Read::Mistaken(unread) => Self {
                mistake: Some(Arc::clone(unread)),
                ..Self::new(None, origin, launch)
            },
        }
    }

    /// Begin again from `origin`, for a launch that moved before anything was sent, with any edit in it.
    pub fn moved(&self, origin: Origin, launch: BeatTime) -> Self {
        Self {
            mistake: self.mistake.clone(),
            ..Self::new(self.wanted().cloned(), origin, launch)
        }
    }

    /// The edit that waits begins where it was to, and what was answered from there on is dropped. Its run
    /// is a new one. No output has sent any of what is dropped (`Planner::swap_beat`).
    pub(super) fn come_in(&mut self, bpm: f64) {
        self.sets_come_in();
        let Some(Coming { at, playable }) = self.coming.take() else {
            return;
        };
        let played = self.playable.as_ref();
        let played = played.filter(|_| !self.over && !self.is_unasked());
        let before = (at, played.map(|playable| playable.id));
        self.cut(at);
        self.go_to(at, bpm);
        self.said.clear();
        self.in_lanes.clear();
        (self.before, self.told) = (before, None);
        (self.playable, self.run, self.over) = (playable, None, false);
    }

    /// Its clip, over since `end`, may sound again from `to` on, both in ticks since the origin: nothing of the
    /// time between is asked for, sent or set. What a late output has still to send from before `end` stays. An
    /// edit that waits comes in there, as nothing plays for it to wait for.
    pub(super) fn skip(&mut self, end: BeatTime, to: BeatTime, bpm: f64) {
        self.cut(end);
        self.go_to(to, bpm);
        self.before = (to, None);
        if self.run.take().is_some() {
            self.told = self.playable.clone();
        }
        if let Some(coming) = &mut self.coming {
            coming.at = to;
            self.come_in(bpm);
        }
    }

    /// Whether what plays is silent until its next stretch, the first that is asked for since its launch or
    /// since a silence: nothing of it has gone anywhere yet.
    pub(super) fn is_unasked(&self) -> bool {
        self.run.is_none() && self.before == (self.answered(), None)
    }

    /// Drop what was answered from `at` on, and end there the ramps from before it.
    fn cut(&mut self, at: BeatTime) {
        self.end_ramps(at);
        self.ramps.retain(|ramp| ramp.emit.at < at);
        for held in &mut self.answers {
            let kept = held.emits.partition_point(|emit| emit.at < at);
            if kept < held.emits.len() {
                held.emits = Arc::new(held.emits[..kept].to_vec());
            }
        }
        self.answers.retain(|held| !held.emits.is_empty());
        self.next = self.answers.last().map_or(self.next, |held| held.end());
        for (_, sent) in &mut self.sent {
            *sent = self.next.min(*sent);
        }
        self.ran = self.next.min(self.ran);
    }

    /// Have the next stretch begin at `at`.
    fn go_to(&mut self, at: BeatTime, bpm: f64) {
        let apart = seconds(at.0.abs_diff(self.answered), bpm);
        self.seconds = self.seconds.map(|seconds| {
            if at.0 < self.answered {
                seconds - apart
            } else {
                seconds + apart
            }
        });
        self.answered = at.0;
    }

    /// Where the next stretch begins.
    pub fn answered(&self) -> BeatTime {
        BeatTime(self.answered)
    }

    /// The seconds since the origin there, at the tempo `bpm` where nothing has been asked yet.
    pub fn seconds(&self, bpm: f64) -> f64 {
        self.seconds.unwrap_or_else(|| seconds(self.answered, bpm))
    }

    /// End at `at`, ticks since the origin, every ramp that began before it or is still to begin.
    fn end_ramps(&mut self, at: BeatTime) {
        let ramps = self.ramps.iter_mut().map(|ramp| &mut ramp.held);
        for held in ramps.chain(&mut self.answers) {
            held.until = Some(held.until.map_or(at, |until| until.min(at)));
        }
    }

    /// The instant of `at`, ticks since the origin.
    pub fn instant(&self, at: BeatTime, clock: &impl TempoClock) -> Option<Instant> {
        self.instant_of(self.origin.plus(at.0)?, clock)
    }

    /// The instant of the set's beat `beat`, though the clock has forgotten its tempo.
    pub(super) fn instant_of(&self, beat: BeatTime, clock: &impl TempoClock) -> Option<Instant> {
        let now = (!self.stopped).then(|| clock.instant_at(beat)).flatten();
        now.or_else(|| {
            let past = self.past.iter().find(|past| past.end >= beat);
            past.or(self.past.last())?.instant(beat)
        })
    }

    /// The ticks since the origin at `at`, the other way about.
    pub(super) fn ticks_at(&self, at: Instant, clock: &impl TempoClock) -> Option<BeatTime> {
        let now = (!self.stopped).then(|| clock.beat_at(at)).flatten();
        let beat = now.or_else(|| {
            let past = self.past.iter().find(|past| past.at >= at);
            Some(past.or(self.past.last())?.beat(at))
        })?;
        Some(BeatTime(self.origin.until(beat)))
    }

    /// The clock is about to forget its tempo up to now, or has `stopped`.
    pub fn leave(&mut self, past: Past, stopped: bool) {
        let first = self.answers.first().and_then(|held| held.emits.first());
        let needed = first.map_or(self.answered, |emit| emit.at.0);
        // A ramp reads where it has got to, and to a late output that is behind the clock.
        let ramps = self.ramps.iter().map(|ramp| ramp.held.stretch.from.0);
        let needed = ramps.fold(needed, u64::min);
        if let Some(needed) = self.origin.plus(needed) {
            self.past.retain(|past| past.end >= needed);
        }
        self.past.push(past);
        if stopped {
            self.end_ramps(BeatTime(self.origin.until(past.end)));
        }
        self.stopped |= stopped;
    }

    /// Keep an answer, and let go of those that every one of `outputs` has sent and whose time is past at
    /// `now`. An early output is done with one long before then, and a track that is off at once, but the
    /// track may be routed elsewhere or turned on while another output could still play it.
    pub fn take(
        &mut self,
        stretch: Stretch,
        emits: Vec<Emit>,
        outputs: impl Iterator<Item = TrackId>,
        (clock, now): (&impl TempoClock, Instant),
    ) {
        self.starting = false;
        let sent = outputs.map(|output| self.cursor(output)).min();
        let sent = sent.unwrap_or(self.next);
        // Of the setters, those of a row that plays are left to run: the others of its answer never will.
        let ran = self.next_set().map_or(self.next, |(number, _)| number);
        let mut answers = std::mem::take(&mut self.answers);
        answers.retain(|held| {
            let ahead = || {
                self.instant(held.stretch.to, clock)
                    .is_some_and(|at| at > now)
            };
            held.end() > sent || (held.playable.writes && held.end() > ran) || ahead()
        });
        self.answers = answers;
        self.drop_ramps(clock, now);
        self.answered = stretch.to.0;
        self.seconds =
            Some(stretch.seconds + seconds(stretch.to.0 - stretch.from.0, stretch.tempo));
        if let Some(playable) = self.playable.as_ref().filter(|_| !emits.is_empty()) {
            let first = self.next;
            self.next += emits.len() as u64;
            self.answers.push(Held {
                playable: Arc::clone(playable),
                stretch,
                first,
                emits: Arc::new(emits),
                until: None,
            });
        }
        let comes = self.coming.as_ref().map(|coming| coming.at);
        if comes.is_some_and(|at| self.answered() >= at) {
            self.come_in(stretch.tempo);
        }
    }

    /// The number of the next message for `output`. One that has sent none begins with what is held.
    pub fn cursor(&self, output: TrackId) -> u64 {
        let first = self.answers.first().map_or(self.next, |held| held.first);
        let sent = self.sent.iter().find(|(to, _)| *to == output);
        sent.map_or(first, |(_, next)| first.max(*next))
    }

    /// The message at `number`, and the answer that holds it.
    pub fn message(&self, number: u64) -> Option<(&Held, &Emit)> {
        let held = self.answers.iter().find(|held| number < held.end())?;
        let index = usize::try_from(number.checked_sub(held.first)?).ok()?;
        Some((held, held.emits.get(index)?))
    }

    /// How long after its instant message `number` reads and sets, so that on one beat the hits of the clip go
    /// first, then the ramps that end there, then the rows from the top: as on an output that sends on time,
    /// so on one that reads later what stood then. A nanosecond each, which nothing else can tell.
    pub(super) fn turn(&self, number: u64) -> Duration {
        let Some((held, emit)) = self.message(number) else {
            return Duration::ZERO;
        };
        let index = (number - held.first) as usize;
        let above = held.emits[..index].iter().rev();
        let above = above.take_while(|before| before.at == emit.at).count() as u64;
        RAMP_TURN + Duration::from_nanos(1 + above)
    }

    /// The messages whose row sets a control and is still to run, each with its number and its answer.
    pub(super) fn sets_left(&self) -> impl Iterator<Item = (u64, &Held, &Emit)> {
        let writing = self.answers.iter().filter(|held| held.playable.writes);
        let left = writing.flat_map(|held| {
            let from = usize::try_from(self.ran.saturating_sub(held.first)).unwrap_or(usize::MAX);
            let numbered = (held.first..).zip(held.emits.iter()).skip(from);
            numbered.map(move |(number, emit)| (number, held, emit))
        });
        left.filter(|(_, held, emit)| {
            let block = held.playable.program.line(emit.line);
            block.is_some_and(MessageBlock::writes)
        })
    }

    /// The next of them.
    pub fn next_set(&self) -> Option<(u64, &Emit)> {
        let (number, _, emit) = self.sets_left().next()?;
        Some((number, emit))
    }

    /// Whether the setters of the row of message `number` have run.
    pub fn has_run(&self, number: u64) -> bool {
        number < self.ran
    }

    /// The setters of every row before message `to` have run.
    pub fn run_to(&mut self, to: u64) {
        self.ran = to.max(self.ran);
    }

    /// Whether it sets a control, or has one still to set.
    pub fn writes(&self) -> bool {
        let held = self.answers.iter().map(|held| &held.playable);
        held.chain(&self.playable).any(|playable| playable.writes)
    }

    /// Note that line `place` of the row on `line` was said to have gone wrong. False where it had been.
    pub fn say(&mut self, line: u16, place: usize) -> bool {
        let first = !self.said.contains(&(line, place));
        if first {
            self.said.push((line, place));
        }
        first
    }

    /// Note that a lane was said to have `control`. False where it had been.
    pub fn say_lane(&mut self, control: &str) -> bool {
        let first = !self.in_lanes.iter().any(|said| said == control);
        if first {
            self.in_lanes.push(control.to_owned());
        }
        first
    }

    /// Whether nothing more is asked of it: it plays nothing, or the clock has stopped.
    pub(super) fn is_done(&self) -> bool {
        self.stopped || self.is_idle()
    }

    /// Whether an edit to it is still to come in. None does once the clock has stopped.
    pub(super) fn waits(&self) -> bool {
        !self.stopped && (self.coming.is_some() || (self.starting && !self.is_idle()))
    }

    /// How many answers it holds.
    #[cfg(test)]
    pub(super) fn held(&self) -> usize {
        self.answers.len()
    }

    /// Whether there is nothing to send to any output.
    pub fn is_empty(&self) -> bool {
        self.answers.is_empty() && self.ramps.is_empty()
    }

    /// `output` has gone past every message before `to`.
    pub fn advance(&mut self, output: TrackId, to: u64) {
        match self.sent.iter_mut().find(|(sent, _)| *sent == output) {
            Some((_, next)) => *next = to.max(*next),
            None => self.sent.push((output, to)),
        }
    }

    /// Whether an output has sent any of it, or a row has set a control.
    pub fn has_sent(&self) -> bool {
        !self.sent.is_empty() || self.ran > 0
    }

    /// Have the text that `to` is a reading of read its controls as `to` does, wherever it is held.
    pub(super) fn fit(&mut self, to: &Arc<Playable>) {
        let coming = self.coming.as_mut().map(|coming| &mut coming.playable);
        let playing = coming.into_iter().chain([&mut self.playable]).flatten();
        let ramps = self.ramps.iter_mut().map(|ramp| &mut ramp.held);
        let held = self.answers.iter_mut().chain(ramps);
        let held = held.map(|held| &mut held.playable);
        for playable in playing.chain(held).filter(|held| held.text == to.text) {
            *playable = Arc::clone(to);
        }
    }
}

impl Held {
    fn end(&self) -> u64 {
        self.first + self.emits.len() as u64
    }
}
