//! Message lanes typed as text. The engine parses, so every client types the same syntax and
//! gets the same refusals (`parse_message`).
use super::{EditReport, get_slot, lane_list};
use crate::model::*;

fn err(message: &str) -> ModelError {
    ModelError(message.into())
}

/// The lane `text` types on `track`: refused as the text is when it isn't a message, and when a
/// reference in it names nothing on the track (`{target.opacty}`), with the resolver's reason.
/// A reference that dangles later stays (decided 2026-12-20), and so does one the retyped lane
/// already held: `kept` lists those, and the lane is retyped around them with no refusal
/// (decided 2026-12-21: a status line says the lane still dangles). Only typing one is refused.
/// Also gives whether the new lane still reads a reference that names nothing.
fn parse(
    project: &Project,
    track: TrackId,
    key: MessageKey,
    text: &str,
    kept: &[Reference],
) -> Result<(MessageLane, bool), ModelError> {
    let lane = MessageLane::parse(key, text)?;
    let mut dangles = false;
    if lane.references().next().is_some() {
        let track = project.track(track).ok_or_else(|| err("track not found"))?;
        for reference in lane.references() {
            if let Err(error) = track.resolve_reference(&project.definitions, reference) {
                if !kept.contains(reference) {
                    return Err(error.into());
                }
                dangles = true;
            }
        }
    }
    Ok((lane, dangles))
}

pub(super) fn add(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    text: &str,
) -> Result<EditReport, ModelError> {
    let key = lane_list::get_clip(project, track, slot)?.fresh_message_key();
    // One message, one lane: validation refuses a second lane holding this message ("another
    // lane already holds that message"), as it refuses a second lane for one event.
    let (lane, _) = parse(project, track, key, text, &[])?;
    let clip = lane_list::get_clip(project, track, slot)?;
    let at = lane_list::message_insertion(clip);
    clip.lanes.insert(at, Lane::Message(lane));
    Ok(EditReport::default())
}

/// Retyping changes the lane only: its hits name it by key, so every one plays the new message
/// and none is converted. A lane that already read a reference naming nothing on its track can
/// be retyped keeping it; the report counts it in `still_dangling` when it still reads one.
pub(super) fn set(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    key: MessageKey,
    text: &str,
) -> Result<EditReport, ModelError> {
    let clip = lane_list::get_clip(project, track, slot)?;
    let (index, old) = clip
        .lanes
        .iter()
        .enumerate()
        .find_map(|(i, l)| l.message().filter(|m| m.key == key).map(|m| (i, m)))
        .ok_or_else(|| err("message lane not found"))?;
    let kept: Vec<Reference> = old.references().cloned().collect();
    let (lane, dangles) = parse(project, track, key, text, &kept)?;
    let clip = lane_list::get_clip(project, track, slot)?;
    clip.lanes[index] = Lane::Message(lane);
    Ok(EditReport {
        still_dangling: usize::from(dangles),
        ..EditReport::default()
    })
}

/// A clip made from one typed message: one bar of the project's time signature with Loop off,
/// no name (a client shows its message), one lane and one hit at its start.
pub(super) fn create_clip(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    text: &str,
) -> Result<(), ModelError> {
    let (lane, _) = parse(project, track, MessageKey::fresh([]), text, &[])?;
    let length = project.time_signature.bar_length();
    let mut clip = super::clips::new_clip(project, track, "", length)?;
    let target = get_slot(project, track, slot)?;
    if target.clip.is_some() {
        return Err(err("slot already contains a clip"));
    }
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
