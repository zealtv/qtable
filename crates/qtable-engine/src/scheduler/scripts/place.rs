//! Where the rows of a clip that plays stand, for a client: published with the rest of a voice, and worked
//! out from the beat whenever a client asks. The scheduler does nothing for it as a hit goes.
use super::VoiceScript;
use crate::model::{BeatTime, ClipId, TICKS_PER_BEAT, TrackId};
use crate::scheduler::PublishedState;
use crate::scheduler::timeline::Origin;
use crate::source::KeyId;
use std::time::Instant;

/// What a voice publishes of its script.
#[derive(Clone, Copy, Debug)]
pub(in crate::scheduler) struct PublishedScript {
    origin: Origin,
    /// What a row with no length of its own lasts.
    bar: BeatTime,
    /// The texts that sound, each from so many ticks after the origin: the one an edit took the place of,
    /// the one that plays, and the one that waits. None is silence, or a text with a mistake.
    texts: [(BeatTime, Option<KeyId>); 3],
}

/// Where the rows of a clip stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptPlace {
    /// The text that sounds (`KeyId::of` it).
    pub text: KeyId,
    /// The ticks since the beat its rows count from, and the bar they go by: what
    /// `script::Program::reached` takes.
    pub at: BeatTime,
    pub bar: BeatTime,
}

impl VoiceScript {
    pub(in crate::scheduler) fn published(&self, bar: BeatTime) -> PublishedScript {
        let (since, before) = self.before;
        let playing = self.playable.as_ref().filter(|_| !self.over);
        let coming = self.coming.as_ref().map(|coming| {
            let text = coming.playable.as_ref();
            (coming.at, text.map(|playable| playable.id))
        });
        PublishedScript {
            origin: self.origin,
            bar,
            texts: [
                (BeatTime::ZERO, before),
                (since, playing.map(|playable| playable.id)),
                coming.unwrap_or((BeatTime(u64::MAX), None)),
            ],
        }
    }
}

impl PublishedState {
    /// Where the rows of `clip` stand at `now`, as the first output to hear them does: `delay` gives the ms
    /// that one is behind the beat on a track, or before it. None where they don't play.
    pub(crate) fn script_place(
        &self,
        clip: ClipId,
        delay: impl Fn(TrackId) -> f64,
        now: Instant,
    ) -> Option<ScriptPlace> {
        if !self.playing {
            return None;
        }
        let since = now.saturating_duration_since(self.anchor).as_secs_f64()
            - self.anchor.saturating_duration_since(now).as_secs_f64();
        let places = self.tracks.iter().filter(|voice| voice.clip == clip);
        let places = places.filter_map(|voice| {
            let script = voice.script.as_ref()?;
            let ticks = (since - delay(voice.track) / 1000.0) * self.tempo.bpm() / 60.0
                * TICKS_PER_BEAT as f64;
            let beat = self.beat.ticks() as f64 + ticks;
            let beat = (beat >= 0.0).then_some(BeatTime(beat as u64))?;
            let mut stops = self.pending_stops.iter();
            let stopped = stops.any(|(track, stop)| *track == voice.track && *stop <= beat);
            let over = stopped || voice.cutoff.is_some_and(|end| end <= beat);
            if beat < voice.launch || over {
                return None;
            }
            let at = BeatTime(script.origin.until(beat));
            let text = script.texts.iter().rfind(|(from, _)| *from <= at)?.1?;
            let bar = script.bar;
            Some((voice.launch, ScriptPlace { text, at, bar }))
        });
        let place = places.max_by_key(|(launch, _)| *launch);
        place.map(|(_, place)| place)
    }
}
