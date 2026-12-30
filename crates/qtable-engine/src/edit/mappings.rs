//! Mapping-list edits, cleanup when a stable control identity disappears, and Min and Max when a path
//! variable's values change.
use super::EditReport;
use crate::model::*;

#[derive(Clone, Debug, PartialEq)]
pub enum MappingEdit {
    /// Replace this control's binding of the same source kind with a fresh row and learn
    /// defaults. MIDI and key bindings coexist; repeated sources on other controls fan out.
    Add {
        source: Source,
        control: ControlRef,
        min: f64,
        max: f64,
    },
    Remove {
        mapping: MappingId,
    },
    SetRange {
        mapping: MappingId,
        min: f64,
        max: f64,
    },
    SetMode {
        mapping: MappingId,
        mode: SourceMode,
    },
    SetTakeover {
        mapping: MappingId,
        takeover: Takeover,
    },
    /// A relative encoder's step, as a factor of the standard step (1.0). Validation keeps it
    /// between 0.01 and 10; a source that is not a relative CC keeps the value and ignores it.
    SetSensitivity {
        mapping: MappingId,
        sensitivity: f64,
    },
}

pub(super) fn apply(project: &mut Project, edit: MappingEdit) -> Result<EditReport, ModelError> {
    let mut report = EditReport::default();
    match edit {
        MappingEdit::Add {
            source,
            control,
            min,
            max,
        } => {
            let id = project.next_mapping_id()?;
            let before = project.mappings.len();
            project
                .mappings
                .retain(|row| row.control != control || row.source.kind() != source.kind());
            report.removed_mappings = before - project.mappings.len();
            project
                .mappings
                .push(RemoteMapping::new(id, source, control, min, max));
        }
        MappingEdit::Remove { mapping } => {
            get(project, mapping)?;
            project.mappings.retain(|row| row.id != mapping);
            report.removed_mappings = 1;
        }
        MappingEdit::SetRange { mapping, min, max } => {
            let row = get(project, mapping)?;
            row.min = min;
            row.max = max;
        }
        MappingEdit::SetMode { mapping, mode } => get(project, mapping)?.mode = mode,
        MappingEdit::SetTakeover { mapping, takeover } => {
            get(project, mapping)?.takeover = takeover
        }
        MappingEdit::SetSensitivity {
            mapping,
            sensitivity,
        } => get(project, mapping)?.sensitivity = sensitivity,
    }
    Ok(report)
}

fn get(project: &mut Project, id: MappingId) -> Result<&mut RemoteMapping, ModelError> {
    project
        .mappings
        .iter_mut()
        .find(|row| row.id == id)
        .ok_or_else(|| ModelError("mapping not found".into()))
}

/// The rows of `old` whose control existed there and no longer exists in `new`. A row that the edit
/// moved to another control (a Remap's row that takes another argument) stays.
pub(crate) fn deleted_mappings(old: &Project, new: &Project) -> Vec<RemoteMapping> {
    old.mappings
        .iter()
        .filter(|row| {
            describe_control(old, &row.control).is_some()
                && describe_control(new, &row.control).is_none()
                && !new.mappings.iter().any(|now| {
                    now.id == row.id
                        && now.control != row.control
                        && describe_control(new, &now.control).is_some()
                })
        })
        .cloned()
        .collect()
}

/// Only remove rows whose control existed before this edit. An invalid newly added row
/// must fail validation, never silently disappear and turn a rejected edit into success.
// Not yet decided (2026-11-06): preserve stable mappings on all surviving
// descendants; remove bindings only when their controls disappear (existing policy).
pub(crate) fn remove_deleted_controls(old: &Project, new: &mut Project, report: &mut EditReport) {
    let deleted: std::collections::HashSet<_> = deleted_mappings(old, new)
        .into_iter()
        .map(|row| row.id)
        .collect();
    let before = new.mappings.len();
    new.mappings.retain(|row| !deleted.contains(&row.id));
    report.removed_mappings += before - new.mappings.len();
}

/// A mapping on a path variable whose set of values the edit changed keeps the values its Min and
/// Max stood for (`moved_range`), as the points of a lane there do.
pub(super) fn conform_ranges(before: &Project, project: &mut Project) {
    let mut rows = std::mem::take(&mut project.mappings);
    for row in &mut rows {
        if let ControlRef::Argument(field) = &row.control
            && let Some((old, new)) = changed_values(before, project, field)
        {
            [row.min, row.max] = moved_range([row.min, row.max], old, new);
        }
    }
    project.mappings = rows;
}

fn changed_values<'a>(
    before: &'a Project,
    after: &'a Project,
    field: &FieldRef,
) -> Option<(&'a VariableValues, &'a VariableValues)> {
    let ParameterRef { track, device, key } = &field.parameter;
    let target = (*device, key, &field.field);
    super::envelopes::changed_values(before, after, *track, target)
}

/// `conform_ranges` for an undo or a redo from `current` to `restored`, which holds the current
/// rows. `snapshot` holds the rows as they stood on the side it returns to. A row still as the
/// change made it from its row there takes that row's Min and Max again, a value the change took
/// away included; one set by hand since moves with the values.
pub(crate) fn restore_ranges(
    current: &Project,
    restored: &mut Project,
    snapshot: &[RemoteMapping],
) {
    let mut rows = std::mem::take(&mut restored.mappings);
    for row in &mut rows {
        let ControlRef::Argument(field) = &row.control else {
            continue;
        };
        let Some((now, then)) = changed_values(current, restored, field) else {
            continue;
        };
        let range = [row.min, row.max];
        let made_here = snapshot.iter().find(|was| {
            (was.id, &was.control, &was.source) == (row.id, &row.control, &row.source)
                && moved_range([was.min, was.max], then, now) == range
        });
        [row.min, row.max] = match made_here {
            Some(was) => [was.min, was.max],
            None => moved_range(range, now, then),
        };
    }
    restored.mappings = rows;
}

