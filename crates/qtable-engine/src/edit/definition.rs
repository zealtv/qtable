//! Changes to a definition that several Surfaces may share, and how each Surface that uses it
//! conforms. A definition's entries and arguments are matched by key, which never changes, so a
//! change carries every user track's hits, values, lanes and envelopes across by key in the same
//! edit (decided 2026-12-06). A track the change doesn't reach is never taken for writing, so it
//! stays shared with the undo snapshot (`Track` copies on write).
use super::{EditReport, FieldVariable, argument_variable, joint, lanes};
use crate::model::*;

/// A change to a definition's entries or arguments. Every Surface that uses the definition sees
/// it, and each one's values, hits, lanes, envelopes and mappings conform in the same edit
/// (`ProjectEdit::EditDefinition`).
#[derive(Clone, Debug, PartialEq)]
pub enum DefinitionEdit {
    /// What the receiver is called.
    Rename(String),
    AddEvent {
        path: OscAddress,
        name: String,
    },
    AddParameter {
        path: OscAddress,
        name: String,
    },
    RemoveEntries {
        keys: Vec<EntryKey>,
    },
    SetName {
        key: EntryKey,
        name: String,
    },
    SetEntryPath {
        key: EntryKey,
        path: OscAddress,
    },
    /// Move an event among the events, or a parameter among the parameters, to index `to` of
    /// its own list once moved (decided 2026-12-09). Clips, envelopes and mappings name entries
    /// by key, so no Surface's values, hits or lanes change; every Surface sharing the definition
    /// shows the new order, and the clip editor's rows follow it. The set stores each list in
    /// order already, so the format stays as it is.
    MoveEntry {
        key: EntryKey,
        to: usize,
    },
    AddField {
        entry: EntryKey,
        value_type: FieldType,
    },
    RemoveField {
        entry: EntryKey,
        field: FieldKey,
    },
    MoveField {
        entry: EntryKey,
        field: FieldKey,
        to: usize,
    },
    SetFieldName {
        entry: EntryKey,
        field: FieldKey,
        name: String,
    },
    SetFieldType {
        entry: EntryKey,
        field: FieldKey,
        value_type: FieldType,
    },
    SetFieldControl {
        entry: EntryKey,
        field: FieldKey,
        control: Control,
    },
    SetFieldRange {
        entry: EntryKey,
        field: FieldKey,
        range: Option<[f64; 2]>,
    },
    SetFieldOptions {
        entry: EntryKey,
        field: FieldKey,
        options: Vec<EnumOption>,
    },
    SetFieldDefault {
        entry: EntryKey,
        field: FieldKey,
        default: OscArgument,
    },
    SetFieldThreshold {
        entry: EntryKey,
        field: FieldKey,
        threshold: f64,
    },
    /// Have the argument send a variable's value in place of one of its own, or give it its own
    /// control again (decided 2026-12-23). Every Surface sharing the definition gets the variable,
    /// each with its own value. `SetFieldControl` takes the variable away too.
    SetFieldVariable {
        entry: EntryKey,
        field: FieldKey,
        variable: FieldVariable,
    },
    /// Give a parameter's argument a control that takes its neighbours too, such as an XY pad, in
    /// place of any that takes one of them (decided 2026-12-28); or, with None, end the one that
    /// takes the argument. Each argument's own Control stays stored under it and comes back when it
    /// ends. `SetFieldControl` on an argument it takes ends it too, and so does an edit that leaves
    /// it without the arguments it was given: one deleted, moved out of the run, given a variable, or
    /// retyped to what it can't take, which Float and Int aren't (`joint`).
    SetFieldJoint {
        entry: EntryKey,
        field: FieldKey,
        joint: Option<JointControl>,
    },
    /// Give a parameter's number a new control that takes several, adding right after those it can take
    /// the values it lacks (`JointKind::lacks`; accepted 2026-12-29). An added value has the type, control,
    /// range and default of the first, but a Span's High and a colour's three start at Max. Those without a
    /// name get one. Refused where the parameter would have more than 16 arguments.
    MakeFieldJoint {
        entry: EntryKey,
        field: FieldKey,
        kind: JointKind,
    },
    SetParameterSendMode {
        key: EntryKey,
        mode: SendMode,
    },
    /// Make the definition a template. Each entry whose absolute address lies under `mount`
    /// (`/strings/p/gain` under `/strings`) becomes relative to it (`/p/gain`), and every Surface
    /// that uses the definition takes `mount` as its Target Path, so every address every
    /// recipient receives stays as it was. Refused, with the addresses it would move, when a
    /// track, group or destination Path, or a Target Path already set, would change one
    /// (`relative`).
    MakeRelative {
        mount: Path,
    },
}

