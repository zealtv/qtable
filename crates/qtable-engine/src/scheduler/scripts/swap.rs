//! A clip's script edited while the clip plays: the rows that play go on to the next point of the clip's
//! launch quantisation, and the new ones come in there with their beats counting on. A text with a mistake
//! changes nothing that plays. In a clip that is over, and may yet sound again, the new ones come in at once.
use super::programs::{Programs, Read};
use super::voice::Coming;
use super::{Playable, VoiceScript, delay};
use crate::clock::TempoClock;
use crate::model::{BeatTime, ClipId, GlobalQuantisation, Project};
use crate::scheduler::follow::{LaunchOrigin, grid_boundary};
use crate::scheduler::{Planner, Voice};
use std::sync::Arc;
use std::time::Instant;

impl Planner {
    /// The set's scripts are now `programs`, after an edit at `now`. What they replace, for another
    /// thread to free.
    pub(in crate::scheduler) fn take_programs(
        &mut self,
        programs: Programs,
        clock: &impl TempoClock,
        now: Instant,
    ) -> Programs {
        for index in 0..self.voices.len() {
            let voice = &self.voices[index];
            if self.programs.same_for(&programs, voice.clip) {
                continue;
            }
            let to = match programs.get(voice.clip) {
                // The last that could be read plays on.
                Some(Read::Mistaken(_)) => continue,
                Some(Read::Plays(playable)) => Some(playable),
                None => None,
            };
            if voice.script.is_none() && to.is_none() {
                continue;
            }
            let beat = if voice.silent {
                let cut = clock.beat_at(now).is_none_or(|beat| voice.is_cut(beat));
                let beat = resumes(&self.project, voice, clock, now);
                beat.filter(|_| !cut)
            } else {
                self.swap_beat(voice, clock, now)
            };
            let Some(beat) = beat else {
                continue;
            };
            let clip = self.project.clip(voice.track, voice.slot);
            let end = clip.and_then(|clip| voice.timeline(clip).end());
            let voice = &mut self.voices[index];
            if voice.silent {
                voice.skip_silence(end, beat, clock);
            }
            match &mut voice.script {
                Some(script) => {
                    let bpm = clock.tempo_at(beat).bpm();
                    let at = BeatTime(script.origin.until(beat));
                    let script = Arc::make_mut(script);
                    script.swap(to.cloned(), at, bpm);
                    script.reset_sets(clock.beat_at(now).unwrap_or(beat));
                }
                None => {
                    let mut script = VoiceScript::new(to.cloned(), voice.origin, beat);
                    script.starting = true;
                    voice.script = Some(Arc::new(script));
                }
            }
        }
        for clip in self.programs.clips() {
            let Some(Read::Plays(old)) = self.programs.get(clip) else {
                continue;
            };
            let kept = match programs.get(clip) {
                Some(Read::Plays(new)) => Arc::ptr_eq(old, new),
                _ => false,
            };
            if !kept {
                self.scripts_replaced.push(Arc::clone(old));
            }
        }
        for clip in self.programs.clips().chain(programs.clips()) {
            let plays = !matches!(programs.get(clip), Some(Read::Mistaken(_)));
            let changed = plays && !self.programs.same_for(&programs, clip);
            if changed && !self.scripts_edited.contains(&clip) {
                self.scripts_edited.push(clip);
            }
        }
        // What an edit sets may be new to its track.
        self.mark_early();
        std::mem::replace(&mut self.programs, programs)
    }

    /// The replaced readings that nothing holds any more, for another thread to free: a voice may be the last
    /// to let go of one, as an edit comes in on the beat.
    pub(in crate::scheduler) fn scripts_unheld(&mut self) -> Vec<Arc<Playable>> {
        let unheld = |playable: &mut Arc<Playable>| Arc::strong_count(playable) == 1;
        self.scripts_replaced.extract_if(.., unheld).collect()
    }

    /// The edits that have come in since the last call: each clip, and the text that plays there, or the
    /// clip's own where that holds no rows. One to a clip that isn't playing is in at once.
    pub(in crate::scheduler) fn scripts_begun(&mut self) -> Vec<(ClipId, String)> {
        if self.scripts_edited.is_empty() {
            return Vec::new();
        }
        let waits = |clip: &ClipId| {
            let waiting = |voice: &Voice| {
                let script = voice.script.as_ref();
                let sounds = voice.clip == *clip && !voice.silent;
                sounds && script.is_some_and(|script| script.waits())
            };
            self.voices.iter().any(waiting)
        };
        let edited = std::mem::take(&mut self.scripts_edited);
        let (left, begun): (_, Vec<_>) = edited.into_iter().partition(waits);
        self.scripts_edited = left;
        let text = |clip: ClipId| match self.programs.get(clip) {
            Some(Read::Plays(playable)) => Some(playable.text.clone()),
            // A text that can't be read came after the edit, which plays on.
            Some(Read::Mistaken(_)) => {
                let voices = self.voices.iter().filter(|voice| voice.clip == clip);
                let mut playing = voices.filter_map(|v| v.script.as_ref()?.playable.as_ref());
                playing.next().map(|playable| playable.text.clone())
            }
            None => {
                let slots = self.project.tracks.iter().flat_map(|track| &track.slots);
                let mut clips = slots.filter_map(|slot| slot.clip.as_ref());
                clips.find(|c| c.id == clip).map(|c| c.script.clone())
            }
        };
        let begun = begun.into_iter();
        begun.filter_map(|clip| Some((clip, text(clip)?))).collect()
    }

