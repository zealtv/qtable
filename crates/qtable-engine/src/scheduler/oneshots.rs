//! Manual event hits, timed independently of transport and clip voices.
use super::references::{self, Owner, SkippedSend};
use super::values::Values;
use super::*;
use crate::model::{
    ClipTime, Draw, EventRef, HitMessage, HitValues, Message, MessageArgument, MessageBlock,
    MessageLine, NO_PINS, OscArgument, ReadValue, Reference, ReferenceError, SendTime, Setter,
    Track, fire_key,
};
use crate::sender::hit_packet;

/// Whether sending `message` draws: its address or an argument holds an expression.
fn message_draws(message: &Message) -> bool {
    !message.path.is_constant()
        || message
            .arguments
            .iter()
            .any(|argument| matches!(argument, MessageArgument::Expr(_)))
}

/// The report of a press that skipped the row's line `line` (counted from 0), once for every
/// output: what it read, and why that named nothing.
fn skipped_send(
    track: &Track,
    event: &EventRef,
    line: usize,
    address: &str,
    (reference, why): (String, ReferenceError),
) -> SkippedSend {
    let row = Owner::row(track, event);
    SkippedSend {
        line: row.shown_line(line),
        track: track.id,
        clip: None,
        clip_name: track
            .device(event.device)
            .and_then(|device| device.triggers())
            .and_then(|list| list.row(&event.key))
            .map_or_else(String::new, |row| match row.name.is_empty() {
                true => row.block.shown_line(),
                false => row.name.clone(),
            }),
        lane: row.key,
        address: address.into(),
        reference,
        why,
    }
}

impl Planner {
    /// Where a press falls in time, for a fired row's time reads (decided 2026-12-21): the
    /// transport's beat and tempo at `now`, and the clip playing on `track` then, read where its
    /// playhead is. With the transport stopped the beat is where it stopped and no clip plays.
    pub(super) fn fired_time(
        &self,
        clock: &impl TempoClock,
        track: TrackId,
        now: Instant,
    ) -> SendTime {
        let beat = clock.beat_at(now);
        let tempo = beat.map_or_else(|| clock.tempo(), |beat| clock.tempo_at(beat));
        let clip = beat.filter(|_| clock.is_playing()).and_then(|beat| {
            let model = self.project.track(track)?;
            if self.stops.get(&track).is_some_and(|stop| beat >= stop.beat) {
                return None;
            }
            self.voices
                .iter()
                .filter(|voice| voice.track == track && !voice.silent && voice.launch <= beat)
                .filter_map(|voice| {
                    let clip = model.clip(voice.slot)?;
                    let timeline = voice.timeline(clip);
                    timeline.end().is_none_or(|end| beat < end).then_some((
                        voice.launch,
                        clip,
                        timeline,
                    ))
                })
                .max_by_key(|(launch, ..)| *launch)
                .map(|(_, clip, timeline)| {
                    ClipTime::at(
                        Region::of(clip),
                        timeline.position_at(beat),
                        timeline.elapsed(beat),
                    )
                })
        });
        SendTime::at(beat.unwrap_or_default(), tempo.bpm(), clip)
    }
}

pub(super) struct Shot {
    pub at: Instant,
    pub track: TrackId,
    pub output: TrackId,
    pub event: EventRef,
    pub packet: OscPacket,
}

#[derive(Default)]
pub(super) struct Queue {
    shots: VecDeque<Shot>,
    /// How many times each event has been fired by hand, note or key since this scheduler took
    /// the set: a Triggers row's expressions draw from it (`Draw::fired`). Runtime only, so a
    /// load, which starts a new scheduler, starts every count again from 0.
    fires: HashMap<(TrackId, EventRef), u64>,
}

/// The value seam as a press meets it: a row with a setter line writes to it.
enum Seam<'a> {
    Read(&'a Values),
    Write(&'a mut Values),
}

impl Seam<'_> {
    fn read(&self) -> &Values {
        match self {
            Self::Read(values) => values,
            Self::Write(values) => values,
        }
    }
}

/// One press of an event, as each of its lines meets it.
struct Press<'a> {
    project: &'a Project,
    owner: &'a Track,
    event: &'a EventRef,
    /// The lines of a Triggers row; None for a Surface's event.
    block: Option<&'a MessageBlock>,
    now: Instant,
    /// When its messages read. A setter line writes past the newest write or state
    /// (`Values::write_instant`), which can stand just after the press where a clip's setter went
    /// first, so a row that writes reads there too; any other row reads at the press.
    reads_at: Instant,
    time: SendTime,
    /// One draw for every line and every output.
    draw: Draw,
}

