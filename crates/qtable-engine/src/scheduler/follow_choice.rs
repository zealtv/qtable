//! The follow action a playing clip has chosen, drawn when the clip launches.
//!
//! Live 12.1 (observed over AbletonOSC, 2026-10-11): right after A launched, Live already
//! reported B as triggered, so the destination is chosen at launch and shown until the timer
//! fires.
//! `QueuedFollow` keeps the weighted A/B pick plus one raw random number. The
//! destination is resolved from the current project on each use, so edits to
//! the slot layout or scenes keep it consistent; edits to the action settings
//! draw again (`Planner::update_project`).
use super::*;
use crate::model::FollowActions;

// Status notes moved with the rules from follow.rs; IDs refer to the Live test plan.
// C01: observed in Live 12, 2026-10-11, the Live observations check 1.
const PREVIOUS_WRAPS: bool = true;
const SINGLETON_RESTARTS: bool = true; // C07, C08: documented, Live 12 manual Any/Other include a singleton.
const EMPTY_JUMP_STOP_BUTTON: bool = true; // C10, C11: guessed, not yet observed.

#[derive(Clone, Copy, Debug)]
pub(super) struct QueuedFollow {
    pub(super) action: FollowAction,
    /// Raw draw used by Any and Other, scaled to however many slots then qualify.
    pub(super) pick: u64,
}

/// What a follow timer does with a queued choice in the current project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FollowOutcome {
    Nothing,
    Stop,
    Launch(usize),
}

/// Maps a raw draw onto `0..bound` (multiply-shift; bias below `bound / 2^64`).
pub(super) fn scale(pick: u64, bound: usize) -> usize {
    ((u128::from(pick) * bound as u128) >> 64) as usize
}

impl Planner {
    pub(super) fn draw_follow(&mut self, actions: &FollowActions) -> QueuedFollow {
        QueuedFollow {
            action: self.choose(actions),
            pick: self.next_u64(),
        }
    }

    /// The slot the queued choice would launch now, if any.
    pub(super) fn queued_follow_slot(&self, voice: &Voice) -> Option<usize> {
        match self.follow_outcome(voice.track, voice.slot, voice.queued?) {
            FollowOutcome::Launch(slot) => Some(slot),
            _ => None,
        }
    }

    pub(super) fn follow_outcome(
        &self,
        track: TrackId,
        source: usize,
        queued: QueuedFollow,
    ) -> FollowOutcome {
        let Some(data) = self.project.track(track) else {
            return FollowOutcome::Nothing;
        };
        let slots = &data.slots;
        let first = (0..source)
            .rev()
            .find(|&i| slots[i].clip.is_none())
            .map_or(0, |i| i + 1);
        let last = (source + 1..slots.len())
            .find(|&i| slots[i].clip.is_none())
            .map_or(slots.len() - 1, |i| i - 1);
        // A deactivated clip keeps its place in the group but is never chosen: Next passes over
        // it and Any doesn't pick it (Live 12.1, observed 2026-12-15). Previous, First, Last
        // and Other skip it the same way. The playing source is active, since turning a clip
        // off stops it.
        let active = |i: &usize| slots[*i].clip.as_ref().is_some_and(|clip| clip.active);
        let actives: Vec<usize> = (first..=last).filter(active).collect();
        let first_active = actives.first().copied().unwrap_or(source);
        let last_active = actives.last().copied().unwrap_or(source);
        let destination = match queued.action {
            FollowAction::NoAction => return FollowOutcome::Nothing,
            // Live 12 manual: Stop overrides loop/region settings.
            FollowAction::Stop => return FollowOutcome::Stop,
            FollowAction::PlayAgain => source,
            FollowAction::Previous => match actives.iter().rev().find(|&&i| i < source) {
                Some(&i) => i,
                None if PREVIOUS_WRAPS => last_active,
                None => first_active,
            },
            FollowAction::Next => actives
                .iter()
                .find(|&&i| i > source)
                .copied()
                .unwrap_or(first_active),
            FollowAction::First => first_active,
            FollowAction::Last => last_active,
            FollowAction::Any => {
                if actives.len() <= 1 {
                    if !SINGLETON_RESTARTS {
                        return FollowOutcome::Nothing;
                    }
                    source
                } else {
                    actives[scale(queued.pick, actives.len())]
                }
            }
            FollowAction::Other => {
                let others: Vec<usize> = actives.into_iter().filter(|&i| i != source).collect();
                if others.is_empty() {
                    if !SINGLETON_RESTARTS {
                        return FollowOutcome::Nothing;
                    }
                    source
                } else {
                    others[scale(queued.pick, others.len())]
                }
            }
            FollowAction::Jump(scene) => {
                match self.project.scenes.iter().position(|s| s.id == scene) {
                    Some(row) => row,
                    None => return FollowOutcome::Nothing,
                }
            }
        };
        match slots.get(destination) {
            // A Jump has no other clip to choose: onto a deactivated clip it launches it, which
            // stops the track as a launch of one does (a choice; Live wasn't checked here).
            Some(slot) if slot.clip.as_ref().is_some_and(|clip| !clip.active) => {
                FollowOutcome::Stop
            }
            Some(slot) if slot.clip.is_some() => FollowOutcome::Launch(destination),
            Some(slot) if EMPTY_JUMP_STOP_BUTTON && slot.has_stop_button => FollowOutcome::Stop,
            _ => FollowOutcome::Nothing,
        }
    }
}
