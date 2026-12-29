//! Changes to a Particles device's settings, as pure functions of the stored settings: the face
//! builds one `SetParticles` from the result, and the model's validation has the last word (a
//! rejected change shows its message in the status bar and leaves the device as it was).
//!
//! The template arguments reuse the Surface's argument model (a type, then a value) and its text
//! parsing (`surface_face::argument`), so a constant reads and refuses what a Surface's default
//! does.
use crate::drafts::ParticlesField;
use qtable_engine::model::{
    FieldType, MAX_ID_OFFSET, MessageTemplate, OscAddress, OscArgument, ParticleBounds,
    ParticleForm, ParticleOutput, ParticlesSettings, PointField, RangeEnd, TemplateArgument,
    slide_range,
};

/// What an argument takes its value from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    /// One of the point's fields, sent in its natural type until retyped.
    Point(PointField),
    /// A constant of its own declared type.
    Constant,
}

impl Source {
    /// The choices the editor offers, in order: the point's fields, then a constant.
    pub(crate) fn all() -> Vec<Source> {
        PointField::ALL
            .into_iter()
            .map(Source::Point)
            .chain([Source::Constant])
            .collect()
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Point(field) => field.name(),
            Self::Constant => "Constant",
        }
    }

    pub(crate) fn of(argument: &TemplateArgument) -> Self {
        match argument {
            TemplateArgument::Point { field, .. } => Self::Point(*field),
            TemplateArgument::Constant(_) => Self::Constant,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Change {
    Form(ParticleForm),
    /// Start or End on or off; the Update message is always on.
    On(ParticleOutput, bool),
    /// The template's address, relative to the track's path or absolute.
    ToggleAbsolute(ParticleOutput),
    Source(ParticleOutput, usize, Source),
    Type(ParticleOutput, usize, FieldType),
    /// A Bool constant's value.
    Bool(ParticleOutput, usize, bool),
    Add(ParticleOutput),
    Remove(ParticleOutput, usize),
}

fn template_mut(
    settings: &mut ParticlesSettings,
    output: ParticleOutput,
) -> Option<&mut MessageTemplate> {
    match output {
        ParticleOutput::Update => Some(&mut settings.update),
        ParticleOutput::Start => settings.start.as_mut(),
        ParticleOutput::End => settings.end.as_mut(),
    }
}

fn argument_mut(
    settings: &mut ParticlesSettings,
    output: ParticleOutput,
    index: usize,
) -> Result<&mut TemplateArgument, String> {
    template_mut(settings, output)
        .and_then(|template| template.arguments.get_mut(index))
        .ok_or_else(|| "That argument is no longer there".to_owned())
}

/// What a template starts as when it is switched on: the Update message's address with a suffix,
/// carrying the point's id (and, for Start, where it is and how big).
fn starting_template(settings: &ParticlesSettings, output: ParticleOutput) -> MessageTemplate {
    let suffix = match output {
        ParticleOutput::Start => "/start",
        _ => "/end",
    };
    let address = match &settings.update.address {
        OscAddress::Relative(text) => OscAddress::Relative(format!("{text}{suffix}")),
        OscAddress::Absolute(text) => OscAddress::Absolute(format!("{text}{suffix}")),
    };
    let fields: &[PointField] = if output == ParticleOutput::Start {
        &[
            PointField::Id,
            PointField::X,
            PointField::Y,
            PointField::Size,
        ]
    } else {
        &[PointField::Id]
    };
    MessageTemplate {
        address,
        arguments: fields
            .iter()
            .map(|field| TemplateArgument::point(*field))
            .collect(),
    }
}

/// A constant of `to` as close to `from` as the types allow.
fn converted(from: &OscArgument, to: FieldType) -> OscArgument {
    let number = match from {
        OscArgument::Int(v) => Some(f64::from(*v)),
        OscArgument::Float(v) => Some(f64::from(*v)),
        OscArgument::Bool(v) => Some(f64::from(u8::from(*v))),
        OscArgument::String(text) => text.trim().parse::<f64>().ok(),
        OscArgument::Colour(_) => None,
    };
    match to {
        FieldType::Int => OscArgument::Int(number.map_or(0, |n| n.round() as i32)),
        FieldType::Float => OscArgument::Float(number.map_or(0.0, |n| n as f32)),
        FieldType::Bool => OscArgument::Bool(number.is_some_and(|n| n != 0.0)),
        FieldType::String => OscArgument::String(crate::control::argument_text(from)),
        FieldType::Colour => from.clone().convert(to),
    }
}

pub(crate) fn apply(settings: &mut ParticlesSettings, change: &Change) -> Result<(), String> {
    match change {
        Change::Form(form) => settings.form = *form,
        Change::On(ParticleOutput::Update, _) => {
            return Err("The Update message is always on".into());
        }
        Change::On(output, on) => {
            let template = on.then(|| starting_template(settings, *output));
            match output {
                ParticleOutput::Start => settings.start = template,
                _ => settings.end = template,
            }
        }
        Change::ToggleAbsolute(output) => {
            let template =
                template_mut(settings, *output).ok_or_else(|| "That message is off".to_owned())?;
            template.address = match &template.address {
                OscAddress::Relative(text) => OscAddress::Absolute(text.clone()),
                OscAddress::Absolute(text) => OscAddress::Relative(text.clone()),
            };
        }
        Change::Source(output, index, source) => {
            let argument = argument_mut(settings, *output, *index)?;
            *argument = match source {
                Source::Point(field) => TemplateArgument::point(*field),
                Source::Constant => {
                    let value_type = argument.value_type();
                    TemplateArgument::Constant(converted(&OscArgument::Int(0), value_type))
                }
            };
        }
        Change::Type(output, index, value_type) => {
            let argument = argument_mut(settings, *output, *index)?;
            match argument {
                TemplateArgument::Point {
                    value_type: current,
                    ..
                } => *current = *value_type,
                TemplateArgument::Constant(constant) => {
                    *constant = converted(constant, *value_type);
                }
            }
        }
        Change::Bool(output, index, value) => {
            *argument_mut(settings, *output, *index)? =
                TemplateArgument::Constant(OscArgument::Bool(*value));
        }
        Change::Add(output) => {
            let template =
                template_mut(settings, *output).ok_or_else(|| "That message is off".to_owned())?;
            let used: Vec<PointField> = template
                .arguments
                .iter()
                .filter_map(|argument| match argument {
                    TemplateArgument::Point { field, .. } => Some(*field),
                    TemplateArgument::Constant(_) => None,
                })
                .collect();
            let field = PointField::ALL
                .into_iter()
                .find(|field| !used.contains(field))
                .unwrap_or(PointField::Id);
            template.arguments.push(TemplateArgument::point(field));
        }
        Change::Remove(output, index) => {
            let template =
                template_mut(settings, *output).ok_or_else(|| "That message is off".to_owned())?;
            if *index >= template.arguments.len() {
                return Err("That argument is no longer there".into());
            }
            template.arguments.remove(*index);
        }
    }
    Ok(())
}

/// "X Max moved to 11" when typing a bound slid the other end of its axis, as the status bar says
/// it; None for any other field, or when nothing moved.
pub(crate) fn slid_notice(
    field: ParticlesField,
    before: &ParticleBounds,
    after: &ParticleBounds,
) -> Option<String> {
    let (name, was, now) = match field {
        ParticlesField::XMin => ("X Max", before.x_max, after.x_max),
        ParticlesField::XMax => ("X Min", before.x_min, after.x_min),
        ParticlesField::YMin => ("Y Max", before.y_max, after.y_max),
        ParticlesField::YMax => ("Y Min", before.y_min, after.y_min),
        _ => return None,
    };
    (was != now).then(|| {
        format!(
            "{name} moved to {}",
            qtable_engine::model::format_float(now, None)
        )
    })
}

/// The name a number box of the Particles editor goes by in a refusal ("X Min", "Seed", or the
/// parameter's name), or None for a field that takes text (the units, an address, a String or Bool
/// constant).
pub(crate) fn number_box_name(
    settings: &ParticlesSettings,
    field: ParticlesField,
) -> Option<String> {
    Some(match field {
        ParticlesField::Parameter(parameter) => parameter.spec(&settings.bounds).name.into_owned(),
        ParticlesField::Seed => "Seed".into(),
        ParticlesField::IdOffset => "Id offset".into(),
        ParticlesField::XMin => "X Min".into(),
        ParticlesField::XMax => "X Max".into(),
        ParticlesField::YMin => "Y Min".into(),
        ParticlesField::YMax => "Y Max".into(),
        ParticlesField::Constant(output, index) => {
            let template = match output {
                ParticleOutput::Update => Some(&settings.update),
                ParticleOutput::Start => settings.start.as_ref(),
                ParticleOutput::End => settings.end.as_ref(),
            }?;
            match template.arguments.get(index)? {
                TemplateArgument::Constant(OscArgument::Int(_) | OscArgument::Float(_)) => {
                    "Constant".into()
                }
                _ => return None,
            }
        }
        ParticlesField::Units | ParticlesField::Address(_) => return None,
    })
}

/// A text field's landed draft: the Surface's number and argument parsing, then the field.
pub(crate) fn apply_text(
    settings: &mut ParticlesSettings,
    field: ParticlesField,
    text: &str,
) -> Result<(), String> {
    let number = || super::super::surface_face::number(text);
    match field {
        ParticlesField::Parameter(_) => {}
        ParticlesField::Seed => {
            // A fraction rounds, as it does in any whole-number box.
            settings.seed = text
                .trim()
                .parse::<u64>()
                .ok()
                .or_else(|| number().ok().map(f64::round).map(|n| n.max(0.0) as u64))
                .ok_or_else(|| "The seed is a whole number from 0".to_owned())?;
        }
        ParticlesField::IdOffset => {
            settings.id_offset = number()
                .map(|n| n.round().clamp(0.0, f64::from(MAX_ID_OFFSET)) as i32)
                .map_err(|_| "The id offset is a whole number".to_owned())?;
        }
        // A typed bound lands, and the other one on its axis slides out of its way.
        ParticlesField::XMin | ParticlesField::XMax => {
            let end = if field == ParticlesField::XMin {
                RangeEnd::Min
            } else {
                RangeEnd::Max
            };
            let bounds = &mut settings.bounds;
            [bounds.x_min, bounds.x_max] =
                slide_range([bounds.x_min, bounds.x_max], end, number()?);
        }
        ParticlesField::YMin | ParticlesField::YMax => {
            let end = if field == ParticlesField::YMin {
                RangeEnd::Min
            } else {
                RangeEnd::Max
            };
            let bounds = &mut settings.bounds;
            [bounds.y_min, bounds.y_max] =
                slide_range([bounds.y_min, bounds.y_max], end, number()?);
        }
        ParticlesField::Units => settings.units = text.trim().to_owned(),
        ParticlesField::Address(output) => {
            let template =
                template_mut(settings, output).ok_or_else(|| "That message is off".to_owned())?;
            template.address = match &template.address {
                OscAddress::Relative(_) => OscAddress::Relative(text.to_owned()),
                OscAddress::Absolute(_) => OscAddress::Absolute(text.to_owned()),
            };
        }
        ParticlesField::Constant(output, index) => {
            let argument = argument_mut(settings, output, index)?;
            let TemplateArgument::Constant(current) = argument else {
                return Err("That argument is not a constant".into());
            };
            *current = super::super::surface_face::argument(FieldType::of(current), text)?;
        }
    }
    Ok(())
}
