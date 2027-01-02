//! Clip and event edits: create, move, recolour and the event lanes/hits they hold.
use super::{
    Carried, EditReport, ProjectEdit, apply_inner, get_slot, get_track, paste_clip, rehome,
};
use crate::clip_script::plays_nothing;
use crate::model::{
    BeatTime, Clip, ClipFollowActions, Colour, Event, HitRef, LaunchQuantisation, ModelError,
    PathValue, Project, SpeedChange, TrackId, VariableKey,
};

fn err(message: &str) -> ModelError {
    ModelError(message.to_owned())
}

fn get_clip(project: &mut Project, id: TrackId, index: usize) -> Result<&mut Clip, ModelError> {
    get_slot(project, id, index)?;
    project
        .clip_mut(id, index)
        .ok_or_else(|| err("slot is empty"))
}

pub(super) fn create(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    length: BeatTime,
) -> Result<(), ModelError> {
    let clip = new_clip(project, track, "Clip", length)?;
    fill(project, track, slot, clip)
}

/// Puts a new clip of one bar in an empty slot, holding `script`. Loop is on, unlike in any other new clip: a pattern
/// dropped in a slot is meant to go on, and with Loop off it would stop after its one bar.
pub(super) fn create_scripted(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    name: &str,
    script: String,
) -> Result<(), ModelError> {
    let length = project.time_signature.bar_length();
    let mut clip = new_clip(project, track, name, length)?;
    clip.script = script;
    clip.looping = true;
    fill(project, track, slot, clip)
}

fn fill(project: &mut Project, track: TrackId, slot: usize, clip: Clip) -> Result<(), ModelError> {
    let target = get_slot(project, track, slot)?;
    if target.clip.is_some() {
        return Err(err("slot already contains a clip"));
    }
    target.clip = Some(clip);
    Ok(())
}

/// A clip a user makes on `track`: a fresh id, the track's colour, Loop off. Every edit that
/// makes a new clip (rather than copying one) builds it here, so a later `Clip` field takes the
/// same default for all of them. `create_scripted` turns Loop on, and so does a first script (`set_script`).
pub(super) fn new_clip(
    project: &mut Project,
    track: TrackId,
    name: &str,
    length: BeatTime,
) -> Result<Clip, ModelError> {
    let id = project.next_clip_id();
    let colour = get_track(project, track)?.colour;
    let mut clip = Clip::new(id, name, length, colour)?;
    // A new clip plays once; Loop is on only if the user turns it on. `Clip::new` keeps Loop on,
    // since file load, paste, duplicate and the sims build clips through it.
    clip.looping = false;
    Ok(clip)
}

pub(super) fn delete(project: &mut Project, track: TrackId, slot: usize) -> Result<(), ModelError> {
    get_slot(project, track, slot)?.clip = None;
    Ok(())
}

/// Empties every slot of `clips`; refused, with nothing changed, if the list is empty, repeats a
/// slot or names one that holds no clip, so a client never deletes less than it meant.
pub(super) fn delete_many(
    project: &mut Project,
    clips: &[(TrackId, usize)],
) -> Result<(), ModelError> {
    if clips.is_empty() {
        return Err(err("no clips to delete"));
    }
    for (i, &(track, slot)) in clips.iter().enumerate() {
        if clips[..i].contains(&(track, slot)) {
            return Err(err("a slot is listed twice"));
        }
        // Read only: a track detaches from the undo history's copy on any `&mut`.
        project
            .track(track)
            .ok_or_else(|| err("unknown track"))?
            .clip_slot(slot)
            .ok_or_else(|| err("slot index out of range"))?
            .clip
            .as_ref()
            .ok_or_else(|| err("slot is empty"))?;
    }
    for &(track, slot) in clips {
        delete(project, track, slot)?;
    }
    Ok(())
}

pub(super) fn paste(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    mut clip: Box<Clip>,
    carried: Vec<Carried>,
) -> Result<EditReport, ModelError> {
    let report = rehome::rehome_clip(project, track, &mut clip, &carried)?;
    paste_clip(project, track, slot, *clip, "")?;
    Ok(report)
}

/// One clip of `ProjectEdit::PasteClips`: the slot it lands in, and the definitions it plays
/// (`Carried::from_clip` on the track it was copied from).
#[derive(Clone, Debug, PartialEq)]
pub struct PastedClip {
    pub track: TrackId,
    pub slot: usize,
    pub clip: Clip,
    pub carried: Vec<Carried>,
}

