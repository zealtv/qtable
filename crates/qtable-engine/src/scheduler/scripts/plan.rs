//! A script's messages as planned sends. The plan says only when one goes and where: the message itself
//! is built as it is sent, so that a plan made again builds none twice.
use super::ramps::RampSend;
use super::voice::{Held, Past};
use super::{VoiceScript, delay};
use crate::clock::TempoClock;
use crate::model::{BeatTime, Draw, Expression, Message, Project, ReadReference, TrackId};
use crate::scheduler::{DueEvent, PlannedAction, Planner, Voice};
use crate::script::Emit;
use crate::sender::hit_packet;
use rosc::OscPacket;
use std::cell::Cell;
use std::sync::Arc;
use std::time::Instant;

impl Planner {
    /// The next message of `voice`'s script, to the output it is due at first. None is planned at or after
    /// the clip's own end, a cutoff or a stop.
    pub(in crate::scheduler) fn next_script(
        &self,
        voice: &Voice,
        clock: &impl TempoClock,
        now: Instant,
    ) -> Option<DueEvent> {
        let script = voice.script.as_ref()?;
        #[cfg(test)]
        super::LOOKS.set(super::LOOKS.get() + 1);
        if script.is_empty() {
            return None;
        }
        let clip = self.project.clip(voice.track, voice.slot)?;
        let stop = self.stops.get(&voice.track).map(|stop| stop.beat);
        let end = voice.timeline(clip).end().into_iter().chain(stop).min();
        let outputs = self.project.sending_outputs(voice.track);
        let due = outputs.filter_map(|output| {
            let number = script.cursor(output.id);
            let (_, emit) = script.message(number)?;
            let beat = script.origin.plus(emit.at.0)?;
            if end.is_some_and(|end| beat >= end) {
                return None;
            }
            let delay = self.project.send_delay_ms(voice.track, output.id);
            let at = delay::shift(script.instant(emit.at, clock)?, delay)?;
            Some((at, output.id, number))
        });
        let due = due.map(|(at, output, number)| (at, Some(output), number, None));
        let set = script.next_set().and_then(|(number, emit)| {
            let beat = script.origin.plus(emit.at.0)?;
            let over = end.is_some_and(|end| beat >= end);
            (!over).then_some((script.instant(emit.at, clock)?, None, number, None))
        });
        // Of those at one instant a ramp ends before the next mark begins, the rows go from the top, and a
        // row's setters before its messages.
        let all = self.next_ramps(voice, script, (clock, now));
        let all = all.chain(set).chain(due);
        let (at, output, number, ramp) = all.min_by_key(|(at, output, number, ramp)| {
            let row = ramp.is_none().then_some((*number, output.is_some()));
            (*at, row)
        })?;
        Some(DueEvent {
            at,
            voice: voice.id,
            cursor: number,
            action: PlannedAction::Script { output, ramp },
        })
    }

    /// Whether `voice`, whose clip has ended, has no more of its script to send.
    pub(in crate::scheduler) fn script_finished(&self, voice: &Voice) -> bool {
        let Some(script) = &voice.script else {
            return true;
        };
        let clip = self.project.clip(voice.track, voice.slot);
        let Some(end) = clip.and_then(|clip| voice.timeline(clip).end()) else {
            return true;
        };
        let ends = |at: BeatTime| script.origin.plus(at.0).is_none_or(|beat| beat >= end);
        let mut outputs = self.project.sending_outputs(voice.track).peekable();
        let set = script.next_set();
        (outputs.peek().is_none() && !script.writes())
            || self.ramps_finished(voice, script)
                && (script.is_done() || ends(script.answered()))
                && set.is_none_or(|(_, emit)| ends(emit.at))
                && outputs.all(|output| {
                    let next = script.message(script.cursor(output.id));
                    next.is_none_or(|(_, emit)| ends(emit.at))
                })
    }

    /// Go past the message `event` sent, or the setters it ran, or one send of a ramp. Whether its voice has ended, and may now be over.
    pub(in crate::scheduler) fn consume_script(
        &mut self,
        event: &DueEvent,
        (output, ramp): (Option<TrackId>, Option<RampSend>),
    ) -> bool {
        let Some(voice) = self.voices.iter_mut().find(|v| v.id == event.voice) else {
            return false;
        };
        if let Some(script) = &mut voice.script {
            let script = Arc::make_mut(script);
            if let Some(send) = ramp {
                script.ramp_sent((output, event.cursor), send, event.at);
            } else {
                script.begin_ramp(output, event.cursor, event.at);
                match output {
                    Some(output) => script.advance(output, event.cursor + 1),
                    None => script.run_to(event.cursor + 1),
                }
            }
        }
        voice.silent
    }

    /// The clock is about to forget its tempo up to `now`, or to stop: keep what places the messages
    /// before then that are still to send.
    pub(in crate::scheduler) fn leave_tempo(
        &mut self,
        clock: &impl TempoClock,
        now: Instant,
        stopped: bool,
    ) {
        let mut past = None;
        for script in self.voices.iter_mut().filter_map(|v| v.script.as_mut()) {
            let past = past.get_or_insert_with(|| Past::leaving(clock, now));
            if let Some(past) = *past {
                Arc::make_mut(script).leave(past, stopped);
            }
        }
    }

    /// The packet that `message`, a line of a row, sends through `output`, with its controls given by
    /// `read`. None where it has no address there, and an expression in it that has no value.
    pub(in crate::scheduler) fn script_packet<'a>(
        &self,
        track: TrackId,
        message: &'a Message,
        draw: Draw,
        read: ReadReference,
        output: TrackId,
    ) -> Result<Option<OscPacket>, &'a Expression> {
        let hit = message.hit_message(|| draw, read);
        let address = self
            .project
            .resolve_event_address(track, output, &hit.piece);
        let Some(address) = address else {
            return Ok(None);
        };
        let no_value = Cell::new(None);
        let packet = hit_packet(&hit, &[], &address, || draw, read, &no_value);
        match no_value.get() {
            Some(expression) => Err(expression),
            None => Ok(packet),
        }
    }
}

impl VoiceScript {
    /// What the messages of `emit`, in `held`, draw from and read: the tempo as the clock has it at their
    /// beat.
    pub(in crate::scheduler) fn draw(
        &self,
        (held, emit): (&Held, &Emit),
        clock: &impl TempoClock,
    ) -> Draw {
        let mut draw = held.stretch.draw(self.launch, emit.at, &emit.hit);
        draw.time.tempo = clock.tempo_at(draw.beat).bpm();
        draw
    }

    /// The route or a delay changed at `now`: an output skips what fell behind there, as it does a
    /// clip's hits, rather than send it late all at once.
    pub(in crate::scheduler) fn rejoin(
        &mut self,
        project: &Project,
        track: TrackId,
        clock: &impl TempoClock,
        now: Instant,
    ) {
        for output in project.sending_outputs(track) {
            let delay = project.send_delay_ms(track, output.id);
            let behind = |emit: &Emit| {
                let at = self.instant(emit.at, clock);
                at.and_then(|at| delay::shift(at, delay))
                    .is_none_or(|at| at < now)
            };
            let mut next = self.cursor(output.id);
            while self.message(next).is_some_and(|(_, emit)| behind(emit)) {
                next += 1;
            }
            if next > self.cursor(output.id) {
                self.advance(output.id, next);
            }
            // A ramp goes on from here, without the frames it missed.
            let ramps = self.ramps.iter_mut();
            for ramp in ramps.filter(|ramp| ramp.output == Some(output.id)) {
                ramp.last = ramp.last.max(now);
            }
        }
    }
}
