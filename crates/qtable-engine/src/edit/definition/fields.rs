//! Edits of one entry's arguments: adding, removing, moving and changing them, and the joint
//! controls that take several.
use super::argument::{argument_number, default_text, kept_notes, numeric_default, set_field};
use super::conform::reshaped;
use super::{DefinitionEdit, err};
use crate::edit::{EditReport, joint};
use crate::model::*;

impl DefinitionEdit {
    /// A field edit as the entry it edits and what it does to that entry's arguments; any other
    /// edit as it is.
    pub(super) fn into_field_edit(self) -> Result<(EntryKey, FieldEdit), Self> {
        use FieldEdit::Set;
        use FieldSet as To;
        Ok(match self {
            Self::AddField { entry, value_type } => (entry, FieldEdit::Add(value_type)),
            Self::RemoveField { entry, field } => (entry, FieldEdit::Remove(field)),
            Self::MoveField { entry, field, to } => (entry, FieldEdit::Move(field, to)),
            Self::SetFieldName { entry, field, name } => (entry, Set(field, To::Name(name))),
            Self::SetFieldType {
                entry,
                field,
                value_type: t,
            } => (entry, Set(field, To::Type(t))),
            Self::SetFieldControl {
                entry,
                field,
                control,
            } => (entry, Set(field, To::Control(control))),
            Self::SetFieldRange {
                entry,
                field,
                range,
            } => (entry, Set(field, To::Range(range))),
            Self::SetFieldOptions {
                entry,
                field,
                options,
            } => (entry, Set(field, To::Options(options))),
            Self::SetFieldDefault {
                entry,
                field,
                default,
            } => (entry, Set(field, To::Default(default))),
            Self::SetFieldThreshold {
                entry,
                field,
                threshold: t,
            } => (entry, Set(field, To::Threshold(t))),
            Self::SetFieldJoint {
                entry,
                field,
                joint,
            } => (entry, FieldEdit::Join(field, joint)),
            Self::MakeFieldJoint { entry, field, kind } => (entry, FieldEdit::Make(field, kind)),
            other => return Err(other),
        })
    }
}

/// What conforming an event's hits needs after a field edit: the entry, the fields before the
/// edit and the fields after it.
pub(super) type Conform = (EntryKey, Vec<FieldDef>, Vec<FieldDef>);

/// What a field edit does, once the entry's argument list is resolved.
pub(super) enum FieldEdit {
    Add(FieldType),
    Remove(FieldKey),
    Move(FieldKey, usize),
    Set(FieldKey, FieldSet),
    Join(FieldKey, Option<JointControl>),
    Make(FieldKey, JointKind),
}

/// A change to one argument's definition.
#[derive(Clone)]
pub(super) enum FieldSet {
    Name(String),
    Type(FieldType),
    Control(Control),
    Range(Option<[f64; 2]>),
    Options(Vec<EnumOption>),
    Default(OscArgument),
    Threshold(f64),
}