/// What a press has done so far.
#[derive(Default)]
struct Outcome {
    /// The report of each line that did nothing, once each.
    skipped: Vec<Arc<SkippedSend>>,
    /// Whether a line that holds an expression was sent or wrote.
    drew: bool,
}

impl Outcome {
    fn skip(&mut self, report: SkippedSend) {
        // Once for the press: every output reads the same.
        if !self.skipped.iter().any(|held| held.line == report.line) {
            self.skipped.push(Arc::new(report));
        }
    }
}

impl<'a> Press<'a> {
    /// What a read of this track's Surface gives at the press.
    fn reads<'v>(&self, values: &'v Values) -> impl Fn(&Reference) -> Option<ReadValue> + 'v
    where
        'a: 'v,
    {
        let (project, owner, at) = (self.project, self.owner, self.reads_at);
        move |reference| references::read_now(values, project, owner, reference, at).ok()
    }

    /// Why line `line` does nothing at all: it reads the clip playing on the track and none does.
    fn unplayed(&self, line: usize) -> Option<(String, ReferenceError)> {
        if self.time.clip.is_some() {
            return None;
        }
        let expression = self.block?.clip_read(line)?;
        let reference = expression.text().trim().to_owned();
        let why = ReferenceError::NoClip {
            reference: reference.clone(),
        };
        Some((reference, why))
    }

    /// Run the row's setter `setter`, its line `line`, once whatever the outputs.
    fn write(&self, line: usize, setter: &Setter, values: &mut Values, outcome: &mut Outcome) {
        let on = (self.project, self.owner);
        let unwritten = match self.unplayed(line) {
            Some(unplayed) => unplayed,
            None if setters::run(on, setter, &self.draw, values, self.now) => {
                outcome.drew |= setter.value().expression().is_some();
                return;
            }
            None => setters::unwritten(on, setter, &self.draw, values, self.now),
        };
        outcome.skip(skipped_send(
            self.owner,
            self.event,
            line,
            &setter.text(),
            unwritten,
        ));
    }
}

impl Queue {
    /// Capture current field values, paths, recipients and delays when the command arrives. Each
    /// path variable takes the value automation gives it now, else the stored value, for every
    /// output alike, and so does each Surface value a Triggers row reads. A row that reads one
    /// its track doesn't have sends nothing, and the reports of what it skipped come back. `time`
    /// is where the press falls ([`Planner::fired_time`]): a line that reads the clip with none
    /// playing sends nothing and says so.
    ///
    /// For a row with no setter line: [`Queue::fire_writing`] takes any.
    pub fn fire(
        &mut self,
        set: (&Project, u64),
        values: &Values,
        fired: (TrackId, &EventRef),
        now: Instant,
        time: SendTime,
    ) -> Vec<Arc<SkippedSend>> {
        self.press(set, Seam::Read(values), fired, now, time)
    }

    /// How many messages wait to go.
    pub(super) fn waiting(&self) -> usize {
        self.shots.len()
    }

    /// `fire`, for a row whose setter lines write to `values`: the lines run top to bottom, each
    /// reading what the ones above it wrote. A setter runs once whatever the outputs, and on a
    /// muted track too, where the messages stay silent; with the row's device off nothing runs.
    pub fn fire_writing(
        &mut self,
        set: (&Project, u64),
        values: &mut Values,
        fired: (TrackId, &EventRef),
        now: Instant,
        time: SendTime,
    ) -> Vec<Arc<SkippedSend>> {
        self.press(set, Seam::Write(values), fired, now, time)
    }

