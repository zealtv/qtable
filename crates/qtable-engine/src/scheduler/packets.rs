//! Independently ordered OSC sends for every enabled output in a route, while
//! the track is sending (`model::mixer`).
use super::references::{self, Refers};
use super::*;
use crate::model::{Clip, ClipTime, Draw, Event, HitMessage, ReadReference, SendAt, SendTime};
use crate::sender::hit_packet;
use std::cell::Cell;

#[cfg(test)]
thread_local! {
    /// How many times this thread worked out what a hit draws from.
    pub(super) static DRAWS: Cell<usize> = const { Cell::new(0) };
}

/// A hit as a voice plays it: which of its clip's hits, and the beat this pass of it falls on.
pub(super) struct PlannedHit<'a> {
    pub voice: &'a Voice,
    pub clip: &'a Clip,
    pub timeline: Timeline,
    pub place: keep_place::Place,
}

impl<'a> PlannedHit<'a> {
    pub fn event(&self) -> &'a Event {
        &self.clip.events[self.place.index]
    }
}

/// A line's planned message and what it reads, or an empty message where the line is skipped,
/// which keeps its place in the block.
type PlannedLine = (OscPacket, Option<Refers>);

/// What a hit's lines plan, `first` apart from the `rest`: most hits send one message, and those
/// go without a list.
fn planned_lines(
    first: Option<PlannedLine>,
    rest: Vec<PlannedLine>,
) -> (Option<OscPacket>, Option<Refers>) {
    let Some(first) = first else {
        return (None, None);
    };
    if rest.is_empty() {
        let (packet, refers) = first;
        let dangles = matches!(refers, Some(Refers::Dangling(_)));
        return ((!dangles).then_some(packet), refers);
    }
    let (content, reads): (Vec<_>, Vec<_>) = std::iter::once(first).chain(rest).unzip();
    (
        Some(OscPacket::Bundle(rosc::OscBundle {
            timetag: (0, 1).into(),
            content,
        })),
        Some(Refers::Block(reads.into())),
    )
}

