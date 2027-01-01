//! Injectable transport clock. Beat positions use the model's exact integer ticks.

use std::time::{Duration, Instant};

use crate::model::{BeatTime, Meter, TICKS_PER_BEAT, Tempo, TimeSignature};

/// A scene's tempo and signature, due at the beat its clips start (`TempoClock::schedule`).
/// With neither set the scene changes nothing, but scheduling it still withdraws what it replaces:
/// every change to come for a launch by hand (`schedule`), and those from its beat on for a follow
/// action (`schedule_after`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransportChange {
    pub beat: BeatTime,
    pub tempo: Option<Tempo>,
    pub signature: Option<TimeSignature>,
}

impl TransportChange {
    fn changes_nothing(&self) -> bool {
        self.tempo.is_none() && self.signature.is_none()
    }
}

/// What launched scenes have set, so a client can keep the set's saved tempo and signature in
/// step with the transport.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneSet {
    /// How many scene changes have come due on this clock.
    pub changes: u64,
    /// The tempo the transport runs at because a scene set it: None once a tempo change by
    /// hand (`set_tempo`) came after, or while no scene has set one.
    pub tempo: Option<Tempo>,
    /// The last signature a scene set.
    pub signature: Option<TimeSignature>,
}

impl SceneSet {
    /// With `change` come due.
    fn with(self, change: &TransportChange) -> Self {
        Self {
            changes: self.changes.saturating_add(1),
            tempo: change.tempo.or(self.tempo),
            signature: change.signature.or(self.signature),
        }
    }
}

/// Scheduler-facing seam for internal or externally synchronised transport.
/// All mutation timestamps must be at or after the current playback anchor.
pub trait TempoClock: Clone {
    /// Starts at zero when stopped; repeated play while playing is a no-op.
    fn play(&mut self, at: Instant);
    /// Freezes at the supplied time. Returns false for a time before the anchor.
    /// A scene change not yet due is dropped with the launch it belonged to.
    fn stop(&mut self, at: Instant) -> bool;
    fn is_playing(&self) -> bool;
    /// Moves a stopped clock back to beat zero; a playing clock is untouched.
    fn rewind(&mut self);
    /// The tempo now, before any scene change still to come.
    fn tempo(&self) -> Tempo;
    /// Preserves the current tick position; false leaves state unchanged.
    fn set_tempo(&mut self, tempo: Tempo, at: Instant) -> bool;
    /// The signature now, before any scene change still to come.
    fn time_signature(&self) -> TimeSignature;
    fn set_time_signature(&mut self, signature: TimeSignature);
    /// The tempo at `beat`, a scheduled scene change included.
    fn tempo_at(&self, beat: BeatTime) -> Tempo;
    /// The signature and bar origin at `beat`, a scheduled scene change included.
    fn meter_at(&self, beat: BeatTime) -> Meter;
    /// The next scene change still to come, if any.
    fn pending_change(&self) -> Option<TransportChange>;
    /// Change tempo and signature at `change.beat`, keeping the beat continuous: the beat
    /// runs on at the new tempo from that beat's instant. Replaces every change still to come.
    /// A stopped clock takes it at once.
    fn schedule(&mut self, change: TransportChange);
    /// As `schedule`, but a change to come before `change.beat` stays, and times this one: a scene's
    /// follow action launches the next scene after the change its own launch made.
    fn schedule_after(&mut self, change: TransportChange);
    /// Take the scheduled changes that have come due by `now`. True when one did.
    fn settle(&mut self, now: Instant) -> bool;
    /// What launched scenes have set so far.
    fn scene_set(&self) -> SceneSet;
    /// Stopped clocks return their frozen position regardless of the query time.
    /// Playing clocks return None before the latest anchor or on tick overflow.
    fn beat_at(&self, at: Instant) -> Option<BeatTime>;
    /// Earliest representable nanosecond at which this tick has been reached.
    /// None when stopped, before the latest anchor beat, or on overflow.
    fn instant_at(&self, beat: BeatTime) -> Option<Instant>;
}