fn err(message: &str) -> ModelError {
    ModelError(message.into())
}

fn parameter<'a>(
    target: &'a mut DefinitionData,
    key: &EntryKey,
) -> Result<&'a mut ParameterDef, ModelError> {
    target
        .parameters
        .iter_mut()
        .find(|p| &p.key == key)
        .ok_or_else(|| err("parameter not found"))
}

/// Apply `edit` to definition `id` and conform every Surface that uses it. The definition is
/// copied if a snapshot shares it; a user track is written only where its values, hits or lanes
/// change, so a rename, a Send Mode or a Threshold change writes no track at all.
pub(super) fn edit(
    project: &mut Project,
    id: DefinitionId,
    edit: DefinitionEdit,
) -> Result<EditReport, ModelError> {
    if project.definitions.get(id).is_none() {
        return Err(err("definition not found"));
    }
    if let DefinitionEdit::MakeRelative { mount } = edit {
        return super::relative::make_relative(project, id, mount);
    }
    // It writes no value and no hit: what they hold stays for when the argument has its own
    // control again.
    if let DefinitionEdit::SetFieldVariable {
        entry,
        field,
        variable,
    } = edit
    {
        return argument_variable::set(project, id, &entry, &field, variable);
    }
    let users = project.users_of(id);
    let mut report = EditReport::default();
    // The entries whose values may change, and for a field edit each user's values for that
    // entry, worked out apart from the tracks so a track is written only when they change.
    let mut touched: Vec<EntryKey> = Vec::new();
    let mut held: Vec<SurfaceValues> = Vec::new();
    let mut conform = None;
    let mut removed = false;
    let edit = match edit.into_field_edit() {
        Ok((entry, field_edit)) => {
            held = users
                .iter()
                .map(|(_, device)| {
                    project
                        .surface_view(*device)
                        .expect("a user of the definition")
                        .instance
                        .values
                        .split_entry(&entry)
                })
                .collect();
            let target = project.definitions.get_mut(id).expect("checked above");
            conform = apply_field(target, &mut held, entry.clone(), field_edit, &mut report)?;
            touched.push(entry);
            None
        }
        Err(edit) => Some(edit),
    };
    let target = project.definitions.get_mut(id).expect("checked above");
    match edit {
        None => {}
        Some(DefinitionEdit::Rename(name)) => target.name = name,
        Some(DefinitionEdit::AddEvent { path: piece, name }) => {
            let path = piece.normalised()?;
            let key = target.fresh_key(&path);
            target.events.push(EventDef {
                key: key.clone(),
                path,
                name,
                fields: vec![],
                description: String::new(),
                source: None,
                trigger_encoding: Default::default(),
            });
            touched.push(key);
        }
        Some(DefinitionEdit::AddParameter { path: piece, name }) => {
            let path = piece.normalised()?;
            let key = target.fresh_key(&path);
            target.parameters.push(ParameterDef {
                key: key.clone(),
                path,
                name,
                fields: vec![FieldDef::new(FieldKey("f1".into()), FieldType::Float, true)],
                send_mode: SendMode::Continuous,
                description: String::new(),
                source: None,
            });
            touched.push(key);
        }
        Some(DefinitionEdit::RemoveEntries { keys }) => {
            if keys.is_empty() {
                return Err(err("no entries selected"));
            }
            for key in &keys {
                if !target.events.iter().any(|e| &e.key == key)
                    && !target.parameters.iter().any(|p| &p.key == key)
                {
                    return Err(err("entry not found"));
                }
            }
            target.events.retain(|e| !keys.contains(&e.key));
            target.parameters.retain(|p| !keys.contains(&p.key));
            touched = keys;
            removed = true;
        }
        Some(DefinitionEdit::SetName { key, name }) => {
            if let Some(e) = target.events.iter_mut().find(|e| e.key == key) {
                e.name = name;
            } else {
                parameter(target, &key)?.name = name;
            }
        }
        Some(DefinitionEdit::SetEntryPath { key, path: piece }) => {
            let path = piece.normalised()?;
            if let Some(e) = target.events.iter_mut().find(|e| e.key == key) {
                e.path = path;
            } else {
                parameter(target, &key)?.path = path;
            }
        }
        Some(DefinitionEdit::MoveEntry { key, to }) => {
            if let Some(at) = target.events.iter().position(|e| e.key == key) {
                move_within(&mut target.events, at, to)?;
            } else {
                let at = target
                    .parameters
                    .iter()
                    .position(|p| p.key == key)
                    .ok_or_else(|| err("entry not found"))?;
                move_within(&mut target.parameters, at, to)?;
            }
        }
        Some(DefinitionEdit::SetParameterSendMode { key, mode }) => {
            parameter(target, &key)?.send_mode = mode
        }
        Some(DefinitionEdit::MakeRelative { .. } | DefinitionEdit::SetFieldVariable { .. }) => {
            unreachable!("handled above")
        }
        Some(
            DefinitionEdit::AddField { .. }
            | DefinitionEdit::RemoveField { .. }
            | DefinitionEdit::MoveField { .. }
            | DefinitionEdit::SetFieldName { .. }
            | DefinitionEdit::SetFieldType { .. }
            | DefinitionEdit::SetFieldControl { .. }
            | DefinitionEdit::SetFieldRange { .. }
            | DefinitionEdit::SetFieldOptions { .. }
            | DefinitionEdit::SetFieldDefault { .. }
            | DefinitionEdit::SetFieldThreshold { .. }
            | DefinitionEdit::SetFieldJoint { .. }
            | DefinitionEdit::MakeFieldJoint { .. },
        ) => unreachable!("into_field_edit takes field edits"),
    }
    if touched.is_empty() {
        return Ok(report);
    }
    let definition = project.definitions.get(id).expect("checked above").clone();
    for (index, (track, device)) in users.into_iter().enumerate() {
        let (track, definitions) = project
            .track_and_definitions_mut(track)
            .expect("a user of the definition");
        let current = &track
            .surface_view(definitions, device)
            .expect("a user of the definition")
            .instance
            .values;
        let mut values = None;
        for entry in &touched {
            let mut part = held.get(index).cloned().unwrap_or_default();
            part.conform_entry(&definition, entry);
            if let Some((fields, true)) = definition.entry_fields(entry) {
                part.order_spans(entry, fields);
            }
            if current.entry(entry) != part.entry(entry) {
                values
                    .get_or_insert_with(|| current.clone())
                    .set_entry(entry, &part);
            }
        }
        if let Some(values) = values {
            instance_mut(track, definitions, device).values = values;
        }
        if removed {
            lanes::remove_matching(
                track,
                |r| r.device == device && touched.contains(&r.key),
                &mut report,
            );
        }
        if let Some((key, before, fields)) = &conform {
            conform_hits(track, device, key, before, fields, &mut report);
        }
    }
    Ok(report)
}

