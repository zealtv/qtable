//! Envelope edits and definition conformance, shared by every command client.
use super::EditReport;
use crate::model::*;

#[derive(Clone, Debug, PartialEq)]
pub enum EnvelopeEdit {
    Add {
        target: ArgumentRef,
    },
    Remove {
        target: ArgumentRef,
    },
    /// Move to an index in the complete mixed lane list.
    Move {
        target: ArgumentRef,
        to: usize,
    },
    /// Replace points atomically; stable argument identity survives lane reordering.
    SetPoints {
        target: ArgumentRef,
        points: Vec<Breakpoint>,
    },
}

pub(super) fn apply(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    edit: EnvelopeEdit,
) -> Result<EditReport, ModelError> {
    let clip = project
        .track_mut(track)
        .and_then(|t| t.slots.get_mut(slot))
        .and_then(|s| s.clip.as_mut())
        .ok_or_else(|| ModelError("clip not found".into()))?;
    let target = match &edit {
        EnvelopeEdit::Add { target }
        | EnvelopeEdit::Remove { target }
        | EnvelopeEdit::SetPoints { target, .. }
        | EnvelopeEdit::Move { target, .. } => target,
    };
    let index = clip
        .lanes
        .iter()
        .position(|l| l.envelope().is_some_and(|e| e.target == *target));
    if matches!(
        edit,
        EnvelopeEdit::Remove { .. } | EnvelopeEdit::Move { .. }
    ) {
        let index = index.ok_or_else(|| ModelError("envelope not found".into()))?;
        return match edit {
            EnvelopeEdit::Remove { .. } => {
                super::lane_list::remove(project, track, slot, vec![index])
            }
            EnvelopeEdit::Move { to, .. } => {
                super::lane_list::move_lanes(project, track, slot, index..index + 1, to)
            }
            _ => unreachable!(),
        };
    }
    match edit {
        EnvelopeEdit::Add { target } => {
            if index.is_some() {
                return Err(ModelError(
                    "another lane already automates that argument".into(),
                ));
            }
            clip.lanes.push(Lane::Envelope(AutomationEnvelope {
                region: None,
                target,
                points: vec![],
            }));
        }
        EnvelopeEdit::Remove { .. } | EnvelopeEdit::Move { .. } => unreachable!("handled above"),
        EnvelopeEdit::SetPoints { points, .. } => {
            let Lane::Envelope(envelope) =
                &mut clip.lanes[index.ok_or_else(|| ModelError("envelope not found".into()))?]
            else {
                unreachable!()
            };
            envelope.points = points;
        }
    }
    Ok(EditReport::default())
}

fn definition<'a>(
    track: &'a Track,
    definitions: &'a Definitions,
    target: &ArgumentRef,
) -> Option<&'a FieldDef> {
    Some(track.argument(definitions, target)?.2)
}

/// Called only for definition edits/deletions; ordinary point edits must fail validation,
/// rather than silently conforming invalid user input.
pub(super) fn conform(before: &Project, project: &mut Project, report: &mut EditReport) {
    let Project {
        tracks,
        definitions,
        ..
    } = project;
    for track in tracks {
        let Some(old_track) = before.track(track.id) else {
            continue;
        };
        let rules: Vec<_> = track
            .slots
            .iter()
            .filter_map(|s| s.clip.as_ref())
            .flat_map(|c| c.lanes.iter().filter_map(Lane::envelope))
            .map(|e| {
                (
                    e.target.clone(),
                    track.argument_spec(definitions, &e.target),
                    definition(old_track, &before.definitions, &e.target).cloned(),
                    definition(track, definitions, &e.target).cloned(),
                )
            })
            .collect();
        // Only a lane whose argument went, or whose argument changed shape, needs its clip
        // written; a track with neither stays shared with the snapshot.
        if rules.iter().all(|(_, spec, old, new)| {
            spec.is_some() && new.as_ref().is_none_or(|new| same_shape(old.as_ref(), new))
        }) {
            continue;
        }
        for clip in track.slots.iter_mut().filter_map(|s| s.clip.as_mut()) {
            let mut removed = 0;
            clip.lanes.retain_mut(|lane| {
                let Lane::Envelope(e) = lane else { return true };
                let (_, spec, old, new) = rules
                    .iter()
                    .find(|(t, ..)| *t == e.target)
                    .expect("collected above");
                let Some(_spec) = spec else {
                    removed += 1;
                    return false;
                };
                if old == new {
                    return true;
                }
                if let Some(new) = new {
                    conform_points(e, old.as_ref(), new, report);
                }
                true
            });
            report.removed(removed, 0);
        }
    }
    conform_variable_lanes(before, project, report);
}