    /// Where an edit at `now` comes in: at the next boundary of the clip's launch quantisation, or with
    /// none where the answers in hand end. It is never before the launch, nor before a beat that an output
    /// set early may have sent already. Where nothing of the old text has been asked for, it takes its place.
    fn swap_beat(&self, voice: &Voice, clock: &impl TempoClock, now: Instant) -> Option<BeatTime> {
        let clip = self.project.clip(voice.track, voice.slot)?;
        let sent = clock.beat_at(now + delay::early(&self.project, voice.track))?;
        let unsent = BeatTime(sent.0.saturating_add(1));
        let unasked = voice.script.as_ref();
        let unasked = unasked.filter(|script| !script.is_idle() && script.is_unasked());
        if let Some(script) = unasked {
            return script.origin.plus(script.answered().0);
        }
        let origin = LaunchOrigin::Manual;
        let grid = origin.grid(clip.quantisation, self.project.global_quantisation);
        let beat = if grid == GlobalQuantisation::None {
            let answered = voice.script.as_ref().and_then(|script| {
                let answered = (!script.is_idle()).then(|| script.answered())?;
                script.origin.plus(answered.0)
            });
            answered.map_or(unsent, |answered| answered.max(unsent))
        } else {
            // With none to be found it comes in as soon as it can.
            grid_boundary(origin, grid, unsent, clock).unwrap_or(unsent)
        };
        Some(beat.max(voice.launch))
    }
}

/// The first beat from `now` on that no output of `voice` is behind, where a clip that was over goes on.
fn resumes(
    project: &Project,
    voice: &Voice,
    clock: &impl TempoClock,
    now: Instant,
) -> Option<BeatTime> {
    let at = now + delay::early(project, voice.track);
    let beat = clock.beat_at(at)?;
    let passed = clock.instant_at(beat).is_some_and(|on| on < at);
    Some(BeatTime(beat.0.saturating_add(u64::from(passed))))
}

impl Voice {
    /// An edit at `now` to a clip that is over, by its `end` before the edit, which may sound again in
    /// `project`: its script goes on from now, without the time it was silent.
    pub(in crate::scheduler) fn leave_silence(
        &mut self,
        project: &Project,
        end: Option<BeatTime>,
        clock: &impl TempoClock,
        now: Instant,
    ) {
        if self.script.is_some()
            && let Some(to) = resumes(project, self, clock, now)
        {
            self.skip_silence(end, to, clock);
        }
    }

    fn skip_silence(&mut self, end: Option<BeatTime>, to: BeatTime, clock: &impl TempoClock) {
        let Some(script) = &mut self.script else {
            return;
        };
        let end = end.map_or(to, |end| end.min(to));
        let ticks = |beat| BeatTime(script.origin.until(beat));
        let (end, from) = (ticks(end), ticks(to));
        Arc::make_mut(script).skip(end, from, clock.tempo_at(to).bpm());
    }
}

impl VoiceScript {
    /// Whether it plays nothing, and so will answer nothing more.
    pub(super) fn is_idle(&self) -> bool {
        self.over || self.playable.is_none()
    }

    /// What plays once any edit has come in.
    pub(super) fn wanted(&self) -> Option<&Arc<Playable>> {
        let coming = self.coming.as_ref().map(|coming| &coming.playable);
        coming.unwrap_or(&self.playable).as_ref()
    }

    /// Play `to` from `at`, ticks since the origin. An edit to the text that plays already, as an undo is
    /// while the edit before it waits, changes nothing, though a script that failed starts again.
    fn swap(&mut self, to: Option<Arc<Playable>>, at: BeatTime, bpm: f64) {
        if let Some(to) = &to {
            self.fit(to);
        }
        let text = |playable: Option<&Arc<Playable>>| match (playable, &to) {
            (Some(playable), Some(to)) => playable.text == to.text,
            (None, None) => true,
            _ => false,
        };
        if !self.over && text(self.wanted()) {
            return;
        }
        if !self.over && text(self.playable.as_ref()) {
            self.coming = None;
            return;
        }
        self.mistake = None;
        self.coming = Some(Coming { at, playable: to });
        if self.is_idle() || self.answered() >= at {
            self.starting |= self.is_idle();
            self.come_in(bpm);
        }
    }
}
