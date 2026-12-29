//! An argument that sends a variable's value in place of one of its own (decided 2026-12-23), and
//! the one rule its edits keep: every Surface using a definition declares each variable the
//! definition names, with values the argument can send (`validate_argument_variables`). The link
//! is a name in the definition, which every Surface sharing it reads, so an edit that adds,
//! renames or needs one reaches each of those Surfaces in the same step.
//!
//! The argument's own control, range, options, default and Threshold stay stored, and each
//! Surface's value and each hit's with them, so taking the variable away brings all of them back.
use super::{EditReport, joint};
use crate::model::*;

/// What `DefinitionEdit::SetFieldVariable` gives an argument.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldVariable {
    /// Its own control again, with all it kept. The variable stays on each Surface.
    Off,
    /// The variable of this name. A sharing Surface without one gets a copy, starting at its own
    /// current value for the argument where the values hold it, else at the first.
    Named(String),
    /// A new variable on every sharing Surface, named after the argument and starting at that
    /// Surface's own current value for it.
    New,
}

impl FieldVariable {
    /// What choosing Variable for `argument` on the Surface `device` gives it: the Surface's
    /// variable of the argument's own name, where it has one and the argument can send the values
    /// of that name on every Surface sharing the definition, else a new one. So the choice itself
    /// is never refused for what another Surface holds; naming that variable is (`take_named`).
    pub fn for_argument(project: &Project, device: DeviceId, argument: &FieldDef) -> Self {
        let own = |device| project.surface_view(device).map(|view| view.instance);
        let (Some(name), Some(surface)) = (own_name(argument), own(device)) else {
            return Self::New;
        };
        let fits = |surface: &SurfaceDevice| {
            surface
                .variable_named(&name)
                .is_none_or(|v| v.values.fits(argument.value_type).is_ok())
        };
        let sharing = || project.users_of(surface.definition).into_iter();
        if surface.variable_named(&name).is_some()
            && sharing().all(|(_, device)| own(device).is_none_or(fits))
        {
            Self::Named(name)
        } else {
            Self::New
        }
    }
}

/// `argument`'s name in the characters a variable's name takes; None for an unnamed one.
fn own_name(argument: &FieldDef) -> Option<String> {
    let name = argument.name.trim();
    (!name.is_empty()).then(|| FieldKey::fresh(&[], name).0)
}

fn err(message: &str) -> ModelError {
    ModelError(message.into())
}

/// The entries of `definition` with an argument that takes the variable `name`, events first.
fn users<'a>(definition: &'a DefinitionData, name: &str) -> impl Iterator<Item = &'a EntryKey> {
    definition
        .entries()
        .filter(move |(_, fields)| fields.iter().any(|f| f.variable.as_deref() == Some(name)))
        .map(|(key, _)| key)
}

/// Whether an argument of `definition` takes the variable `name`.
pub(super) fn uses(definition: &DefinitionData, name: &str) -> bool {
    users(definition, name).next().is_some()
}

/// The refusal to delete the variable `name` while arguments of `definition` take it, naming the
/// first entries that do. None where none does.
pub(super) fn refuse_delete(definition: &DefinitionData, name: &str) -> Option<ModelError> {
    let users: Vec<&str> = users(definition, name)
        .filter_map(|key| definition.entry_name(key))
        .collect();
    let (list, them) = match &users[..] {
        [] => return None,
        [one] => ((*one).to_owned(), "it"),
        [one, two] => (format!("{one} and {two}"), "them"),
        [one, two, more @ ..] => (format!("{one}, {two} and {} more", more.len()), "them"),
    };
    Some(ModelError(format!(
        "{name} is used by {list}; choose another Control for {them} first"
    )))
}

/// `device` and its track by name, for a refusal about one of several Surfaces.
pub(super) fn place(project: &Project, device: DeviceId) -> String {
    project
        .device(device)
        .map_or_else(String::new, |(track, device)| {
            format!("Surface {:?} on track {:?}", device.name, track.name)
        })
}

