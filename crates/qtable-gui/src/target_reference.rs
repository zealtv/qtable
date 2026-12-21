//! The text a message uses to read a Target argument, `{target.opacity}` or `{target.pos.y}`
//! (decided 2026-12-20): what the Argument menu's Copy Reference puts on the clipboard and what a
//! Target parameter's Info View shows. A parameter of one argument is named by its key alone; one
//! of several adds the argument's key.
use qtable_engine::model::{
    DeviceRef, EntryKey, FieldRef, Project, Reference, TARGET_PATH, TrackId,
};

/// A Target argument's reference: its text in braces, and whether that text reads this very
/// argument on its track (the resolver's refusal where it doesn't, as when two Targets on the
/// track have a parameter of that key).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Copyable {
    pub(crate) text: String,
    pub(crate) reads: Result<(), String>,
}

/// The reference for `field`, or None where it isn't a Target parameter's argument (a Probe's, a
/// path variable's) or no longer exists.
pub(crate) fn of(project: &Project, field: &FieldRef) -> Option<Copyable> {
    let DeviceRef::Chain(device) = field.parameter.device;
    if field.parameter.key.0 == TARGET_PATH {
        return None;
    }
    let track = project.track(field.parameter.track)?;
    let target = track.device(device)?.target_view(&project.definitions)?;
    let parameter = target
        .parameters()
        .iter()
        .find(|p| p.key.0 == field.parameter.key.0)?;
    parameter.fields.iter().find(|f| f.key == field.field)?;
    let reference = Reference {
        parameter: EntryKey(parameter.key.0.clone()),
        field: (parameter.fields.len() > 1).then(|| field.field.clone()),
    };
    let reads = match track.resolve_reference(&project.definitions, &reference) {
        Ok(resolved)
            if resolved.parameter_ref(track.id) == field.parameter
                && resolved.field.key == field.field =>
        {
            Ok(())
        }
        Ok(_) => Err("another Target on this track answers to it".to_owned()),
        Err(error) => Err(error.to_string()),
    };
    Some(Copyable {
        text: format!("{{{}}}", reference.text()),
        reads,
    })
}

/// Each argument's reference of the Target parameter `key` on `device`, in order.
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
        .and_then(|d| d.target_view(&project.definitions))
        .and_then(|target| {
            target
                .parameters()
                .iter()
                .find(|p| p.key.0 == key)
                .map(|p| p.fields.iter().map(|f| f.key.clone()).collect::<Vec<_>>())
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

/// The Info View's line for a Target parameter or one of its arguments: "In a message:
/// {target.opacity}", or why a message can't read it.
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
