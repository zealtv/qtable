//! The scripts of the clips that play. They run on a thread of their own, `qtable-scripts` ([`host`]):
//! the scheduler never calls one and never waits for one. Two bounded queues join the two, with
//! `try_send` at both ends.
//!
//! - **Asking** ([`Scripts::ask`], on a pass with no hit due within a millisecond): a voice whose
//!   answers end less than [`AHEAD`] from now is asked for its next stretch, one at a time.
//! - **Receiving** ([`Scripts::receive`], as a pass opens): the answer goes to its voice.
//! - **Planning** ([`plan`]): the voice's next message, as a `PlannedAction::Script`.
//!
//! The thread starts with the first script there is to play. A set that holds none has no `Scripts`,
//! and its voices no `VoiceScript`.
mod carried;
mod controls;
mod host;
mod note;
mod place;
mod plan;
mod pool;
mod programs;
mod ramps;
mod sets;
mod stretch;
mod swap;
#[cfg(test)]
pub(super) mod tests;
mod voice;

pub use note::{ScriptNote, ScriptTrouble, Unfit};
pub(super) use place::PublishedScript;
pub use place::ScriptPlace;
pub(super) use programs::{Playable, Programs};
pub use ramps::RampSend;
pub(super) use sets::{Part, Ran, RowHit, run_row};
pub(super) use voice::VoiceScript;

use super::values::Values;
use super::{Planner, Voice, delay};
use crate::clock::{InternalClock, TempoClock};
use crate::model::{ClipId, Draw, Project};
use crate::script::Unlike;
use carried::Carried;
use host::{Answer, Ask, Dropped};
use std::io;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::thread;
use std::time::{Duration, Instant};
use stretch::{Next, outputs};

/// How long before it is due a stretch is asked for, and how long one is. As measured on 2027-01-01, the
/// least time in hand was 15.5 ms and no answer came late in 96 s.
const AHEAD: Duration = Duration::from_millis(40);
const STRETCH: Duration = Duration::from_millis(20);
/// The longest stretch a script takes.
const LONGEST: Duration = Duration::from_secs(1);
/// A run that hasn't answered for this long is ended.
const GIVE_UP: Duration = Duration::from_secs(1);
/// How many asks, and how many answers, can wait.
const QUEUE: usize = 64;
const ANSWERS_A_PASS: usize = 4;
/// How long what passes a limit is counted before it is said.
const SAY_AFTER: Duration = Duration::from_secs(1);

/// What the scheduler keeps of a run on the thread. The voice that plays it holds its number.
struct Running {
    id: u64,
    /// The reading it was last asked with.
    playable: Arc<Playable>,
    /// When the ask that is out was made.
    asked: Option<Instant>,
    over: Option<Over>,
    /// When to ask next: kept until an answer, or a change of the clock or the voices.
    due: Option<Instant>,
}

/// A run that asked for more than a limit allows: said once, when what it dropped in a second is counted,
/// or the run is over.
struct Over {
    since: Instant,
    dropped: Dropped,
    /// What to say, but for the count. None once it is said.
    note: Option<ScriptNote>,
}

impl Running {
    /// What is to be said of the limits by `now`, or as the run ends.
    fn over_by(&mut self, now: Option<Instant>) -> Option<ScriptNote> {
        let over = self.over.as_mut()?;
        let still = now.is_some_and(|now| now.saturating_duration_since(over.since) < SAY_AFTER);
        let note = over.note.take_if(|_| !still)?;
        let Dropped { own, set } = over.dropped;
        // Which limit it met, where it met both: the one it can do something about.
        let trouble = ScriptTrouble::TooMany {
            dropped: own.saturating_add(set),
            by_set: own == 0,
        };
        Some(ScriptNote { trouble, ..note })
    }
}

