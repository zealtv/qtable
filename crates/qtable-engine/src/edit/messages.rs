//! Message lanes typed as text. The engine parses, so every client types the same syntax and
//! gets the same refusals (`parse_message`).
use super::{EditReport, get_slot, get_track, lane_list};
use crate::model::*;

fn err(message: &str) -> ModelError {
    ModelError(message.into())
}

pub(super) fn add(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    text: &str,
) -> Result<EditReport, ModelError> {
    let clip = lane_list::get_clip(project, track, slot)?;
    // One message, one lane: validation refuses a second lane holding this message ("another
    // lane already holds that message"), as it refuses a second lane for one event.
    let lane = MessageLane::parse(clip.fresh_message_key(), text)?;
    let at = lane_list::message_insertion(clip);
    clip.lanes.insert(at, Lane::Message(lane));
    Ok(EditReport::default())
}

/// Retyping changes the lane only: its hits name it by key, so every one plays the new message
/// and none is converted.
pub(super) fn set(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    key: MessageKey,
    text: &str,
) -> Result<EditReport, ModelError> {
    let clip = lane_list::get_clip(project, track, slot)?;
    let index = clip
        .lanes
        .iter()
        .position(|l| l.message().is_some_and(|m| m.key == key))
        .ok_or_else(|| err("message lane not found"))?;
    let lane = MessageLane::parse(key, text)?;
    clip.lanes[index] = Lane::Message(lane);
    Ok(EditReport::default())
}

/// A clip made from one typed message: one bar of the project's time signature with Loop off,
/// no name (a client shows its message), one lane and one hit at its start.
pub(super) fn create_clip(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    text: &str,
) -> Result<(), ModelError> {
    let lane = MessageLane::parse(MessageKey::fresh([]), text)?;
    let id = project.next_clip_id();
    let length = project.time_signature.bar_length();
    let colour = get_track(project, track)?.colour;
    let target = get_slot(project, track, slot)?;
    if target.clip.is_some() {
        return Err(err("slot already contains a clip"));
    }
    let mut clip = Clip::new(id, "", length, colour)?;
    clip.looping = false;
    clip.events.push(Event {
        position: BeatTime::ZERO,
        definition: HitRef::Message(lane.key.clone()),
        arguments: Vec::new(),
        variables: Default::default(),
    });
    clip.lanes.push(Lane::Message(lane));
    target.clip = Some(clip);
    Ok(())
}
