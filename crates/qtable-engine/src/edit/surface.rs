//! Instance edits: what one Surface holds for itself, on its own track. Its Target Path, its path
//! variables, an event's current value and which definition it uses are the instance's;
//! everything about the entries is the definition's (`DefinitionEdit`), shared by every Surface
//! that uses it.
use super::EditReport;
use crate::model::*;

#[derive(Clone, Debug, PartialEq)]
pub enum SurfaceEdit {
    /// Set the Target Path. Its braces must each name a path variable this Surface declares.
    SetPath(String),
    /// Declare a path variable named `name` (its key made from the name) and append `/{name}` to
    /// the Target Path, so it works at once.
    AddVariable {
        name: String,
        values: VariableValues,
    },
    /// Remove a path variable and its braces from the Target Path. Hits that pinned it follow
    /// the Surface again; the report counts them (`unpinned_hits`).
    RemoveVariable(VariableKey),
    /// Rename a path variable, rewriting its braces in the Target Path and each message on the
    /// track that reads it by name (`{path.box}`; decided 2026-12-22), which the report counts
    /// (`renamed_messages`). Hits refer to its key, so they keep their values. A message whose
    /// reference doesn't name this variable alone, before or after, stays as typed: where another
    /// Surface on the track already has the new name, the messages dangle and are counted as such.
    RenameVariable { variable: VariableKey, name: String },
    /// Give a path variable another set of values. Hits that pinned a value outside it follow the
    /// Surface again (counted in `unpinned_hits`), and a control value outside it goes back to the
    /// first.
    SetVariableValues {
        variable: VariableKey,
        values: VariableValues,
    },
    /// Set an event field's current value, which a bang sends. The default stays as it is.
    SetFieldValue {
        entry: EntryKey,
        field: FieldKey,
        value: OscArgument,
    },
    /// Point this Surface at another definition already in the set, conforming its values, hits
    /// and lanes by entry and argument key as `ReplaceDefinition` does. This is how two Surfaces
    /// come to share one definition: deliberately (decided 2026-12-06). A definition left with
    /// no Surface goes in the same edit.
    UseDefinition(DefinitionId),
    /// Give this Surface a copy of its definition under a fresh id, with the same keys, so its
    /// clips stay valid and later edits change it alone. Refused when no other Surface shares the
    /// definition.
    MakeUnique,
}

fn err(message: &str) -> ModelError {
    ModelError(message.into())
}

pub(super) fn apply(
    project: &mut Project,
    device: DeviceId,
    edit: SurfaceEdit,
) -> Result<EditReport, ModelError> {
    let (track, definitions) = project
        .device_owner_mut(device)
        .ok_or_else(|| err("device not found"))?;
    let id = track
        .device(device)
        .and_then(|d| d.surface_view(definitions))
        .map(|t| t.instance.definition)
        .ok_or_else(|| err("device is not a Control Surface"))?;
    // Each edit writes the instance alone: it copies the track that holds it and leaves the
    // definition shared.
    match edit {
        SurfaceEdit::SetPath(text) => {
            // `apply` works on a candidate, so a refused path leaves the set as it was.
            let instance = instance_mut(track, device);
            instance.path = Path::checked_by_caller(lead_with_slash(text));
            instance.validate_path(validate_address)?;
        }
        SurfaceEdit::AddVariable { name, values } => {
            let instance = instance_mut(track, device);
            let key = VariableKey::fresh(&instance.variables, &name);
            let path = format!("{}/{{{name}}}", instance.path.as_str());
            instance
                .variables
                .push(PathVariable::new(key, name, values));
            instance.path = Path::checked_by_caller(path);
            instance.validate_path(validate_address)?;
        }
        SurfaceEdit::RemoveVariable(key) => {
            let instance = instance_mut(track, device);
            let index = variable_index(instance, &key)?;
            let gone = instance.variables.remove(index);
            instance.path =
                Path::checked_by_caller(remove_braces(instance.path.as_str(), &gone.name));
            instance.validate_path(validate_address)?;
            return Ok(unpin(track, device));
        }
        SurfaceEdit::RenameVariable { variable, name } => {
            // Whether a message on this track that reads `name` reads this variable.
            let names_it = |track: &Track, name: &str| {
                track
                    .resolve_path_variable(definitions, &Reference::variable(name))
                    .is_ok_and(|found| {
                        found.surface.id() == device && found.variable.key == variable
                    })
            };
            let read = track
                .device(device)
                .and_then(Device::surface)
                .and_then(|surface| surface.variable(&variable))
                .is_some_and(|held| names_it(track, &held.name));
            let instance = instance_mut(track, device);
            let index = variable_index(instance, &variable)?;
            let old = std::mem::replace(&mut instance.variables[index].name, name.clone());
            instance.path =
                Path::checked_by_caller(rename_braces(instance.path.as_str(), &old, &name));
            instance.validate_path(validate_address)?;
            if name != old && read && names_it(track, &name) {
                let read = Reference::variable(&old);
                return super::messages::rename_reads(track, &old, &name, &|held| {
                    (*held == read).then(|| Reference::variable(&name))
                });
            }
        }
        SurfaceEdit::SetVariableValues { variable, values } => {
            let instance = instance_mut(track, device);
            let index = variable_index(instance, &variable)?;
            let variable = &mut instance.variables[index];
            if variable.value.as_ref().is_some_and(|v| !values.contains(v)) {
                variable.value = None;
            }
            variable.values = values;
            instance.validate_path(validate_address)?;
            return Ok(unpin(track, device));
        }
        SurfaceEdit::SetFieldValue {
            entry,
            field,
            value,
        } => {
            let (fields, is_parameter) = definitions
                .get(id)
                .and_then(|d| d.entry_fields(&entry))
                .ok_or_else(|| err("parameter not found"))?;
            let f = fields
                .iter()
                .find(|f| f.key == field)
                .ok_or_else(|| err("argument not found"))?;
            let value = event_value(f, is_parameter, value)?;
            instance_mut(track, device)
                .values
                .set(&entry, &field, value);
        }
        SurfaceEdit::UseDefinition(new_id) => {
            if new_id == id {
                return Err(err("the Surface already uses that definition"));
            }
            let new = definitions
                .get(new_id)
                .ok_or_else(|| err("definition not found"))?
                .clone();
            let old = definitions.get(id).expect("resolved above").clone();
            let track = track.id;
            let mut report = EditReport::default();
            super::definition::conform_user(project, track, device, &old, &new, &mut report)?;
            owner(project, device).definition = new_id;
            return Ok(report);
        }
        SurfaceEdit::MakeUnique => {
            if project.users_of(id).len() < 2 {
                return Err(err("no other Surface uses this definition"));
            }
            let copy = DefinitionData::clone(project.definitions.get(id).expect("resolved above"));
            let copy = project.definitions.add(copy);
            owner(project, device).definition = copy;
        }
    }
    Ok(EditReport::default())
}

