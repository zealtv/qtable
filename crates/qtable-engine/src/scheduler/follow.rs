//! Live source status as of 2026-10-11; checklist IDs refer to the Live test plan.
use super::follow_choice::FollowOutcome;
use super::planner::{By, Followed};
use super::*;
const BYPASS_GLOBAL: bool = true; // Q01–Q07: documented, Live 12 manual bypasses global, not clip quantisation.
const FOLLOW_AFTER_END: bool = true; // T03, T05: inferred from Live 12 duration-from-start rule, nonloop end unverified.

pub(super) fn follow_position(
    clock: &impl TempoClock,
    beat: BeatTime,
    now: Instant,
) -> Option<(BeatTime, Instant)> {
    let current = clock.beat_at(now)?;
    // Preserve on-grid launches through ordinary scheduling jitter. Earlier
    // tempo segments may be unmappable; estimate their age at the current tempo.
    let stale = clock.instant_at(beat).map_or_else(
        || {
            current.0.saturating_sub(beat.0) as f64
                > late::LATE_SEND_MARGIN.as_secs_f64()
                    * (clock.tempo().bpm() / 60.0)
                    * crate::model::TICKS_PER_BEAT as f64
        },
        |at| now.saturating_duration_since(at) > late::LATE_SEND_MARGIN,
    );
    // Live 12 check 5 (2026-10-11, the Live observations): a timer missed
    // while disabled is spent until relaunch. Apply this to edits by inference.
    // Clamp stale timers to now so consumption can spend them without launching.
    if beat < current && stale {
        Some((current, now))
    } else {
        Some((beat, due_at(clock, beat, now)?))
    }
}

/// Where a launch came from. Follow timers fire exactly on musical positions, so
/// their launches round to the boundary at or after the timer, not strictly after.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LaunchOrigin {
    Manual,
    ClipFollow,
    /// `ahead` of the beat it is due, for the set's early tracks: its stops wait for the beat.
    SceneFollow {
        ahead: bool,
    },
}

impl LaunchOrigin {
    /// The grid a clip launches on; follow launches may bypass global quantisation.
    pub(super) fn grid(
        self,
        clip: LaunchQuantisation,
        global: GlobalQuantisation,
    ) -> GlobalQuantisation {
        let bypass = match self {
            Self::Manual => false,
            Self::ClipFollow => BYPASS_GLOBAL,
            Self::SceneFollow { .. } => SCENE_FOLLOW_BYPASS_GLOBAL,
        };
        match clip {
            LaunchQuantisation::Global if bypass => GlobalQuantisation::None,
            LaunchQuantisation::Global => global,
            LaunchQuantisation::None => GlobalQuantisation::None,
            LaunchQuantisation::Value(value) => GlobalQuantisation::Value(value),
        }
    }

    pub(super) fn boundary(
        self,
        grid: GlobalQuantisation,
        at: BeatTime,
        meter: crate::model::Meter,
    ) -> Result<BeatTime, crate::model::ModelError> {
        match self {
            Self::Manual => grid.next_boundary(at, meter),
            _ => grid.boundary_at_or_after(at, meter),
        }
    }
}

/// The launch boundary for a request at `at` on `clock`'s grids. A scene's signature change
/// still to come starts a new grid at its beat: a boundary the current grid would put past it
/// is that beat instead, the first point of the new grid. Only the next change is asked: with two to
/// come and the signature in the second, a boundary past it stands. By reading (2026-12-30), that
/// takes a stall between two scene follow actions and a launch received before the first.
pub(super) fn grid_boundary(
    origin: LaunchOrigin,
    grid: GlobalQuantisation,
    at: BeatTime,
    clock: &impl TempoClock,
) -> Result<BeatTime, crate::model::ModelError> {
    let boundary = origin.boundary(grid, at, clock.meter_at(at))?;
    Ok(match clock.pending_change() {
        Some(change)
            if change.signature.is_some() && at < change.beat && boundary > change.beat =>
        {
            change.beat
        }
        _ => boundary,
    })
}

