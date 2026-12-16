//! The Message field: the one place a message lane is typed (design of 2026-12-13, section 5).
//! It sits in the clip editor's bottom bar on Events and Overview, where Envelopes keeps its
//! choosers. With a message lane selected it shows that lane's text and Return retypes it, so
//! every hit on the lane follows; with none selected it is empty and Return adds a lane. The
//! Paths the message inherits show dim before it, as in every path field; `abs` drops them.
use super::event_editor::lanes::Identity;
use super::message_line::Line;
use super::{Message, event_editor::ClipKey, event_strip::Fields, field_key};
use crate::app::App;
use crate::control::path_field::Prefix;
use crate::control::{PathField, SizeRole};
use crate::control_focus::View;
use crate::drafts::{ClipField, Control, ControlId, DraftKey};
use crate::info::{Id, Subject};
use crate::style::detail;
use iced::widget::{Space, container, row, text};
use iced::{Element, Length};
use qtable_engine::edit::{LaneEdit, ProjectEdit};
use qtable_engine::engine::Command;
use qtable_engine::model::{MessageKey, MessageLane, PathLevel, Project, TrackId};

/// The draft key the field types into.
pub(crate) fn key(track: TrackId, slot: usize) -> DraftKey {
    field_key(track, slot, ClipField::Message)
}

/// The message lane `selected` names in the clip at `key`, while the clip still holds it.
pub(crate) fn lane<'a>(
    project: &'a Project,
    (track, slot): (TrackId, usize),
    selected: Option<&MessageKey>,
) -> Option<&'a MessageLane> {
    let selected = selected?;
    project
        .clip(track, slot)?
        .lanes
        .iter()
        .filter_map(|l| l.message())
        .find(|m| m.key == *selected)
}

/// What the field holds: the draft, else the selected lane's text, else nothing.
pub(super) fn value(
    project: &Project,
    fields: &Fields<'_>,
    selected: Option<&MessageKey>,
) -> String {
    fields
        .drafts
        .get(&key(fields.track, fields.slot))
        .cloned()
        .unwrap_or_else(|| {
            lane(project, (fields.track, fields.slot), selected)
                .map(super::lane_model::message_text)
                .unwrap_or_default()
        })
}

/// Whether typed text opts out of inherited Paths, as the engine's parser reads it.
fn absolute(text: &str) -> bool {
    text.split_whitespace().next() == Some("abs")
}

/// The bar: "Message", then what `line` says to show there, as wide as
/// `detail::MESSAGE_FIELD_WIDTH` at most (design of 2026-12-14). Nothing or a message
/// lane selected: the field. A Target event or envelope lane, its hits or points: the same
/// message read out, which takes no typing. Several lanes (no line): nothing, and no typing.
/// The row keeps its height in every state.
pub(super) fn bar(
    project: &Project,
    key: ClipKey,
    fields: &Fields<'_>,
    line: Option<&Line>,
    selected: Option<&MessageKey>,
) -> Element<'static, Message> {
    let (track, slot) = (key.track, key.slot);
    let shown: Element<'static, Message> = match line {
        Some(line) if line.editable => field(project, key, fields, selected),
        Some(line) => super::message_line::readout(
            &fields.controls,
            (track, slot),
            line,
            crate::control::path_readout::Short::Cut,
        ),
        None => Space::new().into(),
    };
    row![
        text("Message").size(detail::TEXT_SIZE),
        // A row gives its fill child an exact width; the outer container loosens it so the field
        // stops at its own width and the rest of the bar stays empty.
        container(
            container(shown)
                .width(Length::Fill)
                .max_width(detail::MESSAGE_FIELD_WIDTH)
        )
        .width(Length::Fill),
    ]
    .spacing(detail::CONTROL_GAP)
    .align_y(iced::alignment::Vertical::Center)
    .height(detail::CONTROL_HEIGHT)
    .width(Length::Fill)
    .into()
}

/// The Message field: the selected message lane's text, or empty to add one.
fn field(
    project: &Project,
    key: ClipKey,
    fields: &Fields<'_>,
    selected: Option<&MessageKey>,
) -> Element<'static, Message> {
    let (track, slot) = (key.track, key.slot);
    let draft = self::key(track, slot);
    let value = value(project, fields, selected);
    let error = crate::drafts::field_error(fields.drafts, fields.errors, draft, Ok(()));
    let subject = lane(project, (track, slot), selected).map(|lane| {
        Subject::Line(super::message_line::Source {
            track,
            slot,
            lane: Identity::Message(lane.key.clone()),
            items: Vec::new(),
        })
    });
    fields.controls.path(
        Control::new(
            ControlId::field(View::Clip, draft),
            Id::MessageField,
            PathField {
                placeholder: "/path",
                prefix: Prefix::of(project, track, PathLevel::Under, absolute(&value)),
                absolute: None,
                subject,
            },
        )
        .role(SizeRole::Fill)
        .invalid(error.is_some()),
        &value,
        move |text| Message::Draft(draft, text),
        Message::TypedLane(track, slot, value.clone()),
        Message::ControlFocused(ControlId::field(View::Clip, draft)),
        None,
    )
}

