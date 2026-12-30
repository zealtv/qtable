//! A change to one argument: its definition, and the current value a Surface holds for it.
use super::err;
use super::fields::FieldSet;
use crate::model::*;

/// An argument's Default as the status bar writes it.
pub(in crate::edit) fn default_text(field: &FieldDef) -> String {
    match &field.default {
        OscArgument::Float(v) => format_float(*v, None),
        other => argument_number(other).to_string(),
    }
}

/// Change one argument's definition, and the current value a Surface holds for it (`value`, or
/// `text` for a Text argument) as the change requires; returns that value.
pub(super) fn set_field(
    f: &mut FieldDef,
    mut value: Option<f64>,
    text: Option<String>,
    set: &FieldSet,
    is_parameter: bool,
) -> Result<(Option<f64>, Option<String>), ModelError> {
    match set.clone() {
        FieldSet::Name(name) => f.name = name,
        FieldSet::Type(value_type) => retype(f, &mut value, value_type, is_parameter)?,
        FieldSet::Control(control) => {
            let held = current_argument(f, value);
            let current = if f.control == Control::Enum {
                held.as_ref().map(argument_number)
            } else {
                value
            };
            if control == Control::Enum && f.value_type == FieldType::Bool {
                return Err(err("control is not allowed for this field type and range"));
            }
            f.variable = None;
            // A Control chosen by hand ends any wait to bring a forced one back.
            f.set_aside.control = None;
            let was_continuous = !matches!(
                f.control,
                Control::Toggle | Control::Enum | Control::Text | Control::Colour
            );
            let leaves_enum = f.control == Control::Enum && control != Control::Enum;
            if leaves_enum {
                f.set_aside.options = f.options.clone();
            }
            if was_continuous && matches!(control, Control::Toggle | Control::Enum) {
                f.set_aside.default = Some(f.default.clone());
            }
            f.control = control;
            if matches!(control, Control::Slider | Control::Dial) && f.range.is_none() {
                // A Slider or Dial needs a range: switch one on.
                f.range = Some(f.first_range());
            }
            if control == Control::Enum && f.options.is_empty() {
                seed_options(f);
                value = value.map(|_| 0.0);
            }
            if control == Control::Colour {
                // Text that wrote a colour keeps it.
                let colour = |argument: OscArgument| argument.convert(FieldType::Colour);
                value = held.map(|held| argument_number(&colour(held)));
                f.options.clear();
                f.default = f.argument_at(argument_number(&colour(f.default.clone())));
            } else if control != Control::Enum {
                f.options.clear();
                if control == Control::Toggle {
                    f.default = toggle_default(f.value_type, argument_number(&f.default) >= 0.5);
                    value = current.map(|v| f64::from(v >= 0.5));
                } else if f.value_type != FieldType::String {
                    // A continuous control takes back the Default it had before a Toggle or Enum.
                    if let Some(kept) = f.set_aside.default.take()
                        && FieldType::of(&kept) == f.value_type
                        && !was_continuous
                    {
                        f.default = kept;
                    }
                    let spec = f.spec();
                    f.default = numeric_default(
                        f.value_type,
                        argument_number(&f.default).clamp(spec.min, spec.max),
                    );
                    value = current
                        .map(|v| spec.check(v.clamp(spec.min, spec.max)))
                        .transpose()
                        .map_err(ModelError)?;
                }
            }
        }
        FieldSet::Range(range) => {
            if range.is_none()
                && let Some(old) = f.range
            {
                // Range off keeps the pair, so the switch brings it back.
                f.set_aside.range = Some(old);
            }
            f.set_aside.range_was_on = false;
            f.range = range;
            if range.is_none() && matches!(f.control, Control::Slider | Control::Dial) {
                // Without a range there is nothing for the bar or knob to span.
                f.control = Control::NumberBox;
            }
            if let Some([min, max]) = range {
                if !min.is_finite() || !max.is_finite() || min >= max {
                    return Err(err("argument range must be finite with min less than max"));
                }
                if !matches!(f.control, Control::Enum | Control::Toggle) {
                    let clamp = |v: f64| v.clamp(min, max);
                    f.default = numeric_default(f.value_type, clamp(f.default_value()));
                    value = value.map(clamp);
                }
            }
        }
        FieldSet::Options(options) => {
            let current = current_argument(f, value);
            let previous = f.default.clone();
            f.options = options;
            if !f.options.iter().any(|o| o.value == previous)
                && let Some(o) = f.options.first()
            {
                f.default = o.value.clone();
            }
            value = current.map(|current| {
                f.options
                    .iter()
                    .position(|o| o.value == current)
                    .map(|i| i as f64)
                    .unwrap_or_else(|| f.default_value())
            });
        }
        FieldSet::Default(default) => {
            f.default = default;
            // A Default typed outside the range moves the nearer bound out to include it, so
            // the Default lands and the range stays legal. Toggles and Enums show no range.
            if let Some([min, max]) = f.range
                && !matches!(f.control, Control::Enum | Control::Toggle | Control::Text)
                && matches!(f.value_type, FieldType::Int | FieldType::Float)
            {
                let typed = argument_number(&f.default);
                if typed.is_finite() && (typed < min || typed > max) {
                    f.range = Some([min.min(typed), max.max(typed)]);
                }
            }
        }
        FieldSet::Threshold(threshold) => f.threshold = threshold,
    }
    Ok((value, text))
}