pub(super) fn set(
    project: &mut Project,
    id: DefinitionId,
    entry: &EntryKey,
    field: &FieldKey,
    variable: FieldVariable,
) -> Result<EditReport, ModelError> {
    let argument = project
        .definitions
        .get(id)
        .ok_or_else(|| err("definition not found"))?
        .entry_fields(entry)
        .ok_or_else(|| err("parameter not found"))?
        .0
        .iter()
        .find(|f| f.key == *field)
        .ok_or_else(|| err("argument not found"))?
        .clone();
    let name = match variable {
        FieldVariable::Off => None,
        FieldVariable::Named(name) => {
            take_named(project, id, entry, &argument, &name)?;
            Some(name)
        }
        FieldVariable::New => Some(make(project, id, entry, &argument)?),
    };
    let definition = project.definitions.get_mut(id).expect("found above");
    let (fields, is_parameter) = definition.entry_fields_mut(entry).expect("found above");
    let was = fields.clone();
    let held = fields
        .iter_mut()
        .find(|f| f.key == *field)
        .expect("found above");
    held.variable = name;
    let mut report = EditReport::default();
    joint::end_broken(&was, fields, &mut report);
    if is_parameter {
        joint::play_colours(&was, fields);
    }
    FieldDef::validate_fields(fields, is_parameter)?;
    Ok(report)
}

/// Give every Surface using definition `id` the variable `name`, which one of them has, for
/// `argument` to take. Refused, naming the Surface, where one has it with values the argument
/// can't send.
fn take_named(
    project: &mut Project,
    id: DefinitionId,
    entry: &EntryKey,
    argument: &FieldDef,
    name: &str,
) -> Result<(), ModelError> {
    let users = project.users_of(id);
    let mut found = false;
    for (_, device) in &users {
        let surface = project.surface_view(*device).expect("a user");
        let Some(variable) = surface.instance.variable_named(name) else {
            continue;
        };
        found = true;
        variable.values.fits(argument.value_type).map_err(|why| {
            ModelError(format!(
                "{name} on {} holds {}: {}",
                place(project, *device),
                variable.values.text(),
                why.0
            ))
        })?;
    }
    if !found {
        return Err(ModelError(format!(
            "no Surface using this definition has a variable named {name}"
        )));
    }
    share(project, &users, name, Some((entry, argument)));
    Ok(())
}

/// A copy of the variable `name` for each of `users` that lacks it, from the first that has it:
/// the same name and values, and the same key where it is free. `own`, an entry and its argument,
/// starts each copy at that Surface's own current value for the argument; without it a copy
/// starts where the first Surface's stands.
fn share(
    project: &mut Project,
    users: &[(TrackId, DeviceId)],
    name: &str,
    own: Option<(&EntryKey, &FieldDef)>,
) {
    let held = |device: &DeviceId| {
        let surface = project.surface_view(*device)?;
        surface.instance.variable_named(name).cloned()
    };
    let Some(source) = users.iter().find_map(|(_, device)| held(device)) else {
        return;
    };
    for (_, device) in users {
        let surface = project.surface_view(*device).expect("a user");
        if surface.instance.variable_named(name).is_some() {
            continue;
        }
        let mut copy = source.clone();
        if surface.instance.variable(&source.key).is_some() {
            copy.key = VariableKey::fresh(&surface.instance.variables, name);
        }
        if let Some((entry, argument)) = own {
            let sent = argument_text(&surface.current_argument(entry, argument));
            let value = copy.values.value_of(&sent);
            copy.set_current(value.unwrap_or_else(|| copy.values.first()));
        }
        declare(project, *device, copy);
    }
}

