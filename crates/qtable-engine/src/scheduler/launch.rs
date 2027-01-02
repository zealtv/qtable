//! Clip and scene launches, and immediate or quantised stops.
use super::planner::{By, Followed};
use super::*;
use crate::model::Clip;

impl Planner {
    /// Apply clip override/global quantisation. A stopped transport starts at
    /// beat zero with an immediate launch, regardless of the selected grid.
    pub fn launch(
        &mut self,
        track: TrackId,
        slot: usize,
        clock: &mut impl TempoClock,
        now: Instant,
    ) -> io::Result<BeatTime> {
        self.launch_from(LaunchOrigin::Manual, track, slot, clock, now)
    }

    pub(super) fn launch_from(
        &mut self,
        origin: LaunchOrigin,
        track: TrackId,
        slot: usize,
        clock: &mut impl TempoClock,
        now: Instant,
    ) -> io::Result<BeatTime> {
        let clip = self
            .project
            .clip(track, slot)
            .ok_or_else(|| invalid("empty or unknown slot/track"))?;
        if !clip.active {
            return self.launch_deactivated(track, slot, clock, now);
        }
        let stopped = !clock.is_playing();
        let beat = if stopped {
            BeatTime::ZERO
        } else {
            clock
                .beat_at(now)
                .ok_or_else(|| invalid("clock position unavailable"))?
        };
        let quantisation = origin.grid(clip.quantisation, self.project.global_quantisation);
        let launch = if stopped {
            BeatTime::ZERO
        } else {
            follow::grid_boundary(origin, quantisation, beat, clock)
                .map_err(|e| invalid(&e.to_string()))?
        };
        if !stopped
            && let Some(pending) = self
                .voices
                .iter_mut()
                .find(|v| v.track == track && v.slot == slot && v.launch > beat)
        {
            // A press on the clip a follow action has queued makes the launch the hand's, and it
            // comes no later than the press alone would have it.
            let by_hand = origin == LaunchOrigin::Manual && pending.followed.is_some();
            if !by_hand || pending.launch <= launch {
                if by_hand {
                    pending.followed = None;
                }
                return Ok(pending.launch);
            }
        }
        let ahead = origin == LaunchOrigin::SceneFollow { ahead: true };
        if ahead {
            self.keep_tail(track, beat);
        }
        // Validate before replacing a trigger or starting the transport.
        // Replace the trigger, undoing its cutoff on the old playing voice.
        self.cancel_triggers(track, beat);
        let stop = self.stops.remove(&track);
        if !ahead {
            self.stops_before.remove(&track);
        } else if let Some(stop) = stop.filter(|stop| stop.beat <= beat && stop.beat < launch) {
            // The track still stops there, and is silent until the launch. With a stop before it that
            // stands already, this one ends a clip still waiting, and the first is kept.
            self.cut_off(track, stop.beat);
            self.stops_before.entry(track).or_insert(stop);
        }
        debug_assert!(launch >= beat, "launch precedes current position");
        self.launch_at(track, slot, launch)?;
        if ahead {
            self.note_followed(beat, By::Scene);
        }
        if stopped {
            clock.play(now);
        }
        Ok(launch)
    }

    /// A deactivated clip launches as a stop does (Live 12.1, observed over AbletonOSC on
    /// 2026-12-15): it shows as fired until the global launch point, where the track's playing
    /// clip stops and nothing plays. A stopped transport stays stopped. Returns the stop's beat.
    fn launch_deactivated(
        &mut self,
        track: TrackId,
        slot: usize,
        clock: &impl TempoClock,
        now: Instant,
    ) -> io::Result<BeatTime> {
        self.request_slot_stop(LaunchOrigin::Manual, track, slot, clock, now)?;
        match self.stops.get(&track) {
            Some(stop) => Ok(stop.beat),
            None => clock
                .beat_at(now)
                .ok_or_else(|| invalid("clock position unavailable")),
        }
    }

    /// Clicking an empty slot either requests a track stop or leaves it untouched.
    pub fn trigger_slot(
        &mut self,
        track: TrackId,
        slot: usize,
        clock: &mut impl TempoClock,
        now: Instant,
    ) -> io::Result<bool> {
        let item = self
            .project
            .clip_slot(track, slot)
            .ok_or_else(|| invalid("unknown slot/track"))?;
        if item.clip.is_some() {
            self.launch(track, slot, clock, now)?;
            Ok(false)
        } else if item.has_stop_button {
            self.request_slot_stop(LaunchOrigin::Manual, track, slot, clock, now)
        } else {
            Ok(false)
        }
    }

