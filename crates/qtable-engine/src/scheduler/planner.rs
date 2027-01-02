//! Pure musical state, candidate generation and speculative consumption.
use super::*;
use crate::model::ParameterRef;

#[derive(Clone, Debug)]
pub enum PlannedAction {
    /// Complete parameter messages at an exact envelope discontinuity, before tied hits.
    Automate {
        output: TrackId,
        fields: Vec<crate::model::FieldRef>,
    },
    Send {
        /// Looked up in the project at dispatch, so the send follows edits to the output.
        output: TrackId,
        /// None for a hit whose event doesn't resolve: it is still consumed on time, so the
        /// voice keeps its place and sends nothing.
        packet: Option<OscPacket>,
        /// The track and device whose Device On the hit asks at its own beat when it is sent
        /// (`Values::device_on`): while the device is off the hit is consumed and sends nothing.
        /// None sends regardless.
        switch: Option<(TrackId, crate::model::DeviceId)>,
        /// The hit takes a path variable from its Surface: its address is resolved again when it
        /// is sent, at the variable's value at the hit's own beat (`Planner::following_packet`).
        /// Holds the Surface's `TARGET_PATH` parameter, built here so dispatch builds no key.
        follows: Option<ParameterRef>,
        /// The hit's message reads Surface values: each is read again at the hit's own beat when
        /// it is sent (`Planner::referring_packet`), or, where one names nothing, the hit sends
        /// nothing and reports it once per launch. None for a message that reads none.
        refers: Option<super::references::Refers>,
        /// It leaves before its beat and reads what a clip on its track may write by then, so the
        /// beats still to run are rehearsed for it (`carry::rehearse`).
        rehearsed: bool,
    },
    /// One of the messages of a clip's script: `cursor` is its number among those the voice has been
    /// given (`scripts`), and it is built as it is sent. After a hit at the same instant, and no hit waits
    /// for it.
    Script {
        /// None for the setters of its row, which run once at its own beat whatever the outputs.
        output: Option<TrackId>,
        /// Which of its ramp's sends, after the first.
        ramp: Option<scripts::RampSend>,
    },
    /// The hits of one beat that hold a setter line, for no output: `cursor` holds the beat.
    /// Carried out once, on the beat (`runs`); after an exact jump there, before its sends.
    Run {
        hits: Arc<[super::runs::RunHit]>,
    },
    TrackSilent(TrackId),
    /// Retire a cut-off voice after its positively delayed tail, including dummy clips.
    RetireVoice,
    Follow {
        track: TrackId,
        /// Original timer position, retained to validate consumption.
        beat: BeatTime,
        /// Timer position, or the current beat when stale; clamped timers are spent.
        launch_beat: BeatTime,
        /// The signature and bar origin at `launch_beat`, a scheduled scene change included.
        meter: crate::model::Meter,
        /// The instant of `launch_beat`: after the event's own where a track sends early, and
        /// what the action does then waits for the beat.
        due: Instant,
    },
    SceneFollow {
        scene: SceneId,
        /// Original timer position, retained to validate consumption.
        beat: BeatTime,
        /// Timer position, or the current beat when stale; clamped timers are spent.
        launch_beat: BeatTime,
        /// Tempo, signature and bar origin at `launch_beat`, a scheduled scene change included.
        tempo: Tempo,
        meter: crate::model::Meter,
        /// The instant of `launch_beat`, as for `Follow`.
        due: Instant,
    },
    /// A global-quantised track stop, independent of track delay.
    StopTrack(TrackId),
}

#[derive(Clone, Debug)]
pub struct DueEvent {
    /// Original deadline; mildly overdue sends run immediately, stale sends are dropped.
    pub at: Instant,
    pub action: PlannedAction,
    pub(super) voice: u64,
    pub(super) cursor: u64,
}

/// A quantised stop and the slot that asked for it, when one did: an empty one, or a deactivated
/// clip's.
#[derive(Clone, Copy, Debug)]
pub(super) struct PendingStop {
    pub beat: BeatTime,
    // Scene identity keeps the indication attached to its slot across row edits.
    pub scene: Option<SceneId>,
    /// Left by a clip deactivated while it waited to launch, at that launch point. No press of Stop
    /// asked for it, so the first press replaces it.
    pub left: bool,
    pub followed: Option<Followed>,
}

