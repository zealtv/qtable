//! Changes to a definition that several Surfaces may share, and how each Surface that uses it
//! conforms. A definition's entries and arguments are matched by key, which never changes, so a
//! change carries every user track's hits, values, lanes and envelopes across by key in the same
//! edit (decided 2026-12-06). A track the change doesn't reach is never taken for writing, so it
//! stays shared with the undo snapshot (`Track` copies on write).
//!
//! The edits of an entry's arguments are in `fields`, with what each does to one argument in
//! `argument`; `conform` carries a Surface's values and hits from one definition to another, and
//! `place` adds Surfaces on new or existing definitions.
use super::{EditReport, FieldVariable, argument_variable, lanes};
use crate::model::*;

mod argument;
mod conform;
mod fields;
mod place;
pub(super) use argument::{argument_number, default_text, numeric_default};
pub(super) use conform::{conform_user, replace};
pub use place::{NewSurface, PlacedDefinition};
pub(super) use place::{place, place_surfaces};

use conform::conform_hits;
use fields::apply_field;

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