/// Pastes each clip into its slot, replacing what is there, after appending the scenes the
/// lowest slot needs. Each clip is rehomed by the rule one pasted clip follows, in turn, so clips
/// that play one definition on a track without it add it once: the first adds it, the rest find
/// it there. The reports are summed.
pub(super) fn paste_many(
    project: &mut Project,
    clips: Vec<PastedClip>,
) -> Result<EditReport, ModelError> {
    if clips.is_empty() {
        return Err(err("no clips to paste"));
    }
    for (i, pasted) in clips.iter().enumerate() {
        if clips[..i]
            .iter()
            .any(|other| (other.track, other.slot) == (pasted.track, pasted.slot))
        {
            return Err(err("a slot is listed twice"));
        }
        // Read only: a track detaches from the undo history's copy on any `&mut`.
        if !project
            .track(pasted.track)
            .ok_or_else(|| err("unknown track"))?
            .capabilities()
            .holds_clips
        {
            return Err(err("this track holds no clips"));
        }
    }
    let needed = clips.iter().map(|c| c.slot + 1).max().unwrap_or(0);
    while project.scenes.len() < needed {
        apply_inner(
            project,
            ProjectEdit::AddScene {
                at: project.scenes.len(),
                name: format!("Scene {}", project.scenes.len() + 1),
            },
        )?;
    }
    let mut report = EditReport::default();
    for PastedClip {
        track,
        slot,
        mut clip,
        carried,
    } in clips
    {
        report.absorb(rehome::rehome_clip(project, track, &mut clip, &carried)?);
        paste_clip(project, track, slot, clip, "")?;
    }
    Ok(report)
}

pub(super) fn move_clip(
    project: &mut Project,
    from: (TrackId, usize),
    to: (TrackId, usize),
) -> Result<EditReport, ModelError> {
    let mut clip = get_slot(project, from.0, from.1)?
        .clip
        .clone()
        .ok_or_else(|| err("source slot is empty"))?;
    if from == to {
        return Ok(EditReport::default());
    }
    let source = project.track(from.0).ok_or_else(|| err("unknown track"))?;
    let carried = Carried::from_clip(&project.definitions, source, &clip);
    let report = rehome::rehome_clip(project, to.0, &mut clip, &carried)?;
    get_slot(project, to.0, to.1)?.clip = Some(clip);
    get_slot(project, from.0, from.1)?.clip = None;
    Ok(report)
}

/// Moves (or copies) the clips at `slots` in one track by `offset` rows. Every source is read
/// before any slot changes, so a selection may land on its own members' old slots.
pub(super) fn move_clips(
    project: &mut Project,
    track: TrackId,
    slots: &[usize],
    offset: isize,
    copy: bool,
) -> Result<(), ModelError> {
    if slots.is_empty() {
        return Err(err("no clips to move"));
    }
    let len = project
        .track(track)
        .ok_or_else(|| err("unknown track"))?
        .slots
        .len();
    let mut moves = Vec::with_capacity(slots.len());
    for (i, &slot) in slots.iter().enumerate() {
        if slots[..i].contains(&slot) {
            return Err(err("a slot is listed twice"));
        }
        let to = slot
            .checked_add_signed(offset)
            .filter(|to| *to < len)
            .ok_or_else(|| err("clips would move past the scenes"))?;
        let clip = project
            .clip(track, slot)
            .cloned()
            .ok_or_else(|| err("source slot is empty"))?;
        moves.push((slot, to, clip));
    }
    if offset == 0 {
        return Ok(());
    }
    if !copy {
        for &(from, _, _) in &moves {
            get_slot(project, track, from)?.clip = None;
        }
    }
    for (_, to, clip) in moves {
        if copy {
            paste_clip(project, track, to, clip, "")?;
        } else {
            get_slot(project, track, to)?.clip = Some(clip);
        }
    }
    Ok(())
}