/// Wall time is converted to ticks by flooring, so a tick is never reported
/// before it is reached. Tempo is the model's finite positive floating BPM;
/// only positions are integer ticks. Tempo changes re-anchor at the current
/// whole tick's deadline under the old tempo, retaining elapsed sub-tick wall
/// time instead of dropping it. That deadline rounds upward to a nanosecond;
/// the retained wall-time phase runs at the new tempo. Earlier tempo segments
/// are not retained. Scheduled scene changes are the later segments kept: each
/// starts at its beat's deadline under the tempo before it, as a tempo change made
/// then would. No method reads the system clock or sleeps.
#[derive(Clone, Debug, PartialEq)]
pub struct InternalClock {
    tempo: Tempo,
    meter: Meter,
    anchor: Option<Instant>,
    position: BeatTime,
    /// The scene changes to come, in order, each with the instant its beat falls due; only while playing.
    pending: Vec<(TransportChange, Instant)>,
    scene_set: SceneSet,
}

impl InternalClock {
    pub(crate) fn at_position(tempo: Tempo, meter: Meter, position: BeatTime, at: Instant) -> Self {
        Self {
            tempo,
            meter,
            position,
            anchor: Some(at),
            pending: Vec::new(),
            scene_set: SceneSet::default(),
        }
    }
    pub fn new(tempo: Tempo, signature: TimeSignature) -> Self {
        Self {
            tempo,
            meter: signature.into(),
            anchor: None,
            position: BeatTime::ZERO,
            pending: Vec::new(),
            scene_set: SceneSet::default(),
        }
    }

    /// The clock as it runs from the last of its first `taken` changes to come, with none of the rest:
    /// `settle` keeps those. So reading the clock at any beat or instant allocates nothing.
    fn after_changes(&self, taken: usize) -> Self {
        let mut after = Self {
            tempo: self.tempo,
            meter: self.meter,
            anchor: self.anchor,
            position: self.position,
            pending: Vec::new(),
            scene_set: self.scene_set,
        };
        for (change, due) in &self.pending[..taken] {
            if let Some(tempo) = change.tempo {
                after.tempo = tempo;
            }
            if let Some(signature) = change.signature {
                after.meter = after.meter.changed_at(change.beat, signature);
            }
            (after.anchor, after.position) = (Some(*due), change.beat);
            after.scene_set = after.scene_set.with(change);
        }
        after
    }

    /// The segment that holds `beat`, if a change to come has begun by it.
    fn segment_of(&self, beat: BeatTime) -> Option<Self> {
        let begun = |(change, _): &&(TransportChange, Instant)| beat >= change.beat;
        let taken = self.pending.iter().take_while(begun).count();
        (taken > 0).then(|| self.after_changes(taken))
    }

    /// The segment running at `at`, if a change to come has begun by then.
    fn segment_at(&self, at: Instant) -> Option<Self> {
        let taken = self.begun_by(at);
        (taken > 0).then(|| self.after_changes(taken))
    }

    /// The instant of the first change to come after `at`.
    pub(crate) fn next_change_after(&self, at: Instant) -> Option<Instant> {
        let mut dues = self.pending.iter().map(|(_, due)| *due);
        dues.find(|due| *due > at)
    }

    /// How many of the changes to come have begun by `at`.
    fn begun_by(&self, at: Instant) -> usize {
        self.pending
            .iter()
            .take_while(|(_, due)| at >= *due)
            .count()
    }

    /// Add `change` behind those to come, timed by the segment before it.
    fn push_pending(&mut self, change: TransportChange) {
        let last = self.after_changes(self.pending.len());
        let change = TransportChange {
            beat: change.beat.max(last.position),
            ..change
        };
        let due = last.base_instant_at(change.beat);
        self.pending.extend(due.map(|due| (change, due)));
    }

    /// Work out again when each change's beat falls due, after the anchor or tempo moved.
    fn retime_pending(&mut self) {
        for (change, _) in std::mem::take(&mut self.pending) {
            self.push_pending(change);
        }
    }

