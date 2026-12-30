//! Envelope edits and definition conformance, shared by every command client.
pub(super) use super::joint_lanes::driven;
use super::{EditReport, joint_lanes};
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
    let mut edit = edit;
    if let EnvelopeEdit::SetPoints { target, points } = &mut edit
        && let Some(owner) = project.track(track)
        && let Some(clip) = project.clip(track, slot)
    {
        joint_lanes::keep_ways(owner, &project.definitions, clip, target, points);
    }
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
    // Each argument has a lane of its own before the ones no value carries over go, so that only
    // those go.
    let split = joint_lanes::split_ended(before, project, report);
    joint_lanes::drop_uncarried(before, project, report);
    conform_values(before, project, &split, report);
    conform_variable_lanes(before, project, report);
    joint_lanes::join_new(before, project, report);
}

/// Fit each lane's points to its arguments as they now are, and remove a lane whose argument went.
/// The points of a lane in `split` are counted already.
fn conform_values(
    before: &Project,
    project: &mut Project,
    split: &[(TrackId, ArgumentRef)],
    report: &mut EditReport,
) {
    let Project {
        tracks,
        definitions,
        ..
    } = project;
    for track in tracks {
        let Some(old_track) = before.track(track.id) else {
            continue;
        };
        let track_id = track.id;
        let rules: Vec<_> = track
            .slots
            .iter()
            .filter_map(|s| s.clip.as_ref())
            .flat_map(|c| c.lanes.iter().filter_map(Lane::envelope))
            .map(|e| {
                // A control's lane holds a number for each argument it takes.
                let arguments = track
                    .lane_numbers(definitions, &e.target)
                    .map_or_else(|_| vec![e.target.clone()], |lane| lane.arguments);
                let fields: Vec<_> = arguments
                    .iter()
                    .map(|argument| {
                        (
                            definition(old_track, &before.definitions, argument).cloned(),
                            definition(track, definitions, argument).cloned(),
                        )
                    })
                    .collect();
                let stands = track.argument_spec(definitions, &e.target).is_some();
                // A lane with none to convert.
                let colours = track
                    .argument_parameter(definitions, &e.target)
                    .is_some_and(|(_, parameter)| joint_lanes::holds_colours(parameter, e));
                let fields = if colours { Vec::new() } else { fields };
                (e.target.clone(), stands, fields)
            })
            .collect();
        // Only a lane whose argument went, or whose argument changed shape, needs its clip
        // written; a track with neither stays shared with the snapshot.
        if rules.iter().all(|(_, stands, fields)| {
            *stands
                && fields
                    .iter()
                    .all(|(old, new)| new.as_ref().is_none_or(|new| same_shape(old.as_ref(), new)))
        }) {
            continue;
        }
        for clip in track.slots.iter_mut().filter_map(|s| s.clip.as_mut()) {
            let mut removed = 0;
            clip.lanes.retain_mut(|lane| {
                let Lane::Envelope(e) = lane else { return true };
                let (_, stands, fields) = rules
                    .iter()
                    .find(|(t, ..)| *t == e.target)
                    .expect("collected above");
                if !stands {
                    removed += 1;
                    return false;
                }
                let fields: Option<Vec<_>> = fields
                    .iter()
                    .map(|(old, new)| Some((old.as_ref(), new.as_ref()?)))
                    .collect();
                if let Some(fields) = fields {
                    let counted = split.contains(&(track_id, e.target.clone()));
                    let mut uncounted = EditReport::default();
                    let report = if counted {
                        &mut uncounted
                    } else {
                        &mut *report
                    };
                    conform_points(e, &fields, report);
                }
                true
            });
            report.removed(removed, 0);
        }
    }
}

/// The values of the path variable that `target` on `track` moves (an argument of `TARGET_PATH`), in
/// `before` and in `after`, where the two differ. None for any other argument, and where a side lacks
/// it.
pub(super) fn changed_values<'a>(
    before: &'a Project,
    after: &'a Project,
    track: TrackId,
    (device, parameter, field): (DeviceRef, &ParameterKey, &FieldKey),
) -> Option<(&'a VariableValues, &'a VariableValues)> {
    if parameter.0 != TARGET_PATH {
        return None;
    }
    let DeviceRef::Chain(device) = device;
    let values = |project: &'a Project| {
        let device = project.track(track)?.device(device)?;
        let mut variables = device.path_variables().iter();
        Some(&variables.find(|v| v.key.0 == field.0)?.values)
    };
    let (old, new) = (values(before)?, values(after)?);
    (old != new).then_some((old, new))
}

/// A lane on a path variable (`TARGET_PATH`) whose set of values changed: each point keeps its
/// value where the new set holds it, else reads to the nearest step of the new set. A lane whose
/// variable went is removed by `conform` with every other lane whose argument went.
fn conform_variable_lanes(before: &Project, project: &mut Project, report: &mut EditReport) {
    let mut changes = Vec::new();
    for track in &project.tracks {
        for (slot, clip) in track.slots.iter().enumerate() {
            let Some(clip) = &clip.clip else { continue };
            for (lane, envelope) in clip.lanes.iter().enumerate() {
                let Some(envelope) = envelope.envelope() else {
                    continue;
                };
                let target = &envelope.target;
                let target = (target.device, &target.parameter, &target.field);
                if let Some((old, new)) = changed_values(before, project, track.id, target) {
                    changes.push((track.id, slot, lane, old.clone(), new.clone()));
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

/// Definition conversion shared by edits and cross-track adoption. `fields` holds the argument of
/// each number of the lane's points, as it was and as it is.
pub(super) fn conform_points(
    envelope: &mut AutomationEnvelope,
    fields: &[(Option<&FieldDef>, &FieldDef)],
    report: &mut EditReport,
) {
    let changed: Vec<_> = fields
        .iter()
        .enumerate()
        .filter(|(_, (old, new))| !same_shape(*old, new))
        .collect();
    if changed.is_empty() {
        return;
    }
    for point in &mut envelope.points {
        let before = point.clone();
        // A lane still to be joined holds one number under a control that takes several.
        let count = point.numbers().len();
        let straight = fields[..count.min(fields.len())]
            .iter()
            .all(|(_, new)| new.axis() != Axis::Continuous);
        for (number, (old, new)) in changed.iter().filter(|(number, _)| *number < count) {
            let value = point.number_mut(*number);
            *value = conformed(*value, *old, new);
        }
        if straight {
            point.curve = 0.0;
        }
        report.converted_points += usize::from(*point != before);
    }
}

/// What `value` of the argument `old` becomes on the argument `new`.
fn conformed(value: f64, old: Option<&FieldDef>, new: &FieldDef) -> f64 {
    let spec = new.spec();
    let value = if let Some(old) =
        old.filter(|o| o.control == Control::Enum && new.control == Control::Enum)
    {
        if old.value_type != new.value_type {
            // A type change keeps the options' order and count, and only renumbers or
            // retexts their values (decided 2026-12-19): a point keeps the option it
            // chose, which value equality across two types can't find.
            (value.max(0.0) as usize).min(new.options.len().saturating_sub(1)) as f64
        } else {
            old.options
                .get(value as usize)
                .and_then(|o| new.options.iter().position(|n| n.value == o.value))
                .map_or_else(|| new.default_value(), |i| i as f64)
        }
    } else if new.control == Control::Toggle && old.is_some_and(|o| o.control != Control::Toggle) {
        let old = old.unwrap().spec();
        f64::from(value >= old.min + (old.max - old.min) / 2.0)
    } else {
        value
    };
    spec.check(value.clamp(spec.min, spec.max))
        .expect("clamped domain")
}