/// `ProjectEdit::MoveClipsAcross`: every check and every read before the first write, so a
/// refusal changes nothing and the clips may land on one another's old slots.
pub(super) fn move_clips_across(
    project: &mut Project,
    moves: &[super::ClipMove],
    copy: bool,
) -> Result<EditReport, ModelError> {
    if moves.is_empty() {
        return Err(err("no clips to move"));
    }
    let mut read = Vec::with_capacity(moves.len());
    for (i, &(from, to)) in moves.iter().enumerate() {
        if moves[..i].iter().any(|(other, _)| *other == from) {
            return Err(err("a slot is listed twice"));
        }
        if moves[..i].iter().any(|(_, other)| *other == to) {
            return Err(err("two clips would land in one slot"));
        }
        let destination = project.track(to.0).ok_or_else(|| err("unknown track"))?;
        if !destination.capabilities().holds_clips {
            return Err(err("this track holds no clips"));
        }
        if to.1 >= destination.slots.len() {
            return Err(err("clips would move past the scenes"));
        }
        let source = project.track(from.0).ok_or_else(|| err("unknown track"))?;
        let clip = source
            .clip(from.1)
            .cloned()
            .ok_or_else(|| err("source slot is empty"))?;
        let carried = Carried::from_clip(&project.definitions, source, &clip);
        read.push((from, to, clip, carried));
    }
    let mut report = EditReport::default();
    if read.iter().all(|(from, to, ..)| from == to) {
        return Ok(report);
    }
    if !copy {
        for &(from, ..) in &read {
            get_slot(project, from.0, from.1)?.clip = None;
        }
    }
    for (from, to, mut clip, carried) in read {
        if to.0 != from.0 {
            report.absorb(rehome::rehome_clip(project, to.0, &mut clip, &carried)?);
        }
        if copy {
            paste_clip(project, to.0, to.1, clip, "")?;
        } else {
            get_slot(project, to.0, to.1)?.clip = Some(clip);
        }
    }
    Ok(report)
}

pub(super) fn recolour(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    colour: Colour,
) -> Result<(), ModelError> {
    get_clip(project, track, slot)?.colour = colour;
    Ok(())
}

pub(super) fn rename(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    name: String,
) -> Result<(), ModelError> {
    get_clip(project, track, slot)?.name = name;
    Ok(())
}

/// Leaves a clip that already has the script untouched, so its track stays shared with the undo
/// history. The first script that plays turns Loop on where there are no lanes, as `create_scripted` has it from the
/// start (decided 2027-01-02): lanes may be meant to play once, and a later script leaves Loop as the user has it.
pub(super) fn set_script(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    script: String,
) -> Result<(), ModelError> {
    let held = project.clip(track, slot);
    let held = held.ok_or_else(|| err("slot is empty"))?;
    if held.script == script {
        return Ok(());
    }
    let first = !held.has_lanes() && plays_nothing(&held.script) && !plays_nothing(&script);
    let clip = get_clip(project, track, slot)?;
    clip.looping |= first;
    clip.script = script;
    Ok(())
}

/// Names every listed clip `name`, or refuses the whole edit when the list is empty or any slot
/// holds no clip. A clip that already has the name is left untouched, so its track stays shared
/// with the undo history.
pub(super) fn rename_many(
    project: &mut Project,
    clips: &[(TrackId, usize)],
    name: &str,
) -> Result<(), ModelError> {
    if clips.is_empty() {
        return Err(err("no clips to rename"));
    }
    for &(track, slot) in clips {
        if project
            .clip(track, slot)
            .ok_or_else(|| err("slot is empty"))?
            .name
            != name
        {
            rename(project, track, slot, name.to_owned())?;
        }
    }
    Ok(())
}

pub(super) fn set_markers(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    markers: crate::model::region::Region,
) -> Result<(), ModelError> {
    let markers = markers.normalised();
    markers.validate()?;
    let clip = get_clip(project, track, slot)?;
    clip.start = markers.start;
    clip.end = markers.end;
    clip.loop_start = markers.loop_start;
    clip.loop_end = markers.loop_end;
    clip.looping = markers.looping;
    Ok(())
}

// Compatibility edits used by the existing clip panel; all marker rules live above.
pub(super) fn set_length(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    length: BeatTime,
) -> Result<(), ModelError> {
    let mut markers = get_clip(project, track, slot)?.region();
    markers.end = BeatTime(
        markers
            .start
            .0
            .checked_add(length.0)
            .ok_or_else(|| err("clip end overflow"))?,
    );
    markers.loop_end = BeatTime(
        markers
            .loop_start
            .0
            .checked_add(length.0)
            .ok_or_else(|| err("loop end overflow"))?,
    );
    set_markers(project, track, slot, markers)
}

/// `ProjectEdit::ChangeClipSpeed`. A refusal names the marker or the lane that stopped it.
pub(super) fn change_speed(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    change: SpeedChange,
) -> Result<EditReport, ModelError> {
    let owner = project.track(track).ok_or_else(|| err("unknown track"))?;
    let clip = owner.clip(slot).ok_or_else(|| err("slot is empty"))?;
    let (clip, rounded) = clip.at_speed(change).map_err(|refusal| {
        ModelError(refusal.text(|lane| {
            owner
                .lane_name(&project.definitions, lane)
                .unwrap_or_default()
        }))
    })?;
    *get_clip(project, track, slot)? = clip;
    Ok(EditReport {
        rounded_hits: rounded.hits,
        rounded_points: rounded.points,
        ..EditReport::default()
    })
}