/// A field edit on one entry's arguments, found through `DefinitionData::entry_fields_mut`, and
/// on the current values each user holds for the entry (`held`, one per user). An event's edit
/// returns what conforming its hits needs: the entry, the fields before and the fields after.
pub(super) fn apply_field(
    target: &mut DefinitionData,
    held: &mut [SurfaceValues],
    entry: EntryKey,
    edit: FieldEdit,
    report: &mut EditReport,
) -> Result<Option<Conform>, ModelError> {
    let (fields, is_parameter) = target
        .entry_fields_mut(&entry)
        .ok_or_else(|| err("parameter not found"))?;
    let was = fields.clone();
    match edit {
        FieldEdit::Add(value_type) => {
            if fields.len() >= FieldDef::MAX_ARGUMENTS {
                return Err(err(&format!(
                    "cannot add arguments beyond {}",
                    FieldDef::MAX_ARGUMENTS
                )));
            }
            fields.push(FieldDef::new(
                FieldKey::fresh(fields, ""),
                value_type,
                is_parameter,
            ));
        }
        FieldEdit::Remove(field) => {
            if is_parameter && fields.len() == 1 {
                return Err(err("cannot remove the last parameter argument"));
            }
            let index = field_index(fields, &field)?;
            fields.remove(index);
        }
        FieldEdit::Move(field, to) => {
            if to >= fields.len() {
                return Err(err("argument position out of range"));
            }
            let index = field_index(fields, &field)?;
            let field = fields.remove(index);
            fields.insert(to, field);
        }
        FieldEdit::Set(key, set) => {
            let index = field_index(fields, &key)?;
            let mut change = Change {
                entry: &entry,
                is_parameter,
                held: &mut *held,
                report: &mut *report,
            };
            change.set(fields, index, &set)?;
            // A span has one type and one range, whichever end they were set on.
            if let Some(other) = JointControl::other_end(&was, index) {
                let now = &fields[index];
                let same = match &set {
                    FieldSet::Type(FieldType::Float | FieldType::Int) => Some(set.clone()),
                    // A Default typed past the range moves it.
                    FieldSet::Range(Some(_)) | FieldSet::Default(_)
                        if now.range != was[index].range =>
                    {
                        Some(FieldSet::Range(now.range))
                    }
                    _ => None,
                };
                if let Some(same) = same {
                    change.set(fields, other, &same)?;
                }
                if matches!(set, FieldSet::Default(_)) {
                    joint::order_defaults(fields, Some(index), report);
                }
            }
            if matches!(set, FieldSet::Control(_)) {
                joint::end_at(fields, index);
            }
        }
        FieldEdit::Join(field, control) => {
            let index = field_index(fields, &field)?;
            if control.is_none() && fields[index].is_colour() {
                return Err(err(
                    "an argument that holds a colour has a Swatch or a Picker",
                ));
            }
            if control.as_ref().is_some_and(JointControl::is_one_colour)
                && fields[index].value_type == FieldType::String
                && !fields[index].is_colour()
            {
                // The text becomes a colour's hex.
                let mut change = Change {
                    entry: &entry,
                    is_parameter,
                    held: &mut *held,
                    report: &mut *report,
                };
                change.set(fields, index, &FieldSet::Control(Control::Colour))?;
            }
            joint::give(fields, index, control, report);
        }
        FieldEdit::Make(field, kind) => {
            let index = field_index(fields, &field)?;
            let mut change = Change {
                entry: &entry,
                is_parameter,
                held: &mut *held,
                report: &mut *report,
            };
            make_joint(fields, index, kind, &mut change)?;
            joint::give(
                fields,
                index,
                Some(JointControl::new(kind, kind.new_count())),
                report,
            );
        }
    }
    if is_parameter {
        joint::keep_alpha(&was, fields);
    }
    joint::end_broken(&was, fields, report);
    if is_parameter {
        joint::play_colours(&was, fields);
    }
    FieldDef::validate_fields(fields, is_parameter)?;
    // An event's hits conform only when its argument keys or types changed.
    Ok((!is_parameter && reshaped(&was, fields)).then(|| (entry, was, fields.clone())))
}