/// The follow action that queued a launch or a stop, carried out ahead of its beat. None once a press
/// by hand has made the launch or the stop its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Followed {
    /// The follow action's beat, which what it queued may come after.
    pub beat: BeatTime,
    pub by: By,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum By {
    /// The clip playing as this voice.
    Clip(u64),
    Scene,
}

/// A scene's follow action carried out ahead of its beat, still to come.
#[derive(Clone, Copy, Debug)]
pub(super) struct SceneAhead {
    pub beat: BeatTime,
    /// The scene whose follow action it is, and what it drew.
    pub scene: SceneId,
    pub queued: super::follow_choice::QueuedFollow,
    /// The scene launched last before it.
    pub last: Option<SceneId>,
}

#[derive(Clone)]
pub(super) struct Voice {
    pub(super) id: u64,
    pub(super) track: TrackId,
    pub(super) clip: ClipId,
    pub(super) slot: usize,
    pub(super) launch: BeatTime,
    pub(super) followed: Option<Followed>,
    /// Where elapsed clip time begins; before `launch` for a legato take-over.
    pub(super) origin: timeline::Origin,
    /// The voice this one takes its place over from, for a Legato launch, if that one lasts until then.
    pub(super) takes_over: Option<u64>,
    /// Where a Linked follow action counts the clip's length from: `launch`, moved with the content by
    /// a change of speed. An Unlinked one counts from `launch` whatever the speed.
    pub(super) linked_from: timeline::Origin,
    /// Legacy pass count; live Loop-off uses a content-position continuation.
    pub(super) passes: u64,
    pub(super) continuation: Option<timeline::Continuation>,
    /// Origins inherited by lanes unlinked during playback; others take the voice's `origin`.
    pub(super) envelope_origins: HashMap<crate::model::ArgumentRef, timeline::Origin>,
    pub(super) envelope_continuations: HashMap<crate::model::ArgumentRef, timeline::Continuation>,
    pub(super) cutoff: Option<BeatTime>,
    /// Musical cutoff retained across discarded clock segments and transport stops.
    pub(super) cutoff_deadline: Option<Instant>,
    pub(super) cursor: u64,
    pub(super) jumps: Arc<jumps::Jumps>,
    pub(super) jump_cursors: HashMap<TrackId, BeatTime>,
    pub(super) output_cursors: HashMap<TrackId, u64>,
    pub(super) order: Vec<usize>,
    /// The hits around the playhead at the last change of speed, until they have gone (`keep_place`).
    pub(super) kept: Vec<keep_place::Kept>,
    /// Each lane, and each Triggers row the clip hits, that shuffles or steps, with its own hits
    /// in `order`'s order: its count of hits before a beat is a shuffle's or step's k. Empty
    /// for a clip that counts nothing.
    pub(super) lane_orders: Vec<(crate::model::HitRef, Vec<usize>)>,
    /// Its hits that write, and how far it has run them.
    pub(super) runs: runs::Runs,
    pub(super) follow_done: bool,
    /// Follow choice drawn at launch; `None` only for voices armed after the fact.
    pub(super) queued: Option<follow_choice::QueuedFollow>,
    pub(super) silent: bool,
    /// The lines of this launch's hits that were skipped and have said so, each by its lane or
    /// row (`lane_hash`) and its place from 1: the report goes once per launch (`SkippedSend`).
    pub(super) reported_skip: Vec<(u64, usize)>,
    pub(super) silent_deadline: Option<Instant>,
    /// Its clip's script; None for a clip without one.
    pub(super) script: Option<Arc<scripts::VoiceScript>>,
}

impl Voice {
    /// Whether its cutoff has come by `beat`, though a second Stop has rewound the clock to before it: it
    /// never sounds again.
    pub(super) fn is_cut(&self, beat: BeatTime) -> bool {
        self.cutoff_deadline.is_some() || self.cutoff.is_some_and(|end| beat >= end)
    }

    /// Unlinked envelopes start at their own Start at each launch/retrigger; on a legato
    /// take-over they take the clip's phase, as if launched with it at its Start (Live 12).
    /// Their natural end holds a value, while the voice's end still cuts them off.
    pub(super) fn envelope_timeline(
        &self,
        clip: &crate::model::Clip,
        envelope: &crate::model::AutomationEnvelope,
    ) -> Timeline {
        match envelope.region {
            None => self.timeline(clip),
            Some(region) => Timeline::new(
                self.launch,
                self.envelope_origin(envelope),
                1,
                self.timeline(clip).end(),
                region.normalised(),
            )
            .continuing(self.envelope_continuations.get(&envelope.target).copied()),
        }
    }