impl Planner {
    /// The hit a planned send was made from.
    pub(super) fn planned_hit(&self, event: &DueEvent) -> Option<PlannedHit<'_>> {
        let voice = self.voices.iter().find(|v| v.id == event.voice)?;
        let clip = self.project.track(voice.track)?.clip(voice.slot)?;
        let timeline = voice.timeline(clip);
        let place = voice.place(clip, timeline, event.cursor)?;
        Some(PlannedHit {
            voice,
            clip,
            timeline,
            place,
        })
    }

    /// What `hit`'s expressions, and its chance, draw from: where its send falls. It holds no
    /// output, so every output gets the same values. A lane or Triggers row that shuffles or
    /// steps also counts its own hits before this beat, from the timeline, so a rebuilt look-ahead
    /// counts the same; the voice gathered its hits at launch (`rebase::lane_orders`). The time
    /// reads come from where the hit sits: its beat, its place in the clip's loop, the clip's time
    /// since the launch, and the clock's tempo at the beat, a scene's change still to come
    /// included. A tempo changed by hand plans the hit again.
    pub(super) fn draw_of(&self, hit: &PlannedHit, clock: &impl TempoClock) -> Draw {
        #[cfg(test)]
        DRAWS.set(DRAWS.get() + 1);
        let PlannedHit {
            voice,
            clip,
            timeline,
            place,
        } = *hit;
        let event = hit.event();
        let lane_before = voice
            .lane_order(&event.definition)
            .map_or(0, |hits| timeline.dispatched_events(clip, hits, place.at));
        SendAt {
            seed: self.project.random_seed,
            session: self.session,
            voice: voice.id,
            beat: place.drawn,
            hit: place.index,
            by_position: &voice.order,
            lane_before,
            time: SendTime::at(
                place.beat,
                clock.tempo_at(place.beat).bpm(),
                Some(ClipTime::at(
                    Region::of(clip),
                    event.position,
                    place.elapsed,
                )),
            ),
        }
        .draw_for(clip, &event.definition)
    }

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
        self.project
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
                let beat = voice.place(clip, timeline, cursor)?.beat;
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
                let place = voice.place(clip, timeline, cursor).expect("selected event");
                let event = &clip.events[place.index];
                // The hit's owner gives the piece (a Surface: its Path, its variables at the
                // values the hit pins or the Surface's, + entry path; a message lane: its path)
                // and the arguments; the route adds the rest. A hit that takes a variable from
                // its Surface is resolved again when it is sent, and a device's hit asks its
                // Device On then. A message lane belongs to no device, so it needs neither.
                // What a lane's expressions draw from is worked out at the first that asks, and
                // once for the whole hit: a hit with no expression and no chance works out none.
                let hit = PlannedHit {
                    voice,
                    clip,
                    timeline,
                    place,
                };
                let drawn = Cell::new(None);
                let draw = || {
                    drawn.get().unwrap_or_else(|| {
                        let draw = self.draw_of(&hit, clock);
                        drawn.set(Some(draw));
                        draw
                    })
                };
                // A lane's references read the values the Surface stores; playback reads them
                // again at the hit's own beat.
                let read =
                    |reference: &_| track.reference_value(&self.project.definitions, reference);
                // One that is a whole argument and selects nothing yet holds its place in the
                // packet: what it reads at the beat decides.
                let placed = |reference: &_| {
                    read(reference).map(|mut read| {
                        read.value
                            .get_or_insert(crate::model::OscArgument::Float(0.0));
                        read
                    })
                };
                // A hit its chance passes over this time is consumed on time and does nothing:
                // none of its lines sends, no Device On is asked, nothing is read again at
                // dispatch. The draw is pure, so a rebuilt look-ahead and every output skip the
                // same hits.
                let fires =
                    event.chance.is_always() || draw().fires(event.chance, &event.definition);
                let (mut follows, mut switch) = (None, None);
                let (mut first, mut rest) = (None, Vec::new());
                // Each line of the hit: its message and what it reads.
                let mut plan_line = |line: usize, mut message: HitMessage| {
                    follows = message.follows.take();
                    switch = message.switch.map(|device| (track.id, device));
                    let Some(address) =
                        self.project
                            .resolve_event_address(track.id, output.id, &message.piece)
                    else {
                        return;
                    };
                    let owner = (clip, &event.definition);
                    let place = (line, message.piece.text());
                    // A lane's message and a Triggers row's both read the Surface values on this
                    // track, at the hit's beat.
                    let mut refers = message.line.and_then(|held| {
                        references::refers(&self.project, track, owner, place, held, draw)
                    });
                    let mut packet = None;
                    if !matches!(refers, Some(Refers::Dangling(_))) {
                        let no_value = Cell::new(None);
                        // A line worked out at its beat may have no value now and one then.
                        let worked = matches!(refers, Some(Refers::Worked(_)));
                        let read: ReadReference = if worked { &read } else { &placed };
                        packet =
                            hit_packet(&message, &event.arguments, &address, draw, read, &no_value);
                        // An expression with no value reports as a dangling reference does.
                        if let Some(expression) = no_value.get().filter(|_| !worked) {
                            refers = Some(references::no_value(track, owner, place, expression));
                        }
                    }
                    let packet = match (packet, &refers) {
                        (Some(packet), _) => packet,
                        // A skipped line keeps its place, and its report, until dispatch, and so
                        // does one that has no value yet.
                        (None, Some(Refers::Dangling(_) | Refers::Worked(_))) => {
                            OscPacket::Message(rosc::OscMessage {
                                addr: address,
                                args: Vec::new(),
                            })
                        }
                        (None, _) => return,
                    };
                    if first.is_none() {
                        first = Some((packet, refers));
                    } else {
                        rest.push((packet, refers));
                    }
                };
                if fires {
                    track.each_hit_message(
                        &self.project.definitions,
                        clip,
                        &event.definition,
                        &event.variables,
                        draw,
                        &read,
                        &mut plan_line,
                    );
                }
                let (packet, refers) = planned_lines(first, rest);
                let rehearsed = voice.runs.early
                    && (follows.is_some() || refers.as_ref().is_some_and(Refers::reads))
                    && self.project.send_delay_ms(track.id, output.id) < 0.0;
                DueEvent {
                    at,
                    voice: voice.id,
                    cursor,
                    action: PlannedAction::Send {
                        output: output.id,
                        packet,
                        follows,
                        switch,
                        refers,
                        rehearsed,
                    },
                }
            })
    }

    /// When `voice` falls silent: at its clip's own end, or where another launch or a stop cuts it off while
    /// delayed hits are still to go. A track that sends nothing, muted or soloed away, falls silent too.
    pub(super) fn next_end(
        &self,
        voice: &Voice,
        clock: &impl TempoClock,
        now: Instant,
    ) -> Option<DueEvent> {
        if voice.silent {
            return None;
        }
        let clip = self.project.clip(voice.track, voice.slot)?;
        let end = (!clip.looping)
            .then(|| voice.timeline(clip).pass_end())
            .flatten()
            .filter(|&end| {
                voice.cutoff.is_none_or(|cutoff| end < cutoff)
                    && (self.stops.get(&voice.track)).is_none_or(|stop| end < stop.beat)
            })
            // An edit may put the end before the clock's last change of tempo: it is over now.
            .and_then(|end| voice.silent_deadline.or_else(|| due_at(clock, end, now)));
        let cut = voice
            .cutoff
            .filter(|_| self.tail_offset_ms(voice.track) > 0.0)
            .and_then(|beat| voice.cutoff_deadline.or_else(|| clock.instant_at(beat)));
        let at = end.into_iter().chain(cut).min()?;
        Some(DueEvent {
            at,
            action: PlannedAction::TrackSilent(voice.track),
            voice: voice.id,
            cursor: voice.cursor,
        })
    }
}