/// Move `list[at]` so that it ends at index `to`.
fn move_within<T>(list: &mut Vec<T>, at: usize, to: usize) -> Result<(), ModelError> {
    if to >= list.len() {
        return Err(err("entry position out of range"));
    }
    let entry = list.remove(at);
    list.insert(to, entry);
    Ok(())
}

/// The instance `device` is on `track`, for writing. Copies the track if a snapshot shares it.
pub(super) fn instance_mut<'a>(
    track: &'a mut Track,
    definitions: &'a mut Definitions,
    device: DeviceId,
) -> &'a mut SurfaceDevice {
    track
        .surface_view_mut(definitions, device)
        .expect("a user of the definition")
        .into_instance()
}

impl DefinitionEdit {
    /// A field edit as the entry it edits and what it does to that entry's arguments; any other
    /// edit as it is.
    fn into_field_edit(self) -> Result<(EntryKey, FieldEdit), Self> {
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
type Conform = (EntryKey, Vec<FieldDef>, Vec<FieldDef>);

/// What a field edit does, once the entry's argument list is resolved.
enum FieldEdit {
    Add(FieldType),
    Remove(FieldKey),
    Move(FieldKey, usize),
    Set(FieldKey, FieldSet),
    Join(FieldKey, Option<JointControl>),
    Make(FieldKey, JointKind),
}

/// A change to one argument's definition.
#[derive(Clone)]
enum FieldSet {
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
fn apply_field(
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

/// An argument's Default as the status bar writes it.
pub(super) fn default_text(field: &FieldDef) -> String {
    match &field.default {
        OscArgument::Float(v) => format_float(*v, None),
        other => argument_number(other).to_string(),
    }
}

/// Change one argument's definition, and the current value a Surface holds for it (`value`, or
/// `text` for a Text argument) as the change requires; returns that value.
fn set_field(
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

fn field_index(fields: &[FieldDef], key: &FieldKey) -> Result<usize, ModelError> {
    fields
        .iter()
        .position(|f| &f.key == key)
        .ok_or_else(|| err("argument not found"))
}

/// What an edit set aside or brought back, as lines for the status bar: the range an argument
/// lost or got back from the session's memory, and its options likewise.
fn kept_notes(was: &FieldDef, now: &FieldDef) -> Vec<String> {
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

pub(super) fn numeric_default(kind: FieldType, value: f64) -> OscArgument {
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

/// Which definition a Surface placed by `PlaceSurfaces` uses.
#[derive(Clone, Debug, PartialEq)]
pub enum PlacedDefinition {
    /// One of the definitions the same `PlaceSurfaces` adds, by its position in that list.
    New(usize),
    /// A definition already in the set.
    Existing(DefinitionId),
}

/// One Surface that `PlaceSurfaces` adds.
#[derive(Clone, Debug, PartialEq)]
pub struct NewSurface {
    pub track: TrackId,
    pub definition: PlacedDefinition,
    /// The Target Path: which of the receiver's targets this track drives (`/strings`).
    pub path: Path,
    /// The gap it goes in, as given; with none chosen, after the last source, as AddDevice's.
    pub at: Option<ChainGap>,
}

/// Add `definitions` to the registry, each under a fresh id, and the Surfaces in `targets`, in
/// one step. Several Surfaces may name one definition, each on its own track with its own Target
/// Path: placing a definition on several tracks is one of the deliberate ways to share it (decided
/// 2026-12-06), and how an import commits a receiver template. Each Surface is named after its
/// definition and seeded with its defaults. One that places an existing definition gets a copy of
/// each variable its arguments take. Refused when a new definition would have no Surface.
pub(super) fn place(
    project: &mut Project,
    definitions: Vec<DefinitionData>,
    surfaces: Vec<NewSurface>,
) -> Result<EditReport, ModelError> {
    place_surfaces(project, definitions, surfaces)?;
    Ok(EditReport::default())
}

/// `place`, answering the id of each Surface it added, in the order of `surfaces`.
pub(super) fn place_surfaces(
    project: &mut Project,
    definitions: Vec<DefinitionData>,
    surfaces: Vec<NewSurface>,
) -> Result<Vec<DeviceId>, ModelError> {
    if surfaces.is_empty() {
        return Err(err("no Surfaces to place"));
    }
    for index in 0..definitions.len() {
        if !surfaces
            .iter()
            .any(|t| t.definition == PlacedDefinition::New(index))
        {
            return Err(err("every placed definition needs a Surface"));
        }
    }
    let ids: Vec<DefinitionId> = definitions
        .into_iter()
        .map(|data| project.definitions.add(data))
        .collect();
    let mut placed = Vec::with_capacity(surfaces.len());
    for target in surfaces {
        let id = match target.definition {
            PlacedDefinition::New(index) => *ids
                .get(index)
                .ok_or_else(|| err("a Surface names a definition that isn't placed"))?,
            PlacedDefinition::Existing(id) => id,
        };
        let data = project
            .definitions
            .get(id)
            .ok_or_else(|| err("definition not found"))?;
        let name = if data.name.is_empty() {
            SURFACE_NAME.to_owned()
        } else {
            data.name.clone()
        };
        let mut instance = SurfaceDevice::new(id);
        instance.path = target.path;
        instance.values.seed_all(data);
        let device = Device::new_surface(DeviceId(0), name, instance);
        let device_id = project.next_device_id();
        super::devices::insert(project, target.track, vec![device], target.at)?;
        argument_variable::share_missing(project, id);
        placed.push(device_id);
    }
    Ok(placed)
}

/// Replace a whole definition in one step, conforming every Surface that uses it: entries that
/// went take their lanes, hits and values with them; entries in both carry their hits and values
/// across by argument key, converted where an argument's type or control changed; new entries
/// seed their values. The definition keeps its id, whatever id `with` carries.
pub(super) fn replace(
    project: &mut Project,
    id: DefinitionId,
    mut with: DefinitionData,
) -> Result<EditReport, ModelError> {
    let old = project
        .definitions
        .get(id)
        .ok_or_else(|| err("definition not found"))?
        .clone();
    with.id = id;
    let mut report = EditReport::default();
    if *old == with {
        return Ok(report);
    }
    *project.definitions.entry_mut(id).expect("found above") = Definition::new(with);
    let new = project.definitions.get(id).expect("replaced above").clone();
    for (track, device) in project.users_of(id) {
        conform_user(project, track, device, &old, &new, &mut report)?;
    }
    argument_variable::share_missing(project, id);
    Ok(report)
}

/// Bring one Surface, `device` on `track`, from definition `old` to `new` by entry and argument
/// key: what `replace` does for each user, and what Use Definition does for the one Surface it
/// re-points. The Surface's values convert where an argument changed and drop where one went; its
/// events' hits conform to their new argument lists; the lanes and hits of events that went are
/// removed. Envelopes and mappings conform after the edit, across the set (`edit::apply`).
pub(super) fn conform_user(
    project: &mut Project,
    track: TrackId,
    device: DeviceId,
    old: &DefinitionData,
    new: &DefinitionData,
    report: &mut EditReport,
) -> Result<(), ModelError> {
    let (track, definitions) = project
        .track_and_definitions_mut(track)
        .ok_or_else(|| err("unknown track"))?;
    let held = &track
        .surface_view(definitions, device)
        .ok_or_else(|| err("device is not a Control Surface"))?
        .instance
        .values;
    let values = convert_values(held, old, new);
    if values != *held {
        track
            .surface_view_mut(definitions, device)
            .expect("resolved above")
            .instance_mut()
            .values = values;
    }
    let gone: Vec<&EntryKey> = old
        .events
        .iter()
        .filter(|e| new.event(&e.key).is_none())
        .map(|e| &e.key)
        .collect();
    if !gone.is_empty() {
        lanes::remove_matching(
            track,
            |r| r.device == device && gone.contains(&&r.key),
            report,
        );
    }
    for event in &old.events {
        let Some(now) = new.event(&event.key) else {
            continue;
        };
        if reshaped(&event.fields, &now.fields) {
            conform_hits(
                track,
                device,
                &event.key,
                &event.fields,
                &now.fields,
                report,
            );
        }
    }
    Ok(())
}

/// Whether an argument list changed what hits hold: an argument's key, position or type.
pub(super) fn reshaped(before: &[FieldDef], after: &[FieldDef]) -> bool {
    before.len() != after.len()
        || before
            .iter()
            .zip(after)
            .any(|(b, a)| b.key != a.key || b.value_type != a.value_type)
}

/// Conform every hit of event `key` on Surface `device` to `fields`: each argument carries across
/// by key from `before` (the fields in the hits' order), converted to its new type, and a new one
/// takes its default. An Enum that stays an Enum through a type change keeps the option a hit
/// chose (`carry_hit_value`). The track is taken for writing only when it holds such a hit. The
/// report counts the hits that had a value retyped or dropped.
pub(super) fn conform_hits(
    track: &mut Track,
    device: DeviceId,
    key: &EntryKey,
    before: &[FieldDef],
    fields: &[FieldDef],
    report: &mut EditReport,
) {
    let plays = |e: &Event| {
        e.definition
            .event()
            .is_some_and(|r| r.device == device && r.key == *key)
    };
    if !track
        .slots
        .iter()
        .filter_map(|s| s.clip.as_ref())
        .any(|clip| clip.events.iter().any(plays))
    {
        return;
    }
    let signature: Vec<_> = fields.iter().map(|f| f.value_type).collect();
    let mut converted = 0;
    for clip in track.slots.iter_mut().filter_map(|s| s.clip.as_mut()) {
        for hit in clip.events.iter_mut().filter(|e| plays(e)) {
            let old = std::mem::take(&mut hit.arguments);
            let held = |f: &FieldDef| {
                before
                    .iter()
                    .position(|b| b.key == f.key)
                    .and_then(|i| Some((&before[i], old.get(i)?)))
            };
            converted += usize::from(
                before
                    .iter()
                    .any(|b| !fields.iter().any(|f| f.key == b.key))
                    || fields
                        .iter()
                        .any(|f| held(f).is_some_and(|(_, v)| FieldType::of(v) != f.value_type)),
            );
            hit.arguments = fields
                .iter()
                .map(|f| {
                    held(f)
                        .map(|(was, v)| carry_hit_value(was, f, v))
                        .unwrap_or_else(|| f.default.clone())
                })
                .collect();
        }
    }
    report.converted(converted, &signature);
}

/// A hit's value for argument `was`, carried to the same argument as `now` defines it. An Enum
/// that stays an Enum through a type change keeps its options' order and count while their
/// values are renumbered or retexted (decided 2026-12-19), so a value one of the old options held
/// becomes the new value of that option; any other value converts on its own.
fn carry_hit_value(was: &FieldDef, now: &FieldDef, value: &OscArgument) -> OscArgument {
    if was.control == Control::Enum
        && now.control == Control::Enum
        && was.value_type != now.value_type
        && let Some(option) = was
            .options
            .iter()
            .position(|o| o.value == *value)
            .and_then(|i| now.options.get(i))
    {
        return option.value.clone();
    }
    value.clone().convert(now.value_type)
}

/// The values a Surface holds for `old`, carried to `new` by entry and argument key: a value
/// whose argument kept its shape stays as it is, one whose argument changed converts
/// (`convert_value`), one whose entry or argument went (or turned from an event into a
/// parameter, or back) is dropped, and a new argument is seeded from its default. A value the
/// Surface didn't hold stays unheld, reading as its default.
fn convert_values(
    held: &SurfaceValues,
    old: &DefinitionData,
    new: &DefinitionData,
) -> SurfaceValues {
    let mut values = SurfaceValues::default();
    for (entry, fields) in new.entries() {
        let is_parameter = new.event(entry).is_none();
        let before = old
            .entry_fields(entry)
            .filter(|(_, was_parameter)| *was_parameter == is_parameter)
            .map(|(fields, _)| fields);
        for field in fields {
            match before.and_then(|b| b.iter().find(|f| f.key == field.key)) {
                Some(previous) => {
                    if let Some(current) = held.get(entry, &field.key) {
                        values.set(entry, &field.key, convert_value(previous, field, current));
                    }
                }
                None => values.seed(entry, field),
            }
        }
        if is_parameter {
            values.order_spans(entry, fields);
        }
    }
    values
}

/// A current value for argument `old`, carried to the same argument as `new` defines it. It
/// stays as it is while the shape (type, control, range, options) is unchanged; otherwise the
/// argument it sends converts to the new type and is read back under the new control: the
/// matching option for an Enum (else the default), on or off for a Toggle, the text for a Text
/// argument, and a number clamped into the new range for the rest.
fn convert_value(old: &FieldDef, new: &FieldDef, current: &CurrentValue) -> CurrentValue {
    if same_shape(old, new) {
        return current.clone();
    }
    // A number kept as a number under a new range or a new numeric control is clamped as it is
    // held, as the field edits do: sending it through an argument would round it to f32.
    let numeric =
        |f: &FieldDef| !matches!(f.control, Control::Text | Control::Enum | Control::Toggle);
    if let CurrentValue::Number(value) = current
        && old.value_type == new.value_type
        && numeric(old)
        && numeric(new)
    {
        let spec = new.spec();
        return CurrentValue::Number(
            spec.check(value.clamp(spec.min, spec.max))
                .unwrap_or(spec.default),
        );
    }
    let argument = old.current_argument(Some(current)).convert(new.value_type);
    match new.control {
        Control::Text => CurrentValue::Text(match argument {
            OscArgument::String(text) => text,
            _ => match &new.default {
                OscArgument::String(text) => text.clone(),
                _ => String::new(),
            },
        }),
        Control::Enum => CurrentValue::Number(
            new.options
                .iter()
                .position(|o| o.value == argument)
                .map_or_else(|| new.default_value(), |i| i as f64),
        ),
        Control::Toggle => CurrentValue::Number(f64::from(argument_number(&argument) >= 0.5)),
        _ => {
            let spec = new.spec();
            CurrentValue::Number(
                spec.check(argument_number(&argument).clamp(spec.min, spec.max))
                    .unwrap_or(spec.default),
            )
        }
    }
}

/// Whether an argument kept what its values and envelope points depend on: type, control, range
/// and options.
pub(super) fn same_shape(old: &FieldDef, new: &FieldDef) -> bool {
    old.value_type == new.value_type
        && old.control == new.control
        && old.range == new.range
        && old.options == new.options
}

pub(super) fn argument_number(value: &OscArgument) -> f64 {
    match value {
        OscArgument::Float(v) => f64::from(*v),
        OscArgument::Int(v) => f64::from(*v),
        OscArgument::Bool(v) => f64::from(*v),
        OscArgument::String(_) => 0.0,
        OscArgument::Colour(v) => v.number(),
    }
}