    /// Fractional content time for frame sampling; event scheduling still uses exact ticks.
    pub(crate) fn fractional_ticks_at(&self, at: Instant) -> Option<f64> {
        if let Some(segment) = self.segment_at(at) {
            return segment.fractional_ticks_at(at);
        }
        let elapsed = match self.anchor {
            Some(anchor) => {
                at.checked_duration_since(anchor)?.as_secs_f64()
                    * (self.tempo.bpm() / 60.0)
                    * TICKS_PER_BEAT as f64
            }
            None => 0.0,
        };
        let ticks = self.position.0 as f64 + elapsed;
        // instant_at rounds to nanoseconds. Recover exact tick boundaries so a discrete
        // jump is not evaluated a fraction of a nanosecond before its breakpoint.
        let tolerance = (self.tempo.bpm() / 60.0) * TICKS_PER_BEAT as f64 * 1e-9;
        let ticks = if (ticks - ticks.round()).abs() <= tolerance {
            ticks.round()
        } else {
            ticks
        };
        (ticks.is_finite() && ticks < 18_446_744_073_709_551_616.0).then_some(ticks)
    }

    fn elapsed_ticks(&self, duration: Duration) -> Option<u64> {
        let ticks =
            (duration.as_secs_f64() * (self.tempo.bpm() / 60.0) * TICKS_PER_BEAT as f64).floor();
        // The exclusive upper bound avoids saturating float-to-integer casts.
        if !ticks.is_finite() || ticks >= 18_446_744_073_709_551_616.0 {
            None
        } else {
            Some(ticks as u64)
        }
    }

    /// `beat_at` within the current segment, ignoring a scheduled change.
    fn base_beat_at(&self, at: Instant) -> Option<BeatTime> {
        let Some(anchor) = self.anchor else {
            return Some(self.position);
        };
        let ticks = self.elapsed_ticks(at.checked_duration_since(anchor)?)?;
        self.position.ticks().checked_add(ticks).map(BeatTime)
    }

    /// `instant_at` within the current segment, ignoring a scheduled change.
    fn base_instant_at(&self, beat: BeatTime) -> Option<Instant> {
        let anchor = self.anchor?;
        let ticks = beat.ticks().checked_sub(self.position.ticks())?;
        if ticks == 0 {
            return Some(anchor);
        }
        // Binary search uses the same forward mapping: floating rounding cannot
        // make the returned deadline precede its tick. It also handles tiny BPM
        // and platform Instant limits without panics or unchecked casts.
        let reached = |nanos: u128| -> bool {
            let duration = Duration::new(
                (nanos / 1_000_000_000) as u64,
                (nanos % 1_000_000_000) as u32,
            );
            self.elapsed_ticks(duration)
                .is_none_or(|value| value >= ticks)
        };
        let mut low = 0;
        let mut high = Duration::MAX.as_nanos();
        if !reached(high) {
            return None;
        }
        while low < high {
            let mid = low + (high - low) / 2;
            if reached(mid) {
                high = mid;
            } else {
                low = mid + 1;
            }
        }
        let duration = Duration::new((low / 1_000_000_000) as u64, (low % 1_000_000_000) as u32);
        let at = anchor.checked_add(duration)?;
        // Some enormous tempos skip ticks even within one nanosecond.
        (self.base_beat_at(at)? == beat).then_some(at)
    }

    /// Take `change` now, on a stopped clock: the next play starts its first bar at zero.
    fn apply_stopped(&mut self, change: TransportChange) {
        if change.changes_nothing() {
            return;
        }
        if let Some(tempo) = change.tempo {
            self.tempo = tempo;
        }
        if let Some(signature) = change.signature {
            self.meter = signature.into();
        }
        self.scene_set = self.scene_set.with(&change);
    }
}

impl Default for InternalClock {
    fn default() -> Self {
        Self::new(Tempo::default(), TimeSignature::default())
    }
}

impl TempoClock for InternalClock {
    fn play(&mut self, at: Instant) {
        if self.anchor.is_none() {
            self.position = BeatTime::ZERO;
            self.meter = self.meter.signature.into();
            self.anchor = Some(at);
        }
    }

    fn stop(&mut self, at: Instant) -> bool {
        self.settle(at);
        let Some(position) = self.beat_at(at) else {
            return false;
        };
        self.position = position;
        self.anchor = None;
        self.pending.clear();
        true
    }

    fn is_playing(&self) -> bool {
        self.anchor.is_some()
    }