fn variable_index(instance: &SurfaceDevice, key: &VariableKey) -> Result<usize, ModelError> {
    instance
        .variables
        .iter()
        .position(|v| &v.key == key)
        .ok_or_else(|| err("path variable not found"))
}

/// Drop every pinned value on `track`'s hits of Surface `device` that no longer fits it, and
/// report how many hits lost one. Takes mutable access to a clip only where a value goes.
fn unpin(track: &mut Track, device: DeviceId) -> EditReport {
    let instance = track
        .device(device)
        .and_then(Device::surface)
        .expect("a Surface, checked by the caller")
        .clone();
    let misfit = |hit: &Event| {
        hit.definition.event().is_some_and(|r| r.device == device)
            && !instance.pins_fit(&hit.variables)
    };
    let mut report = EditReport::default();
    for slot in &mut track.slots {
        if !slot
            .clip
            .as_ref()
            .is_some_and(|c| c.events.iter().any(misfit))
        {
            continue;
        }
        let clip = slot.clip.as_mut().expect("checked above");
        for hit in clip.events.iter_mut().filter(|h| misfit(h)) {
            instance.conform_pins(&mut hit.variables);
            report.unpinned_hits += 1;
        }
    }
    report
}

/// The Surface that `device` is, found anywhere in the set, for writing its instance.
fn owner(project: &mut Project, device: DeviceId) -> &mut SurfaceDevice {
    let (track, _) = project
        .device_owner_mut(device)
        .expect("a Surface, checked by the caller");
    instance_mut(track, device)
}

/// The Surface that `device` is on `track`, for writing its instance. Copies the track if a
/// snapshot shares it.
fn instance_mut(track: &mut Track, device: DeviceId) -> &mut SurfaceDevice {
    track
        .device_mut(device)
        .and_then(Device::surface_mut)
        .expect("a Surface, checked by the caller")
}

/// The current value an event argument takes from `argument`, which a bang sends. Parameter
/// values go through `SetParameter`.
fn event_value(
    f: &FieldDef,
    is_parameter: bool,
    argument: OscArgument,
) -> Result<CurrentValue, ModelError> {
    if is_parameter {
        return Err(err("parameter values are set with SetParameter"));
    }
    require_type(f, &argument)?;
    match (f.control, argument) {
        (Control::Text, OscArgument::String(new)) => Ok(CurrentValue::Text(new)),
        (Control::Text, _) => Err(err("value must match the argument's wire type")),
        (control, argument) => {
            let number = match control {
                Control::Enum => f
                    .options
                    .iter()
                    .position(|o| o.value == argument)
                    .ok_or_else(|| err("value is not one of the options"))?
                    as f64,
                _ => super::definition::argument_number(&argument),
            };
            Ok(CurrentValue::Number(
                f.spec().check(number).map_err(ModelError)?,
            ))
        }
    }
}

fn require_type(f: &FieldDef, value: &OscArgument) -> Result<(), ModelError> {
    if FieldType::of(value) == f.value_type {
        Ok(())
    } else {
        Err(err("value must match the argument's wire type"))
    }
}