    pub(super) fn envelope_origin(
        &self,
        envelope: &crate::model::AutomationEnvelope,
    ) -> timeline::Origin {
        if envelope.region.is_some() {
            self.envelope_origins
                .get(&envelope.target)
                .copied()
                .unwrap_or(self.origin)
        } else {
            self.origin
        }
    }

    /// The hits of the lane or row `key` in playback order, if it shuffles or steps.
    pub(super) fn lane_order(&self, key: &crate::model::HitRef) -> Option<&[usize]> {
        self.lane_orders
            .iter()
            .find(|(lane, _)| lane == key)
            .map(|(_, order)| order.as_slice())
    }

    pub(super) fn event_limit(&self, clip: &crate::model::Clip) -> u64 {
        self.timeline(clip).event_limit(clip, &self.order)
    }

    pub(super) fn timeline(&self, clip: &crate::model::Clip) -> Timeline {
        Timeline::new(
            self.launch,
            self.origin,
            self.passes,
            self.cutoff,
            Region::of(clip),
        )
        .continuing(self.continuation)
    }
}

/// The next event of each voice, kept between iterations of `plan()` so that
/// only a consumed voice pays for building its packet again.
struct Candidates(Vec<(u64, Option<DueEvent>)>);

impl Candidates {
    fn new(planner: &Planner, clock: &impl TempoClock, now: Instant) -> Self {
        Self(
            planner
                .voices
                .iter()
                .map(|v| (v.id, planner.next(v, clock, now)))
                .collect(),
        )
    }

    fn earliest(&self) -> Option<DueEvent> {
        self.0
            .iter()
            .filter_map(|(_, event)| event.as_ref())
            .min_by_key(|e| (e.at, scene_follow::priority(e), e.voice, e.cursor))
            .cloned()
    }

    /// Bring the cache up to date after `planner` consumed `consumed`.
    fn refresh(
        &mut self,
        planner: &Planner,
        consumed: &DueEvent,
        clock: &impl TempoClock,
        now: Instant,
    ) {
        // A clip's follow action launches, cuts off or stops on its own track alone. On an early track
        // it may find many clips waiting there, and on the others.
        if let PlannedAction::Follow { track, .. } = consumed.action {
            self.0.retain(|(id, _)| {
                let voice = planner.voices.iter().find(|v| v.id == *id);
                voice.is_some_and(|voice| voice.track != track)
            });
            let own = planner.voices.iter().filter(|v| v.track == track);
            self.0
                .extend(own.map(|v| (v.id, planner.next(v, clock, now))));
            return;
        }
        if !matches!(
            consumed.action,
            PlannedAction::Send { .. }
                | PlannedAction::Automate { .. }
                | PlannedAction::Run { .. }
                | PlannedAction::Script { .. }
                | PlannedAction::TrackSilent(_)
        ) {
            *self = Self::new(planner, clock, now);
            return;
        }
        let Some(slot) = self.0.iter().position(|(id, _)| *id == consumed.voice) else {
            return;
        };
        match planner.voices.iter().find(|v| v.id == consumed.voice) {
            Some(voice) => self.0[slot].1 = planner.next(voice, clock, now),
            None => {
                self.0.remove(slot);
            }
        }
    }
}