    fn rewind(&mut self) {
        if self.anchor.is_none() {
            self.position = BeatTime::ZERO;
            self.meter = self.meter.signature.into();
        }
    }
    fn tempo(&self) -> Tempo {
        self.tempo
    }

    fn set_tempo(&mut self, tempo: Tempo, at: Instant) -> bool {
        self.settle(at);
        let Some(position) = self.beat_at(at) else {
            return false;
        };
        if self.is_playing() && tempo != self.tempo {
            let Some(anchor) = self.base_instant_at(position) else {
                return false;
            };
            self.position = position;
            self.anchor = Some(anchor);
        }
        self.tempo = tempo;
        self.scene_set.tempo = None;
        self.retime_pending();
        true
    }

    fn time_signature(&self) -> TimeSignature {
        self.meter.signature
    }
    fn set_time_signature(&mut self, signature: TimeSignature) {
        self.meter.signature = signature;
        self.scene_set.signature = None;
    }

    fn tempo_at(&self, beat: BeatTime) -> Tempo {
        self.segment_of(beat).map_or(self.tempo, |s| s.tempo)
    }

    fn meter_at(&self, beat: BeatTime) -> Meter {
        self.segment_of(beat).map_or(self.meter, |s| s.meter)
    }

    fn pending_change(&self) -> Option<TransportChange> {
        self.pending.first().map(|(change, _)| *change)
    }

    fn schedule(&mut self, change: TransportChange) {
        self.pending.clear();
        self.schedule_after(change);
    }

    fn schedule_after(&mut self, change: TransportChange) {
        if !self.is_playing() {
            self.apply_stopped(change);
            return;
        }
        // One at the anchor has begun, though it hasn't been taken: overdue when a hand's tempo
        // moved the anchor past it, it waits at the anchor's beat, and `change` comes after it
        // even if its own beat is before that.
        self.pending
            .retain(|(earlier, _)| earlier.beat < change.beat || earlier.beat <= self.position);
        if !change.changes_nothing() {
            self.push_pending(change);
        }
    }

    fn settle(&mut self, now: Instant) -> bool {
        let taken = self.begun_by(now);
        if taken == 0 {
            return false;
        }
        let mut after = self.after_changes(taken);
        after.pending = self.pending.split_off(taken);
        *self = after;
        true
    }

    fn scene_set(&self) -> SceneSet {
        self.scene_set
    }

    fn beat_at(&self, at: Instant) -> Option<BeatTime> {
        match self.segment_at(at) {
            Some(segment) => segment.base_beat_at(at),
            None => self.base_beat_at(at),
        }
    }