    fn press(
        &mut self,
        (project, session): (&Project, u64),
        mut values: Seam,
        (track, event): (TrackId, &EventRef),
        now: Instant,
        time: SendTime,
    ) -> Vec<Arc<SkippedSend>> {
        let mut outcome = Outcome::default();
        let Some(owner) = project.track(track) else {
            return outcome.skipped;
        };
        let sends = project.track_sends(track);
        let block = owner.event_lines(event);
        let writes = block.filter(|block| {
            block.writes() && values.read().device_on(track, event.device, now, 0.0)
        });
        if !sends && writes.is_none() {
            return outcome.skipped;
        }
        // The count moves on only for a fire that queued a line holding an expression, or wrote by
        // one: a fire that does nothing, or runs only its plain lines, spends no value of a
        // `shuffle` round, and a plain event keeps no count.
        let count = self
            .fires
            .get(&(track, event.clone()))
            .copied()
            .unwrap_or(0);
        let press = Press {
            project,
            owner,
            event,
            block,
            now,
            reads_at: match writes {
                Some(_) => values.read().write_instant(now),
                None => now,
            },
            time,
            draw: Draw::fired(project.random_seed, session, fire_key(track, event), count).at(time),
        };
        let draw = || press.draw;
        match (writes, &mut values) {
            // Line by line, since what a line reads may be what the one above it wrote.
            (Some(block), Seam::Write(values)) => {
                for (line, held) in block.lines.iter().enumerate() {
                    match held {
                        MessageLine::Setter(setter) => {
                            press.write(line, setter, values, &mut outcome);
                        }
                        MessageLine::Message(_) if sends => {
                            let read = press.reads(values);
                            if let Some(message) = owner.event_line(event, line, draw, &read) {
                                self.queue_line(&press, values, line, message, &mut outcome);
                            }
                        }
                        MessageLine::Message(_) | MessageLine::Comment(_) => {}
                    }
                }
            }
            (_, values) if sends => {
                let values = values.read();
                let read = press.reads(values);
                let definitions = &project.definitions;
                for (line, message) in
                    owner.event_messages(definitions, event, &NO_PINS, draw, &read)
                {
                    if !self.queue_line(&press, values, line, message, &mut outcome) {
                        break;
                    }
                }
            }
            _ => {}
        }
        if outcome.drew {
            self.fires.insert((track, event.clone()), count + 1);
        }
        outcome.skipped
    }