/// What an edit set aside or brought back, as lines for the status bar: the range an argument
/// lost or got back from the session's memory, and its options likewise.
pub(super) fn kept_notes(was: &FieldDef, now: &FieldDef) -> Vec<String> {
    let pair = |[min, max]: [f64; 2]| format!("Range {min} to {max}");
    let mut notes = Vec::new();
    match (was.range, now.range) {
        (Some(old), None) if now.set_aside.range == Some(old) => {
            notes.push(format!("{} set aside", pair(old)));
        }
        (None, Some(new))
            if was.set_aside.range.is_some()
                && !now.set_aside.range_was_on
                && was.first_range() == new =>
        {
            notes.push(format!("{} brought back", pair(new)));
        }
        _ => {}
    }
    if !was.options.is_empty() && now.options.is_empty() && now.set_aside.options == was.options {
        notes.push("Options set aside".into());
    } else if was.options.is_empty()
        && !now.options.is_empty()
        && now.options == was.set_aside.options
    {
        notes.push("Options brought back".into());
    }
    notes
}

/// Options for an Enum that has none: the ones set aside when it last stopped being one, if they
/// fit its type, else two numbered ones. The Default becomes the first.
fn seed_options(f: &mut FieldDef) {
    let kept = std::mem::take(&mut f.set_aside.options);
    f.options = if !kept.is_empty() && kept.iter().all(|o| FieldType::of(&o.value) == f.value_type)
    {
        kept
    } else {
        (1..=2)
            .filter_map(|n| EnumOption::numbered(f.value_type, n))
            .collect()
    };
    f.default = f.options[0].value.clone();
}

pub(in crate::edit) fn numeric_default(kind: FieldType, value: f64) -> OscArgument {
    match kind {
        FieldType::Int => OscArgument::Int(value as i32),
        FieldType::Float => OscArgument::Float(value as f32),
        FieldType::Bool => OscArgument::Bool(value >= 0.5),
        FieldType::String => OscArgument::String(value.to_string()),
        FieldType::Colour => OscArgument::Colour(Rgba::of_number(value)),
    }
}
fn toggle_default(kind: FieldType, on: bool) -> OscArgument {
    numeric_default(kind, f64::from(on))
}
fn current_argument(f: &FieldDef, value: Option<f64>) -> Option<OscArgument> {
    value.and_then(|value| {
        if f.control == Control::Enum {
            f.options.get(value as usize).map(|o| o.value.clone())
        } else if f.is_colour() {
            Some(f.argument_at(value))
        } else {
            Some(numeric_default(f.value_type, value))
        }
    })
}
/// Retype an Enum's options to `kind`, keeping every label. Each value is its label's number when
/// all labels read as distinct numbers; otherwise, or where converting would make two values
/// equal, the values are 1, 2, 3… in order (a String's labels are One, Two, Three…). A type
/// change is never refused for want of unique option values. (Bool takes no options; the caller
/// leaves them to be cleared.)
fn retype_options(options: &mut [EnumOption], kind: FieldType) {
    let converted: Option<Vec<OscArgument>> = options
        .iter()
        .map(|o| match (&o.value, kind) {
            (OscArgument::String(text), FieldType::Int | FieldType::Float) => {
                let n = text.trim().parse::<f64>().ok().filter(|n| n.is_finite())?;
                match kind {
                    FieldType::Int => {
                        let n = n.round();
                        (n >= f64::from(i32::MIN) && n <= f64::from(i32::MAX))
                            .then_some(OscArgument::Int(n as i32))
                    }
                    _ => Some(OscArgument::Float(n as f32)),
                }
            }
            (value, kind) => Some(value.clone().convert(kind)),
        })
        .collect();
    let distinct = |values: &[OscArgument]| {
        values
            .iter()
            .enumerate()
            .all(|(i, v)| !values[..i].contains(v))
    };
    match converted.filter(|values| distinct(values)) {
        Some(values) => {
            for (option, value) in options.iter_mut().zip(values) {
                if let OscArgument::String(text) = &value {
                    option.label = text.clone();
                }
                option.value = value;
            }
        }
        None => {
            for (option, n) in options.iter_mut().zip(1..) {
                let numbered = EnumOption::numbered(kind, n)
                    .expect("a numbered option exists for a number or String type");
                if kind == FieldType::String {
                    option.label = numbered.label;
                }
                option.value = numbered.value;
            }
        }
    }
}

