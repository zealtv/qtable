//! The text a message uses to read a Surface argument, `{target.opacity}` or `{target.pos.y}`
//! (decided 2026-12-20): what the Argument menu's Copy Reference puts on the clipboard and what a
//! Surface parameter's Info View shows. A parameter of one argument is named by its key alone; one
//! of several adds the argument's key. A variable, on its VARIABLES cell, is named by its shown
//! name: `{var.box}` (decided 2026-12-22). Where two Surfaces on the track have the key, the text
//! names this one: `{surface("Layer B").opacity}`.
use qtable_engine::model::{
    DeviceRef, EntryKey, FieldRef, Project, Reference, ReferenceError, TARGET_PATH, TrackId,
    VariableKey,
};

/// A Surface argument's reference: its text in braces, and whether that text reads this very
/// argument on its track (the resolver's refusal where it doesn't, as when two Surfaces on the
/// track have a parameter of that key, or a variable of that name).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Copyable {
    pub(crate) text: String,
    pub(crate) reads: Result<(), String>,
}

/// The reference for `field`, or None where it is neither a Surface parameter's argument nor a path
/// variable (a Probe's) or no longer exists.
pub(crate) fn of(project: &Project, field: &FieldRef) -> Option<Copyable> {
    let DeviceRef::Chain(device) = field.parameter.device;
    let track = project.track(field.parameter.track)?;
    let surface = track.device(device)?.surface_view(&project.definitions)?;
    let copyable = |reference: &Reference, reads: Result<bool, String>| Copyable {
        text: format!("{{{}}}", reference.text()),
        reads: match reads {
            Ok(true) => Ok(()),
            Ok(false) => Err("another Surface on this track answers to it".to_owned()),
            Err(why) => Err(why),
        },
    };
    if field.parameter.key.0 == TARGET_PATH {
        let variable = surface.variable(&VariableKey(field.field.0.clone()))?;
        let reference = Reference::variable(&variable.name);
        let reads = track
            .resolve_path_variable(&project.definitions, &reference)
            .map(|found| found.surface.id() == device && found.variable.key == variable.key)
            .map_err(|error| error.to_string());
        return Some(copyable(&reference, reads));
    }
    let parameter = surface
        .parameters()
        .iter()
        .find(|p| p.key.0 == field.parameter.key.0)?;
    parameter.fields.iter().find(|f| f.key == field.field)?;
    // In the current word (decided 2026-12-21), whatever word the set's other messages use.
    let reference = Reference::new(
        EntryKey(parameter.key.0.clone()),
        (parameter.fields.len() > 1).then(|| field.field.clone()),
    );
    // Named where the key alone could mean another Surface's, if its name tells it apart.
    let reference = match track.resolve_reference(&project.definitions, &reference) {
        Err(ReferenceError::Several { .. }) => track
            .surface_name(&project.definitions, device)
            .map_or(reference.clone(), |name| reference.on_surface(name)),
        _ => reference,
    };
    let reads = track
        .resolve_reference(&project.definitions, &reference)
        .map(|resolved| {
            resolved.parameter_ref(track.id) == field.parameter && resolved.field.key == field.field
        })
        .map_err(|error| error.to_string());
    Some(copyable(&reference, reads))
}

/// The reference of each argument with a control of its own, of the Surface parameter `key` on
/// `device`, in order. One that takes a variable is read as the variable is.
pub(crate) fn of_parameter(
    project: &Project,
    track: TrackId,
    device: qtable_engine::model::DeviceId,
    key: &str,
) -> Vec<Copyable> {
    let parameter = qtable_engine::model::ParameterRef {
        track,
        device: DeviceRef::Chain(device),
        key: qtable_engine::model::ParameterKey(key.to_owned()),
    };
    let fields = project
        .track(track)
        .and_then(|t| t.device(device))
        .and_then(|d| d.surface_view(&project.definitions))
        .and_then(|target| {
            target
                .parameters()
                .iter()
                .find(|p| p.key.0 == key)
                .map(|p| {
                    let own = p.fields.iter().filter(|f| f.has_control());
                    own.map(|f| f.key.clone()).collect::<Vec<_>>()
                })
        })
        .unwrap_or_default();
    fields
        .into_iter()
        .filter_map(|field| {
            of(
                project,
                &FieldRef {
                    parameter: parameter.clone(),
                    field,
                },
            )
        })
        .collect()
}

/// The Info View's line for a Surface parameter, one of its arguments or a variable: "In a
/// message: {target.opacity}", or why a message can't read it.
pub(crate) fn info_line(references: &[Copyable]) -> Option<String> {
    let first = references.first()?;
    if let Err(why) = &first.reads {
        return Some(format!(
            "In a message: {} reads nothing here: {why}",
            first.text
        ));
    }
    let texts: Vec<&str> = references
        .iter()
        .filter(|r| r.reads.is_ok())
        .map(|r| r.text.as_str())
        .collect();
    Some(format!("In a message: {}", texts.join(", ")))
}

#[cfg(test)]
mod tests;