/// The scheduler's end of the thread.
pub(super) struct Scripts {
    asks: SyncSender<Ask>,
    answers: Receiver<Answer>,
    runs: Vec<Running>,
    /// The last run's number. None is used twice, so an answer for one that has ended finds no voice.
    serial: u64,
    /// The asks not answered yet: at most `QUEUE`, so that the answers' queue has a place for each.
    out: usize,
    /// The last look for answers found no more.
    drained: bool,
    /// When `ask` was last called.
    asked: Option<Instant>,
    /// An answer brought a message that the plan in hand reaches past.
    replan: bool,
    notes: Vec<ScriptNote>,
    /// The control values last sent to the thread. A changed snapshot always has a new address, as this
    /// end holds the one it last sent (`Generators::publish`).
    values: Option<Arc<Values>>,
    carried: Vec<Carried>,
    /// The last that was told of each clip's controls on another scale: a set may mean it so, and it isn't
    /// told again at each launch.
    scales: Vec<(ClipId, String, Unlike)>,
}

#[cfg(test)]
thread_local! {
    /// How many times this thread came to anything here: to start the scripts' thread, to ask it, to
    /// take its answers or to plan a message.
    pub(super) static LOOKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Scripts {
    /// Start the thread. It ends when this is dropped.
    pub fn spawn() -> io::Result<Self> {
        #[cfg(test)]
        LOOKS.set(LOOKS.get() + 1);
        let (asks, asked) = mpsc::sync_channel(QUEUE);
        let (answer, answers) = mpsc::sync_channel(QUEUE);
        thread::Builder::new()
            .name("qtable-scripts".into())
            .spawn(move || {
                #[cfg(target_os = "macos")]
                super::generators::priority();
                host::run(&asked, &answer);
            })?;
        Ok(Self {
            asks,
            answers,
            runs: Vec::new(),
            serial: 0,
            out: 0,
            drained: true,
            asked: None,
            replan: false,
            notes: Vec::new(),
            values: None,
            carried: Vec::new(),
            scales: Vec::new(),
        })
    }

    /// Whether the plan should be made again, for what an answer brought.
    pub fn wants_plan(&self) -> bool {
        self.replan
    }

    pub fn planned(&mut self) {
        self.replan = false;
    }

    /// The clock or the voices have changed: work out again when to ask.
    pub fn changed(&mut self) {
        for run in &mut self.runs {
            run.due = None;
        }
    }

    /// What there is to tell the user since the last call.
    pub fn notes(&mut self) -> std::vec::Drain<'_, ScriptNote> {
        self.notes.drain(..)
    }

    /// Ask for what falls due to be asked, and end the runs that no voice plays any more. Gives control
    /// values that it let go of, for another thread to free.
    pub fn ask(
        &mut self,
        planner: &mut Planner,
        clock: &InternalClock,
        values: &Arc<Values>,
        now: Instant,
    ) -> Option<Arc<Values>> {
        #[cfg(test)]
        LOOKS.set(LOOKS.get() + 1);
        // The machine stood still, not a script: the scripts' thread is given its second again.
        let last = self.asked.replace(now);
        let still = last.map_or(Duration::ZERO, |last| now.saturating_duration_since(last));
        if still > GIVE_UP {
            for asked in self.runs.iter_mut().filter_map(|run| run.asked.as_mut()) {
                *asked += still;
            }
        }
        let Planner {
            project,
            session,
            voices,
            ..
        } = planner;
        let project: &Project = project;
        let notes = &mut self.notes;
        self.runs.retain_mut(|run| {
            let plays = |voice: &Voice| {
                let script = voice.script.as_ref();
                script.is_some_and(|script| script.run == Some(run.id))
            };
            let plays = voices.iter().any(plays);
            notes.extend(run.over_by(plays.then_some(now)));
            // One a full queue can't be told of waits for the next pass.
            plays
                || matches!(
                    self.asks.try_send(Ask::End { run: run.id }),
                    Err(TrySendError::Full(_))
                )
        });
        if self.runs.is_empty() && self.values.is_some() {
            // Held for nothing, it would have every write copy the values.
            return self.values.take();
        }
        if !clock.is_playing() {
            return None;
        }
        let mut replaced = None;
        for voice in voices {
            let let_go = self.ask_for(voice, (project, *session), (clock, values), now);
            replaced = let_go.or(replaced);
        }
        replaced
    }

    fn ask_for(
        &mut self,
        voice: &mut Voice,
        (project, session): (&Project, u64),
        (clock, values): (&InternalClock, &Arc<Values>),
        now: Instant,
    ) -> Option<Arc<Values>> {
        let script = voice.script.as_ref()?;
        if script.is_idle() {
            // A text with a mistake, launched: said once.
            if let Some(unread) = script.mistake.clone() {
                let trouble = ScriptTrouble::Mistake(unread.mistake.clone());
                self.notes.extend(ScriptNote::of(project, voice, trouble));
                let script = voice.script.as_mut()?;
                Arc::make_mut(script).mistake = None;
            }
            return None;
        }
        // A run is begun as soon as its voice waits to launch, so that when to ask is worked out once.
        let id = match script.run {
            Some(id) => id,
            None => self.start(voice, (project, session), clock)?,
        };
        let playable = Arc::clone(voice.script.as_ref()?.playable.as_ref()?);
        let run = self.runs.iter_mut().find(|run| run.id == id)?;
        if let Some(asked) = run.asked {
            // Its answer may be one of those still waiting to be taken.
            if self.drained && now.saturating_duration_since(asked) > GIVE_UP {
                self.end(voice, project, ScriptTrouble::NoAnswer);
            }
            return None;
        }
        if self.out >= QUEUE || run.due.is_some_and(|due| now < due) {
            return None;
        }
        let next = Next::of(voice, project, clock)?;
        let stretch = match next.asked_by(clock, now) {
            Ok(stretch) => stretch,
            Err(due) => {
                run.due = due;
                return None;
            }
        };
        let sent = self.values.as_ref();
        let changed = playable.names_any() && !sent.is_some_and(|sent| Arc::ptr_eq(sent, values));
        let render = Ask::Render {
            run: id,
            playable: Arc::clone(&playable),
            stretch,
            asked: now,
            at: next.at,
            values: changed.then(|| Arc::clone(values)),
            outputs: outputs(project, voice.track),
        };
        self.asks.try_send(render).ok()?;
        run.asked = Some(now);
        self.out += 1;
        // Its text or its track's controls changed since the last ask.
        let before = std::mem::replace(&mut run.playable, Arc::clone(&playable));
        if !Arc::ptr_eq(&before, &playable) {
            self.say_controls(project, voice, &playable, Some(&before));
        }
        if changed {
            return self.values.replace(Arc::clone(values));
        }
        None
    }

    /// Tell of each control that `playable` names and can't read as its text has it, but for what was told of
    /// `before`.
    fn say_controls(
        &mut self,
        project: &Project,
        voice: &Voice,
        playable: &Playable,
        before: Option<&Playable>,
    ) {
        for trouble in playable.troubles(before) {
            if let ScriptTrouble::Scale { control, scale } = &trouble {
                let told = (voice.clip, control.clone(), scale.clone());
                if self.scales.contains(&told) {
                    continue;
                }
                let same = |held: &(ClipId, String, Unlike)| held.0 == told.0 && held.1 == told.1;
                self.scales.retain(|held| !same(held));
                self.scales.push(told);
            }
            self.notes.extend(ScriptNote::of(project, voice, trouble));
        }
    }

    /// Hand the script of `voice` to the thread. None where its queue is full: the next pass tries again.
    fn start(
        &mut self,
        voice: &mut Voice,
        (project, session): (&Project, u64),
        clock: &InternalClock,
    ) -> Option<u64> {
        let script = voice.script.as_mut()?;
        let id = self.serial + 1;
        let launch = Draw {
            seed: project.random_seed,
            session,
            voice: voice.id,
            beat: script.origin.wrapped(),
            ..Draw::default()
        };
        let bar = clock.meter_at(voice.launch).signature.bar_length();
        let playable = Arc::clone(script.playable.as_ref()?);
        let start = Ask::Start {
            run: id,
            playable: Arc::clone(&playable),
            bar,
            launch,
        };
        self.asks.try_send(start).ok()?;
        self.serial = id;
        let script = Arc::make_mut(script);
        (script.run, script.launch) = (Some(id), launch);
        let told = script.told.take();
        self.runs.push(Running {
            id,
            playable: Arc::clone(&playable),
            asked: None,
            over: None,
            due: None,
        });
        self.say_controls(project, voice, &playable, told.as_deref());
        Some(id)
    }

    /// The script of `voice` plays no more in this launch, and the user is told why.
    fn end(&mut self, voice: &mut Voice, project: &Project, trouble: ScriptTrouble) {
        let Some(script) = &mut voice.script else {
            return;
        };
        Arc::make_mut(script).over = true;
        self.notes.extend(ScriptNote::of(project, voice, trouble));
    }

    /// Hand each answer to its voice. `reach` is how far the plan in hand goes. True when one brought a
    /// message, so that a plan known to be empty may not be any more.
    pub fn receive(
        &mut self,
        planner: &mut Planner,
        clock: &InternalClock,
        now: Instant,
        reach: Option<Instant>,
    ) -> bool {
        #[cfg(test)]
        LOOKS.set(LOOKS.get() + 1);
        self.drained = self.out == 0;
        if self.drained {
            return false;
        }
        let (mut brought, mut ended) = (false, false);
        for _ in 0..ANSWERS_A_PASS {
            let Ok(answer) = self.answers.try_recv() else {
                self.drained = true;
                break;
            };
            self.out = self.out.saturating_sub(1);
            let mut run = self.runs.iter_mut().find(|run| run.id == answer.run);
            if let Some(run) = &mut run {
                (run.asked, run.due) = (None, None);
            }
            let project = Arc::clone(&planner.project);
            let playing = |voice: &&mut Voice| {
                let script = voice.script.as_ref();
                script.is_some_and(|script| script.run == Some(answer.run) && !script.over)
            };
            let Some(voice) = planner.voices.iter_mut().find(playing) else {
                continue;
            };
            ended |= voice.silent;
            let Some(rendered) = answer.rendered else {
                self.end(voice, &project, ScriptTrouble::Failed);
                continue;
            };
            if let Some(run) = run.filter(|_| rendered.dropped != Dropped::default()) {
                let note = || {
                    let trouble = ScriptTrouble::TooMany {
                        dropped: 0,
                        by_set: false,
                    };
                    ScriptNote::of(&project, voice, trouble)
                };
                let over = run.over.get_or_insert_with(|| Over {
                    since: now,
                    dropped: Dropped::default(),
                    note: note(),
                });
                over.dropped.own = over.dropped.own.saturating_add(rendered.dropped.own);
                over.dropped.set = over.dropped.set.saturating_add(rendered.dropped.set);
            }
            let Some(script) = voice.script.as_mut().map(Arc::make_mut) else {
                continue;
            };
            let first = rendered.emits.first().map(|emit| emit.at);
            let outputs = project.sending_outputs(voice.track).map(|output| output.id);
            script.take(answer.stretch, rendered.emits, outputs, (clock, now));
            if let Some(first) = first {
                brought = true;
                let early = delay::early(&project, voice.track);
                let at = script.instant(first, clock);
                let at = at.and_then(|at| at.checked_sub(early));
                self.replan |= reach.is_some_and(|reach| at.is_none_or(|at| at <= reach));
            }
        }
        if ended {
            // The answer a clip that has ended was kept for may hold nothing more to send.
            planner.retire_finished();
        }
        brought
    }

    /// Ask as `ask` does and wait for every answer. Whether one brought a message.
    #[cfg(test)]
    pub fn ask_and_wait(
        &mut self,
        planner: &mut Planner,
        clock: &InternalClock,
        values: &Arc<Values>,
        (now, reach): (Instant, Option<Instant>),
    ) -> bool {
        self.ask(planner, clock, values, now);
        let (waits, mut brought) = (Instant::now(), false);
        while self.out > 0 {
            brought |= self.receive(planner, clock, now, reach);
            assert!(waits.elapsed() < Duration::from_secs(5), "no answer");
            thread::yield_now();
        }
        brought
    }

    /// Whether a run is being played.
    #[cfg(test)]
    pub fn running(&self) -> usize {
        self.runs.len()
    }
}
