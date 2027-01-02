//! Add controls: a track gets the controls that a script's `control` lines declare and it lacks.
//!
//! They go on the track's first Surface, or on a new one where it has none, with the kind, the range and the default
//! each line gives. Their Send Mode is Off: a control made for a script to read sends nothing of its own. One that
//! is there already stays as it is, whatever the line says of it (decided 2027-01-01).
use super::{EditReport, definition, devices};
use crate::model::*;
use crate::script::{ControlLine, Kind};

/// The lines that name a parameter which no Surface of `track` has, each name once, in the order typed.
pub fn missing_controls<'l>(
    track: &Track,
    definitions: &Definitions,
    lines: &'l [ControlLine],
) -> Vec<&'l ControlLine> {
    let mut missing: Vec<&ControlLine> = vec![];
    for line in lines {
        let key = EntryKey(line.name.to_string());
        let mut surfaces = track.surfaces(definitions);
        let there =
            surfaces.any(|surface| surface.parameter(&ParameterKey(key.0.clone())).is_some());
        if !there && missing.iter().all(|other| other.name != line.name) {
            missing.push(line);
        }
    }
    missing
}

pub(super) fn add(
    project: &mut Project,
    track: TrackId,
    lines: &[ControlLine],
) -> Result<EditReport, ModelError> {
    let refused = |said: String| Err(ModelError(said));
    let Some(on) = project.track(track) else {
        return refused("track not found".into());
    };
    let wanted = missing_controls(on, &project.definitions, lines);
    if wanted.is_empty() {
        return refused("the track has every control the script declares".into());
    }
    if on.surfaces(&project.definitions).next().is_none() {
        devices::add(project, track, NewDevice::Surface, None)?;
    }
    let on = project.track(track).expect("found above");
    let surface = on.surfaces(&project.definitions).next();
    let surface = surface.ok_or_else(|| ModelError("the track takes no Surface".into()))?;
    let id = surface.instance.definition;
    for line in &wanted {
        let name = &line.name;
        if [DEVICE_ON, TARGET_PATH].contains(&&**name) {
            return refused(format!(
                "every device has a {name}: give the control another name"
            ));
        }
        if surface.event(&EntryKey(name.to_string())).is_some() {
            let device = &surface.device.name;
            return refused(format!(
                "{name} is an event on {device}: give it or the control another name"
            ));
        }
    }
    let made: Vec<_> = wanted.into_iter().map(parameter).collect();
    let keys: Vec<_> = made.iter().map(|made| made.key.clone()).collect();
    let definition = project.definitions.get_mut(id).expect("a Surface's own");
    definition.parameters.extend(made);
    let definition = definition.clone();
    for (track, device) in project.users_of(id) {
        let (track, definitions) = project
            .track_and_definitions_mut(track)
            .expect("a user of the definition");
        let values = &mut definition::instance_mut(track, definitions, device).values;
        for key in &keys {
            values.conform_entry(&definition, key);
        }
    }
    Ok(EditReport::default())
}

/// The parameter a line declares, named by its key, at the address `/key`.
fn parameter(line: &ControlLine) -> ParameterDef {
    ParameterDef {
        key: EntryKey(line.name.to_string()),
        name: line.name.to_string(),
        path: OscAddress::Relative(format!("/{}", line.name)),
        description: String::new(),
        fields: fields(line),
        send_mode: SendMode::Off,
        source: None,
    }
}

fn fields(line: &ControlLine) -> Vec<FieldDef> {
    let field = |key: &str, value_type, part: Option<&str>| {
        let mut field = FieldDef::new(FieldKey(key.into()), value_type, true);
        if let Some(default) = line.default(part) {
            field.default = default;
        }
        field
    };
    let number = |key: &str, whole: bool, range: (f64, f64), part| {
        let value_type = if whole {
            FieldType::Int
        } else {
            FieldType::Float
        };
        FieldDef {
            range: Some([range.0, range.1]),
            ..field(key, value_type, part)
        }
    };
    match &line.kind {
        Kind::Number { range, whole, .. } => vec![number("f1", *whole, *range, None)],
        Kind::Switch { .. } => vec![field("f1", FieldType::Bool, None)],
        Kind::List { options } => {
            let value_type = match options.first() {
                Some(OscArgument::Int(_)) => FieldType::Int,
                Some(OscArgument::Float(_)) => FieldType::Float,
                _ => FieldType::String,
            };
            let range = spanned(options);
            let options = options.iter().map(|value| EnumOption {
                label: shown(value),
                value: value.clone(),
            });
            vec![FieldDef {
                control: Control::Enum,
                range,
                options: options.collect(),
                ..field("f1", value_type, None)
            }]
        }
        Kind::Pad { range, whole, .. } => {
            let [mut x, y] = ["x", "y"].map(|key| FieldDef {
                name: key.into(),
                ..number(key, *whole, *range, Some(key))
            });
            x.joint = Some(JointControl::new(JointKind::Xy, 2));
            vec![x, y]
        }
    }
}

/// The range a list of numbers keeps beside its options: as far as they reach. None for a list of words.
fn spanned(options: &[OscArgument]) -> Option<[f64; 2]> {
    let numbers = options.iter().filter_map(|option| match option {
        OscArgument::Int(number) => Some(f64::from(*number)),
        OscArgument::Float(number) => Some(f64::from(*number)),
        _ => None,
    });
    let (low, high) = numbers.fold((f64::MAX, f64::MIN), |(low, high), number| {
        (low.min(number), high.max(number))
    });
    (low <= high).then_some([low, if high > low { high } else { low + 1.0 }])
}

/// An option as its list shows it: as it was typed.
fn shown(value: &OscArgument) -> String {
    match value {
        OscArgument::String(text) => text.to_string(),
        OscArgument::Int(number) => number.to_string(),
        OscArgument::Float(number) => number.to_string(),
        other => format!("{other:?}"),
    }
}

#[cfg(test)]
mod tests;
