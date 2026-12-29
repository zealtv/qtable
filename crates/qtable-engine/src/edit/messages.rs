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
    kept: &Kept,
) -> Result<(MessageLane, bool, Vec<String>), ModelError> {
    let lane =
        MessageLane::parse(key, text).map_err(|error| explain(project, track, text, error))?;
    let dangles = check_references(project, track, text, &lane.block, kept)?;
    Ok((lane, dangles, bare_reads(text)))
}

/// `error`, the parser's refusal of `text` typed for `track`, with the reason the track gives
/// for a read in it, where it has one: the parser doesn't know the track.
pub(super) fn explain(
    project: &Project,
    track: TrackId,
    text: &str,
    error: ModelError,
) -> ModelError {
    match project.track(track) {
        Some(track) => explain_block_refusal(text, error, &|place, inner| {
            track.explain_read(&project.definitions, place, inner)
        }),
        None => error,
    }
}

/// What a retyped message already held, and so may go on holding: every Surface value it read,
/// and every expression and setter line that made no sense on its track, as typed.
#[derive(Default)]
pub(super) struct Kept {
    references: Vec<Reference>,
    expressions: Vec<String>,
}

impl Kept {
    pub fn of(project: &Project, track: TrackId, old: &MessageBlock) -> Self {
        let expressions = project.track(track).map_or_else(Vec::new, |track| {
            let setters = old
                .setters()
                .filter(|(_, setter)| {
                    let definitions = &project.definitions;
                    track.setter_mismatch(definitions, setter).is_some()
                        || track.setter_lacks_option(definitions, setter).is_some()
                })
                .map(|(_, setter)| setter.text());
            old.expressions()
                .filter(|&(line, expression)| !old.is_written(line, expression))
                .map(|(_, expression)| expression)
                .filter(|expression| {
                    matches!(
                        track.expression_strands(&project.definitions, expression),
                        Some((_, ReferenceError::Untyped { .. }))
                    )
                })
                .map(|expression| expression.text().trim().to_owned())
                .chain(setters)
                .collect()
        });
        Self {
            references: old.references().cloned().collect(),
            expressions,
        }
    }

    /// Whether the message already held what strands `expression`.
    fn holds(&self, track: &Track, definitions: &Definitions, expression: &Expression) -> bool {
        // Every read that names nothing has to be one it held, not only the first.
        expression.references().iter().all(|reference| {
            self.references.contains(reference)
                || track.resolve_read(definitions, reference).is_ok()
        }) && (track.read_types(definitions, expression).is_err()
            || self
                .expressions
                .iter()
                .any(|held| held == expression.text().trim()))
    }
}

/// Refuses `block`, typed as `text` for `track`, when an expression in it can send nothing there
/// (a reference that names nothing, arithmetic over text), with the reason. What `kept` holds was
/// there already and stays (the edit retypes around it); whether any does is the answer.
pub(super) fn check_references(
    project: &Project,
    track: TrackId,
    text: &str,
    block: &MessageBlock,
    kept: &Kept,
) -> Result<bool, ModelError> {
    let mut dangles = false;
    if block.references().next().is_some() {
        let track = project.track(track).ok_or_else(|| err("track not found"))?;
        let definitions = &project.definitions;
        for (line, expression) in block.expressions() {
            let error = if block.is_written(line, expression) {
                // A setter's left side only has to name something: what it takes is asked below. A
                // path variable of numbers and names can be set, though no argument can read it.
                track.read_types(definitions, expression).err()
            } else {
                track
                    .expression_strands(definitions, expression)
                    .or_else(|| {
                        // It would send, but its typing may still refuse it (a count that can only
                        // be below 0 now its type is known).
                        let types = track.read_types(definitions, expression).ok()?;
                        let refusal = expression.typed_on(&types).err()?;
                        Some((String::new(), ReferenceError::Untyped { reason: refusal.0 }))
                    })
            };
            let Some((_, error)) = error else {
                continue;
            };
            if !kept.holds(track, definitions, expression) {
                // The first of its reads that names nothing and wasn't there already.
                let error = expression
                    .references()
                    .iter()
                    .filter(|reference| !kept.references.contains(reference))
                    .find_map(|reference| track.resolve_read(definitions, reference).err())
                    .unwrap_or(error);
                return Err(block_source_error(text, line, error.into()));
            }
            dangles = true;
        }
        // Both sides stand here; what is left is whether the one takes the other, and has the
        // option a plain value chooses.
        for (line, setter) in block.setters() {
            let mismatch = track.setter_mismatch(definitions, setter);
            // An option that isn't there strands nothing the edit reports: it warns when it runs.
            let strands = mismatch.is_some();
            let Some(error) = mismatch.or_else(|| track.setter_lacks_option(definitions, setter))
            else {
                continue;
            };
            if !kept.expressions.contains(&setter.text()) {
                return Err(block_source_error(text, line, error.into()));
            }
            dangles |= strands;
        }
    }
    Ok(dangles)
}