/// Planning has no socket, sleeps or system-clock reads. Consume only events
/// actually dispatched; lookahead is speculative and can be recalculated.
#[derive(Clone)]
pub struct Planner {
    pub(super) project: Arc<Project>,
    /// The project's scripts, as they were read.
    pub(super) programs: scripts::Programs,
    /// The clips whose scripts were edited, until the edit has come in.
    pub(super) scripts_edited: Vec<ClipId>,
    /// The readings that edits replaced, until nothing that plays holds them.
    pub(super) scripts_replaced: Vec<Arc<scripts::Playable>>,
    /// Where every output's frame grid counts from, for the ramps of the scripts.
    pub(super) frames_from: Instant,
    /// The project's rows that fire when their track stops.
    pub(super) on_stop: on_stop::Rows,
    pub(super) voices: Vec<Voice>,
    pub(super) resume_clips: Vec<(TrackId, ClipId)>,
    pub(super) rng: u64,
    /// Taken from the system once when the planner is built, as the engine starts: what the
    /// `true` expression functions mix into the set's seed. Clones (look-ahead) share it.
    pub(super) session: u64,
    pub(super) serial: u64,
    pub(super) base_lookahead: Duration,
    pub(super) lookahead: Duration,
    /// How far ahead of its beat the set's earliest track sends: zero in a set with none early.
    pub(super) early: Duration,
    pub(super) jump_deadlines: HashMap<(u64, u64, TrackId), Instant>,
    pub(super) deadlines: HashMap<(u64, u64, TrackId), Instant>,
    /// The instants of runs whose beats the clock can no longer map, by voice and beat.
    pub(super) run_deadlines: HashMap<(u64, BeatTime), Instant>,
    pub(super) stops: HashMap<TrackId, PendingStop>,
    /// The stop still to come on a track where a scene has queued a clip for after it, ahead of its beat.
    /// The clip that plays is cut off there already; this is for the report of its silence, for
    /// clients, and for Cancel Scene Launch.
    pub(super) stops_before: HashMap<TrackId, PendingStop>,
    pub(super) last_triggered_scene: Option<SceneId>,
    /// Voices the last scene launch created or reused, so Cancel Scene Launch drops
    /// only those still waiting, not clips launched by hand since.
    pub(super) scene_voices: Vec<u64>,
    pub(super) scene_queued: Option<super::follow_choice::QueuedFollow>,
    pub(super) scene_timer: Option<(SceneId, BeatTime)>,
    /// The scenes' follow actions carried out ahead, until their beats pass (`settle`).
    pub(super) scenes_ahead: Vec<SceneAhead>,
    /// The tempo and signature change of the last scene launched, for the clock to schedule. A
    /// launch by hand takes it at once (`launch_scene`); a scene follow action launches against a
    /// clock of its own, so its change waits here (`adopt_transport_change`).
    pub(super) transport_change: Option<crate::clock::TransportChange>,
    /// Late-send drops not yet handed to the meters, by `(track, output)`. `LateSends` fills it
    /// as it skips and discards; the worker drains it after each, so it stays short.
    pub(super) late_drops: Vec<LateDrop>,
}

/// `count` sends of `track` to `output` dropped as too late.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LateDrop {
    pub track: TrackId,
    pub output: TrackId,
    pub count: u64,
}

impl Planner {
    /// Take the late drops noted so far, leaving the list empty with its room kept: the next
    /// burst of drops allocates nothing on the scheduler thread.
    pub(super) fn drain_late_drops(&mut self) -> std::vec::Drain<'_, LateDrop> {
        self.late_drops.drain(..)
    }

    /// Note `count` late drops of `track` to `output`, adding to an entry already waiting.
    pub(super) fn note_late_drop(&mut self, track: TrackId, output: TrackId, count: u64) {
        if count == 0 {
            return;
        }
        match self
            .late_drops
            .iter_mut()
            .find(|d| d.track == track && d.output == output)
        {
            Some(drop) => drop.count = drop.count.saturating_add(count),
            None => self.late_drops.push(LateDrop {
                track,
                output,
                count,
            }),
        }
    }
}

impl Planner {
    pub fn new(project: Project, lookahead: Duration) -> io::Result<Self> {
        project
            .validate_stored()
            .map_err(|e| invalid(&e.to_string()))?;
        let base_lookahead = lookahead;
        let early = delay::max_early(&project)?;
        Ok(Self {
            rng: project.random_seed,
            session: crate::model::session_seed(),
            on_stop: on_stop::rows(&project),
            project: Arc::new(project),
            programs: scripts::Programs::default(),
            scripts_edited: Vec::new(),
            scripts_replaced: Vec::new(),
            frames_from: Instant::now(),
            voices: Vec::new(),
            resume_clips: Vec::new(),
            serial: 0,
            base_lookahead,
            lookahead: base_lookahead.max(early),
            early,
            deadlines: HashMap::new(),
            jump_deadlines: HashMap::new(),
            run_deadlines: HashMap::new(),
            stops: HashMap::new(),
            stops_before: HashMap::new(),
            last_triggered_scene: None,
            scene_voices: Vec::new(),
            scene_timer: None,
            scenes_ahead: Vec::new(),
            transport_change: None,
            late_drops: Vec::new(),
            scene_queued: None,
        })
    }