/// A lane on a path variable (`TARGET_PATH`) whose set of values changed: each point keeps its
/// value where the new set holds it, else reads to the nearest step of the new set. A lane whose
/// variable went is removed by `conform` with every other lane whose argument went.
fn conform_variable_lanes(before: &Project, project: &mut Project, report: &mut EditReport) {
    let variable = |project: &Project, track: TrackId, target: &ArgumentRef| {
        let DeviceRef::Chain(device) = target.device;
        if target.parameter.0 != TARGET_PATH {
            return None;
        }
        project
            .track(track)?
            .surface_view(&project.definitions, device)?
            .variables()
            .iter()
            .find(|v| v.key.0 == target.field.0)
            .cloned()
    };
    let mut changes = Vec::new();
    for track in &project.tracks {
        for (slot, clip) in track.slots.iter().enumerate() {
            let Some(clip) = &clip.clip else { continue };
            for (lane, envelope) in clip.lanes.iter().enumerate() {
                let Some(envelope) = envelope.envelope() else {
                    continue;
                };
                if let (Some(old), Some(new)) = (
                    variable(before, track.id, &envelope.target),
                    variable(project, track.id, &envelope.target),
                ) && old.values != new.values
                {
                    changes.push((track.id, slot, lane, old.values, new.values));
                }
            }
        }
    }
    for (track, slot, lane, old, new) in changes {
        let Some(Lane::Envelope(envelope)) = project
            .track_mut(track)
            .and_then(|t| t.slots[slot].clip.as_mut())
            .map(|clip| &mut clip.lanes[lane])
        else {
            continue;
        };
        conform_variable_points(envelope, Some(&old), &new, report);
    }
}

/// Fit a lane on a path variable to the set `new`: a point whose value under `old` the new set
/// still holds keeps it (a name keeps its name), any other takes the new set's nearest step.
/// Points become steps; the report counts those that changed.
pub(super) fn conform_variable_points(
    envelope: &mut AutomationEnvelope,
    old: Option<&VariableValues>,
    new: &VariableValues,
    report: &mut EditReport,
) {
    for point in &mut envelope.points {
        let before = point.clone();
        let kept = old.and_then(|old| new.number(&old.quantise(point.value)));
        point.value = kept
            .or_else(|| new.number(&new.quantise(point.value)))
            .expect("a quantised value is in its set");
        point.curve = 0.0;
        report.converted_points += usize::from(*point != before);
    }
}

/// Whether an argument kept what its envelope points depend on: type, control, range and
/// options. Its points then need no conversion.
fn same_shape(old: Option<&FieldDef>, new: &FieldDef) -> bool {
    old.is_some_and(|old| {
        old.value_type == new.value_type
            && old.control == new.control
            && old.range == new.range
            && old.options == new.options
    })
}

/// Definition conversion shared by edits and cross-track adoption.
pub(super) fn conform_points(
    envelope: &mut AutomationEnvelope,
    old: Option<&FieldDef>,
    new: &FieldDef,
    report: &mut EditReport,
) {
    if same_shape(old, new) {
        return;
    }
    let spec = new.spec();
    for point in &mut envelope.points {
        let before = point.clone();
        let value = if let Some(old) =
            old.filter(|o| o.control == Control::Enum && new.control == Control::Enum)
        {
            if old.value_type != new.value_type {
                // A type change keeps the options' order and count, and only renumbers or
                // retexts their values (decided 2026-12-19): a point keeps the option it
                // chose, which value equality across two types can't find.
                (point.value.max(0.0) as usize).min(new.options.len().saturating_sub(1)) as f64
            } else {
                old.options
                    .get(point.value as usize)
                    .and_then(|o| new.options.iter().position(|n| n.value == o.value))
                    .map_or_else(|| new.default_value(), |i| i as f64)
            }
        } else if new.control == Control::Toggle
            && old.is_some_and(|o| o.control != Control::Toggle)
        {
            let old = old.unwrap().spec();
            f64::from(point.value >= old.min + (old.max - old.min) / 2.0)
        } else {
            point.value
        };
        point.value = spec
            .check(value.clamp(spec.min, spec.max))
            .expect("clamped domain");
        if new.axis() != Axis::Continuous {
            point.curve = 0.0;
        }
        report.converted_points += usize::from(*point != before);
    }
}