impl Planner {
    /// When a clip's follow action on `track` is carried out, `due` the instant of its `beat`: ahead by
    /// as much as the track sends early, so that by the time any hit goes, every follow action due
    /// at or before its beat has been carried out. What it does is queued for the beat, as a launch
    /// by hand is.
    ///
    /// A scene's follow action goes ahead by the set's longest, and the clips' due by its beat
    /// go no later than it does: each is still taken in the order of the beats, and the scene last.
    pub(super) fn clip_follow_at(
        &self,
        track: TrackId,
        beat: BeatTime,
        due: Instant,
        clock: &impl TempoClock,
        now: Instant,
    ) -> Instant {
        if self.early.is_zero() {
            return due;
        }
        let early = delay::early(&self.project, track);
        let at = due.checked_sub(early).unwrap_or(due);
        if early == self.early || self.scene_timer.is_none_or(|(_, scene)| beat > scene) {
            return at;
        }
        self.scene_event(clock, now)
            .map_or(at, |scene| at.min(scene.at))
    }

    pub(super) fn follow_beat(&self, voice: &Voice) -> Option<BeatTime> {
        let clip = self.project.clip(voice.track, voice.slot)?;
        let follow = &clip.follow_actions;
        if voice.follow_done || !follow.actions.enabled || !self.project.follow_actions_enabled {
            return None;
        }
        // Live 12 manual (2026-10-10 capture): Linked = length × Multiplier;
        // Unlinked = Follow Action Time from the actual start of play.
        // A Live 12 screenshot (2026-10-12): with Loop off, Linked
        // shows an unclickable "Clip End" in place of the multiplier, so it fires at clip end.
        let duration = if follow.linked {
            voice.timeline(clip).linked_duration(
                u64::from(follow.multiplier.numerator()),
                u64::from(follow.multiplier.denominator()),
            )?
        } else {
            follow.time.0
        };
        if !FOLLOW_AFTER_END && !clip.looping && duration > clip.length().0 {
            return None;
        }
        // A clip whose Loop was turned off ends where its continuation does, whatever came before.
        let from = match follow.linked && voice.continuation.is_none() {
            true => voice.linked_from,
            false => voice.launch.into(),
        };
        let beat = from.later(duration)?.beat();
        let beat = beat.max(BeatTime(voice.launch.0.checked_add(1)?));
        if voice.cutoff.is_some_and(|end| beat >= end)
            || self
                .stops
                .get(&voice.track)
                .is_some_and(|stop| beat >= stop.beat)
        {
            return None;
        }
        Some(beat)
    }

    // SplitMix64: reproducible from the project's seed.
    pub(super) fn next_u64(&mut self) -> u64 {
        self.rng = self.rng.wrapping_add(0x9e3779b97f4a7c15);
        let mut value = self.rng;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
        value ^ (value >> 31)
    }

    // Rejection sampling keeps the result unbiased for all weights.
    pub(super) fn random_below(&mut self, bound: u64) -> u64 {
        let threshold = bound.wrapping_neg() % bound;
        loop {
            let value = self.next_u64();
            if value >= threshold {
                return value % bound;
            }
        }
    }

    pub(super) fn apply_follow(
        &mut self,
        id: u64,
        beat: BeatTime,
        launch_beat: BeatTime,
        meter: crate::model::Meter,
        ahead: bool,
    ) -> io::Result<()> {
        let Some(voice) = self.voices.iter().find(|v| v.id == id).cloned() else {
            return Ok(());
        };
        if self.follow_beat(&voice) != Some(beat) {
            return Ok(());
        }
        if let Some(live) = self.voices.iter_mut().find(|v| v.id == id) {
            live.follow_done = true;
        }
        // Live 12.1, 2026-10-11, observed over AbletonOSC:
        // a pending track stop suppresses clip follow actions. Spend the timer
        // without choosing an action; keep playing until the stop boundary.
        if self.stops.contains_key(&voice.track) {
            return Ok(());
        }
        // So does a clip that a scene's follow action, carried out ahead of its beat, has queued for that
        // beat or later: an edit or a change of speed since has brought this one before it, too late to
        // go first. The clip plays on until the scene's starts.
        let scenes = |followed: Followed| followed.by == By::Scene && followed.beat >= beat;
        let mut own = self.voices.iter().filter(|v| v.track == voice.track);
        if own.any(|v| v.followed.is_some_and(scenes)) {
            return Ok(());
        }
        // A clamped timer is spent; only relaunching arms another follow action.
        if launch_beat > beat {
            return Ok(());
        }
        let queued = match voice.queued {
            Some(queued) => queued,
            None => {
                let Some(clip) = self.project.clip(voice.track, voice.slot) else {
                    return Ok(());
                };
                let actions = clip.follow_actions.actions.clone();
                self.draw_follow(&actions)
            }
        };
        let destination = match self.follow_outcome(voice.track, voice.slot, queued) {
            FollowOutcome::Nothing => return Ok(()),
            FollowOutcome::Stop if ahead => {
                self.stop_by(voice.track, launch_beat, By::Clip(id));
                return Ok(());
            }
            FollowOutcome::Stop => {
                self.stop_now(voice.track);
                return Ok(());
            }
            FollowOutcome::Launch(destination) => destination,
        };
        let Some(clip) = self.project.clip(voice.track, destination) else {
            return Ok(());
        };
        let origin = LaunchOrigin::ClipFollow;
        let grid = origin.grid(clip.quantisation, self.project.global_quantisation);
        let launch = origin
            .boundary(grid, launch_beat, meter)
            .map_err(|error| invalid(&error.to_string()))?;
        debug_assert!(
            launch >= launch_beat,
            "follow launch precedes current position"
        );
        // Follow launches replace any queued manual trigger on this track.
        self.voices
            .retain(|v| v.track != voice.track || v.launch <= launch_beat);
        self.stops.remove(&voice.track);
        self.launch_at(voice.track, destination, launch)?;
        if ahead {
            self.note_followed(launch_beat, By::Clip(id));
        }
        Ok(())
    }