    pub fn lookahead(&self) -> Duration {
        self.lookahead
    }

    pub(super) fn next(
        &self,
        voice: &Voice,
        clock: &impl TempoClock,
        now: Instant,
    ) -> Option<DueEvent> {
        let packet = self
            .next_packet(voice, clock)
            .into_iter()
            .chain(self.next_end(voice, clock, now))
            .chain(self.next_jump(voice, clock))
            .chain(self.next_run(voice, clock))
            .chain(self.next_script(voice, clock, now))
            .min_by_key(|event| (event.at, scene_follow::priority(event)))
            .map(|mut event| {
                if let PlannedAction::Run { hits } = &mut event.action {
                    *hits = self.run_hits(voice, BeatTime(event.cursor), clock);
                }
                event
            });
        let retirement = voice
            .cutoff
            .and_then(|beat| voice.cutoff_deadline.or_else(|| due_at(clock, beat, now)))
            .and_then(|at| delay::shift(at, self.tail_offset_ms(voice.track)))
            .map(|at| DueEvent {
                at,
                action: PlannedAction::RetireVoice,
                voice: voice.id,
                cursor: voice.cursor,
            });
        let follow = self.follow_beat(voice).and_then(|beat| {
            let (launch_beat, due) = follow::follow_position(clock, beat, now)?;
            let spent = launch_beat > beat;
            Some(DueEvent {
                at: if spent {
                    due
                } else {
                    self.clip_follow_at(voice.track, beat, due, clock, now)
                },
                action: PlannedAction::Follow {
                    track: voice.track,
                    beat,
                    launch_beat,
                    meter: clock.meter_at(launch_beat),
                    due,
                },
                voice: voice.id,
                cursor: voice.cursor,
            })
        });
        let packet = packet.into_iter().chain(follow).min_by_key(|e| {
            let follows = matches!(e.action, PlannedAction::Follow { .. });
            (e.at, !e.ends_ramp(), !follows)
        });
        match (packet, retirement) {
            (Some(packet), Some(retirement)) => {
                // The two are worked out apart, and after a change of tempo may differ by a rounding.
                let last =
                    packet.ends_ramp() && packet.at <= retirement.at + Duration::from_micros(1);
                Some(if retirement.at <= packet.at && !last {
                    retirement
                } else {
                    packet
                })
            }
            (packet, retirement) => packet.or(retirement),
        }
    }

    /// Ordered candidates through now + lookahead, including overdue sends. Once the first
    /// candidate is found, the horizon extends (once, never again) to that event + lookahead,
    /// so a cluster of closely spaced hits is planned whole, ahead of its first deadline, rather
    /// than again between its deadlines when the worker's queue empties. Planning there cost
    /// ~100 us between hits ~50 us apart (the arm J miss diagnosis).
    pub fn plan(&self, clock: &impl TempoClock, now: Instant) -> Vec<DueEvent> {
        self.plan_until(clock, now).0
    }

    /// Hand the tempo and signature change of a scene launched by a follow action to `clock`, which
    /// applies it at the scene's beat, after any still to come before it. True when there was one:
    /// the clock's mapping of beats ahead has changed, so automation must sync to it.
    pub fn adopt_transport_change(&mut self, clock: &mut impl TempoClock) -> bool {
        let Some(change) = self.transport_change.take() else {
            return false;
        };
        clock.schedule_after(change);
        true
    }

