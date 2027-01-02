//! What a voice's script is asked for next, and when.
use super::{AHEAD, LONGEST, STRETCH};
use crate::clock::{InternalClock, TempoClock};
use crate::model::{BeatTime, Clip, Project, TICKS_PER_BEAT, TrackId};
use crate::scheduler::timeline::Region;
use crate::scheduler::{Voice, delay};
use crate::script::{Outputs, Place, Stretch};
use std::time::{Duration, Instant};

/// The stretch a voice wants next: from `from`, which falls on `beat` and at `at`.
pub(super) struct Next {
    from: BeatTime,
    beat: BeatTime,
    pub at: Instant,
    /// The clip's own end, or where something cuts it off.
    end: Option<BeatTime>,
    /// How long before `at` to ask.
    ahead: Duration,
    place: Option<Place>,
    seconds: f64,
}

impl Next {
    /// None once the clip has ended, or where the clock can't place it.
    pub fn of(voice: &Voice, project: &Project, clock: &InternalClock) -> Option<Self> {
        let script = voice.script.as_ref()?;
        let clip = project.clip(voice.track, voice.slot)?;
        let timeline = voice.timeline(clip);
        let from = script.answered();
        let beat = script.origin.plus(from.0)?;
        // What plays is asked for only up to an edit that waits.
        let coming = script.coming.as_ref();
        let coming = coming.and_then(|coming| script.origin.plus(coming.at.0));
        let end = timeline.end().into_iter().chain(coming).min();
        if end.is_some_and(|end| beat >= end) {
            return None;
        }
        Some(Self {
            from,
            beat,
            at: script.instant(from, clock)?,
            end,
            ahead: AHEAD + delay::early(project, voice.track),
            place: place_in(clip, timeline.position_at(beat)),
            seconds: script.seconds(clock.tempo_at(beat).bpm()),
        })
    }

    /// The stretch to ask for at `now`, or when to ask if that is still to come.
    pub fn asked_by(
        &self,
        clock: &InternalClock,
        now: Instant,
    ) -> Result<Stretch, Option<Instant>> {
        let due = self.at.checked_sub(self.ahead).unwrap_or(self.at);
        if now < due {
            return Err(Some(due));
        }
        let tempo = clock.tempo_at(self.beat).bpm();
        let ticks = |long: Duration| {
            let ticks = long.as_secs_f64() * tempo / 60.0 * TICKS_PER_BEAT as f64;
            (ticks.round() as u64).max(1)
        };
        // At a launch, and after an answer that came late, one stretch covers the whole gap.
        let reach = clock.beat_at(now + self.ahead).map_or(0, |beat| beat.0);
        let to = self.beat.0.saturating_add(ticks(STRETCH));
        let to = to
            .max(reach)
            .min(self.beat.0.saturating_add(ticks(LONGEST)))
            .min(self.end.map_or(u64::MAX, |end| end.0));
        let length = to.saturating_sub(self.beat.0);
        if length == 0 {
            return Err(None);
        }
        Ok(Stretch {
            from: self.from,
            to: BeatTime(self.from.0.saturating_add(length)),
            place: self.place,
            seconds: self.seconds,
            tempo,
        })
    }
}

/// Where the content position `position` stands in the loop of `clip`, or with Loop off from its Start to
/// its End, as `clip.phase` has it for a hit.
fn place_in(clip: &Clip, position: BeatTime) -> Option<Place> {
    let region = Region::of(clip);
    let (from, to) = if region.looping {
        (region.loop_start, region.loop_end)
    } else {
        (region.start, region.end)
    };
    let length = to.0.checked_sub(from.0).filter(|length| *length > 0)?;
    let at = (i128::from(position.0) - i128::from(from.0)).rem_euclid(i128::from(length));
    Some(Place {
        at: BeatTime(u64::try_from(at).unwrap_or(0)),
        length: BeatTime(length),
    })
}

/// The outputs `track` sends to now.
pub(super) fn outputs(project: &Project, track: TrackId) -> Outputs {
    let none = Outputs {
        count: 0,
        frames: 0.0,
    };
    project
        .sending_outputs(track)
        .fold(none, |all, output| Outputs {
            count: all.count.saturating_add(1),
            frames: all.frames
                + output
                    .output_stage()
                    .map_or(0.0, |stage| stage.frame_rate as f32),
        })
}