pub(super) fn set_looping(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    looping: bool,
) -> Result<(), ModelError> {
    let mut markers = get_clip(project, track, slot)?.region();
    markers.looping = looping;
    set_markers(project, track, slot, markers)
}

pub(super) fn set_legato(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    legato: bool,
) -> Result<(), ModelError> {
    get_clip(project, track, slot)?.legato = legato;
    Ok(())
}

pub(super) fn set_active(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    active: bool,
) -> Result<(), ModelError> {
    get_clip(project, track, slot)?.active = active;
    Ok(())
}

pub(super) fn set_quantisation(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    quantisation: LaunchQuantisation,
) -> Result<(), ModelError> {
    get_clip(project, track, slot)?.quantisation = quantisation;
    Ok(())
}

pub(super) fn set_follow_actions(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    follow_actions: ClipFollowActions,
) -> Result<(), ModelError> {
    get_clip(project, track, slot)?.follow_actions = follow_actions;
    Ok(())
}

pub(super) fn add_event(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    event: Event,
    carried: Option<Carried>,
) -> Result<EditReport, ModelError> {
    let mut clip = get_clip(project, track, slot)?.clone();
    let mut event = event;
    // A message hit pasted from another clip lands on a lane here with its message.
    if let Some(Carried::Message(lane)) = &carried {
        if event.definition != HitRef::Message(lane.key.clone()) {
            return Err(err("the hit doesn't play the carried message lane"));
        }
        event.definition = HitRef::Message(rehome::adopt_message(&mut clip, lane));
    }
    // Only the new hit comes from elsewhere: those already here stay as they are, on the same event
    // too.
    let held = std::mem::replace(&mut clip.events, vec![event]);
    let report = rehome::rehome_clip(project, track, &mut clip, carried.as_slice())?;
    clip.events.splice(0..0, held);
    *get_clip(project, track, slot)? = clip;
    Ok(report)
}

pub(super) fn remove_event(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    event: usize,
) -> Result<(), ModelError> {
    let events = &mut get_clip(project, track, slot)?.events;
    if event >= events.len() {
        return Err(err("event index out of range"));
    }
    events.remove(event);
    Ok(())
}

pub(super) fn update_event(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    event: usize,
    value: Event,
) -> Result<(), ModelError> {
    let events = &mut get_clip(project, track, slot)?.events;
    *events
        .get_mut(event)
        .ok_or_else(|| err("event index out of range"))? = value;
    Ok(())
}

/// Pin `value` for `variable` on each listed hit, or clear it. Validation then refuses a hit
/// whose Surface doesn't declare the variable, or a value outside its set.
pub(super) fn set_hits_variable(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    events: &[usize],
    variable: VariableKey,
    value: Option<PathValue>,
) -> Result<(), ModelError> {
    if events.is_empty() {
        return Err(err("no hits to set"));
    }
    let hits = &mut get_clip(project, track, slot)?.events;
    if events.iter().any(|&i| i >= hits.len()) {
        return Err(err("event index out of range"));
    }
    for &i in events {
        let pins = &mut hits[i].variables;
        match &value {
            Some(value) => {
                pins.insert(variable.clone(), value.clone());
            }
            None => {
                pins.remove(&variable);
            }
        }
    }
    Ok(())
}

pub(super) fn set_slot_stop_button(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    enabled: bool,
) -> Result<(), ModelError> {
    get_slot(project, track, slot)?.has_stop_button = enabled;
    Ok(())
}

/// Turns the stop button of every listed slot on or off, or refuses the whole edit when the
/// list is empty or any slot is missing. A slot already in that state is left untouched.
pub(super) fn set_slot_stop_buttons(
    project: &mut Project,
    slots: &[(TrackId, usize)],
    enabled: bool,
) -> Result<(), ModelError> {
    if slots.is_empty() {
        return Err(err("no slots to change"));
    }
    for &(track, slot) in slots {
        if project
            .clip_slot(track, slot)
            .ok_or_else(|| err("slot index out of range"))?
            .has_stop_button
            != enabled
        {
            set_slot_stop_button(project, track, slot, enabled)?;
        }
    }
    Ok(())
}