    pub fn request_stop_group(
        &mut self,
        group: TrackId,
        clock: &impl TempoClock,
        now: Instant,
    ) -> io::Result<Vec<TrackId>> {
        let tracks = self
            .project
            .descendant_clip_track_ids(group)
            .ok_or_else(|| invalid("unknown group"))?;
        // Stage the batch so a boundary error cannot stop only part of a group.
        let mut staged = self.clone();
        let mut immediate = Vec::new();
        for track in tracks {
            if staged.request_stop(track, clock, now)? {
                immediate.push(track);
            }
        }
        *self = staged;
        Ok(immediate)
    }

    /// Apply a whole row using one clock sample. Stage changes so an error cannot
    /// leave half a scene launched. Each clip reuses the normal launch path.
    pub fn launch_scene(
        &mut self,
        scene: SceneId,
        clock: &mut InternalClock,
        now: Instant,
    ) -> io::Result<Vec<TrackId>> {
        let immediate = self.launch_scene_from(LaunchOrigin::Manual, scene, clock, now)?;
        // A launch by hand replaces the tempo and signature that waited. A stop or a clip a scene's
        // follow action has queued stays on the tracks this row leaves alone.
        if let Some(change) = self.transport_change.take() {
            clock.schedule(change);
        }
        self.scenes_ahead.clear();
        Ok(immediate)
    }

    pub(super) fn launch_scene_from(
        &mut self,
        origin: LaunchOrigin,
        scene: SceneId,
        clock: &mut InternalClock,
        now: Instant,
    ) -> io::Result<Vec<TrackId>> {
        let row = self
            .project
            .scenes
            .iter()
            .position(|s| s.id == scene)
            .ok_or_else(|| invalid("unknown scene"))?;
        let tracks: Vec<_> = self.project.clip_tracks().map(|track| track.id).collect();
        let (mut staged, staged_clock, immediate) =
            self.stage_row(origin, &tracks, row, clock, now)?;
        staged.arm_scene(origin, scene, row, clock, now)?;
        staged.last_triggered_scene = Some(scene);
        // A repeated launch reuses pending voices instead of creating new ids.
        // Track the whole row, including those reused voices; cancellation only
        // removes voices still waiting and leaves later manual launches alone.
        // One launched ahead of its beat may find the scene before it still waiting: both are held.
        let ahead = origin == LaunchOrigin::SceneFollow { ahead: true };
        let held = std::mem::take(&mut staged.scene_voices);
        staged.scene_voices = staged
            .voices
            .iter()
            .filter(|v| v.slot == row || ahead && held.contains(&v.id))
            .map(|v| v.id)
            .collect();
        *self = staged;
        *clock = staged_clock;
        Ok(immediate)
    }

    /// Stage a row against one original clock anchor, including stopped launches.
    /// Empty stop buttons affect only their own member; other empty slots are untouched.
    pub(super) fn stage_row(
        &self,
        origin: LaunchOrigin,
        tracks: &[TrackId],
        row: usize,
        clock: &InternalClock,
        now: Instant,
    ) -> io::Result<(Self, InternalClock, Vec<TrackId>)> {
        let mut staged = self.clone();
        let mut staged_clock = clock.clone();
        let mut immediate = Vec::new();
        for &track in tracks {
            let slot = self
                .project
                .clip_slot(track, row)
                .ok_or_else(|| invalid("unknown slot/track"))?;
            if slot.clip.as_ref().is_some_and(|clip| !clip.active) {
                // A deactivated clip stops its track at the scene's launch point, whatever its
                // stop button (Live 12.1, observed 2026-12-15).
                if staged.request_slot_stop(origin, track, row, clock, now)? {
                    immediate.push(track);
                }
            } else if slot.clip.is_some() {
                // Every stopped clip uses beat zero, even after the first starts playback.
                if !clock.is_playing() {
                    staged_clock = clock.clone();
                }
                staged.launch_from(origin, track, row, &mut staged_clock, now)?;
            } else if slot.has_stop_button
                && staged.request_slot_stop(origin, track, row, clock, now)?
            {
                immediate.push(track);
            }
        }
        Ok((staged, staged_clock, immediate))
    }

