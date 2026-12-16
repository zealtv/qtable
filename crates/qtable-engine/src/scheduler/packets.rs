//! Independently ordered OSC sends for every enabled output in a route, while
//! the track is sending (`model::mixer`).
use super::*;
use crate::model::{HitRef, SendAt};
use crate::sender::hit_packet;

impl Planner {
    pub(super) fn next_packet(&self, voice: &Voice, clock: &impl TempoClock) -> Option<DueEvent> {
        let track = self.project.track(voice.track)?;
        if !self.project.track_sends(track.id) {
            return None;
        }
        let clip = track.clip(voice.slot)?;
        let timeline = voice.timeline(clip);
        // Pick the winner from cheap per-output data, then build one packet.
        // Outputs on the same beat share one (binary-search) clock lookup.
        let mut musical: Option<(BeatTime, Option<Instant>)> = None;
        let packet = self
            .project
            .resolved_route(track.id)
            .iter()
            .enumerate()
            .filter_map(|(position, id)| Some((position, self.project.destination(*id)?)))
            .filter(|(_, output)| output.accepts_sends())
            .filter_map(|(position, output)| {
                let cursor = voice
                    .output_cursors
                    .get(&output.id)
                    .copied()
                    .unwrap_or(voice.cursor);
                let (_, beat) = timeline.event_at(clip, &voice.order, cursor)?;
                if voice.cutoff.is_some_and(|cutoff| beat >= cutoff)
                    || self
                        .stops
                        .get(&voice.track)
                        .is_some_and(|stop| beat >= stop.beat)
                {
                    return None;
                }
                let at = self
                    .deadlines
                    .get(&(voice.id, cursor, output.id))
                    .copied()
                    .or_else(|| {
                        let due = match musical {
                            Some((cached, due)) if cached == beat => due,
                            _ => {
                                let due = clock.instant_at(beat);
                                musical = Some((beat, due));
                                due
                            }
                        };
                        delay::shift(due?, self.project.send_delay_ms(track.id, output.id))
                    })?;
                Some((at, position, output, cursor))
            })
            .min_by_key(|(at, position, ..)| (*at, *position))
            .map(|(at, _, output, cursor)| {
                let (index, beat) = timeline
                    .event_at(clip, &voice.order, cursor)
                    .expect("selected event");
                let event = &clip.events[index];
                // The hit's owner gives the piece (a Target: its Path, its variables at the
                // values the hit pins or the Target's, + entry path; a message lane: its path)
                // and the arguments; the route adds the rest. A hit that takes a variable from
                // its Target is resolved again when it is sent, and a device's hit asks its
                // Device On then. A message lane belongs to no device, so it needs neither.
                // A lane's expressions draw from where this send falls, worked out only
                // when the message holds one; the key holds no output, so every output gets
                // the same values. A lane that shuffles or steps also counts its own hits
                // before this beat, from the timeline, so a rebuilt look-ahead counts the same.
                let draw = || {
                    let lane_before = match &event.definition {
                        HitRef::Message(key) => voice
                            .lane_order(key)
                            .map_or(0, |hits| timeline.dispatched_events(clip, hits, beat)),
                        HitRef::Event(_) => 0,
                    };
                    SendAt {
                        seed: self.project.random_seed,
                        session: self.session,
                        voice: voice.id,
                        beat,
                        hit: index,
                        by_position: &voice.order,
                        lane_before,
                    }
                    .draw_for(clip, &event.definition)
                };
                let (packet, follows, switch) = match track.hit_message(
                    &self.project.definitions,
                    clip,
                    &event.definition,
                    &event.variables,
                    draw,
                ) {
                    Some(message) => (
                        self.project
                            .resolve_event_address(track.id, output.id, &message.piece)
                            .map(|address| hit_packet(&message, &event.arguments, &address, draw)),
                        message.follows,
                        message.switch.map(|device| (track.id, device)),
                    ),
                    None => (None, None, None),
                };
                DueEvent {
                    at,
                    voice: voice.id,
                    cursor,
                    action: PlannedAction::Send {
                        output: output.id,
                        packet,
                        follows,
                        switch,
                    },
                }
            });
        let silence = if !clip.looping && !voice.silent {
            let end = timeline.pass_end()?;
            if voice.cutoff.is_some_and(|cutoff| end >= cutoff)
                || self
                    .stops
                    .get(&voice.track)
                    .is_some_and(|stop| end >= stop.beat)
            {
                None
            } else {
                voice
                    .silent_deadline
                    .or_else(|| clock.instant_at(end))
                    .map(|at| DueEvent {
                        at,
                        action: PlannedAction::TrackSilent(track.id),
                        voice: voice.id,
                        cursor: voice.cursor,
                    })
            }
        } else {
            None
        };
        let cutoff_silence = if !voice.silent && self.tail_offset_ms(voice.track) > 0.0 {
            voice
                .cutoff
                .and_then(|beat| voice.cutoff_deadline.or_else(|| clock.instant_at(beat)))
                .map(|at| DueEvent {
                    at,
                    action: PlannedAction::TrackSilent(voice.track),
                    voice: voice.id,
                    cursor: voice.cursor,
                })
        } else {
            None
        };
        packet
            .into_iter()
            .chain(silence)
            .chain(cutoff_silence)
            .min_by_key(|e| e.at)
    }
}