/// Copy to each Surface using definition `id` every variable the definition names and it lacks,
/// from the first of them that has it: what a Surface needs that comes to use a definition whose
/// arguments take variables. One that no Surface has, and one that doesn't fit, validation refuses.
pub(super) fn share_missing(project: &mut Project, id: DefinitionId) {
    let Some(definition) = project.definitions.get(id) else {
        return;
    };
    let mut names: Vec<String> = Vec::new();
    for name in definition
        .entries()
        .flat_map(|(_, fields)| fields.iter().filter_map(|f| f.variable.as_ref()))
    {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    if names.is_empty() {
        return;
    }
    let users = project.users_of(id);
    for name in names {
        share(project, &users, &name, None);
    }
}

/// A new variable for `argument` on every Surface using definition `id`, under one name that is
/// free on all of them.
fn make(
    project: &mut Project,
    id: DefinitionId,
    entry: &EntryKey,
    argument: &FieldDef,
) -> Result<String, ModelError> {
    let users = project.users_of(id);
    let taken = |name: &str| {
        users.iter().any(|(_, device)| {
            let surface = project.surface_view(*device).expect("a user");
            surface.instance.variable_named(name).is_some()
        })
    };
    let base = own_name(argument).unwrap_or_else(|| "var".into());
    let name = std::iter::once(base.clone())
        .chain((2..).map(|n| format!("{base}-{n}")))
        .find(|name| !taken(name))
        .expect("a free name");
    let numbers = users.iter().map(|(_, device)| {
        let surface = project.surface_view(*device).expect("a user");
        surface.number(entry, argument)
    });
    let values = first_values(argument, numbers);
    values.fits(argument.value_type)?;
    for (_, device) in &users {
        let surface = project.surface_view(*device).expect("a user");
        let key = VariableKey::fresh(&surface.instance.variables, &name);
        let sent = argument_text(&surface.current_argument(entry, argument));
        // A value between or outside the whole numbers starts at the nearest one.
        let start = values.value_of(&sent).unwrap_or_else(|| {
            if matches!(argument.control, Control::Enum | Control::Text) {
                values.first()
            } else {
                values.quantise(surface.number(entry, argument))
            }
        });
        let mut variable = PathVariable::new(key, name.clone(), values.clone());
        variable.set_current(start);
        declare(project, *device, variable);
    }
    Ok(name)
}

/// The values a new variable for `argument` starts with: an Enum's option values, where they make
/// a set the argument can send; the argument's range, cut to whole numbers from 0 up; `0..127` for
/// a number with no range, further where a Surface's own number (`numbers`) is past it; else
/// `0..3`, as a variable added to the Target Path starts with.
fn first_values(argument: &FieldDef, numbers: impl Iterator<Item = f64>) -> VariableValues {
    let whole = |number: f64| number.clamp(0.0, f64::from(i32::MAX)) as u32;
    let values = match argument.control {
        Control::Enum => VariableValues::names(argument.options.iter().map(|o| {
            // A whole number reads as one, however the option writes it.
            argument_text(&o.value)
        })),
        Control::Text => VariableValues::range(0, 3),
        Control::NumberBox if argument.range.is_none() => {
            VariableValues::range(0, whole(numbers.fold(127.0, f64::max).ceil()))
        }
        _ => {
            let spec = argument.spec();
            let (first, last) = (spec.min.max(0.0).ceil(), spec.max.floor());
            if first > last {
                VariableValues::range(0, 3)
            } else {
                VariableValues::range(whole(first), whole(last))
            }
        }
    };
    if values.validate().is_ok() && values.fits(argument.value_type).is_ok() {
        values
    } else {
        VariableValues::range(0, 3)
    }
}

/// `argument` as a variable's value writes it.
fn argument_text(argument: &OscArgument) -> String {
    match argument {
        OscArgument::Int(value) => value.to_string(),
        OscArgument::Float(value) => value.to_string(),
        OscArgument::Bool(value) => value.to_string(),
        OscArgument::String(value) => value.clone(),
        OscArgument::Colour(value) => value.to_string(),
    }
}

fn declare(project: &mut Project, device: DeviceId, variable: PathVariable) {
    let mut surface = project.surface_view_mut(device).expect("a user");
    surface.instance_mut().variables.push(variable);
}
