//! A row's ramp, opened out (`hit.ramp`): its first number goes as the mark's own message does, then one on
//! each tick of the output's frame grid, its delay added, and the last number as the ramp ends. Only the
//! scheduler knows the frames, so a script gives one emit for the whole. The row's setters run the same way,
//! with no delay, on the frames of the track's fastest output.
use super::sets::RowHit;
use super::voice::{Held, RAMP_TURN};
use super::{VoiceScript, delay};
use crate::clock::TempoClock;
use crate::model::{
    BeatTime, Draw, FRAME_RATE, MessageBlock, Project, SendTime, TICKS_PER_BEAT, TrackId,
};
use crate::scheduler::ahead::Ahead;
use crate::scheduler::late::LATE_SEND_MARGIN;
use crate::scheduler::output_stage::frame::FrameGrid;
use crate::scheduler::{DueEvent, PlannedAction, Planner, Voice};
use crate::script::Emit;
use std::time::{Duration, Instant};

/// How long after its end a ramp is kept that nothing sends. A frame comes once a second at the least.
const LEFT: Duration = Duration::from_secs(3);

/// Which of a ramp's sends after its first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RampSend {
    /// On a frame.
    Tick,
    /// The last number; or nothing, where something stopped the ramp before it.
    End,
}

/// A ramp under way: to one output, or with none the setters of its row.
#[derive(Clone)]
pub(in crate::scheduler) struct Ramping {
    pub output: Option<TrackId>,
    /// Its mark's message, among those the voice has been given.
    pub number: u64,
    /// The answer it came in, which its voice may have let go of.
    pub held: Held,
    pub emit: Emit,
    /// When it last sent, as the output hears it.
    pub last: Instant,
}

/// Where a ramp ends, as its output hears it.
struct Course {
    at: Instant,
    beat: BeatTime,
    /// Something stops it there, so that its last number isn't sent.
    cut: bool,
    delay: f64,
}

fn length(emit: &Emit) -> f64 {
    emit.hit.length * TICKS_PER_BEAT as f64
}

impl Ramping {
    /// The tick it ends on, since the origin: never past that of a mark that follows it, which was rounded
    /// with its own start.
    fn end(&self) -> u64 {
        let length = (length(&self.emit) + 1e-6).floor() as u64;
        self.emit.at.0.saturating_add(length)
    }

    fn is(&self, output: Option<TrackId>, number: u64) -> bool {
        (self.output, self.number) == (output, number)
    }

    /// Whether `track` still sends it.
    fn sends(&self, project: &Project, track: TrackId) -> bool {
        let sends = |to| project.sending_outputs(track).any(|output| output.id == to);
        self.output.is_none_or(sends)
    }
}

impl VoiceScript {
    /// The mark whose message `number` has gone to `output` at `at`, or whose setters have run, may begin a
    /// ramp.
    pub(super) fn begin_ramp(&mut self, output: Option<TrackId>, number: u64, at: Instant) {
        let Some((held, emit)) = self.message(number) else {
            return;
        };
        if emit.hit.ramp.is_none() {
            return;
        }
        let block = held.playable.program.line(emit.line);
        let does = |block: &MessageBlock| match output {
            Some(_) => block.messages().next().is_some(),
            None => block.writes(),
        };
        if !block.is_some_and(does) {
            return;
        }
        let ramp = Ramping {
            output,
            number,
            held: held.clone(),
            emit: emit.clone(),
            last: at,
        };
        self.ramps.push(ramp);
    }

    /// The ramps under way that set a control.
    pub(super) fn ramps_setting(&self) -> impl Iterator<Item = (&Held, &Emit)> {
        let ramps = self.ramps.iter().filter(|ramp| ramp.output.is_none());
        ramps.map(|ramp| (&ramp.held, &ramp.emit))
    }