    /// As `plan`, with the horizon it planned to: every unconsumed event due by it is in the plan.
    pub fn plan_until<C: TempoClock>(&self, clock: &C, now: Instant) -> (Vec<DueEvent>, Instant) {
        let Some(mut end) = now.checked_add(self.lookahead) else {
            return (Vec::new(), now);
        };
        let mut copy = self.clone();
        // A scene follow action that launches a scene with a tempo or signature changes the
        // clock from its beat on; plan what follows it against that clock, as dispatch will.
        let mut changed: Option<C> = None;
        let mut result = Vec::new();
        // One candidate per voice. Consuming a send or silence changes only its
        // own voice, so only that candidate is rebuilt; other actions can launch,
        // retire or cut off several voices, so they rebuild all of them.
        let mut candidates = Candidates::new(&copy, clock, now);
        let original = clock;
        loop {
            let clock = changed.as_ref().unwrap_or(original);
            let voice_event = candidates.earliest();
            let stop_event = copy
                .stops
                .iter()
                .chain(&copy.stops_before)
                .filter_map(|(&track, stop)| {
                    let at = due_at(clock, stop.beat, now)?;
                    Some(DueEvent {
                        at,
                        action: PlannedAction::StopTrack(track),
                        voice: 0,
                        cursor: track.0,
                    })
                })
                .min_by_key(|e| (e.at, e.cursor));
            let scene_event = copy.scene_event(clock, now);
            let Some(event) = voice_event
                .into_iter()
                .chain(stop_event)
                .chain(scene_event)
                .min_by_key(|e| (e.at, scene_follow::priority(e), e.voice, e.cursor))
            else {
                break;
            };
            if event.at > end {
                break;
            }
            if result.is_empty()
                && let Some(anchored) = event.at.checked_add(self.lookahead)
            {
                end = end.max(anchored);
            }
            // Simulate failures on the copy; only real dispatch reports them to clients.
            let _ = copy.consume_action(&event);
            if let Some(change) = copy.transport_change.take() {
                let mut next = clock.clone();
                next.schedule_after(change);
                changed = Some(next);
            }
            candidates.refresh(&copy, &event, changed.as_ref().unwrap_or(original), now);
            result.push(event);
        }
        (result, end)
    }

    /// Retain deadlines from elapsed tempo segments: InternalClock intentionally
    /// discards their mapping, but positively delayed packets may still be pending.
    pub fn set_tempo(&mut self, clock: &mut impl TempoClock, tempo: Tempo, now: Instant) -> bool {
        self.retain_elapsed(clock, now);
        clock.set_tempo(tempo, now)
    }

    /// Take a scene's tempo or signature change that has come due by `now`, as
    /// `TempoClock::settle` does, keeping the deadlines of the segment it ends as `set_tempo`
    /// does: once the clock re-anchors at the change, a beat before it has no instant, but a
    /// positively delayed send from before the change may still be to come. True when a change
    /// was taken.
    pub fn settle(&mut self, clock: &mut impl TempoClock, now: Instant) -> bool {
        if !self.scenes_ahead.is_empty()
            && let Some(beat) = clock.beat_at(now)
        {
            self.scenes_ahead.retain(|scene| scene.beat > beat);
        }
        // Asked at every pass while a change waits: no copy of the clock before it is due.
        let due = |change: crate::clock::TransportChange| {
            clock.beat_at(now).is_some_and(|beat| beat >= change.beat)
        };
        if !clock.pending_change().is_some_and(due) {
            return false;
        }
        let mut settled = clock.clone();
        if !settled.settle(now) {
            return false;
        }
        self.retain_elapsed(clock, now);
        *clock = settled;
        true
    }

    /// Record the instants of sends, jumps, cutoffs and silences whose musical time has passed
    /// by `now`, while `clock` can still map their beats.
    fn retain_elapsed(&mut self, clock: &impl TempoClock, now: Instant) {
        self.leave_tempo(clock, now, false);
        let mut copy = self.clone();
        let positive = self
            .project
            .clip_tracks()
            .flat_map(|t| {
                let project = &self.project;
                project
                    .routed_outputs(t.id)
                    .map(move |o| project.send_delay_ms(t.id, o.id).max(0.0))
            })
            .fold(0.0, f64::max);
        copy.lookahead = copy
            .lookahead
            .max(Duration::try_from_secs_f64(positive / 1000.0).unwrap_or(Duration::ZERO));
        let events = copy.plan(clock, now);
        for event in events {
            let Some(voice) = self.voices.iter().find(|v| v.id == event.voice) else {
                continue;
            };
            if let PlannedAction::Run { .. } = event.action {
                if event.at <= now {
                    self.run_deadlines
                        .insert((event.voice, BeatTime(event.cursor)), event.at);
                }
                continue;
            }
            let delay = if let PlannedAction::Send { output, .. }
            | PlannedAction::Automate { output, .. } = event.action
            {
                self.project.send_delay_ms(voice.track, output)
            } else {
                0.0
            };
            let musical = delay::shift(event.at, -delay);
            if musical.is_some_and(|at| at <= now)
                && let PlannedAction::Send { output, .. } | PlannedAction::Automate { output, .. } =
                    event.action
            {
                let deadlines = if matches!(event.action, PlannedAction::Automate { .. }) {
                    &mut self.jump_deadlines
                } else {
                    &mut self.deadlines
                };
                deadlines.insert((event.voice, event.cursor, output), event.at);
            }
        }
        for voice in &mut self.voices {
            if let Some(at) = voice.cutoff.and_then(|beat| clock.instant_at(beat))
                && at <= now
            {
                voice.cutoff_deadline = Some(at);
            }
            let Some(clip) = self.project.clip(voice.track, voice.slot) else {
                continue;
            };
            if !clip.looping
                && !voice.silent
                && let Some(end) = voice
                    .timeline(clip)
                    .pass_end()
                    .and_then(|beat| clock.instant_at(beat))
                && end <= now
            {
                voice.silent_deadline = Some(end);
            }
        }
    }