/// Every message on `track`, in its clips' lanes and its Triggers rows, with each read that
/// `renamed` gives another for replaced: what the rename of a path variable or a Surface from `old`
/// to `new` does for the messages that go by its name (decided 2026-12-22). The report counts them.
/// Refused where it would leave two lanes of a clip holding one message, which a clip can't. Takes
/// mutable access only to what changes.
pub(super) fn rename_reads(
    track: &mut Track,
    old: &str,
    new: &str,
    renamed: RenamedRead,
) -> Result<EditReport, ModelError> {
    let mut report = EditReport::default();
    for slot in &mut track.slots {
        let Some(clip) = &slot.clip else { continue };
        let mut lanes = Vec::new();
        for (at, lane) in clip.lanes.iter().enumerate() {
            if let Some(message) = lane.message()
                && let Some(block) = message.block.renaming_reads(renamed)?
            {
                let key = message.key.clone();
                lanes.push((at, MessageLane { key, block }));
            }
        }
        if lanes.is_empty() {
            continue;
        }
        report.renamed_messages += lanes.len();
        let clip = slot.clip.as_mut().expect("checked above");
        let changed: Vec<usize> = lanes.iter().map(|(at, _)| *at).collect();
        for (at, lane) in lanes {
            clip.lanes[at] = Lane::Message(lane);
        }
        let messages = || {
            clip.lanes
                .iter()
                .enumerate()
                .filter_map(|(at, lane)| Some((at, lane.message()?)))
        };
        for (at, lane) in messages().filter(|(at, _)| changed.contains(at)) {
            if messages().any(|(other, held)| other != at && held.same_message(lane)) {
                return Err(ModelError(format!(
                    "renaming {old} to {new} would give two lanes in clip '{}' the same message: {}",
                    clip.label(),
                    lane.text()
                )));
            }
        }
    }
    let devices: Vec<DeviceId> = track.devices.iter().map(|device| device.id).collect();
    for id in devices {
        let mut rows = Vec::new();
        let Some(list) = track.device(id).and_then(Device::triggers) else {
            continue;
        };
        for (at, row) in list.entries.iter().enumerate() {
            if let Some(block) = row.block.renaming_reads(renamed)? {
                rows.push((at, block));
            }
        }
        if rows.is_empty() {
            continue;
        }
        report.renamed_messages += rows.len();
        let list = track
            .device_mut(id)
            .and_then(Device::triggers_mut)
            .expect("a Triggers device, checked above");
        for (at, block) in rows {
            list.entries[at].block = block;
        }
    }
    Ok(report)
}

/// The left side, as typed, of each setter line of `block` that sets a control an envelope of the
/// clip in `slot` drives, once each ([`EditReport::overridden_envelopes`]).
fn overridden_envelopes(
    project: &Project,
    track: TrackId,
    slot: usize,
    block: &MessageBlock,
) -> Vec<String> {
    let mut named = Vec::new();
    let (Some(owner), Some(clip)) = (project.track(track), project.clip(track, slot)) else {
        return named;
    };
    let driven: Vec<_> = clip
        .lanes
        .iter()
        .filter_map(Lane::envelope)
        .filter_map(|lane| owner.lane_numbers(&project.definitions, &lane.target).ok())
        .flat_map(|numbers| numbers.arguments)
        .map(|argument| argument.on(track))
        .collect();
    for (_, setter) in block.setters() {
        let Ok(target) = owner.resolve_setter(&project.definitions, setter.target()) else {
            continue;
        };
        let name = setter.target().text();
        if driven.contains(&target.field) && !named.contains(&name) {
            named.push(name);
        }
    }
    named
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
    let (lane, _, bare_reads) = parse(project, track, key, text, &Kept::default())?;
    let overridden_envelopes = overridden_envelopes(project, track, slot, &lane.block);
    let clip = lane_list::get_clip(project, track, slot)?;
    let at = lane_list::message_insertion(clip);
    clip.lanes.insert(at, Lane::Message(lane));
    Ok(EditReport {
        overridden_envelopes,
        bare_reads,
        ..EditReport::default()
    })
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
    let old = old.block.clone();
    let kept = Kept::of(project, track, &old);
    let (lane, dangles, bare_reads) = parse(project, track, key, text, &kept)?;
    let overridden_envelopes = overridden_envelopes(project, track, slot, &lane.block);
    let clip = lane_list::get_clip(project, track, slot)?;
    clip.lanes[index] = Lane::Message(lane);
    Ok(EditReport {
        overridden_envelopes,
        still_dangling: usize::from(dangles),
        bare_reads,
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
) -> Result<EditReport, ModelError> {
    let (lane, _, bare_reads) = parse(
        project,
        track,
        MessageKey::fresh([]),
        text,
        &Kept::default(),
    )?;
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
        chance: Chance::ALWAYS,
    });
    clip.lanes.push(Lane::Message(lane));
    target.clip = Some(clip);
    Ok(EditReport {
        bare_reads,
        ..EditReport::default()
    })
}
