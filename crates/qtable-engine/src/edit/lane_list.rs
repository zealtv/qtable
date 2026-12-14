//! Track-like edits for the clip's one mixed lane list. Content adoption stays in rehome.
use super::{Carried, EditReport, rehome};
use crate::model::*;
use std::ops::Range;

fn err(message: &str) -> ModelError {
    ModelError(message.into())
}

pub(super) fn get_clip(
    project: &mut Project,
    track: TrackId,
    slot: usize,
) -> Result<&mut Clip, ModelError> {
    project
        .clip_mut(track, slot)
        .ok_or_else(|| err("clip not found"))
}

/// Where a new message lane goes in the stored list: after the clip's last message lane, or
/// before its first envelope when it has none, so the stored order keeps the displayed one
/// (message lanes, then envelopes) and a multi-header drag finds its lanes consecutive.
pub(super) fn message_insertion(clip: &Clip) -> usize {
    let lanes = &clip.lanes;
    match lanes.iter().rposition(|l| l.message().is_some()) {
        Some(last) => last + 1,
        None => lanes
            .iter()
            .position(|l| l.envelope().is_some())
            .unwrap_or(lanes.len()),
    }
}

/// Old clips can have hits without declared lanes. Preserve their first-appearance
/// order after the declared mixed list before applying an indexed list edit.
pub(super) fn declare_events(clip: &mut Clip) {
    for definition in clip.lane_refs() {
        if !clip
            .lanes
            .iter()
            .any(|l| l.event().is_some_and(|l| l.definition == definition))
        {
            clip.lanes.push(Lane::Events(EventLane { definition }));
        }
    }
}

pub(super) fn move_lanes(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    from: Range<usize>,
    to: usize,
) -> Result<EditReport, ModelError> {
    let clip = get_clip(project, track, slot)?;
    declare_events(clip);
    super::move_range(&mut clip.lanes, from, to)?;
    Ok(EditReport::default())
}

pub(super) fn remove(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    mut indices: Vec<usize>,
) -> Result<EditReport, ModelError> {
    let clip = get_clip(project, track, slot)?;
    declare_events(clip);
    indices.sort_unstable();
    indices.dedup();
    if indices.iter().any(|i| *i >= clip.lanes.len()) {
        return Err(err("lane index out of range"));
    }
    let mut report = EditReport::default();
    let hits = clip.events.len();
    for index in indices.iter().rev() {
        match clip.lanes.remove(*index) {
            Lane::Events(l) => clip.events.retain(|e| e.definition != l.definition),
            Lane::Envelope(e) => report.removed_points += e.points.len(),
            Lane::Message(l) => clip
                .events
                .retain(|e| e.definition != HitRef::Message(l.key.clone())),
        }
    }
    report.removed(indices.len(), hits - clip.events.len());
    Ok(report)
}

pub(super) fn paste(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    at: usize,
    lanes: Vec<Lane>,
    hits: Vec<Event>,
    carried: Vec<Carried>,
) -> Result<EditReport, ModelError> {
    let mut target = get_clip(project, track, slot)?.clone();
    declare_events(&mut target);
    if at > target.lanes.len() {
        return Err(err("lane index out of range"));
    }
    if lanes.is_empty() {
        return Err(err("nothing to paste"));
    }
    // A hit pastes with its own lane: a message key names a lane only in the copy.
    if hits.iter().any(|hit| {
        !lanes.iter().any(|lane| match (lane, &hit.definition) {
            (Lane::Events(l), HitRef::Event(r)) => l.definition == *r,
            (Lane::Message(l), HitRef::Message(key)) => l.key == *key,
            _ => false,
        })
    }) {
        return Err(err("pasted hit has no copied lane"));
    }
    // A temporary clip lets lane copies use exactly the same adoption, conformance
    // and within-copy duplicate resolution as whole clip copies.
    let mut copy = target.clone();
    copy.lanes = lanes;
    copy.events = hits;
    let mut report = rehome::rehome_clip(project, track, &mut copy, &carried)?;
    // Match clip-paste resolution: one event or message lane with distinct merged hits; first
    // envelope wins. Existing destination envelopes have priority regardless of insertion index.
    // A message lane merges with one holding the same message, or takes a fresh key.
    rehome::retain_unique_lanes(&mut copy, &target.lanes, &target.events, &mut report);
    if report.removed_lanes + report.removed_hits + report.removed_points > 0 {
        report.removed_in_clips = 1;
    }
    // Pasted message lanes stay among the message lanes and pasted envelopes after them, so
    // the stored order keeps the displayed one wherever the paste was aimed.
    let (messages, others): (Vec<_>, Vec<_>) =
        copy.lanes.into_iter().partition(|l| l.message().is_some());
    let first = target.lanes.iter().position(|l| l.message().is_some());
    let message_at = match first {
        Some(first) => at.clamp(first, message_insertion(&target)),
        None => at.min(message_insertion(&target)),
    };
    let count = messages.len();
    target.lanes.splice(message_at..message_at, messages);
    let at = if at > message_at { at + count } else { at };
    let others_at = match target.lanes.iter().rposition(|l| l.message().is_some()) {
        Some(last) => at.max(last + 1),
        None => at,
    };
    target.lanes.splice(others_at..others_at, others);
    target.events.extend(copy.events);
    target.events.sort_by_key(|e| e.position);
    *get_clip(project, track, slot)? = target;
    Ok(report)
}

#[cfg(test)]
mod tests;