/// Make the arguments a new control of `kind` takes from the one at `index`: `MakeFieldJoint`.
fn make_joint(
    fields: &mut Vec<FieldDef>,
    index: usize,
    kind: JointKind,
    change: &mut Change<'_>,
) -> Result<(), ModelError> {
    let name = kind.name();
    if !change.is_parameter {
        return Err(err(&format!(
            "{name} belongs to a parameter; an event's arguments can't take it"
        )));
    }
    let lacks = kind
        .lacks(fields, index)
        .ok_or_else(|| err(&format!("{name} starts on a number")))?;
    if fields.len() + lacks > FieldDef::MAX_ARGUMENTS {
        return Err(err(&format!(
            "{name} adds {lacks}, and a parameter has at most {} arguments",
            FieldDef::MAX_ARGUMENTS
        )));
    }
    let taken = index..index + kind.new_count();
    let added = taken.end - lacks..taken.end;
    let first = &fields[index];
    if !first.has_control() || !first.takes_range() {
        // A Toggle, an Enum or a variable's gets a control that plays a number.
        let control = if first.takes_range() {
            first.control
        } else {
            Control::Slider
        };
        change.set(fields, index, &FieldSet::Control(control))?;
    }
    for at in added.clone() {
        let first = &fields[index];
        let new = FieldDef {
            control: first.control,
            range: first.range,
            default: first.default.clone(),
            ..FieldDef::new(FieldKey::fresh(fields, ""), first.value_type, true)
        };
        fields.insert(at, new);
    }
    // At its least a new span is a sliver, and a new colour black.
    let at_max = match kind {
        _ if lacks == 0 => 0..0,
        JointKind::Xy => 0..0,
        JointKind::Span => added,
        JointKind::Colour(_) => taken.clone(),
    };
    for field in &mut fields[at_max] {
        // A parameter's number always has one.
        let Some([_, max]) = field.range else {
            continue;
        };
        let was = argument_number(&field.default);
        field.default = numeric_default(field.value_type, max);
        // A Surface where nobody moved it goes along; one where somebody did keeps its value.
        for values in change.held.iter_mut() {
            let held = values.get(change.entry, &field.key);
            if held.and_then(CurrentValue::number) == Some(was) {
                values.set_number(change.entry, &field.key, max);
            }
        }
    }
    for (field, name) in fields[taken].iter_mut().zip(kind.argument_names()) {
        if field.name.is_empty() {
            field.name = (*name).into();
        }
    }
    Ok(())
}

/// A change to an argument of one entry, on its definition and on the value each user holds.
struct Change<'a> {
    entry: &'a EntryKey,
    is_parameter: bool,
    held: &'a mut [SurfaceValues],
    report: &'a mut EditReport,
}

impl Change<'_> {
    fn set(
        &mut self,
        fields: &mut [FieldDef],
        index: usize,
        set: &FieldSet,
    ) -> Result<(), ModelError> {
        let was = fields[index].clone();
        let key = &was.key;
        // Each user's current value for the argument changes beside its definition. What
        // the definition becomes doesn't depend on any value, so each user works on a copy
        // of the argument as it was, and the definition's own copy is changed once.
        // A range edit, or a Slider or Dial that switches a range on, reports the Default
        // and the held values it pulls inside.
        let ranging = match set {
            FieldSet::Range(_) => true,
            FieldSet::Control(control) => {
                matches!(control, Control::Slider | Control::Dial) && was.range.is_none()
            }
            _ => false,
        };
        for values in self.held.iter_mut() {
            let current = values.get(self.entry, key);
            let value = current.and_then(CurrentValue::number);
            let text = current.and_then(CurrentValue::text).map(str::to_owned);
            let mut f = was.clone();
            match set_field(&mut f, value, text, set, self.is_parameter)? {
                (_, Some(text)) => values.set(self.entry, key, CurrentValue::Text(text)),
                (Some(value), None) => {
                    // A range edit that pulls a held value inside the range says so.
                    if ranging && Some(value) != current.and_then(CurrentValue::number) {
                        self.report.moved_values += 1;
                    }
                    values.set_number(self.entry, key, value)
                }
                (None, None) => {
                    values.remove(self.entry, key);
                }
            }
        }
        set_field(&mut fields[index], None, None, set, self.is_parameter)?;
        self.report.kept.extend(kept_notes(&was, &fields[index]));
        if ranging && fields[index].default != was.default {
            self.report.default_moved_to = Some(default_text(&fields[index]));
        }
        Ok(())
    }
}

fn field_index(fields: &[FieldDef], key: &FieldKey) -> Result<usize, ModelError> {
    fields
        .iter()
        .position(|f| &f.key == key)
        .ok_or_else(|| err("argument not found"))
}