/// A mapping's `[min, max]` on a variable whose values `old` became `new`. An end keeps its value
/// where `new` holds it. An end whose value left goes to the nearest step, as a lane's point does,
/// but from the first or last step of `old` to that of `new`, so a mapping over every value stays
/// one. Two ends that stood apart take the whole of `new` the same way round where they would meet
/// there, the control being otherwise stuck on one value, and where `new` holds none of the values
/// from one to the other (decided 2026-12-30). After an `old` of one value they take
/// the whole of `new` too, the right way up: both ends stood on that value, whatever they were before.
fn moved_range(range: [f64; 2], old: &VariableValues, new: &VariableValues) -> [f64; 2] {
    let (first, last) = old.bounds();
    let (low, high) = new.bounds();
    if first == last {
        return [low, high];
    }
    let steps = range.map(|end| f64::from(old.quantised_step(end)));
    let moved = steps.map(|step| match new.number(&old.quantise(step)) {
        Some(kept) => kept,
        None if step == first => low,
        None if step == last => high,
        None => f64::from(new.quantised_step(step)),
    });
    let [from, to] = range.map(|end| old.quantised_step(end));
    let left = || old.any_in(from.min(to)..=from.max(to), new);
    if steps[0] == steps[1] || (moved[0] != moved[1] && left()) {
        moved
    } else if steps[0] < steps[1] {
        [low, high]
    } else {
        [high, low]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_and_max_follow_the_values_they_stood_for() {
        for (old, new, range, moved) in [
            // Kept values take their new places, either way round.
            ("2..5", "2..5, all", [2.0, 5.0], [0.0, 3.0]),
            ("2..5", "2..5, all", [5.0, 2.0], [3.0, 0.0]),
            ("2..5, all", "2..5", [0.0, 3.0], [2.0, 5.0]),
            ("a, b, c", "c, a", [0.0, 2.0], [1.0, 0.0]),
            ("2..5", "5..2", [2.0, 4.0], [5.0, 3.0]),
            // A value that left: the nearest step, and an end of the set to the new one's.
            ("0..9", "0..5", [1.0, 7.0], [1.0, 5.0]),
            ("2..5", "a, b, c, d", [2.0, 5.0], [0.0, 3.0]),
            ("2..5", "a, b, c, d", [5.0, 2.0], [3.0, 0.0]),
            ("2..5, all", "2..5", [0.0, 4.0], [2.0, 5.0]),
            // Ends that would meet take the whole set, the same way round.
            ("2..5", "5..9", [2.0, 5.0], [5.0, 9.0]),
            ("0..9", "5..9", [3.0, 2.0], [9.0, 5.0]),
            // None of the values between them left: the whole set, the same way round.
            ("2..5", "a, b, c, d, e, f", [3.0, 4.0], [0.0, 5.0]),
            ("2..5", "a, b, c, d, e, f", [4.0, 3.0], [5.0, 0.0]),
            ("2..5", "a, b, c, d, e, f", [2.0, 4.0], [0.0, 5.0]),
            ("a, b, c, d", "w, x, y, z", [1.0, 2.0], [0.0, 3.0]),
            ("a, b, c, d", "0..9", [1.0, 2.0], [0.0, 9.0]),
            ("0..9", "4..20", [1.0, 3.0], [4.0, 20.0]),
            ("0..4000000000", "9..4000000000", [2.0, 8.0], [9.0, 4e9]),
            // One left is enough for the nearest steps, though it stands between the ends.
            ("a, b, c, d, e", "v, w, c, y, z, q", [1.0, 3.0], [1.0, 3.0]),
            ("0..9", "4..6", [1.0, 8.0], [4.0, 6.0]),
            ("0..9", "4, x, y, z", [2.0, 5.0], [2.0, 3.0]),
            ("0..3", "0, 1, 2, all, x", [1.0, 2.0], [1.0, 2.0]),
            // Equal ends stay equal.
            ("a, b, c, d", "w, x, y, z", [2.0, 2.0], [2.0, 2.0]),
            ("2..5", "2..5, all", [4.0, 4.0], [2.0, 2.0]),
            ("0..9", "5..9", [3.0, 3.0], [5.0, 5.0]),
            ("2..5", "a, b, c", [5.0, 5.0], [2.0, 2.0]),
            // One value holds both, and says nothing of which it stood for: the whole set after it.
            ("2..5", "3..3", [2.0, 5.0], [3.0, 3.0]),
            ("3..3", "2..5", [3.0, 3.0], [2.0, 5.0]),
            ("3", "2..5", [0.0, 0.0], [2.0, 5.0]),
            ("a", "a, b, c", [0.0, 0.0], [0.0, 2.0]),
            ("3..3", "4..4", [3.0, 3.0], [4.0, 4.0]),
        ] {
            let values = |text| VariableValues::parse(text).unwrap();
            assert_eq!(
                moved_range(range, &values(old), &values(new)),
                moved,
                "{range:?} from {old} to {new}"
            );
        }
    }
}
