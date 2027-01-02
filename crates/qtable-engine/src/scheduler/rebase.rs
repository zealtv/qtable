//! Keep playing voices coherent when the project is edited under them.
use super::changed::Changed;
use super::*;
use crate::model::{ArgumentRef, AutomationEnvelope, Clip, EventRef, HitRef, Lane, Track};

/// Event indices in playback order. Hits on one beat go top lane first, as the clip editor draws
/// the lanes (`Clip::hit_lanes`), whatever order they were added in; hits stacked in one lane keep
/// insertion order, which their draws and counts rest on.
pub(super) fn event_order(project: &Project, track: TrackId, clip: &Clip) -> Vec<usize> {
    let mut order: Vec<_> = (0..clip.events.len()).collect();
    order.sort_by_key(|&i| clip.events[i].position);
    if stacks_lanes(clip, &order) {
        let lanes: HashMap<HitRef, usize> = clip
            .hit_lanes(&project.definitions, project.track(track))
            .zip(0..)
            .collect();
        // A hit whose lane has gone sends nothing: it goes last.
        let lane = |i: usize| lanes.get(&clip.events[i].definition).copied();
        order.sort_by_cached_key(|&i| (clip.events[i].position, lane(i).unwrap_or(usize::MAX)));
    }
    order
}

/// Whether hits of two lanes fall on one beat, so that the lanes' order decides which goes
/// first. `order` is sorted by position. Allocates nothing.
pub(super) fn stacks_lanes(clip: &Clip, order: &[usize]) -> bool {
    order.windows(2).any(|pair| {
        let (a, b) = (&clip.events[pair[0]], &clip.events[pair[1]]);
        a.position == b.position && a.definition != b.definition
    })
}

/// Each lane of `clip` that shuffles or steps, and each Triggers row of its track that does and
/// that the clip hits, with its own hits in `order`: a shuffle or step counts only its own hits,
/// so other lanes' and rows' hits leave its rounds and its walk whole. Built here, at launch and
/// at each edit, so a send counts with a binary search and builds nothing. A clip with no
/// shuffle or step allocates nothing.
pub(super) fn lane_orders(
    track: Option<&Track>,
    clip: &Clip,
    order: &[usize],
) -> Vec<(HitRef, Vec<usize>)> {
    let lanes = clip
        .lanes
        .iter()
        .filter_map(Lane::message)
        .filter(|lane| lane.counts_hits())
        .map(|lane| HitRef::Message(lane.key.clone()));
    let rows = track
        .into_iter()
        .flat_map(|track| &track.devices)
        .filter_map(|device| Some((device.id, device.triggers()?)))
        .flat_map(|(device, list)| {
            list.entries
                .iter()
                .filter(|row| row.counts_hits())
                .map(move |row| {
                    HitRef::Event(EventRef {
                        device,
                        key: row.key.clone(),
                    })
                })
        });
    lanes
        .chain(rows)
        .filter_map(|key| {
            let hits: Vec<usize> = order
                .iter()
                .copied()
                .filter(|&i| clip.events[i].definition == key)
                .collect();
            // A lane or row the clip never hits counts nothing: it needs no entry.
            (!hits.is_empty()).then_some((key, hits))
        })
        .collect()
}

fn find_clip(project: &Project, track: TrackId, clip: ClipId) -> Option<(usize, &Clip)> {
    let track = project.track(track)?;
    track
        .slots
        .iter()
        .enumerate()
        .find_map(|(i, s)| s.clip.as_ref().filter(|c| c.id == clip).map(|c| (i, c)))
}

fn same_timeline(a: &Clip, b: &Clip) -> bool {
    a.region() == b.region() && a.events == b.events
}

/// A pure Loop-off retains the old stream for delayed recipients.
fn same_envelope_regions(a: &Clip, b: &Clip) -> bool {
    b.lanes.iter().filter_map(|l| l.envelope()).all(|new| {
        a.lanes
            .iter()
            .filter_map(|l| l.envelope())
            .find(|e| e.target == new.target)
            .is_some_and(|old| {
                old.region == new.region
                    || old.region.zip(new.region).is_some_and(|(mut old, new)| {
                        let was_looping = old.looping;
                        old.looping = false;
                        was_looping && old == new
                    })
            })
    })
}