fn retype(
    f: &mut FieldDef,
    value: &mut Option<f64>,
    kind: FieldType,
    parameter: bool,
) -> Result<(), ModelError> {
    let range = match kind {
        FieldType::Bool | FieldType::String | FieldType::Colour => None,
        FieldType::Int => f
            .range
            .map(|[a, b]| {
                let min = a.floor().max(f64::from(i32::MIN));
                let max = b.ceil().min(f64::from(i32::MAX));
                if !a.is_finite() || !b.is_finite() || min >= max {
                    return Err(err("argument range cannot convert to an Int range"));
                }
                Ok([min, max])
            })
            .transpose()?,
        FieldType::Float => f.range,
    };
    let current = current_argument(f, *value).map(|v| v.convert(kind));
    let (was_enum, was_colour) = (f.control == Control::Enum, f.is_colour());
    let (old_type, old_control) = (f.value_type, f.control);
    if !matches!(kind, FieldType::Float | FieldType::Int)
        && let Some(old) = f.range
    {
        // A type with no range sets it aside; a number type brings it back.
        f.set_aside.range = Some(old);
        f.set_aside.range_was_on = true;
    }
    let default_index = f.options.iter().position(|o| o.value == f.default);
    f.default = f.default.clone().convert(kind);
    if was_enum && !matches!(kind, FieldType::Bool | FieldType::Colour) {
        retype_options(&mut f.options, kind);
        // The default stays the option it was, whatever number or text that option now holds.
        if let Some(option) = default_index.and_then(|i| f.options.get(i)) {
            f.default = option.value.clone();
        }
    }
    f.value_type = kind;
    f.range = range;
    let numeric = matches!(kind, FieldType::Float | FieldType::Int);
    if numeric && f.range.is_none() && f.set_aside.range_was_on {
        // The range a Bool or String type took comes back with the number type, as the Range
        // switch would bring it back (for an Int, clamped to what an Int holds).
        f.set_aside.range_was_on = false;
        f.range = f
            .set_aside
            .range
            .filter(|[a, b]| a.is_finite() && b.is_finite() && a < b)
            .map(|_| f.first_range());
    }
    if parameter && numeric && f.range.is_none() {
        f.range = Some([0.0, 1.0]);
    }
    if !kind
        .controls(parameter, f.range.is_some())
        .contains(&f.control)
    {
        // The type forces another Control: keep the one it replaces for the way back.
        f.set_aside.control = Some((old_type, old_control));
        f.control = kind.default_control(parameter, f.range.is_some());
    }
    // Bool and Colour force a Control over a choice the user made: from String an Enum stays (its
    // labels carry over), so the set-aside Control comes back only from those.
    if let Some((was, control)) = f.set_aside.control
        && matches!(old_type, FieldType::Bool | FieldType::Colour)
        && was == kind
        && f.control != control
        && kind
            .controls(parameter, f.range.is_some())
            .contains(&control)
        && !(control == Control::Enum && kind == FieldType::Bool)
    {
        f.set_aside.control = None;
        f.control = control;
    }
    if f.control == Control::Enum {
        if !was_enum {
            seed_options(f);
            *value = Some(0.0);
        }
    } else {
        if was_enum {
            // Options that no longer apply are set aside, not thrown away.
            f.set_aside.options = std::mem::take(&mut f.options);
        }
        f.options.clear();
        if f.is_colour() {
            if !was_colour {
                *value = current.as_ref().map(argument_number);
            }
            f.default = f.argument_at(f.default_value());
            return Ok(());
        }
        // Non-enum numeric controls retain f64 precision for same-type edits.
        if kind == FieldType::Bool || was_enum || was_colour {
            *value = current.as_ref().map(argument_number);
        }
        if kind == FieldType::Int {
            *value = value.map(f64::round);
        }
        if let Some([min, max]) = f.range
            && !matches!(f.control, Control::Toggle)
        {
            f.default = numeric_default(kind, f.default_value().clamp(min, max));
            *value = value.map(|v| v.clamp(min, max));
        }
    }
    Ok(())
}

pub(in crate::edit) fn argument_number(value: &OscArgument) -> f64 {
    match value {
        OscArgument::Float(v) => f64::from(*v),
        OscArgument::Int(v) => f64::from(*v),
        OscArgument::Bool(v) => f64::from(*v),
        OscArgument::String(_) => 0.0,
        OscArgument::Colour(v) => v.number(),
    }
}