    /// Launch only this group's row, atomically, without arming scene follow actions.
    pub fn launch_group_slot(
        &mut self,
        group: TrackId,
        row: usize,
        clock: &mut InternalClock,
        now: Instant,
    ) -> io::Result<Vec<TrackId>> {
        let tracks = self
            .project
            .descendant_clip_track_ids(group)
            .ok_or_else(|| invalid("unknown group"))?;
        let (staged, staged_clock, immediate) =
            self.stage_row(LaunchOrigin::Manual, &tracks, row, clock, now)?;
        *self = staged;
        *clock = staged_clock;
        Ok(immediate)
    }

    pub fn set_global_quantisation(&mut self, value: GlobalQuantisation) -> io::Result<()> {
        value.validate().map_err(|e| invalid(&e.to_string()))?;
        Arc::make_mut(&mut self.project).global_quantisation = value;
        Ok(())
    }

    /// Cancel a trigger immediately; a playing track stops on the global grid.
    /// Returns true only when the track becomes silent immediately.
    ///
    /// A track whose only voice is a queued launch counts as sounding, so
    /// cancelling it reports silence although nothing played (review 2 #7,
    /// pinned by the stop tests). A Triggers row that fires on a stop goes by a
    /// check of its own, which tells the two apart (`on_stop`).
    pub fn request_stop(
        &mut self,
        track: TrackId,
        clock: &impl TempoClock,
        now: Instant,
    ) -> io::Result<bool> {
        self.request_stop_from(LaunchOrigin::Manual, track, None, clock, now)
    }

    fn request_slot_stop(
        &mut self,
        origin: LaunchOrigin,
        track: TrackId,
        slot: usize,
        clock: &impl TempoClock,
        now: Instant,
    ) -> io::Result<bool> {
        let scene = self.project.scenes.get(slot).map(|scene| scene.id);
        self.request_stop_from(origin, track, scene, clock, now)
    }

    fn request_stop_from(
        &mut self,
        origin: LaunchOrigin,
        track: TrackId,
        scene: Option<SceneId>,
        clock: &impl TempoClock,
        now: Instant,
    ) -> io::Result<bool> {
        self.resume_clips.retain(|(id, _)| *id != track);
        let beat = clock
            .beat_at(now)
            .ok_or_else(|| invalid("clock position unavailable"))?;
        let had_voice = self.sounding_tracks().contains(&track);
        let ahead = origin == LaunchOrigin::SceneFollow { ahead: true };
        if ahead {
            self.keep_tail(track, beat);
        }
        self.cancel_triggers(track, beat);
        let playing = |v: &Voice| v.track == track && !(ahead && v.silent);
        let playing = self.voices.iter().any(playing);
        // A press has undone the cutoff it made, and queues it again.
        let before = match ahead {
            true => None,
            false => self.stops_before.remove(&track),
        };
        let quantised = self.project.global_quantisation != GlobalQuantisation::None;
        if !playing || !clock.is_playing() || !quantised && !ahead {
            self.stop_at(track, beat, Some(now));
            return Ok(had_voice);
        }
        // Repeated stop requests retain their original pending boundary. A stop that a deactivated
        // clip left is no request: this one is the first.
        let boundary = follow::grid_boundary(
            LaunchOrigin::Manual,
            self.project.global_quantisation,
            beat,
            clock,
        )
        .map_err(|e| invalid(&e.to_string()))?;
        // One due before a follow action carried out ahead of its beat comes first, whoever left it.
        let earlier = before
            .or_else(|| self.stops.get(&track).copied())
            .filter(|stop| quantised && !stop.left || ahead && stop.beat <= beat);
        // A press of Stop makes a follow action's stop its own, and comes no later than its own boundary.
        let (beat, followed) = match earlier {
            Some(stop) if ahead => (stop.beat, stop.followed),
            Some(stop) if stop.followed.is_some() => (stop.beat.min(boundary), None),
            Some(stop) => (stop.beat, None),
            None if ahead => (
                boundary,
                Some(Followed {
                    beat,
                    by: By::Scene,
                }),
            ),
            None => (boundary, None),
        };
        let stop = PendingStop {
            beat,
            scene,
            left: false,
            followed,
        };
        self.stops.insert(track, stop);
        self.clean_deadlines();
        Ok(false)
    }

    pub fn request_stop_all(
        &mut self,
        clock: &impl TempoClock,
        now: Instant,
    ) -> io::Result<Vec<TrackId>> {
        self.resume_clips.clear();
        self.scene_timer = None;
        self.scene_queued = None;
        self.scenes_ahead.clear();
        let mut tracks: Vec<_> = self.voices.iter().map(|v| v.track).collect();
        tracks.sort_by_key(|t| t.0);
        tracks.dedup();
        let mut immediate = Vec::new();
        for track in tracks {
            if self.request_stop(track, clock, now)? {
                immediate.push(track);
            }
        }
        Ok(immediate)
    }

