//! Instance edits: what one Surface holds for itself, on its own track. Its Target Path, its path
//! variables, an event's current value and which definition it uses are the instance's;
//! everything about the entries is the definition's (`DefinitionEdit`), shared by every Surface
//! that uses it.
use super::{EditReport, argument_variable};
use crate::model::*;

#[derive(Clone, Debug, PartialEq)]
pub enum SurfaceEdit {
    /// Set the Target Path. Its braces must each name a path variable this Surface declares.
    SetPath(String),
    /// Whether this Surface sends its values by itself, as Play makes it. The switch belongs to the
    /// Surface, not to its definition, and turning it sends nothing.
    SetSendAtPlay(bool),
    /// Declare a path variable named `name` (its key made from the name) and append `/{name}` to
    /// the Target Path, so it works at once.
    AddVariable {
        name: String,
        values: VariableValues,
    },
    /// Remove a path variable and its braces from the Target Path. Hits that pinned it follow
    /// the Surface again; the report counts them (`unpinned_hits`). Refused while an argument
    /// takes it.
    RemoveVariable(VariableKey),
    /// Take a path variable's braces out of the Target Path and keep the variable, for the arguments and
    /// messages that take it. Hits keep the values they pin. Typing `{name}` in the path puts it back.
    TakeVariableOutOfPath(VariableKey),
    /// Rename a path variable, rewriting its braces in the Target Path and each message on the
    /// track that reads it by name (`{var.box}`; decided 2026-12-22), which the report counts
    /// (`renamed_messages`). Hits refer to its key, so they keep their values. A message whose
    /// reference doesn't name this variable alone, before or after, stays as typed: where another
    /// Surface on the track already has the new name, the messages dangle and are counted as such.
    /// One that arguments take is renamed in the definition and on every Surface sharing it
    /// (`shared_definition_users`).
    RenameVariable { variable: VariableKey, name: String },
    /// Give a path variable another set of values. Hits that pinned a value outside it follow the
    /// Surface again (counted in `unpinned_hits`), and a control value outside it goes back to the
    /// first. Refused where an argument that takes the variable couldn't send them.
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
    /// come to share one definition: deliberately (decided 2026-12-06). A variable the
    /// definition's arguments take and this Surface lacks is copied from the first Surface using it. A definition left with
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
        SurfaceEdit::SetSendAtPlay(on) => instance_mut(track, device).send_at_play = on,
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
            let used = definitions.get(id).expect("resolved above");
            if let Some(refusal) =
                argument_variable::refuse_delete(used, &instance.variables[index].name)
            {
                return Err(refusal);
            }
            let gone = instance.variables.remove(index);
            instance.path =
                Path::checked_by_caller(remove_braces(instance.path.as_str(), &gone.name));
            instance.validate_path(validate_address)?;
            return Ok(unpin(track, device));
        }
        SurfaceEdit::TakeVariableOutOfPath(key) => {
            let instance = instance_mut(track, device);
            let index = variable_index(instance, &key)?;
            let name = &instance.variables[index].name;
            let path = remove_braces(instance.path.as_str(), name);
            instance.path = Path::checked_by_caller(path);
            instance.validate_path(validate_address)?;
        }
        SurfaceEdit::RenameVariable { variable, name } => {
            return rename_variable(project, id, device, &variable, &name);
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
            argument_variable::share_missing(project, new_id);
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

/// Rename `variable` of the Surface `device`, which uses definition `id`: its braces, and each
/// message on its track that reads it. Where arguments of the definition take it, the same name
/// changes in the definition and on every Surface sharing it, since the name is the link.
fn rename_variable(
    project: &mut Project,
    id: DefinitionId,
    device: DeviceId,
    variable: &VariableKey,
    name: &str,
) -> Result<EditReport, ModelError> {
    let (track, _) = project.device(device).expect("resolved by the caller");
    let track = track.id;
    let old = project
        .surface_view(device)
        .and_then(|surface| surface.variable(variable))
        .ok_or_else(|| err("variable not found"))?
        .name
        .clone();
    let linked = argument_variable::uses(project.definitions.get(id).expect("in use"), &old);
    let users: Vec<(TrackId, DeviceId, VariableKey)> = if linked {
        let held = |device| {
            let surface = project.surface_view(device)?;
            surface.instance.variable_named(&old)
        };
        project
            .users_of(id)
            .into_iter()
            .filter_map(|(track, device)| Some((track, device, held(device)?.key.clone())))
            .collect()
    } else {
        vec![(track, device, variable.clone())]
    };
    // Whether a message on the Surface's track that reads `name` reads this variable.
    let names_it =
        |project: &Project, (track, device, key): &(TrackId, DeviceId, VariableKey), name: &str| {
            project.track(*track).is_some_and(|track| {
                track
                    .resolve_path_variable(&project.definitions, &Reference::variable(name))
                    .is_ok_and(|found| found.surface.id() == *device && found.variable.key == *key)
            })
        };
    let read: Vec<bool> = users.iter().map(|u| names_it(project, u, &old)).collect();
    for (_, sharing, key) in &users {
        let surface = project.surface_view(*sharing).expect("a user").instance;
        if *sharing != device && name != old && surface.variable_named(name).is_some() {
            return Err(ModelError(format!(
                "{} already has a variable named {name}",
                argument_variable::place(project, *sharing)
            )));
        }
        let instance = owner(project, *sharing);
        let index = variable_index(instance, key)?;
        instance.variables[index].name = name.to_owned();
        instance.path = Path::checked_by_caller(rename_braces(instance.path.as_str(), &old, name));
        instance.validate_path(validate_address)?;
    }
    let mut report = EditReport::default();
    if name == old {
        return Ok(report);
    }
    if linked {
        let definition = project.definitions.get_mut(id).expect("in use");
        definition.rename_variable(&old, name);
    }
    for (user, read) in users.iter().zip(read) {
        if !read || !names_it(project, user, name) {
            continue;
        }
        let reference = Reference::variable(&old);
        let track = project.track_mut(user.0).expect("a user's track");
        report.absorb(super::messages::rename_reads(track, &old, name, &|held| {
            (*held == reference).then(|| Reference::variable(name))
        })?);
    }
    Ok(report)
}

fn variable_index(instance: &SurfaceDevice, key: &VariableKey) -> Result<usize, ModelError> {
    instance
        .variables
        .iter()
        .position(|v| &v.key == key)
        .ok_or_else(|| err("variable not found"))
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
pub(super) fn event_value(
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