    /// Let go of the ramps that ended long ago with no output to send them.
    pub(super) fn drop_ramps(&mut self, clock: &impl TempoClock, now: Instant) {
        let gone = |at: Instant| now.saturating_duration_since(at) > LEFT;
        let mut ramps = std::mem::take(&mut self.ramps);
        ramps.retain(|ramp| {
            let end = self.instant(BeatTime(ramp.end()), clock);
            !(gone(ramp.last) && end.is_none_or(gone))
        });
        self.ramps = ramps;
    }

    /// Go past the ramp's send at `at`.
    pub(super) fn ramp_sent(
        &mut self,
        (output, number): (Option<TrackId>, u64),
        send: RampSend,
        at: Instant,
    ) {
        match send {
            RampSend::End => self.ramps.retain(|ramp| !ramp.is(output, number)),
            RampSend::Tick => {
                let ramp = self.ramps.iter_mut().find(|ramp| ramp.is(output, number));
                if let Some(ramp) = ramp {
                    ramp.last = at;
                }
            }
        }
    }
}

impl DueEvent {
    /// Whether it is the last number of a ramp, which goes before anything else at its instant: what stops a
    /// ramp on the very beat it ends leaves it whole.
    pub(in crate::scheduler) fn ends_ramp(&self) -> bool {
        let end = Some(RampSend::End);
        matches!(self.action, PlannedAction::Script { ramp, .. } if ramp == end)
    }
}

impl Planner {
    fn course(&self, voice: &Voice, ramp: &Ramping, clock: &impl TempoClock) -> Option<Course> {
        let script = voice.script.as_ref()?;
        let clip = self.project.clip(voice.track, voice.slot)?;
        let ends = script.origin.plus(ramp.end())?;
        let stop = self.stops.get(&voice.track).map(|stop| stop.beat);
        let until = ramp
            .held
            .until
            .and_then(|until| script.origin.plus(until.0));
        let cuts = stop.into_iter().chain(voice.cutoff).chain(until);
        // What falls on the ramp's own end leaves it its last number.
        let cuts = cuts.chain(voice.timeline(clip).end());
        let cut = cuts.filter(|cut| *cut < ends).min();
        let delay = ramp.output.map_or(0.0, |output| {
            self.project.send_delay_ms(voice.track, output)
        });
        Some(Course {
            beat: cut.unwrap_or(ends),
            at: delay::shift(script.instant_of(cut.unwrap_or(ends), clock)?, delay)?,
            cut: cut.is_some(),
            delay,
        })
    }