/// What decides when a track's events leave the engine: its delay and whether
/// each output is enabled and the track is sending (Activator, Solo). A change
/// here moves send times without touching the clip.
fn send_path(project: &Project, track: TrackId) -> Vec<(TrackId, u64, bool)> {
    let sends = project.track_sends(track);
    project
        .routed_outputs(track)
        .map(|o| {
            (
                o.id,
                project.send_delay_ms(track, o.id).to_bits(),
                sends && o.mixer.active,
            )
        })
        .collect()
}

/// The lane of `old`, a clip on `track` of the project `before`, that fed the arguments a lane on
/// `target` feeds in `after`: the one that drove the first of them. A lane with no points drives
/// nothing, and a join takes its loop from one with some (`join_lanes`), so it comes last.
fn feeding<'a>(
    before: &Project,
    after: &Project,
    track: TrackId,
    old: &'a Clip,
    target: &ArgumentRef,
) -> Option<&'a AutomationEnvelope> {
    let lanes = old.lanes.iter().filter_map(Lane::envelope);
    let same = lanes.clone().find(|e| e.target == *target);
    if same.is_some_and(|e| !e.points.is_empty()) {
        return same;
    }
    let arguments = |project: &Project, target: &ArgumentRef| {
        let track = project.track(track)?;
        let lane = track.lane_numbers(&project.definitions, target).ok()?;
        Some(lane.arguments)
    };
    let Some(now) = arguments(after, target) else {
        return same;
    };
    let rank = |e: &AutomationEnvelope| {
        let fed = arguments(before, &e.target)?;
        now.iter().position(|argument| fed.contains(argument))
    };
    lanes
        .filter_map(|e| Some((e, rank(e)?)))
        .min_by_key(|(e, rank)| (e.points.is_empty(), *rank))
        .map(|(e, _)| e)
}

impl Planner {
    /// Swap model data while voices keep playing. A voice follows its `ClipId`
    /// to wherever the clip now sits on its track, so row moves and inserted
    /// scenes don't stop it. A clip whose events, length or looping changed gets
    /// its event order and cursor rebuilt from the current musical position, so
    /// nothing is skipped, repeated or sent in a burst; so does one whose lanes changed order
    /// where they share a beat. A voice whose track
    /// delay, output latency or route changed is rebased the same way, so a
    /// rerouted or delayed voice skips the events that fell behind
    /// instead of sending them as a burst. Returns tracks that
    /// became silent, using the same transition check as event consumption.
    pub fn update_project(
        &mut self,
        project: Project,
        clock: &impl TempoClock,
        now: Instant,
    ) -> io::Result<Vec<TrackId>> {
        let project = crate::ingress::ValidatedProject::validate(project)
            .map_err(|e| invalid(&e.to_string()))?;
        self.update_validated_project(project, clock, now)
    }