    /// The voice just launched is of `by`'s follow action, carried out ahead of `beat`.
    pub(super) fn note_followed(&mut self, beat: BeatTime, by: By) {
        if let Some(voice) = self.voices.last_mut() {
            voice.followed = Some(Followed { beat, by });
        }
    }

    /// Follow Actions turned off at `now`: take back what the follow actions carried out ahead asked for,
    /// where their beats are still to come. The clips playing go on, a scene's tempo and
    /// signature stay as they are, and the actions wait for their beats again: turned on before then, they
    /// go. True when there was something to take back.
    ///
    /// Hits already sent early stay sent. A launch or a stop by hand that a follow action took the
    /// place of doesn't come back either.
    pub(super) fn take_back(&mut self, clock: &mut impl TempoClock, now: Instant) -> bool {
        let scenes = std::mem::take(&mut self.scenes_ahead);
        let Some(beat) = clock.is_playing().then(|| clock.beat_at(now)).flatten() else {
            return false;
        };
        let scene = scenes.into_iter().find(|scene| scene.beat > beat);
        if let Some(scene) = scene {
            self.scene_timer = Some((scene.scene, scene.beat));
            self.scene_queued = Some(scene.queued);
            self.last_triggered_scene = scene.last;
            // A change from before it, by a scene launched by hand, stays.
            clock.schedule_after(crate::clock::TransportChange {
                beat: scene.beat,
                tempo: None,
                signature: None,
            });
        }
        // Each launch and stop that goes, by its track and beat: a clip may have been cut off there.
        let mut gone = Vec::new();
        let mut stands = |track: TrackId, at: BeatTime, followed: Option<Followed>| {
            let goes = followed.filter(|followed| followed.beat > beat);
            gone.extend(goes.map(|followed| (track, at, followed.by)));
            goes.is_none()
        };
        self.voices
            .retain(|voice| stands(voice.track, voice.launch, voice.followed));
        self.stops
            .retain(|&track, stop| stands(track, stop.beat, stop.followed));
        self.stops_before
            .retain(|&track, stop| stands(track, stop.beat, stop.followed));
        // A clip cut off there goes on, up to the next launch or stop that stands.
        let launches = self.voices.iter().map(|v| (v.track, v.launch));
        let ends: Vec<_> = launches
            .chain(self.stops_before.iter().map(|(&t, stop)| (t, stop.beat)))
            .collect();
        for voice in &mut self.voices {
            if gone.iter().any(|&(_, _, by)| by == By::Clip(voice.id)) {
                voice.follow_done = false;
            }
            let cut = |&(track, at, _): &(TrackId, BeatTime, By)| {
                track == voice.track && Some(at) == voice.cutoff
            };
            if gone.iter().any(cut) {
                let later = ends
                    .iter()
                    .filter(|&&(track, at)| track == voice.track && at > voice.launch);
                voice.cutoff = later.map(|&(_, at)| at).min();
                voice.cutoff_deadline = None;
            }
        }
        self.clean_deadlines();
        scene.is_some() || !gone.is_empty()
    }
}