    pub(super) fn consume_action(&mut self, event: &DueEvent) -> io::Result<()> {
        if let PlannedAction::Script { output, ramp } = event.action {
            // Only a voice that has ended, kept for what a late output has still to send, can be over.
            if self.consume_script(event, (output, ramp)) {
                self.retire_finished();
            }
            return Ok(());
        }
        let result = match event.action {
            PlannedAction::SceneFollow {
                scene,
                beat,
                launch_beat,
                tempo,
                meter,
                due,
            } => {
                // As if at the beat, however far ahead of it.
                let clock = InternalClock::at_position(tempo, meter, launch_beat, due);
                let ahead = event.at < due;
                self.apply_scene_follow(scene, beat, launch_beat, clock, due, ahead)
            }
            PlannedAction::Follow {
                beat,
                launch_beat,
                meter,
                due,
                ..
            } => self.apply_follow(event.voice, beat, launch_beat, meter, event.at < due),
            PlannedAction::StopTrack(track) => {
                if let Some(stop) = self.stops_before.remove(&track) {
                    self.end_before_launch(track, stop.beat, event.at);
                } else if let Some(beat) = self.stops.get(&track).map(|stop| stop.beat) {
                    self.stop_at(track, beat, Some(event.at));
                }
                return Ok(());
            }
            PlannedAction::RetireVoice => {
                self.voices.retain(|v| v.id != event.voice);
                Ok(())
            }
            PlannedAction::Run { .. } => {
                self.consume_run(event.voice, BeatTime(event.cursor));
                Ok(())
            }
            _ => {
                if let Some(v) = self.voices.iter_mut().find(|v| v.id == event.voice) {
                    match &event.action {
                        PlannedAction::TrackSilent(_) => {
                            v.silent = true;
                            if self.project.sending_outputs(v.track).next().is_none() {
                                v.cursor = self
                                    .project
                                    .clip(v.track, v.slot)
                                    .map_or(0, |clip| v.event_limit(clip));
                            }
                        }
                        PlannedAction::Automate { output, .. } => {
                            self.jump_deadlines
                                .remove(&(event.voice, event.cursor, *output));
                            v.jump_cursors.insert(*output, BeatTime(event.cursor));
                        }
                        PlannedAction::Send { output, .. } => {
                            let cursor = v.output_cursors.entry(*output).or_insert(v.cursor);
                            if *cursor == event.cursor {
                                self.deadlines.remove(&(event.voice, event.cursor, *output));
                                *cursor += 1;
                                v.cursor = self
                                    .project
                                    .sending_outputs(v.track)
                                    .map(|o| {
                                        v.output_cursors.get(&o.id).copied().unwrap_or(v.cursor)
                                    })
                                    .min()
                                    .unwrap_or(v.cursor);
                                if !v.kept.is_empty()
                                    && let Some(clip) = self.project.clip(v.track, v.slot)
                                {
                                    v.forget_kept(clip);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Ok(())
            }
        };
        self.retire_finished();
        result
    }

    /// Let go of the voices whose clips have ended and have nothing more to send. Spending a stale follow
    /// can release one retained for its timer.
    pub(super) fn retire_finished(&mut self) {
        let finished: Vec<_> = self
            .voices
            .iter()
            .filter(|v| {
                v.cutoff.is_none()
                    && v.silent
                    && self
                        .project
                        .clip(v.track, v.slot)
                        .is_none_or(|clip| v.cursor >= v.event_limit(clip))
                    && v.follow_done
                    && self.jumps_finished(v)
                    && self.runs_finished(v)
                    && self.script_finished(v)
            })
            .map(|v| v.id)
            .collect();
        self.voices.retain(|v| !finished.contains(&v.id));
        self.clean_deadlines();
    }
}