/// Return in the field (or a click outside it): an unchanged or empty text settles the draft
/// (a lane is cleared from its header, with Delete); otherwise the selected lane is retyped, or
/// a lane is added and selected. A refused message keeps its draft, outlined, and the status
/// bar alone says why. While the row reads out another lane's message, or shows nothing for
/// several lanes, it takes no typing: the draft waits, unsent, until the selection is cleared
/// (decided 2026-12-14).
pub(crate) fn submit(app: &mut App, (track, slot): (TrackId, usize), text: &str) {
    if !typing(app, track, slot) {
        return;
    }
    let draft = key(track, slot);
    let selected = selected(app, track, slot);
    let current =
        lane(app.project(), (track, slot), selected.as_ref()).map(super::lane_model::message_text);
    if text.trim().is_empty() || current.as_deref() == Some(text) {
        app.drafts.values.remove(&draft);
        app.drafts.errors.remove(&draft);
        return;
    }
    let edit = match selected {
        Some(lane) => LaneEdit::SetMessage {
            lane,
            text: text.to_owned(),
        },
        None => LaneEdit::AddMessage(text.to_owned()),
    };
    let adding = matches!(edit, LaneEdit::AddMessage(_));
    let accepted = crate::edit_actions::run_edit_report_said(
        app,
        Command::Edit(ProjectEdit::EditLane { track, slot, edit }),
        draft,
        "Message",
    )
    .is_some();
    if accepted && adding {
        select_last(app, track, slot);
    }
}

/// Whether the Message row is the field now: nothing or one message lane selected in the open
/// clip at `track` and `slot`.
fn typing(app: &App, track: TrackId, slot: usize) -> bool {
    let Some(key) = open_key(app, track, slot) else {
        return true;
    };
    let Some(clip) = app.project().clip(track, slot) else {
        return true;
    };
    super::message_line::of_selection(app.project(), &app.clip_view.editor, key, clip)
        .is_some_and(|line| line.editable)
}

/// Select the clip's newest message lane by its header, as a header press would.
fn select_last(app: &mut App, track: TrackId, slot: usize) {
    let Some(key) = open_key(app, track, slot) else {
        return;
    };
    let Some(newest) = app
        .project()
        .clip(track, slot)
        .and_then(|c| c.lanes.iter().filter_map(|l| l.message()).next_back())
        .map(|m| Identity::Message(m.key.clone()))
    else {
        return;
    };
    let editor = &mut app.clip_view.editor;
    super::event_editor::content::clear(editor);
    editor.selected = None;
    editor.point = None;
    editor.lanes = Some(super::event_editor::lanes::Selection {
        key,
        anchor: newest.clone(),
        items: vec![newest],
        headers: true,
    });
    // The new lane's text is the field's now; nothing typed for it is left to drop.
    app.clip_view.editor.message_shown = selected(app, track, slot);
}

/// The key of the clip the editor has open at `track` and `slot`.
fn open_key(app: &App, track: TrackId, slot: usize) -> Option<ClipKey> {
    let editor = &app.clip_view.editor;
    let (owner_track, owner_slot, id) = editor.owner?;
    ((owner_track, owner_slot) == (track, slot)).then_some(ClipKey {
        track,
        slot,
        id,
        epoch: editor.epoch,
    })
}

/// The selected message lane of the shown clip at `track` and `slot`.
pub(crate) fn selected(app: &App, track: TrackId, slot: usize) -> Option<MessageKey> {
    let key = open_key(app, track, slot)?;
    let clip = app.project().clip(track, slot)?;
    app.clip_view.editor.message_for(key, clip)
}

/// Capture setup for the message line (`QTABLE_CAPTURE_LINE`), on the clip the capture opened:
/// `header` selects the first row's header; `point` selects the first envelope row's header and
/// its second point, as a press on each would. A hit is the capture's startup selection.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn capture(app: &mut App, scenario: &str) {
    let Some((track, slot, _)) = app.clip_view.editor.owner else {
        return;
    };
    let Some(key) = open_key(app, track, slot) else {
        return;
    };
    let Some(clip) = app.project().clip(track, slot).cloned() else {
        return;
    };
    match scenario {
        "header" => super::event_editor::lanes::select(app, key, 0, false),
        "point" => {
            let model = super::lane_model::LaneModel::build(app.project(), track, &clip);
            let Some((row, target)) = model.rows.iter().enumerate().find_map(|(i, row)| match row
                .kind
                .identity()
            {
                Identity::Envelope(target) => Some((i, target)),
                _ => None,
            }) else {
                return;
            };
            super::event_editor::lanes::select(app, key, row, false);
            app.clip_view.editor.point = Some(super::event_editor::PointSelection {
                lane: super::event_editor::PointTarget {
                    key,
                    revision: app.project_revision(),
                    target,
                },
                index: 1,
            });
        }
        _ => {}
    }
    super::event_editor::reconcile(app);
}

#[cfg(test)]
mod tests;
