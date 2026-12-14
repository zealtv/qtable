//! Independently ordered OSC sends for every enabled output in a route, while
//! the track is sending (`model::mixer`).
use super::*;
use crate::model::{HitRef, Lane};
use crate::sender::message_packet;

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
                let (index, _) = timeline
                    .event_at(clip, &voice.order, cursor)
                    .expect("selected event");
                let event = &clip.events[index];
                // The definition gives the piece (Target path, its variables at the values the
                // hit pins or the Target's, + entry path); the route adds the rest. A hit that
                // takes a variable from its Target is resolved again when it is sent, and every
                // hit asks its device's Device On then. A message lane supplies its whole
                // message and belongs to no device, so it needs neither following nor a switch.
                let reference = event.definition.event();
                let mut follows = None;
                let packet = match &event.definition {
                    HitRef::Event(reference) => self
                        .project
                        .event_send_following(track.id, reference, &event.variables)
                        .and_then(|(piece, trigger, following)| {
                            follows = following.then(|| {
                                super::following::variables_parameter(track.id, reference.device)
                            });
                            self.project
                                .resolve_event_address(track.id, output.id, &piece)
                                .map(|address| event_packet(event, trigger, &address))
                        }),
                    HitRef::Message(key) => clip
                        .lanes
                        .iter()
                        .filter_map(Lane::message)
                        .find(|lane| lane.key == *key)
                        .and_then(|lane| {
                            self.project
                                .resolve_event_address(track.id, output.id, &lane.path)
                                .map(|address| message_packet(lane, &address))
                        }),
                };
                DueEvent {
                    at,
                    voice: voice.id,
                    cursor,
                    action: PlannedAction::Send {
                        output: output.id,
                        packet,
                        follows,
                        switch: reference.map(|r| (track.id, r.device)),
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