    pub(crate) fn update_validated_project(
        &mut self,
        project: crate::ingress::ValidatedProject,
        clock: &impl TempoClock,
        now: Instant,
    ) -> io::Result<Vec<TrackId>> {
        let (project, speeds) = project.into_parts();
        let early = delay::max_early(&project)?;
        let before = self.sounding_tracks();
        let (mut rebuilt, mut pressed) = (Vec::new(), Vec::new());
        // A clip kept at Stop for the next Play is forgotten once it is turned off, and turning it
        // on again doesn't bring it back (Live 12.1, observed 2026-12-16).
        self.resume_clips.retain(|&(track, clip)| {
            find_clip(&project, track, clip).is_none_or(|(_, clip)| clip.active)
        });
        let changed = Changed::between(&self.project, &project);
        let old = std::mem::take(&mut self.voices);
        let mut withdrawn = Vec::new();
        for mut voice in old {
            // A clip turned off while it plays stops at once, and one turned off while it waits
            // to launch never starts: the clip it would replace still stops at that launch point,
            // as launching a deactivated clip does (Live 12.1, observed 2026-12-15).
            let found = find_clip(&project, voice.track, voice.clip);
            let Some((slot, clip)) = found.filter(|(_, clip)| clip.active) else {
                let waits = clock.beat_at(now).is_some_and(|beat| voice.launch > beat);
                if let Some((slot, _)) = found.filter(|_| waits) {
                    withdrawn.push((voice.track, slot, voice.launch));
                }
                continue;
            };
            let previous = find_clip(&self.project, voice.track, voice.clip).map(|(_, clip)| clip);
            let unchanged = previous.is_some_and(|previous| same_timeline(previous, clip));
            let old_timeline = previous.map(|old| voice.timeline(old));
            let beat = clock.beat_at(now).unwrap_or(voice.launch).max(voice.launch);
            let gone = previous
                .zip(old_timeline)
                .is_some_and(|(old, timeline)| sent_on(&self.project, &voice, old, timeline, beat));
            let moved = send_path(&self.project, voice.track) != send_path(&project, voice.track);
            // The script of a clip that is over goes on from now, whatever this edit makes of the end: Loop, a
            // longer clip and Half Speed (`keep_place`) all move it.
            if voice.silent && !unchanged && !voice.is_cut(beat) {
                let end = old_timeline.and_then(Timeline::end);
                voice.leave_silence(&project, end, clock, now);
            }
            // A clip whose speed changed goes on from its place in the content (`keep_place`).
            let kept = !moved
                && previous
                    .zip(keep_place::doublings(&speeds, voice.track, voice.clip))
                    .is_some_and(|(old, doublings)| {
                        self.keep_place(&mut voice, &project, (old, clip), doublings, beat)
                    });
            if clip.looping {
                voice.passes = 1;
                voice.continuation = None;
            } else if let Some(old) = previous.filter(|old| old.looping) {
                voice.continuation = Some(timeline::Continuation {
                    at: beat.into(),
                    position: voice.timeline(old).position_at(beat),
                    previous: Region::of(old),
                });
                voice.passes = 1;
            }
            let mut origins = HashMap::new();
            let mut continuations = HashMap::new();
            for envelope in clip.lanes.iter().filter_map(|l| l.envelope()) {
                let Some(region) = envelope.region else {
                    continue;
                };
                let old = previous.and_then(|old| {
                    feeding(&self.project, &project, voice.track, old, &envelope.target)
                });
                // Lanes that joined or came apart go on in the phase of the lane they came from.
                let from = old.map_or(&envelope.target, |old| &old.target);
                // Copy the clip's playback phase as well as its markers on live unlink.
                // Keep it lane-local afterwards; relink/removal and a new voice discard it.
                if old.is_some_and(|e| e.region.is_none())
                    && region.normalised() == Region::of(clip)
                {
                    if voice.origin != voice.launch {
                        origins.insert(envelope.target.clone(), voice.origin);
                    }
                    if let Some(c) = voice.continuation {
                        continuations.insert(envelope.target.clone(), c);
                    }
                    continue;
                }
                if let Some(origin) = voice.envelope_origins.get(from) {
                    origins.insert(envelope.target.clone(), *origin);
                }
                if region.looping {
                    continue;
                }
                if let Some(old) = old.filter(|e| e.region.is_some_and(|r| r.looping)) {
                    continuations.insert(
                        envelope.target.clone(),
                        timeline::Continuation {
                            at: beat.into(),
                            position: voice
                                .envelope_timeline(previous.unwrap(), old)
                                .position_at(beat),
                            previous: old.region.unwrap().normalised(),
                        },
                    );
                } else if old.is_some_and(|e| e.region.is_some())
                    && let Some(c) = voice.envelope_continuations.get(from)
                {
                    continuations.insert(envelope.target.clone(), *c);
                }
            }
            voice.envelope_origins = origins;
            voice.envelope_continuations = continuations;
            voice.slot = slot;
            // Its jumps are worked out from its strip and from continuations that only a change of its
            // clip begins, moves or ends, so they stand while the strip does.
            let jumps = if changed.strip(voice.track) {
                let jump_region = voice.continuation.map_or(Region::of(clip), |c| c.previous);
                Arc::new(jumps::Jumps::new(
                    &project,
                    voice.track,
                    slot,
                    jump_region,
                    &voice.envelope_continuations,
                ))
            } else {
                Arc::clone(&voice.jumps)
            };
            let loop_off = previous.is_some_and(|old| {
                let mut region = old.region();
                region.looping = false;
                old.looping && region == clip.region() && old.lanes == clip.lanes
            });
            if (!loop_off || moved)
                && (jumps != voice.jumps
                    || moved
                    || previous.is_none_or(|old| {
                        old.region() != clip.region() || !same_envelope_regions(old, clip)
                    }))
            {
                for output in project.parameter_outputs(voice.track) {
                    if let Some(position) =
                        delay::shift(now, -project.send_delay_ms(voice.track, output.id))
                            .and_then(|at| clock.beat_at(at))
                            .and_then(|beat| beat.0.checked_sub(1))
                            .map(BeatTime)
                    {
                        let cursor = voice.jump_cursors.entry(output.id).or_insert(position);
                        *cursor = (*cursor).max(position);
                    }
                }
                self.jump_deadlines.retain(|(id, _, _), _| *id != voice.id);
            }
            voice.jumps = jumps;
            // Changed follow settings draw again; layout edits re-resolve the same draw.
            if !voice.follow_done
                && previous.is_none_or(|previous| {
                    previous.follow_actions.actions != clip.follow_actions.actions
                })
            {
                voice.queued = Some(self.draw_follow(&clip.follow_actions.actions));
            }
            // A lane moved among the clip's, or a device or an event on its track, reorders the
            // hits of a beat without touching the clip's own.
            let reordered = unchanged
                && stacks_lanes(clip, &voice.order)
                && event_order(&project, voice.track, clip) != voice.order;
            if kept {
                pressed.push(voice.track);
                self.run_deadlines.retain(|(id, _), _| *id != voice.id);
                self.voices.push(voice);
                continue;
            }
            if moved && let Some(script) = &mut voice.script {
                Arc::make_mut(script).rejoin(&project, voice.track, clock, now);
            }
            if !unchanged || moved || reordered {
                self.rebase_voice(&mut voice, clip, &project, clock, now, old_timeline);
                rebuilt.push(voice.id);
            } else {
                // A retyped lane or row (the Message field, or its undo) keeps the timeline and
                // the order, but may start or stop shuffling. A clip with no shuffle allocates
                // nothing here.
                voice.lane_orders = lane_orders(project.track(voice.track), clip, &voice.order);
            }
            // As the sends have it: a beat whose hit went is over, though the playhead is on it.
            let ahead = BeatTime(beat.0.saturating_add(u64::from(gone)));
            let track = project.track(voice.track);
            self.rebuild_runs(&mut voice, track, clip, !unchanged, ahead);
            self.voices.push(voice);
        }
        self.deadlines.retain(|(id, _, output), _| {
            if !rebuilt.contains(id) {
                return true;
            }
            let Some(voice) = self.voices.iter().find(|v| v.id == *id) else {
                return false;
            };
            let old_clip = find_clip(&self.project, voice.track, voice.clip).map(|(_, c)| c);
            let new_clip = find_clip(&project, voice.track, voice.clip).map(|(_, c)| c);
            old_clip
                .zip(new_clip)
                .is_some_and(|(a, b)| same_timeline(a, b))
                && output_delay(&self.project, voice.track, *output).is_some()
                && output_delay(&self.project, voice.track, *output)
                    == output_delay(&project, voice.track, *output)
        });
        // That stop is a queued one from the clip's slot, as if the clip had been off when it was
        // launched: its square blinks until then (Live 12.1.1, observed 2026-12-30).
        for (track, slot, beat) in withdrawn {
            let mut voices = self.voices.iter().filter(|voice| voice.track == track);
            if voices.clone().all(|voice| voice.launch < beat)
                && voices.any(|voice| !voice.silent && voice.cutoff == Some(beat))
            {
                let scene = project.scenes.get(slot).map(|scene| scene.id);
                let left = true;
                let followed = None;
                let stop = PendingStop {
                    beat,
                    scene,
                    left,
                    followed,
                };
                self.stops.insert(track, stop);
            }
        }
        let there = |track: &TrackId| project.tracks.iter().any(|item| item.id == *track);
        self.stops.retain(|track, _| there(track));
        self.stops_before.retain(|track, _| there(track));
        self.clean_deadlines();
        self.lookahead = self.base_lookahead.max(early);
        self.early = early;
        // Preserve the scene's launch boundary when its live follow time changes.
        if let Some((scene, beat)) = self.scene_timer
            && let Some(previous) = self.project.scenes.iter().find(|s| s.id == scene)
            && let Some(updated) = project.scenes.iter().find(|s| s.id == scene)
            && previous.follow_actions.time != updated.follow_actions.time
        {
            self.scene_timer = beat
                .0
                .checked_sub(previous.follow_actions.time.0.max(1))
                .and_then(|start| start.checked_add(updated.follow_actions.time.0.max(1)))
                .map(|beat| (scene, BeatTime(beat)));
        }
        if self
            .scene_timer
            .is_some_and(|(scene, _)| !project.scenes.iter().any(|s| s.id == scene))
        {
            self.scene_timer = None;
        }
        self.update_scene_choice(&project);
        self.on_stop = on_stop::rows(&project);
        self.project = Arc::new(project);
        if let Some(beat) = clock.beat_at(now).filter(|_| !pressed.is_empty()) {
            self.take_over_again(&pressed, beat);
        }
        self.mark_early();
        Ok(self.silenced_since(before))
    }

