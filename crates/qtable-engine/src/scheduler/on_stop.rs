//! The Triggers rows marked to fire when their track stops playing (decided 2026-12-30), and the check
//! that says when: a clip was playing on the track, and from this beat on none is.
//!
//! It is a check of its own, beside `silence.rs`: that one counts a clip still waiting to launch as
//! sounding, so that a client hears of a cancelled launch, and here a waiting clip has played nothing.
//! It is asked only at a command and at an event that can start or end a clip, never at a hit, and in a
//! set with no such row it looks at nothing.
//!
//! What it finds goes as a press of the row does (`commands::fire`): at the stop, later by a positive
//! delay on each output and never earlier, after any clip hit due by then.
use super::planner::Voice;
use super::*;
use crate::model::EventRef;

/// Every marked row in the set, a track's in the order its chain and its lists have them. Shared by
/// the planner's clones.
pub(super) type Rows = Arc<[(TrackId, EventRef)]>;

pub(super) fn rows(project: &Project) -> Rows {
    let mut rows = Vec::new();
    for track in &project.tracks {
        for device in &track.devices {
            let Some(list) = device.triggers() else {
                continue;
            };
            let marked = list.entries.iter().filter(|row| row.on_stop);
            rows.extend(marked.map(|row| {
                let (device, key) = (device.id, row.key.clone());
                (track.id, EventRef { device, key })
            }));
        }
    }
    rows.into()
}

/// The tracks with a marked row that play as a beat comes, before what happens there.
pub(super) struct Moment {
    /// A clip that starts by here has started.
    beat: BeatTime,
    /// One cut off by here has stopped: `beat`, or where a command that waited for hits applies.
    cut: BeatTime,
    playing: Vec<TrackId>,
}

/// Which stops have been told.
#[derive(Default)]
pub(super) struct Watch {
    /// The clips a told stop ended that are still held, for hits a delay keeps back or because their own
    /// end is still to be taken: what is left of them is no second stop.
    over: Vec<u64>,
}

impl Watch {
    /// Before `event` is consumed. None for one that stops no track: a hit, a follow action carried out
    /// ahead of its beat, whose stops wait for theirs, and any event in a set with no marked row.
    pub(super) fn at_event(&self, planner: &Planner, event: &DueEvent) -> Option<Moment> {
        if planner.on_stop.is_empty() {
            return None;
        }
        let beat = match event.action {
            PlannedAction::StopTrack(track) => {
                let stop = planner.stops_before.get(&track);
                stop.or_else(|| planner.stops.get(&track))?.beat
            }
            PlannedAction::Follow {
                launch_beat, due, ..
            }
            | PlannedAction::SceneFollow {
                launch_beat, due, ..
            } => (event.at >= due).then_some(launch_beat)?,
            PlannedAction::TrackSilent(_) => planner.end_of(planner.voice(event.voice)?)?,
            PlannedAction::RetireVoice => planner.voice(event.voice)?.cutoff?,
            PlannedAction::Send { .. }
            | PlannedAction::Automate { .. }
            | PlannedAction::Run { .. }
            | PlannedAction::Script { .. } => return None,
        };
        // A clip that would start on the beat has played nothing.
        Some(self.moment(planner, (beat, beat), |voice| voice.launch < beat))
    }

    /// Before a command is applied, at `at`. It may have waited for hits due just after it came, and a clip
    /// that started meanwhile has sent: what plays is asked as of now.
    pub(super) fn at_command(
        &self,
        planner: &Planner,
        clock: &impl TempoClock,
        at: Instant,
    ) -> Option<Moment> {
        if planner.on_stop.is_empty() {
            return None;
        }
        let beat = clock.beat_at(at.max(Instant::now()))?;
        // It may be from before the clock's last change of tempo.
        let cut = clock.beat_at(at).unwrap_or(beat);
        // A clip that started within this tick may have sent.
        Some(self.moment(planner, (beat, cut), |voice| voice.launch <= beat))
    }

    fn moment(
        &self,
        planner: &Planner,
        (beat, cut): (BeatTime, BeatTime),
        started: impl Fn(&Voice) -> bool,
    ) -> Moment {
        let mut playing: Vec<TrackId> = Vec::new();
        for &(track, _) in planner.on_stop.iter() {
            let plays = |voice: &Voice| {
                voice.track == track
                    && !voice.silent
                    && started(voice)
                    && !self.over.contains(&voice.id)
            };
            if playing.last() != Some(&track) && planner.voices.iter().any(plays) {
                playing.push(track);
            }
        }
        Moment { beat, cut, playing }
    }

    /// After the event or the command: the rows to fire, for each track that played as `moment` came
    /// and plays nothing from its beat on. A clip that starts on the beat takes over, and is no stop.
    pub(super) fn stopped(
        &mut self,
        planner: &Planner,
        moment: Option<Moment>,
    ) -> Vec<(TrackId, EventRef)> {
        let Some(Moment {
            beat,
            cut,
            mut playing,
        }) = moment
        else {
            return Vec::new();
        };
        playing.retain(|&track| {
            !planner.voices.iter().any(|voice| {
                voice.track == track
                    && !voice.silent
                    && voice.launch <= beat
                    && voice.cutoff.is_none_or(|end| end > cut)
            })
        });
        if playing.is_empty() {
            return Vec::new();
        }
        self.over
            .retain(|id| planner.voices.iter().any(|voice| voice.id == *id));
        let over = planner.voices.iter().filter(|voice| {
            !voice.silent && voice.launch <= beat && playing.contains(&voice.track)
        });
        self.over.extend(over.map(|voice| voice.id));
        let rows = planner.on_stop.iter();
        rows.filter(|(track, _)| playing.contains(track))
            .cloned()
            .collect()
    }
}

impl Planner {
    fn voice(&self, id: u64) -> Option<&Voice> {
        self.voices.iter().find(|voice| voice.id == id)
    }

    /// The beat `voice` ends at: its clip's own end, or where another launch or a stop cuts it off.
    fn end_of(&self, voice: &Voice) -> Option<BeatTime> {
        let clip = self.project.clip(voice.track, voice.slot);
        let end = clip
            .filter(|clip| !clip.looping)
            .and_then(|clip| voice.timeline(clip).pass_end());
        end.into_iter().chain(voice.cutoff).min()
    }
}