    pub(super) fn clean_deadlines(&mut self) {
        self.jump_deadlines
            .retain(|(id, _, _), _| self.voices.iter().any(|v| v.id == *id));
        self.run_deadlines
            .retain(|(id, _), _| self.voices.iter().any(|v| v.id == *id));
        self.deadlines
            .retain(|(id, _, _), _| self.voices.iter().any(|v| v.id == *id));
    }

    /// Explicit launch seam for deterministic tests and later quantisation.
    pub fn launch_at(&mut self, track: TrackId, slot: usize, launch: BeatTime) -> io::Result<()> {
        self.project
            .track(track)
            .ok_or_else(|| invalid("unknown track"))?;
        let clip = self
            .project
            .clip(track, slot)
            .ok_or_else(|| invalid("empty or unknown slot"))?;
        let clip_id = clip.id;
        let region = Region::of(clip);
        let follow_done = !clip.follow_actions.actions.enabled;
        let actions = clip.follow_actions.actions.clone();
        let order = rebase::event_order(&self.project, track, clip);
        let lane_orders = rebase::lane_orders(self.project.track(track), clip, &order);
        let runs = runs::Runs::new(self, track, clip, &order, launch);
        let source = self.legato_source(track, clip, launch);
        let (origin, cursor) = self.start_position(source, clip, &order, launch);
        let takes_over = source.map(|source| source.id);
        // Live chooses the follow destination when the clip launches.
        let queued = (!follow_done).then(|| self.draw_follow(&actions));
        self.voices
            .retain(|v| v.track != track || v.launch < launch || (v.silent && v.cutoff.is_some()));
        for voice in &mut self.voices {
            if voice.track == track && !(voice.silent && voice.cutoff.is_some()) {
                voice.cutoff = Some(voice.cutoff.map_or(launch, |old| old.min(launch)));
            }
        }
        self.clean_deadlines();
        self.serial = self
            .serial
            .checked_add(1)
            .ok_or_else(|| invalid("voice overflow"))?;
        self.voices.push(Voice {
            id: self.serial,
            track,
            clip: clip_id,
            slot,
            launch,
            followed: None,
            origin,
            takes_over,
            linked_from: launch.into(),
            passes: 1,
            continuation: None,
            envelope_origins: HashMap::new(),
            envelope_continuations: HashMap::new(),
            cutoff: None,
            cutoff_deadline: None,
            cursor,
            output_cursors: HashMap::new(),
            jumps: Arc::new(jumps::Jumps::new(
                &self.project,
                track,
                slot,
                region,
                &HashMap::new(),
            )),
            jump_cursors: HashMap::new(),
            lane_orders,
            order,
            kept: Vec::new(),
            runs,
            follow_done,
            queued,
            silent: false,
            reported_skip: Vec::new(),
            silent_deadline: None,
            script: self.programs.get(clip_id).map(|read| {
                let script = scripts::VoiceScript::launched(read, origin, launch);
                Arc::new(script)
            }),
        });
        self.mark_early();
        Ok(())
    }

    /// The voice a Legato `clip` launching on `track` at `launch` takes over from, if that one's own clip
    /// lasts so long.
    fn legato_source(&self, track: TrackId, clip: &Clip, launch: BeatTime) -> Option<&Voice> {
        let voices = self.voices.iter().filter(|_| clip.legato);
        voices
            .filter(|v| v.track == track && !v.silent && v.launch < launch)
            .filter(|v| v.cutoff.is_none_or(|end| end > launch))
            .max_by_key(|v| v.launch)
    }

    /// Whether the clip of `voice` has not ended by itself at `beat`.
    fn plays_on_at(&self, voice: &Voice, beat: BeatTime) -> bool {
        let clip = self.project.clip(voice.track, voice.slot);
        clip.is_some_and(|clip| {
            clip.looping
                || voice
                    .timeline(clip)
                    .pass_end()
                    .is_some_and(|end| beat < end)
        })
    }

