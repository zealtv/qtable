//! Edits to a Triggers device: its rows and its Path. A row's key is fixed when it is made, so
//! a change, a rename or a move re-points nothing: every hit and mapping of the row follows it.
//! Removing rows removes their lanes and hits on the device's track, and their mappings, in the
//! same step (the edit's report counts them), as removing a Surface's event does.
use super::{EditReport, lanes, messages};
use crate::model::*;

#[derive(Clone, Debug, PartialEq)]
pub enum TriggersEdit {
    /// Add rows, one per message, before the row `before` (at the end when None), as one step:
    /// a list typed or filled in one go is one undo. Refused whole when a message doesn't read,
    /// or when the list would pass `MAX_TRIGGER_ROWS`.
    Add {
        before: Option<EntryKey>,
        rows: Vec<NewTriggerRow>,
    },
    /// Type a row's message again (`/id 3`, `abs /lx/blackout`). Its key, its name and whether it
    /// fires on a stop stay.
    Change { row: EntryKey, text: String },
    /// Name a row; an empty name shows its message.
    Rename { row: EntryKey, name: String },
    /// Say whether a row fires when its track stops playing, as well as when it is asked to.
    SetOnStop { row: EntryKey, on: bool },
    /// Move a row before the row `before` (to the end when None).
    Move {
        row: EntryKey,
        before: Option<EntryKey>,
    },
    /// Remove rows, with their lanes, hits and mappings.
    Remove(Vec<EntryKey>),
    /// Set the device's Path, which its relative rows sit under. Typed without a leading slash,
    /// it gains one; it holds no brace (path variables stay the Surface's).
    SetPath(String),
}

/// A row to add: its message text and its name (empty for none).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewTriggerRow {
    pub name: String,
    pub text: String,
}

impl NewTriggerRow {
    /// An unnamed row sending `text`.
    pub fn message(text: impl Into<String>) -> Self {
        Self {
            name: String::new(),
            text: text.into(),
        }
    }
}

fn err(message: &str) -> ModelError {
    ModelError(message.into())
}

pub(super) fn apply(
    project: &mut Project,
    device: DeviceId,
    edit: TriggersEdit,
) -> Result<EditReport, ModelError> {
    let mut report = EditReport::default();
    let (track, found) = project
        .device(device)
        .ok_or_else(|| err("unknown device"))?;
    let track = track.id;
    let triggers = found
        .triggers()
        .ok_or_else(|| err("not a Triggers device"))?;
    let known = |key: &EntryKey| {
        triggers
            .position(key)
            .ok_or_else(|| err("the Triggers device has no such row"))
    };
    match edit {
        TriggersEdit::Add { before, rows } => {
            if rows.is_empty() {
                return Err(err("no rows to add"));
            }
            let at = match &before {
                Some(key) => known(key)?,
                None => triggers.entries.len(),
            };
            if triggers.entries.len() + rows.len() > MAX_TRIGGER_ROWS {
                return Err(ModelError(format!(
                    "a Triggers device holds at most {MAX_TRIGGER_ROWS} rows; it has {}, and \
                     this adds {}",
                    triggers.entries.len(),
                    rows.len()
                )));
            }
            let mut list = triggers.clone();
            for (offset, row) in rows.into_iter().enumerate() {
                let parsed = TriggerRow::parse(list.fresh_key(), row.name, &row.text)
                    .map_err(|e| messages::explain(project, track, &row.text, e))?;
                messages::check_references(
                    project,
                    track,
                    &row.text,
                    &parsed.block,
                    &Default::default(),
                )?;
                report.bare_reads.extend(bare_reads(&row.text));
                list.entries.insert(at + offset, parsed);
            }
            *triggers_mut(project, device)? = list;
        }
        TriggersEdit::Change { row, text } => {
            let at = known(&row)?;
            let name = triggers.entries[at].name.clone();
            let mut parsed = TriggerRow::parse(row, name, &text)
                .map_err(|e| messages::explain(project, track, &text, e))?;
            parsed.on_stop = triggers.entries[at].on_stop;
            // A row already reading what its track doesn't have may be retyped around it.
            let kept = messages::Kept::of(project, track, &triggers.entries[at].block);
            if messages::check_references(project, track, &text, &parsed.block, &kept)? {
                report.still_dangling += 1;
            }
            report.bare_reads.extend(bare_reads(&text));
            triggers_mut(project, device)?.entries[at] = parsed;
        }
        TriggersEdit::Rename { row, name } => {
            let at = known(&row)?;
            triggers_mut(project, device)?.entries[at].name = name;
        }
        TriggersEdit::SetOnStop { row, on } => {
            let at = known(&row)?;
            triggers_mut(project, device)?.entries[at].on_stop = on;
        }
        TriggersEdit::Move { row, before } => {
            let from = known(&row)?;
            if let Some(key) = &before {
                known(key)?;
            }
            if before.as_ref() == Some(&row) {
                return Ok(report);
            }
            let list = triggers_mut(project, device)?;
            let moved = list.entries.remove(from);
            let to = match &before {
                Some(key) => list.position(key).expect("checked above"),
                None => list.entries.len(),
            };
            list.entries.insert(to, moved);
        }
        TriggersEdit::Remove(rows) => {
            if rows.is_empty() {
                return Err(err("no rows to remove"));
            }
            for row in &rows {
                known(row)?;
            }
            triggers_mut(project, device)?
                .entries
                .retain(|row| !rows.contains(&row.key));
            let track = project.track_mut(track).expect("resolved above");
            lanes::remove_matching(
                track,
                |reference| reference.device == device && rows.contains(&reference.key),
                &mut report,
            );
        }
        TriggersEdit::SetPath(path) => {
            let path = Path::new(lead_with_slash(path))?;
            triggers_mut(project, device)?.path = path;
        }
    }
    Ok(report)
}

/// The device's stored list, for writing: mutable access to its track only.
fn triggers_mut(
    project: &mut Project,
    device: DeviceId,
) -> Result<&mut TriggersDevice, ModelError> {
    project
        .device_mut(device)
        .and_then(Device::triggers_mut)
        .ok_or_else(|| err("not a Triggers device"))
}