    fn rebase_voice(
        &self,
        voice: &mut Voice,
        clip: &Clip,
        project: &Project,
        clock: &impl TempoClock,
        now: Instant,
        old_timeline: Option<Timeline>,
    ) {
        let previous = find_clip(&self.project, voice.track, voice.clip).map(|(_, c)| c);
        let keep_sent = previous.is_some_and(|old| same_timeline(old, clip));
        // Where the last hit each output sent fell, by the clip and the order it was sent in. Hits
        // counted anew are counted by where they lie now, so there it is where that one lies now.
        let last_sent = |sent| {
            let last = last_sent(voice, previous?, old_timeline?, sent)?;
            match keep_sent {
                true => Some(last.beat),
                false => last.at.plus(0),
            }
        };
        let last_sent: HashMap<_, _> = project
            .sending_outputs(voice.track)
            .filter_map(|output| {
                let sent = voice.output_cursors.get(&output.id).copied();
                Some((output.id, last_sent(sent.unwrap_or(voice.cursor))?))
            })
            .collect();
        if !keep_sent {
            // Its cursors count other hits from here on.
            voice.kept.clear();
        }
        let order = event_order(project, voice.track, clip);
        let old_order = std::mem::replace(&mut voice.order, order);
        let reordered = keep_sent && old_order != voice.order;
        voice.lane_orders = lane_orders(project.track(voice.track), clip, &voice.order);
        let mut cursors = HashMap::new();
        for output in project.sending_outputs(voice.track) {
            // A cursor counts the hits gone. Between beats it means the same in either order;
            // part-way through a beat the count would name other hits, so that beat is over.
            let split = reordered
                && splits_beat(
                    voice,
                    clip,
                    voice
                        .output_cursors
                        .get(&output.id)
                        .copied()
                        .unwrap_or(voice.cursor),
                );
            if keep_sent
                && !split
                && output_delay(&self.project, voice.track, output.id)
                    == output_delay(project, voice.track, output.id)
            {
                cursors.insert(
                    output.id,
                    voice
                        .output_cursors
                        .get(&output.id)
                        .copied()
                        .unwrap_or(voice.cursor),
                );
                continue;
            }
            let position = delay::shift(now, -project.send_delay_ms(voice.track, output.id))
                .and_then(|at| clock.beat_at(at))
                .unwrap_or(BeatTime::ZERO);
            // Never send again what went: an edit waits for clip events due soon after it
            // arrives, then rebases at its arrival, before events this voice has since sent.
            let position = last_sent.get(&output.id).map_or(position, |beat| {
                position.max(BeatTime(beat.0.saturating_add(1)))
            });
            let passed = voice
                .timeline(clip)
                .dispatched_events(clip, &voice.order, position);
            let mut cursor = voice.passed_by(position, passed);
            if keep_sent {
                cursor = cursor.max(voice.output_cursors.get(&output.id).copied().unwrap_or(0));
            }
            cursors.insert(output.id, cursor);
        }
        voice.cursor = cursors.values().copied().min().unwrap_or_else(|| {
            let beat = clock.beat_at(now).unwrap_or(BeatTime::ZERO);
            voice
                .timeline(clip)
                .dispatched_events(clip, &voice.order, beat)
        });
        voice.output_cursors = cursors;
        // A longer or looping clip is no longer over; a shorter one may be.
        let now_beat = clock.beat_at(now).unwrap_or(BeatTime::ZERO);
        let ended = !clip.looping
            && voice
                .timeline(clip)
                .pass_end()
                .is_some_and(|end| now_beat >= end);
        if !ended && !voice.is_cut(now_beat) {
            voice.silent = false;
            voice.silent_deadline = None;
        }
    }
}