    /// Content origin and first event cursor for a voice launching at `launch`.
    /// A legato clip takes over the unwrapped time since the origin of `source`, the clip that
    /// plays, mapped through its own timeline (Live 12.1 via AbletonOSC, 2026-10-12);
    /// a non-looping clip past its end starts finished. Otherwise it starts at Start.
    fn start_position(
        &self,
        source: Option<&Voice>,
        clip: &Clip,
        order: &[usize],
        launch: BeatTime,
    ) -> (timeline::Origin, u64) {
        let Some(source) = source.filter(|source| self.plays_on_at(source, launch)) else {
            return (launch.into(), 0);
        };
        let timeline = Timeline::new(launch, launch, 1, None, Region::of(clip));
        let origin = timeline.legato_origin(source.origin);
        let timeline = Timeline::new(launch, origin, 1, None, Region::of(clip));
        (origin, timeline.dispatched_events(clip, order, launch))
    }

    /// A clip on each of `tracks` has changed speed at `now`: a Legato clip still waiting there takes over
    /// the place the clip before it will have by then. One an early output has sent some of goes on from
    /// the place it sent, and so does one whose Loop was turned off while it waited.
    pub(super) fn take_over_again(&mut self, tracks: &[TrackId], now: BeatTime) {
        let mut waiting: Vec<_> = self
            .voices
            .iter()
            .filter(|v| tracks.contains(&v.track) && v.launch > now && v.takes_over.is_some())
            .map(|v| (v.launch, v.id))
            .collect();
        // One may take over from another.
        waiting.sort_unstable();
        for (launch, id) in waiting {
            let find = |id| self.voices.iter().position(|v| v.id == id);
            let Some(at) = find(id) else { continue };
            let voice = &self.voices[at];
            let Some(clip) = self.project.clip(voice.track, voice.slot) else {
                continue;
            };
            let start = voice
                .timeline(clip)
                .dispatched_events(clip, &voice.order, launch);
            if voice.output_cursors.values().any(|&sent| sent > start)
                || voice.continuation.is_some()
                || !voice.envelope_continuations.is_empty()
            {
                continue;
            }
            // One that has gone was stopped before then: its place at the launch stands.
            let Some(source) = voice.takes_over.and_then(find).map(|at| &self.voices[at]) else {
                continue;
            };
            let (origin, cursor) = self.start_position(Some(source), clip, &voice.order, launch);
            let voice = &mut self.voices[at];
            // A lane unlinked while it waited took the clip's own origin with it.
            voice.envelope_origins.clear();
            voice.origin = origin;
            voice.cursor = cursor;
            voice.output_cursors.clear();
            voice.kept.clear();
            // Its rows come in where its hits do, unless an early output has begun them.
            if let Some(script) = voice.script.as_mut().filter(|script| !script.has_sent()) {
                *script = Arc::new(script.moved(origin, launch));
            }
        }
    }

    /// Stop `track` at `beat`, still to come: what a follow action's Stop does when it is carried out
    /// ahead. A stop already due by then stands.
    pub(super) fn stop_by(&mut self, track: TrackId, beat: BeatTime, by: By) {
        self.resume_clips.retain(|(id, _)| *id != track);
        if self.stops.get(&track).is_none_or(|stop| stop.beat > beat) {
            let stop = PendingStop {
                beat,
                scene: None,
                left: false,
                followed: Some(Followed { beat, by }),
            };
            self.stops.insert(track, stop);
        }
        self.clean_deadlines();
    }

    /// A scene's `stop_by` for every track with a clip playing or waiting.
    pub(super) fn stop_all_by(&mut self, beat: BeatTime) {
        self.scene_timer = None;
        self.scene_queued = None;
        let tracks: Vec<_> = self.voices.iter().map(|v| v.track).collect();
        self.stops.retain(|track, _| tracks.contains(track));
        for track in tracks {
            self.stop_by(track, beat, By::Scene);
        }
    }

    pub fn stop_now(&mut self, track: TrackId) -> bool {
        self.resume_clips.retain(|(id, _)| *id != track);
        self.stops.remove(&track);
        self.stops_before.remove(&track);
        let active = self.sounding_tracks().contains(&track);
        self.voices.retain(|v| v.track != track);
        self.deadlines
            .retain(|(id, _, _), _| self.voices.iter().any(|v| v.id == *id));
        active
    }
    pub fn stop_all(&mut self) -> Vec<TrackId> {
        self.resume_clips.clear();
        let tracks = self.sounding_tracks();
        self.scene_timer = None;
        self.scene_queued = None;
        self.voices.clear();
        self.stops.clear();
        self.stops_before.clear();
        self.deadlines.clear();
        tracks
    }
}