    /// The next send of each ramp of `voice` that is under way. A frame that would be dropped as too late at
    /// `now` is passed over.
    pub(super) fn next_ramps<'a>(
        &'a self,
        voice: &'a Voice,
        script: &'a VoiceScript,
        (clock, now): (&'a impl TempoClock, Instant),
    ) -> impl Iterator<Item = (Instant, Option<TrackId>, u64, Option<RampSend>)> + 'a {
        let project = &self.project;
        let late = now.checked_sub(self.early.saturating_add(LATE_SEND_MARGIN));
        let ramps = script.ramps.iter();
        let sending = ramps.filter(|ramp| ramp.sends(project, voice.track));
        sending.filter_map(move |ramp| {
            let end = self.course(voice, ramp, clock)?.at;
            let outputs = project.sending_outputs(voice.track);
            let rates = outputs
                .filter(|output| ramp.output.is_none_or(|to| to == output.id))
                .filter_map(|output| output.output_stage());
            let rate = rates.map(|stage| stage.frame_rate).reduce(f64::max);
            let grid = FrameGrid::new(self.frames_from, rate.unwrap_or(FRAME_RATE.default));
            let tick = grid.next_tick(late.map_or(ramp.last, |late| ramp.last.max(late)));
            let tick = tick.filter(|tick| *tick < end);
            let send = tick.map_or((end, RampSend::End), |tick| (tick, RampSend::Tick));
            Some((send.0, ramp.output, ramp.number, Some(send.1)))
        })
    }

    /// The row's hit that `event` sends or sets for, the answer it came in, and what its messages draw from
    /// and read: for a ramp, as it stands at this send. None where there is nothing to do.
    pub(in crate::scheduler) fn script_hit<'a>(
        &'a self,
        event: &DueEvent,
        (output, send): (Option<TrackId>, Option<RampSend>),
        clock: &impl TempoClock,
    ) -> Option<RowHit<'a>> {
        let voice = self.voices.iter().find(|voice| voice.id == event.voice)?;
        let script = voice.script.as_ref()?;
        let Some(send) = send else {
            let (held, emit) = script.message(event.cursor)?;
            let draw = script.draw((held, emit), clock);
            return Some(RowHit {
                voice,
                held,
                emit,
                draw,
                turn: script.turn(event.cursor),
            });
        };
        let ramp = script.ramps.iter().find(|r| r.is(output, event.cursor))?;
        let (held, emit) = (&ramp.held, &ramp.emit);
        let course = self.course(voice, ramp, clock)?;
        let (at, through) = match send {
            RampSend::End if course.cut => return None,
            RampSend::End => (BeatTime(ramp.end()), 1.0),
            RampSend::Tick => {
                let at = script.ticks_at(delay::shift(event.at, -course.delay)?, clock)?;
                let gone = at.0.saturating_sub(emit.at.0) as f64;
                // Short of the last number, which goes as it ends.
                (at, (gone / length(emit).max(1.0)).min(1.0))
            }
        };
        self.ramp_hit(voice, (held, emit), (at, through), clock)
    }

    /// A ramp's row as it stands at `at`, ticks since the origin, `through` of the way.
    fn ramp_hit<'a>(
        &self,
        voice: &'a Voice,
        (held, emit): (&'a Held, &'a Emit),
        (at, through): (BeatTime, f64),
        clock: &impl TempoClock,
    ) -> Option<RowHit<'a>> {
        let script = voice.script.as_ref()?;
        // Its draws stay those of its start, and its reads are of now.
        let start = script.draw((held, emit), clock);
        let time = held.stretch.draw(script.launch, at, &emit.hit).time;
        let beat = script.origin.plus(at.0)?;
        let draw = Draw {
            time: SendTime {
                tempo: clock.tempo_at(beat).bpm(),
                ..time
            },
            row: emit.hit.read(through),
            ..start
        };
        Some(RowHit {
            voice,
            held,
            emit,
            draw,
            turn: RAMP_TURN,
        })
    }

    /// What a ramp will have set last by `beat`, to within a frame, and when. None for one that hasn't begun
    /// by then, and for a hit that is no ramp.
    pub(super) fn ramp_ahead<'a>(
        &self,
        voice: &'a Voice,
        (held, emit): (&'a Held, &'a Emit),
        beat: BeatTime,
        clock: &impl TempoClock,
    ) -> Option<(Instant, Ahead<'a>)> {
        emit.hit.ramp.as_ref()?;
        let script = voice.script.as_ref()?;
        let ramp = Ramping {
            output: None,
            number: 0,
            held: held.clone(),
            emit: emit.clone(),
            last: self.frames_from,
        };
        let by = self.course(voice, &ramp, clock)?.beat.min(beat);
        let at = BeatTime(script.origin.until(by));
        let gone = at.0.checked_sub(emit.at.0).filter(|gone| *gone > 0)?;
        let through = (gone as f64 / length(emit).max(1.0)).min(1.0);
        let hit = self.ramp_hit(voice, (held, emit), (at, through), clock)?;
        Some((script.instant(at, clock)?, Ahead::Ramp(hit)))
    }

    /// Whether `voice` has no ramp left that will end by itself.
    pub(super) fn ramps_finished(&self, voice: &Voice, script: &VoiceScript) -> bool {
        let mut ramps = script.ramps.iter();
        !ramps.any(|ramp| ramp.sends(&self.project, voice.track))
    }
}