    /// Queue one message of a press for each output it reaches. False where the Surface it belongs
    /// to is gone, which ends the press.
    fn queue_line<'a>(
        &mut self,
        press: &Press<'a>,
        values: &Values,
        line: usize,
        mut message: HitMessage<'a>,
        outcome: &mut Outcome,
    ) -> bool {
        let Press {
            project,
            owner,
            event,
            now,
            reads_at,
            ..
        } = *press;
        let (track, definitions) = (owner.id, &project.definitions);
        let report = |message: &HitMessage, unread| {
            skipped_send(owner, event, line, message.piece.text(), unread)
        };
        if let Some(unplayed) = press.unplayed(line) {
            outcome.skip(report(&message, unplayed));
            return true;
        }
        let draw = || press.draw;
        let read_now = |reference: &Reference| {
            references::read_now(values, project, owner, reference, reads_at)
        };
        let read = press.reads(values);
        // What strands a line on its track stops it before anything is worked out.
        let stranded = message
            .line
            .and_then(|held| owner.message_strands(definitions, held));
        // A Surface's path variables, and the current values a Bang sends, are the Surface's own.
        let surface = || owner.surface_view(definitions, event.device);
        if let Some(parameter) = &message.follows {
            let Some(surface) = surface() else {
                return false;
            };
            let pins = super::following::sampled_pins(
                (values, None),
                parameter,
                &surface,
                &NO_PINS,
                reads_at,
            );
            let Some(pinned) = owner.event_message(definitions, event, &pins, draw, &read) else {
                return false;
            };
            message = pinned;
        }
        let arguments: Vec<OscArgument> = match message.values {
            HitValues::OnHit(fields) => {
                let Some(surface) = surface() else {
                    return false;
                };
                fields
                    .iter()
                    .map(|field| surface.current_argument(&event.key, field))
                    .collect()
            }
            HitValues::OnEvent(_) | HitValues::OnLane(..) => Vec::new(),
        };
        for output in project.routed_outputs(track).filter(|o| o.mixer.active) {
            let Some(address) = project.resolve_event_address(track, output.id, &message.piece)
            else {
                continue;
            };
            let offset = project.send_delay_ms(track, output.id);
            let Some(at) = delay::shift(now, offset.max(0.0)) else {
                continue;
            };
            let no_value = std::cell::Cell::new(None);
            let packet = match stranded {
                Some(_) => None,
                None => hit_packet(&message, &arguments, &address, draw, &read, &no_value),
            };
            let Some(packet) = packet else {
                let unread = stranded
                    .clone()
                    .or_else(|| Some(references::why_unread(no_value.get()?, read_now)));
                if let Some(unread) = unread {
                    outcome.skip(report(&message, unread));
                }
                continue;
            };
            outcome.drew |= message.line.is_some_and(message_draws);
            let index = self.shots.partition_point(|shot| shot.at <= at);
            self.shots.insert(
                index,
                Shot {
                    at,
                    track,
                    output: output.id,
                    event: event.clone(),
                    packet,
                },
            );
        }
        true
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.shots.front().map(|shot| shot.at)
    }

    /// Every queued hit's due instant, earliest first.
    pub fn due_times(&self) -> impl Iterator<Item = Instant> + '_ {
        self.shots.iter().map(|shot| shot.at)
    }

    /// Cancel removed sources and recipients before a later edit can reuse their ids, and hits
    /// whose valve closed: a quick mute and unmute must not resurrect an old press.
    pub fn prune(&mut self, project: &Project) {
        // A removed event's count goes with it.
        self.fires
            .retain(|(track, event), _| project.event(*track, event).is_some());
        self.shots.retain(|shot| {
            project.event(shot.track, &shot.event).is_some()
                && project.track_sends(shot.track)
                && project
                    .destination(shot.output)
                    .is_some_and(Track::accepts_sends)
        });
    }

    /// The one-shot to dispatch now: the earliest due, but clip actions win ties.
    pub fn due(&self, now: Instant, clip_at: Option<Instant>) -> Option<&Shot> {
        self.shots
            .front()
            .filter(|shot| shot.at <= now && clip_at.is_none_or(|clip| clip > shot.at))
    }

    /// Take the one-shot `due` names.
    pub fn pop_due(&mut self, now: Instant, clip_at: Option<Instant>) -> Option<Shot> {
        self.due(now, clip_at)?;
        self.shots.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Track 1 of the scheduler fixture with a Triggers list (device 50): `/r {rand(0, 127)}`
    /// (t1, which draws) and `/plain 1` (t2).
    fn with_list() -> (Project, TrackId, EventRef, EventRef) {
        let mut project = super::super::tests::project(0.0, true);
        let mut list = crate::model::TriggersDevice::default();
        for text in ["/r {rand(0, 127)}", "/plain 1"] {
            let row = crate::model::TriggerRow::parse(list.fresh_key(), "", text).unwrap();
            list.entries.push(row);
        }
        project.tracks[0].devices.push(crate::model::Device::new(
            crate::model::DeviceId(50),
            crate::model::DeviceKind::Triggers(list),
        ));
        let row = |key: &str| EventRef {
            device: crate::model::DeviceId(50),
            key: crate::model::EntryKey(key.into()),
        };
        let track = project.tracks[0].id;
        (project, track, row("t1"), row("t2"))
    }

    /// A fire spends a draw only when it queues a send that draws one: one that sends nothing
    /// (no output) leaves the count where it was, a row with no expression keeps no count, and
    /// a removed row's count goes at the next prune.
    #[test]
    fn only_a_sent_fire_that_draws_moves_its_rows_count_and_prune_drops_a_removed_rows() {
        let (mut project, track, drawn, plain) = with_list();
        let now = Instant::now();
        let mut queue = Queue::default();
        let count =
            |queue: &Queue, event: &EventRef| queue.fires.get(&(track, event.clone())).copied();
        let first = |queue: &mut Queue| {
            let OscPacket::Message(message) = queue.pop_due(now, None).unwrap().packet else {
                panic!("one message")
            };
            message.args
        };
        // Routed nowhere: nothing is queued and nothing counted.
        let route = project.tracks[0].route.clone();
        project.tracks[0].route = crate::model::Route::Outputs(vec![]);
        for _ in 0..3 {
            queue.fire(
                (&project, 0),
                &Default::default(),
                (track, &drawn),
                now,
                Default::default(),
            );
        }
        assert!(queue.deadline().is_none());
        assert_eq!(count(&queue, &drawn), None);
        // Routed again, the first send draws what a fresh count draws.
        project.tracks[0].route = route;
        queue.fire(
            (&project, 0),
            &Default::default(),
            (track, &drawn),
            now,
            Default::default(),
        );
        let mut fresh = Queue::default();
        fresh.fire(
            (&project, 0),
            &Default::default(),
            (track, &drawn),
            now,
            Default::default(),
        );
        assert_eq!(first(&mut queue), first(&mut fresh));
        assert_eq!(count(&queue, &drawn), Some(1));
        queue.fire(
            (&project, 0),
            &Default::default(),
            (track, &plain),
            now,
            Default::default(),
        );
        assert!(queue.pop_due(now, None).is_some(), "the plain row sends");
        assert_eq!(count(&queue, &plain), None, "and keeps no count");
        // The drawing row removed: its count goes with it.
        let crate::model::DeviceKind::Triggers(list) =
            &mut project.tracks[0].devices.last_mut().unwrap().kind
        else {
            unreachable!()
        };
        list.entries.remove(0);
        queue.prune(&project);
        assert!(queue.fires.is_empty());
    }

    /// A block's line that reads the clip sends nothing when no clip plays the press, and spends
    /// no draw, though its other lines go.
    #[test]
    fn a_line_skipped_for_a_clip_read_moves_no_count() {
        let (mut project, track, _, _) = with_list();
        let crate::model::DeviceKind::Triggers(list) =
            &mut project.tracks[0].devices.last_mut().unwrap().kind
        else {
            unreachable!()
        };
        let mut fired = |text: &str| {
            let key = list.fresh_key();
            list.entries
                .push(crate::model::TriggerRow::parse(key.clone(), "", text).unwrap());
            EventRef {
                device: crate::model::DeviceId(50),
                key,
            }
        };
        let skips = [
            fired("/plain 1\n/{round(clip.beat)}/x 1"),
            fired("/plain 1\n/x {clip.phase}"),
        ];
        let draws = fired("/n {hit.n}\n/x {clip.phase}");
        let now = Instant::now();
        let mut queue = Queue::default();
        for (row, count) in [(&skips[0], None), (&skips[1], None), (&draws, Some(1))] {
            let skipped = queue.fire(
                (&project, 0),
                &Default::default(),
                (track, row),
                now,
                Default::default(),
            );
            assert_eq!(skipped.len(), 1, "the clip read says so");
            assert!(queue.pop_due(now, None).is_some(), "the other line goes");
            assert_eq!(
                queue.fires.get(&(track, row.clone())).copied(),
                count,
                "{row:?}"
            );
        }
    }

    /// `hit.n` in a fired row reads the row's count of fires: 0 on the first press, then on by one.
    #[test]
    fn a_fired_row_s_hit_n_reads_its_count_of_fires() {
        let (mut project, track, _, _) = with_list();
        let crate::model::DeviceKind::Triggers(list) =
            &mut project.tracks[0].devices.last_mut().unwrap().kind
        else {
            unreachable!()
        };
        let key = list.fresh_key();
        list.entries.push(
            crate::model::TriggerRow::parse(key.clone(), "", "/{hit.n % 2}/n {hit.n}").unwrap(),
        );
        let row = EventRef {
            device: crate::model::DeviceId(50),
            key,
        };
        let now = Instant::now();
        let mut queue = Queue::default();
        let mut sent = Vec::new();
        for _ in 0..4 {
            queue.fire(
                (&project, 0),
                &Default::default(),
                (track, &row),
                now,
                Default::default(),
            );
            let OscPacket::Message(message) = queue.pop_due(now, None).unwrap().packet else {
                panic!("one message")
            };
            sent.push((
                message.addr.rsplit('/').nth(1).unwrap().to_owned(),
                message.args,
            ));
        }
        let expected: Vec<_> = (0..4)
            .map(|n| ((n % 2).to_string(), vec![rosc::OscType::Int(n)]))
            .collect();
        assert_eq!(sent, expected);
    }

    #[test]
    fn queue_orders_fanout_keeps_equal_instants_and_captures_packets() {
        let mut project = super::super::tests::project(200.0, true);
        let track = project.tracks[0].id;
        let event = project.tracks[0].slots[0].clip.as_ref().unwrap().events[0]
            .definition
            .clone();
        let first_output = project.outputs[0].id;
        let mut other = project.outputs[0].clone();
        other.id = TrackId(999);
        other.delay_ms = -500.0;
        project.outputs.push(other);
        project.tracks[0].route = crate::model::Route::Outputs(vec![first_output, TrackId(999)]);
        let now = Instant::now();
        let mut queue = Queue::default();
        queue.fire(
            (&project, 0),
            &Default::default(),
            (track, event.event().unwrap()),
            now,
            Default::default(),
        );
        queue.fire(
            (&project, 0),
            &Default::default(),
            (track, event.event().unwrap()),
            now,
            Default::default(),
        );
        assert_eq!(queue.deadline(), Some(now));
        assert!(queue.pop_due(now, Some(now)).is_none(), "clips win ties");
        for _ in 0..2 {
            let shot = queue.pop_due(now, None).unwrap();
            assert_eq!(shot.output, TrackId(999));
            assert_eq!(shot.at, now);
        }
        let at = now + Duration::from_millis(200);
        assert_eq!(queue.deadline(), Some(at));
        assert!(queue.pop_due(at - Duration::from_nanos(1), None).is_none());
        project
            .event_def_mut(TrackId(1), event.event().unwrap())
            .unwrap()
            .path = crate::model::OscAddress::Absolute("/changed".into());
        project.tracks[0].delay_ms = 900.0;
        project.tracks[0].devices[0].active = false;
        project.tracks[0].route = crate::model::Route::Outputs(vec![]);
        queue.prune(&project);
        for _ in 0..2 {
            let shot = queue.pop_due(at, None).unwrap();
            assert_eq!(shot.output, first_output);
            assert_eq!(shot.at, at);
            let OscPacket::Message(message) = shot.packet else {
                panic!("one message")
            };
            assert_ne!(message.addr, "/changed");
        }
        assert!(queue.deadline().is_none());
    }

    #[test]
    fn prune_cancels_hits_whose_source_or_destination_closed_and_reopening_keeps_them_gone() {
        let mut project = super::super::tests::project(200.0, true);
        let track = project.tracks[0].id;
        let event = project.tracks[0].slots[0].clip.as_ref().unwrap().events[0]
            .definition
            .clone();
        let first_output = project.outputs[0].id;
        let mut other = project.outputs[0].clone();
        other.id = TrackId(999);
        project.outputs.push(other);
        project.tracks[0].route = crate::model::Route::Outputs(vec![first_output, TrackId(999)]);
        let now = Instant::now();
        let at = now + Duration::from_millis(200);
        let mut queue = Queue::default();
        let close: [fn(&mut Project); 3] = [
            |p| p.tracks[0].mixer.active = false,
            |p| {
                let mut soloed = Track::new(TrackId(2), "Solo", p.scenes.len());
                soloed.mixer.solo = true;
                p.tracks.push(soloed);
            },
            |p| p.outputs[0].mixer.active = false,
        ];
        for (case, close) in close.into_iter().enumerate() {
            queue.fire(
                (&project, 0),
                &Default::default(),
                (track, event.event().unwrap()),
                now,
                Default::default(),
            );
            let mut closed = project.clone();
            close(&mut closed);
            queue.prune(&closed);
            // Reopening at once finds the cancelled hits gone.
            queue.prune(&project);
            if case == 2 {
                // Only the closed destination's hit goes; the other output keeps its own.
                assert_eq!(queue.pop_due(at, None).unwrap().output, TrackId(999));
            }
            assert!(queue.deadline().is_none(), "case {case}");
        }
    }

    #[test]
    fn prune_cancels_removed_tracks_and_only_the_removed_fanout_recipient() {
        let mut project = super::super::tests::project(200.0, true);
        let track = project.tracks[0].id;
        let event = project.tracks[0].slots[0].clip.as_ref().unwrap().events[0]
            .definition
            .clone();
        let first_output = project.outputs[0].id;
        let mut other = project.outputs[0].clone();
        other.id = TrackId(999);
        project.outputs.push(other);
        project.tracks[0].route = crate::model::Route::Outputs(vec![first_output, TrackId(999)]);
        let now = Instant::now();
        let mut queue = Queue::default();
        queue.fire(
            (&project, 0),
            &Default::default(),
            (track, event.event().unwrap()),
            now,
            Default::default(),
        );
        project.outputs.remove(0);
        queue.prune(&project);
        let at = now + Duration::from_millis(200);
        assert_eq!(queue.deadline(), Some(at));
        assert_eq!(queue.pop_due(at, None).unwrap().output, TrackId(999));
        assert!(queue.deadline().is_none());

        queue.fire(
            (&project, 0),
            &Default::default(),
            (track, event.event().unwrap()),
            now,
            Default::default(),
        );
        let removed = project.tracks.remove(0);
        queue.prune(&project);
        project.tracks.push(removed);
        queue.prune(&project);
        assert!(queue.deadline().is_none());
    }
}