/// The last of `sent` events on the voice's old timeline, if it sent any.
fn last_sent(
    voice: &Voice,
    old: &Clip,
    timeline: Timeline,
    sent: u64,
) -> Option<keep_place::Place> {
    voice.place(old, timeline, sent.checked_sub(1)?)
}

/// Whether `voice` sent a hit of `beat`, or of a later one, on an output that sends on the beat or
/// after it. One that sends early has sent hits whose beats are still to run.
fn sent_on(
    project: &Project,
    voice: &Voice,
    old: &Clip,
    timeline: Timeline,
    beat: BeatTime,
) -> bool {
    project
        .sending_outputs(voice.track)
        .filter(|output| project.send_delay_ms(voice.track, output.id) >= 0.0)
        .map(|output| voice.output_cursors.get(&output.id).copied())
        .map(|sent| sent.unwrap_or(voice.cursor))
        .max()
        .and_then(|sent| last_sent(voice, old, timeline, sent))
        .is_some_and(|last| last.beat >= beat)
}

/// Whether `cursor` stands between two hits of one beat: the first has gone, the second hasn't.
fn splits_beat(voice: &Voice, clip: &Clip, cursor: u64) -> bool {
    let timeline = voice.timeline(clip);
    let beat = |cursor| voice.place(clip, timeline, cursor).map(|place| place.beat);
    cursor
        .checked_sub(1)
        .and_then(beat)
        .is_some_and(|gone| beat(cursor) == Some(gone))
}

fn output_delay(project: &Project, track: TrackId, output: TrackId) -> Option<u64> {
    project.track(track)?;
    let output = project.sending_outputs(track).find(|o| o.id == output)?;
    Some(project.send_delay_ms(track, output.id).to_bits())
}

#[cfg(test)]
mod validation_tests {
    use super::*;
    use crate::ingress::ValidatedProject;

    #[test]
    fn trusted_updates_skip_the_full_validation_and_raw_updates_still_check() {
        let project = Project::default();
        let mut planner = Planner::new(project.clone(), Duration::ZERO).unwrap();
        let clock = InternalClock::default();
        let now = Instant::now();
        Project::take_stored_validations();
        planner
            .update_validated_project(ValidatedProject::from_edit(project.clone()), &clock, now)
            .unwrap();
        assert_eq!(Project::take_stored_validations(), 0);
        planner
            .update_project(project.clone(), &clock, now)
            .unwrap();
        assert_eq!(Project::take_stored_validations(), 1);
        let mut invalid = project.clone();
        invalid.main.delay_ms = f64::NAN;
        assert!(planner.update_project(invalid, &clock, now).is_err());
        assert_eq!(*planner.project, project);
    }
}
