//! Typing in the Triggers face: what a submitted Path, name, message or new row does, and pastes.
use super::Action;
use super::{key, list, msg, run, scroll_id, selected};
use crate::app::App;
use crate::block_lines::refuse;
use crate::drafts::{DraftKey, TriggersField};
use crate::messages::Message;
use iced::Task;
use qtable_engine::edit::{NewTriggerRow, ProjectEdit, TriggersEdit};
use qtable_engine::engine::Command;
use qtable_engine::model::{DeviceId, fill_messages};

/// The new-row field takes the keyboard.
pub(super) fn focus_new(id: DeviceId) -> Task<Message> {
    iced::widget::operation::focus(key(id, TriggersField::Message).input_id())
}

/// After rows were added at the end: the list scrolls to them, and the field keeps the keyboard.
fn show_added(id: DeviceId) -> Task<Message> {
    let end = iced::widget::scrollable::RelativeOffset::END;
    let scroll = iced::widget::operation::snap_to(scroll_id(id), end);
    Task::batch([focus_new(id), scroll])
}

/// Return in a field, or a click away from it. An unchanged text settles its draft. The Path
/// sets the device's Path; Name renames the selected row; Message retypes it, or with no row
/// selected adds one at the end and keeps the keyboard in the field for the next.
pub(crate) fn submit(app: &mut App, draft: DraftKey) -> Task<Message> {
    let DraftKey::Triggers(id, field) = draft else {
        return Task::none();
    };
    let Some(text) = app.drafts.values.get(&draft).cloned() else {
        return Task::none();
    };
    let Some((_, list, _)) = list(app, id) else {
        app.drafts.forget(draft);
        return Task::none();
    };
    let row = selected(app, id).and_then(|key| list.row(&key).cloned());
    let settle = |app: &mut App| {
        app.drafts.forget(draft);
        Task::none()
    };
    match (field, row) {
        (TriggersField::Path, _) => {
            if text == list.path.as_str() {
                return settle(app);
            }
            run(app, id, TriggersEdit::SetPath(text), Some(draft), "Path");
        }
        (TriggersField::Name, Some(row)) => {
            if text == row.name {
                return settle(app);
            }
            run(
                app,
                id,
                TriggersEdit::Rename {
                    row: row.key,
                    name: text,
                },
                Some(draft),
                "Name",
            );
        }
        (TriggersField::Message, Some(row)) => {
            let kept = crate::block_lines::without_blanks(&text);
            if kept == crate::block_lines::text(&row.block) || kept.is_empty() {
                return settle(app);
            }
            let text = match crate::block_lines::typed(&text, Some(&row.block)) {
                Ok(text) => text,
                Err(error) => {
                    refuse(app, Some(draft), error);
                    return Task::none();
                }
            };
            // A block of several lines retypes the row whole; the engine refuses a fill group
            // in it ("a fill makes rows; type it in the new-row field"). So does the one line
            // left of a block, unchanged: it was a line of the row, so it holds no fill.
            let left = row
                .block
                .lines
                .iter()
                .any(|line| crate::block_lines::line_text(line) == kept);
            if left || crate::block_lines::lines(&kept).len() > 1 {
                run(
                    app,
                    id,
                    TriggersEdit::Change { row: row.key, text },
                    Some(draft),
                    "Message",
                );
                return Task::none();
            }
            // One line may fill: a fill of several goes in the new-row field, as new rows.
            let text = match fill_messages(&text) {
                Ok(messages) if messages.len() > 1 => {
                    let said = format!(
                        "this makes {} rows; type it in the new-row field to add them",
                        messages.len()
                    );
                    refuse(app, Some(draft), said);
                    return Task::none();
                }
                Ok(messages) => messages.into_iter().next().unwrap_or(text),
                Err(error) => {
                    refuse(app, Some(draft), error.0);
                    return Task::none();
                }
            };
            run(
                app,
                id,
                TriggersEdit::Change { row: row.key, text },
                Some(draft),
                "Message",
            );
        }
        (TriggersField::Message, None) => {
            if text.trim().is_empty() {
                return settle(app);
            }
            if add(app, id, &text, Some(draft)) {
                app.device_chain.triggers.keep_typing = true;
                return show_added(id);
            }
        }
        (TriggersField::Name | TriggersField::Fire(_), _) => return settle(app),
    }
    Task::none()
}

/// Add the rows `text` fills (one per line, a brace group making one per value) at the end, as
/// one step. A refusal reads in the status bar, and outlines `draft` when the text is its own.
fn add(app: &mut App, id: DeviceId, text: &str, draft: Option<DraftKey>) -> bool {
    let messages = match fill_messages(text) {
        Ok(messages) => messages,
        Err(error) => {
            refuse(app, draft, error.0);
            return false;
        }
    };
    let rows = messages.into_iter().map(NewTriggerRow::message).collect();
    let edit = TriggersEdit::Add { before: None, rows };
    match draft {
        Some(_) => run(app, id, edit, draft, "Message"),
        None => {
            let command = Command::Edit(ProjectEdit::EditTriggers { device: id, edit });
            crate::edit_actions::run_edit_said(app, command, "Message")
        }
    }
}

/// Cmd+V in the new-row field. The field pastes the clipboard itself, as one line with its
/// line breaks dropped; this reads the clipboard too, so `paste` can fill from its lines. A
/// selected row's field takes a paste of several lines as its own lines (`block_lines::pasted`).
///
/// Only while the field holds the keyboard: a focused field takes the key (`ignored` is false)
/// and its own paste has just made it the pending field. The click outline outlasts the
/// keyboard (Return and Escape leave it), so it doesn't say where the paste went.
pub(crate) fn paste_key(
    app: &App,
    key: &iced::keyboard::Key,
    modifiers: iced::keyboard::Modifiers,
    ignored: bool,
) -> Option<Task<Message>> {
    let paste = modifiers.command()
        && !modifiers.alt()
        && !modifiers.shift()
        && matches!(key.as_ref(), iced::keyboard::Key::Character("v" | "V"));
    let draft = app.pending_field?;
    let DraftKey::Triggers(id, TriggersField::Message) = draft else {
        return None;
    };
    if !paste || ignored || selected(app, id).is_some() {
        return None;
    }
    Some(iced::clipboard::read().map(move |text| msg(Action::Paste(draft, text))))
}

/// A paste of several lines into the new-row field makes a row of each, at the end, as one step,
/// and takes back the one line the field made of them. A paste of one line is the field's own.
pub(super) fn paste(app: &mut App, draft: DraftKey, text: &str) -> Task<Message> {
    let DraftKey::Triggers(id, TriggersField::Message) = draft else {
        return Task::none();
    };
    if text.lines().filter(|line| !line.trim().is_empty()).count() < 2 {
        return Task::none();
    }
    let joined: String = text.chars().filter(|c| !c.is_control()).collect();
    if let Some(value) = app.drafts.values.get(&draft) {
        match value.replacen(&joined, "", 1) {
            kept if kept.is_empty() => app.drafts.forget(draft),
            kept => {
                app.drafts.values.insert(draft, kept);
            }
        }
    }
    if add(app, id, text, None) {
        return show_added(id);
    }
    Task::none()
}

/// Whether the Enter that follows a submit leaves the keyboard where it is: once, after Return
/// added a row.
pub(crate) fn keeps_typing(app: &mut App) -> bool {
    std::mem::take(&mut app.device_chain.triggers.keep_typing)
}