    fn instant_at(&self, beat: BeatTime) -> Option<Instant> {
        match self.segment_of(beat) {
            Some(segment) => segment.base_instant_at(beat),
            None => self.base_instant_at(beat),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_and_round_trip_at_120_and_90() {
        let start = Instant::now();
        for (bpm, seconds, beats) in [(120.0, 2, 4), (90.0, 2, 3)] {
            let mut clock = InternalClock::new(Tempo::new(bpm).unwrap(), TimeSignature::default());
            clock.play(start);
            let beat = BeatTime::from_beats(beats).unwrap();
            assert_eq!(
                clock.beat_at(start + Duration::from_secs(seconds)),
                Some(beat)
            );
            assert_eq!(
                clock.instant_at(beat),
                Some(start + Duration::from_secs(seconds))
            );
            for ticks in [0, 1, 959, 960, 12345, 1000000] {
                let beat = BeatTime(ticks);
                let at = clock.instant_at(beat).unwrap();
                assert_eq!(clock.beat_at(at), Some(beat));
                if ticks > 0 {
                    assert!(clock.beat_at(at - Duration::from_nanos(1)).unwrap() < beat);
                }
            }
        }
    }

    #[test]
    fn tempo_change_is_continuous() {
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        let change = start + Duration::from_millis(1234);
        let before = clock.beat_at(change).unwrap();
        let tick_instant = clock.instant_at(before).unwrap();
        assert!(clock.set_tempo(Tempo::new(90.0).unwrap(), change));
        assert_eq!(clock.beat_at(change), Some(before));
        assert_eq!(clock.instant_at(before), Some(tick_instant));
        assert_eq!(clock.instant_at(BeatTime(before.ticks() - 1)), None);
        assert_eq!(
            clock.beat_at(change + Duration::from_secs(2)),
            Some(BeatTime(before.ticks() + 2880))
        );
        assert!(!clock.set_tempo(Tempo::default(), start));
        assert_eq!(clock.tempo().bpm(), 90.0);
    }

    #[test]
    fn repeated_tempo_changes_retain_phase() {
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        let mut elapsed_ns = 0_u64;
        // Integer segment integral: ticks = ns * BPM * 960 / 60e9.
        let mut weighted_ns = 0_u128;
        let mut bpm = 120_u64;
        for index in 0..1000_u64 {
            let segment_ns = 1_000_003 + (index * 7919 % 3_000_017);
            elapsed_ns += segment_ns;
            weighted_ns += u128::from(segment_ns) * u128::from(bpm);
            bpm = if bpm == 120 { 121 } else { 120 };
            assert!(clock.set_tempo(
                Tempo::new(bpm as f64).unwrap(),
                start + Duration::from_nanos(elapsed_ns),
            ));
        }
        let tail_ns = 987_654_321_u64;
        weighted_ns += u128::from(tail_ns) * u128::from(bpm);
        let expected = (weighted_ns * u128::from(TICKS_PER_BEAT) / 60_000_000_000) as u64;
        let actual = clock
            .beat_at(start + Duration::from_nanos(elapsed_ns + tail_ns))
            .unwrap()
            .ticks();
        assert!(actual.abs_diff(expected) <= 1, "{actual} versus {expected}");
    }

    #[test]
    fn stop_freezes_and_play_restarts() {
        let start = Instant::now();
        let mut clock = InternalClock::default();
        assert!(!clock.is_playing());
        assert_eq!(clock.beat_at(start), Some(BeatTime::ZERO));
        assert_eq!(clock.instant_at(BeatTime::ZERO), None);
        clock.play(start);
        clock.play(start + Duration::from_secs(1));
        assert_eq!(
            clock.beat_at(start + Duration::from_secs(1)),
            Some(BeatTime(1920))
        );
        assert_eq!(clock.beat_at(start - Duration::from_nanos(1)), None);
        assert!(!clock.stop(start - Duration::from_nanos(1)));
        assert!(clock.stop(start + Duration::from_secs(1)));
        assert_eq!(
            clock.beat_at(start + Duration::from_secs(10)),
            Some(BeatTime(1920))
        );
        assert_eq!(clock.instant_at(BeatTime(1920)), None);
        assert!(clock.set_tempo(Tempo::new(90.0).unwrap(), start));
        clock.play(start + Duration::from_secs(10));
        assert_eq!(
            clock.beat_at(start + Duration::from_secs(10)),
            Some(BeatTime::ZERO)
        );
    }

    #[test]
    fn rewind_resets_a_stopped_clock_but_not_a_playing_one() {
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        clock.rewind();
        assert!(clock.is_playing());
        assert_eq!(
            clock.beat_at(start + Duration::from_secs(1)),
            Some(BeatTime(1920))
        );
        assert!(clock.stop(start + Duration::from_secs(1)));
        assert_eq!(clock.beat_at(start), Some(BeatTime(1920)));
        clock.rewind();
        assert_eq!(clock.beat_at(start), Some(BeatTime::ZERO));
        assert!(!clock.is_playing());
    }

    #[test]
    fn signature_helpers_and_changes_do_not_change_position() {
        let start = Instant::now();
        let mut clock = InternalClock::default();
        assert_eq!(clock.time_signature().bar_length(), BeatTime(3840));
        clock.play(start);
        clock.set_time_signature(TimeSignature::new(6, 8).unwrap());
        assert_eq!(clock.time_signature().bar_length(), BeatTime(2880));
        assert_eq!(
            clock.beat_at(start + Duration::from_secs(1)),
            Some(BeatTime(1920))
        );
    }

    fn change(beat: u64, bpm: Option<f64>, signature: Option<(u16, u16)>) -> TransportChange {
        TransportChange {
            beat: BeatTime(beat),
            tempo: bpm.map(|bpm| Tempo::new(bpm).unwrap()),
            signature: signature.map(|(n, d)| TimeSignature::new(n, d).unwrap()),
        }
    }

    #[test]
    fn a_scheduled_change_keeps_the_beat_continuous_and_runs_on_at_its_tempo() {
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        clock.schedule(change(3840, Some(90.0), Some((7, 8))));
        let at = start + Duration::from_secs(2);
        // Before the change: the old tempo, signature and grid; from it on, the new ones.
        assert_eq!(clock.instant_at(BeatTime(3840)), Some(at));
        assert_eq!(
            clock.beat_at(at - Duration::from_nanos(1)),
            Some(BeatTime(3839))
        );
        assert_eq!(clock.beat_at(at), Some(BeatTime(3840)));
        assert_eq!(
            clock.beat_at(at + Duration::from_secs(2)),
            Some(BeatTime(3840 + 2880))
        );
        assert_eq!(
            clock.instant_at(BeatTime(3840 + 2880)),
            Some(at + Duration::from_secs(2))
        );
        assert_eq!(clock.tempo_at(BeatTime(3839)).bpm(), 120.0);
        assert_eq!(clock.tempo_at(BeatTime(3840)).bpm(), 90.0);
        assert_eq!(clock.meter_at(BeatTime(3839)), Meter::default());
        let meter = clock.meter_at(BeatTime(3840));
        assert_eq!(meter.signature, TimeSignature::new(7, 8).unwrap());
        assert_eq!((meter.origin, meter.bars_before), (BeatTime(3840), 1));
        // Nothing moves until it comes due.
        assert_eq!(clock.tempo().bpm(), 120.0);
        assert!(!clock.settle(at - Duration::from_nanos(1)));
        assert_eq!(clock.scene_set(), SceneSet::default());
        assert!(clock.settle(at + Duration::from_millis(5)));
        assert_eq!(clock.tempo().bpm(), 90.0);
        assert_eq!(clock.time_signature(), TimeSignature::new(7, 8).unwrap());
        assert_eq!(clock.pending_change(), None);
        assert_eq!(
            clock.beat_at(at + Duration::from_secs(2)),
            Some(BeatTime(3840 + 2880)),
            "settling moves nothing"
        );
        assert_eq!(
            clock.scene_set(),
            SceneSet {
                changes: 1,
                tempo: Some(Tempo::new(90.0).unwrap()),
                signature: Some(TimeSignature::new(7, 8).unwrap()),
            }
        );
        // A tempo set by hand afterwards is no longer the scene's.
        assert!(clock.set_tempo(Tempo::new(100.0).unwrap(), at + Duration::from_secs(3)));
        assert_eq!(clock.scene_set().tempo, None);
        assert_eq!(clock.scene_set().changes, 1);
    }

    #[test]
    fn a_tempo_change_before_the_scene_change_moves_its_instant_not_its_beat() {
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        clock.schedule(change(3840, Some(90.0), None));
        // Twice as fast from beat 2: beat 4 comes half a second sooner.
        assert!(clock.set_tempo(Tempo::new(240.0).unwrap(), start + Duration::from_secs(1)));
        assert_eq!(
            clock.instant_at(BeatTime(3840)),
            Some(start + Duration::from_millis(1500))
        );
        assert!(clock.settle(start + Duration::from_millis(1500)));
        assert_eq!(clock.tempo().bpm(), 90.0);
        assert_eq!(clock.scene_set().tempo, Some(Tempo::new(90.0).unwrap()));
    }

    #[test]
    fn a_change_due_by_a_tempo_change_or_stop_is_taken_first() {
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        clock.schedule(change(3840, Some(90.0), None));
        assert!(clock.set_tempo(Tempo::new(60.0).unwrap(), start + Duration::from_secs(3)));
        // Beat 4 at two seconds, then one second at 90 BPM: beat 5.5.
        assert_eq!(
            clock.beat_at(start + Duration::from_secs(3)),
            Some(BeatTime(3840 + 1440))
        );
        assert_eq!(clock.scene_set().tempo, None, "the hand's tempo came last");
        let mut clock = InternalClock::default();
        clock.play(start);
        clock.schedule(change(3840, Some(90.0), None));
        assert!(clock.stop(start + Duration::from_secs(3)));
        assert_eq!(clock.beat_at(start), Some(BeatTime(3840 + 1440)));
        assert_eq!(clock.tempo().bpm(), 90.0);
    }

    #[test]
    fn stop_drops_a_waiting_change_and_an_empty_one_withdraws_it() {
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        clock.schedule(change(3840, Some(90.0), Some((3, 4))));
        assert!(clock.stop(start + Duration::from_secs(1)));
        assert_eq!(clock.pending_change(), None);
        assert_eq!(clock.tempo().bpm(), 120.0);
        clock.play(start + Duration::from_secs(5));
        clock.schedule(change(3840, Some(90.0), None));
        clock.schedule(change(7680, None, None));
        assert_eq!(clock.pending_change(), None);
        assert!(!clock.settle(start + Duration::from_secs(60)));
        assert_eq!(clock.scene_set().changes, 0);
    }

    #[test]
    fn a_change_after_another_is_timed_by_it_and_both_are_taken_in_order() {
        let start = Instant::now();
        let ms = |n| start + Duration::from_millis(n);
        let mut clock = InternalClock::default();
        clock.play(start);
        clock.schedule(change(3840, Some(240.0), Some((7, 8))));
        clock.schedule_after(change(4800, Some(60.0), None));
        // Beat 4 at two seconds, beat 5 a quarter of a second on, beat 6 a second after that.
        assert_eq!(clock.pending_change().unwrap().beat, BeatTime(3840));
        for (beat, at, bpm) in [
            (2880, 1500, 120.0),
            (3840, 2000, 240.0),
            (4320, 2125, 240.0),
            (4800, 2250, 60.0),
            (5760, 3250, 60.0),
        ] {
            assert_eq!(clock.instant_at(BeatTime(beat)), Some(ms(at)));
            assert_eq!(clock.beat_at(ms(at)), Some(BeatTime(beat)));
            assert_eq!(clock.fractional_ticks_at(ms(at)), Some(beat as f64));
            assert_eq!(clock.tempo_at(BeatTime(beat)).bpm(), bpm);
        }
        let seven = TimeSignature::new(7, 8).unwrap();
        assert_eq!(clock.meter_at(BeatTime(5760)).signature, seven);

        let mut one_by_one = clock.clone();
        assert!(one_by_one.settle(ms(2000)));
        assert_eq!(one_by_one.tempo().bpm(), 240.0);
        assert_eq!(one_by_one.pending_change().unwrap().beat, BeatTime(4800));
        assert!(one_by_one.settle(ms(2250)));
        // Or both at once, after a stall.
        assert!(clock.settle(ms(3000)));
        for clock in [clock, one_by_one] {
            assert_eq!(clock.tempo().bpm(), 60.0);
            assert_eq!(clock.pending_change(), None);
            assert_eq!(clock.instant_at(BeatTime(5760)), Some(ms(3250)));
            assert_eq!(clock.time_signature(), seven);
            assert_eq!(clock.scene_set().changes, 2);
        }
    }

    #[test]
    fn a_tempo_by_hand_moves_every_change_to_come() {
        let start = Instant::now();
        let ms = |n| start + Duration::from_millis(n);
        let mut clock = InternalClock::default();
        clock.play(start);
        clock.schedule(change(3840, Some(240.0), None));
        clock.schedule_after(change(4800, Some(60.0), None));
        // Twice as fast from beat 2: beat 4 comes half a second sooner, and so do beats 5 and 6.
        assert!(clock.set_tempo(Tempo::new(240.0).unwrap(), ms(1000)));
        for (beat, at) in [(3840, 1500), (4800, 1750), (5760, 2750)] {
            assert_eq!(clock.instant_at(BeatTime(beat)), Some(ms(at)));
        }
    }

    #[test]
    fn a_launch_replaces_every_change_to_come_and_a_follow_action_those_from_its_beat_on() {
        let start = Instant::now();
        let mut two = InternalClock::default();
        two.play(start);
        two.schedule(change(3840, Some(240.0), None));
        two.schedule_after(change(4800, Some(60.0), None));
        let tempos = |clock: &InternalClock| {
            [3839, 3840, 4800, 7680].map(|beat| clock.tempo_at(BeatTime(beat)).bpm())
        };
        assert_eq!(tempos(&two), [120.0, 240.0, 60.0, 60.0]);
        for (after, beat, bpm, expected) in [
            (false, 7680, Some(90.0), [120.0, 120.0, 120.0, 90.0]),
            (false, 7680, None, [120.0; 4]),
            (true, 7680, Some(90.0), [120.0, 240.0, 60.0, 90.0]),
            (true, 4800, Some(90.0), [120.0, 240.0, 90.0, 90.0]),
            (true, 4800, None, [120.0, 240.0, 240.0, 240.0]),
            (true, 3840, None, [120.0; 4]),
        ] {
            let (mut clock, change) = (two.clone(), change(beat, bpm, None));
            if after {
                clock.schedule_after(change);
            } else {
                clock.schedule(change);
            }
            assert_eq!(tempos(&clock), expected, "{after} {beat} {bpm:?}");
        }
    }

    /// Two follow actions overdue when a hand sets the tempo: the clock is past both beats, and both
    /// scenes still count, in their order.
    #[test]
    fn a_change_overdue_at_a_tempo_by_hand_is_kept_when_another_overdue_one_follows() {
        let start = Instant::now();
        let ms = |n| start + Duration::from_millis(n);
        let seven = TimeSignature::new(7, 8).unwrap();
        for signature in [Some((7, 8)), None] {
            let mut clock = InternalClock::default();
            clock.play(start);
            assert!(clock.set_tempo(Tempo::new(240.0).unwrap(), ms(2500)));
            clock.schedule_after(change(3840, Some(60.0), None));
            clock.schedule_after(change(4320, None, signature));
            // Beat 5 at 2.5 seconds, and beat 6 a second on at the first scene's tempo.
            let read = |clock: &InternalClock| {
                assert_eq!(clock.tempo_at(BeatTime(4800)).bpm(), 60.0);
                assert_eq!(clock.instant_at(BeatTime(5760)), Some(ms(3500)));
                let is_seven = clock.meter_at(BeatTime(5760)).signature == seven;
                assert_eq!(is_seven, signature.is_some());
            };
            read(&clock);
            assert!(clock.settle(ms(2500)));
            read(&clock);
            assert_eq!(clock.pending_change(), None);
            // A launch by hand still replaces it.
            clock.schedule_after(change(4800, Some(90.0), None));
            clock.schedule(change(7680, None, None));
            assert_eq!(clock.tempo_at(BeatTime(7680)).bpm(), 60.0);
        }
    }

    #[test]
    fn a_stopped_clock_takes_a_change_at_once_and_play_restarts_bar_counting() {
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.schedule(change(0, Some(90.0), Some((7, 8))));
        assert_eq!(clock.pending_change(), None);
        assert_eq!(clock.tempo().bpm(), 90.0);
        assert_eq!(clock.meter_at(BeatTime::ZERO).origin, BeatTime::ZERO);
        assert_eq!(clock.scene_set().changes, 1);
        clock.play(start);
        clock.schedule(change(3360, None, Some((4, 4))));
        assert!(clock.stop(start + Duration::from_secs(10)));
        assert_eq!(clock.meter_at(BeatTime(20_000)).origin, BeatTime(3360));
        clock.rewind();
        assert_eq!(clock.meter_at(BeatTime(20_000)), Meter::default());
    }

    #[test]
    fn extreme_tempos_fail_without_panicking() {
        let start = Instant::now();
        let mut clock = InternalClock::new(Tempo::new(f64::MAX).unwrap(), TimeSignature::default());
        clock.play(start);
        assert_eq!(clock.beat_at(start), Some(BeatTime::ZERO));
        assert_eq!(clock.beat_at(start + Duration::from_secs(1)), None);
        assert_eq!(clock.instant_at(BeatTime(1)), None);
        assert!(clock.set_tempo(Tempo::new(f64::MIN_POSITIVE).unwrap(), start));
        assert_eq!(clock.instant_at(BeatTime(1)), None);
    }
}
