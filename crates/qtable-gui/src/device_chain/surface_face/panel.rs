//! The open editor's one panel (decided 2026-12-23). With nothing selected it lists every message as
//! sent now; with an entry selected it holds the entry's name, its message on the display, and what can
//! be changed about the selected part; with a variable selected, the variable and the messages it fills.
use super::overview::{self, Row};
use super::view::{PANEL_WIDTH, msg};
use super::{Action, Entry, display, entry, selected, selected_variable, surface};
use crate::app::App;
use crate::control::{Button, Dropdown, Face, SizeRole, State, Text as TextKind};
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{Control, ControlId, DraftKey, SurfaceField};
use crate::info::{EntryRef, Id, Subject};
use crate::messages::Message;
use crate::style::detail;
use iced::widget::{Space, column, container, row, text};
use iced::{Element, Length};
use qtable_engine::edit::DefinitionEdit;
use qtable_engine::model::{
    DeviceId, EntryKey, FieldDef, FieldType, PathVariable, SendMode, TARGET_PATH,
};

/// The panel's width inside its padding.
pub(super) const INNER_WIDTH: f32 = PANEL_WIDTH - 2.0 * detail::PANEL_INSET as f32;

const NAME_LABEL_WIDTH: f32 = 30.0;
const NAME_WIDTH: f32 = 164.0;
const SEND_MODE_LABEL_WIDTH: f32 = 58.0;
const SEND_MODE_WIDTH: f32 = 160.0;
const VALUES_LABEL_WIDTH: f32 = 36.0;
const VALUES_WIDTH: f32 = 210.0;

pub(super) fn view<'a>(app: &'a App, id: DeviceId, location: View) -> Element<'a, Message> {
    let Some((track, surface)) = surface(app, id) else {
        return Space::new().into();
    };
    if let Some(key) = selected(app, id)
        && let Some(found) = entry(surface, &key)
    {
        return of_entry(app, id, &key, found, location);
    }
    let variable = selected_variable(app, id).and_then(|key| surface.variable(&key));
    if let Some(variable) = variable {
        let subject = Subject::SurfaceField(
            EntryRef::surface(true, track.id, id, &EntryKey(TARGET_PATH.into())),
            variable.field_key(),
        );
        return of_variable(app, id, variable, &subject, location);
    }
    let messages = overview::entries(surface).count();
    if messages == 0 {
        return words(
            app,
            "Add an event, a parameter or a variable under the face, at the right.",
        );
    }
    column![
        overview::heading(app.theme, messages, INNER_WIDTH),
        overview::view(app, id, overview::rows(surface, None)),
    ]
    .spacing(detail::DEVICE_HEADING_GAP)
    .into()
}

fn words<'a>(app: &App, words: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    let words = text(words).size(detail::TEXT_SIZE);
    words.color(app.theme.label_ink).into()
}

/// A labelled control of the panel's first row, `width` wide in all.
fn first<'a>(
    app: &App,
    (label, label_width, width): (&'static str, f32, f32),
    control: Element<'a, Message>,
) -> Element<'a, Message> {
    let labelled = app
        .controls()
        .inline(label, label_width, State::default(), control);
    container(labelled).width(width).into()
}

fn delete<'a>(app: &App, id: DeviceId, location: View) -> Element<'a, Message> {
    app.controls().button(
        Control::new(
            ControlId::action(location, "target-delete-entry", ControlOwner::Device(id)),
            Id::SurfaceDeleteEntry,
            Button {
                face: Face::Text("Delete".into()),
                latched: false,
            },
        ),
        msg(Action::Remove(id)),
    )
}

/// A text field of the first row, with what is being typed in it.
fn typed<'a>(
    app: &'a App,
    controls: crate::drafts::Controls<'_>,
    location: View,
    (key, help): (DraftKey, Id),
    stored: &'a str,
    hint: &'static str,
) -> Element<'a, Message> {
    let value = app.drafts.values.get(&key).map_or(stored, String::as_str);
    controls.text(
        Control::new(
            ControlId::field(location, key),
            help,
            TextKind {
                placeholder: hint.into(),
            },
        )
        .role(SizeRole::Fill)
        .invalid(app.drafts.errors.contains_key(&key)),
        value,
        move |v| msg(Action::Draft(key, v)),
        msg(Action::Submit(key)),
    )
}

/// The selected entry: its Name, a parameter's Send Mode, + Arg and Delete; its message; the part
/// chosen there.
fn of_entry<'a>(
    app: &'a App,
    id: DeviceId,
    key: &EntryKey,
    found: Entry<'a>,
    location: View,
) -> Element<'a, Message> {
    let (stored, fields, mode) = match found {
        Entry::Event(e) => (&e.name, &e.fields, None),
        Entry::Parameter(p) => (&p.name, &p.fields, Some(p.send_mode)),
    };
    let name_key = (DraftKey::Surface(id, SurfaceField::Name), Id::SurfaceName);
    let name = typed(
        app,
        app.controls(),
        location,
        name_key,
        stored,
        "Same as path",
    );
    let head = row![first(app, ("Name", NAME_LABEL_WIDTH, NAME_WIDTH), name)]
        .push(mode.map(|mode| {
            let modes = send_mode(app, id, key.clone(), mode, location);
            let label = ("Send Mode", SEND_MODE_LABEL_WIDTH, SEND_MODE_WIDTH);
            first(app, label, modes)
        }))
        .push(Space::new().width(Length::Fill))
        .push(add_argument(app, id, key, fields, location))
        .push(delete(app, id, location))
        .spacing(2.0 * detail::CONTROL_GAP)
        .align_y(iced::Alignment::Center);
    column![
        head,
        display::view(app, id, INNER_WIDTH),
        super::definitions::view(app, id, key, fields, mode, location),
    ]
    .spacing(detail::CONTROL_GAP)
    .into()
}

fn send_mode<'a>(
    app: &App,
    id: DeviceId,
    key: EntryKey,
    mode: SendMode,
    location: View,
) -> Element<'a, Message> {
    app.controls().dropdown(
        Control::new(
            ControlId::action(location, "target-send", ControlOwner::Device(id)),
            Id::SurfaceSend,
            Dropdown,
        )
        .belongs_to(&key)
        .role(SizeRole::Fill),
        &SendMode::ALL[..],
        Some(mode),
        move |mode| {
            let key = key.clone();
            let edit = DefinitionEdit::SetParameterSendMode { key, mode };
            msg(Action::Definition(id, edit))
        },
    )
}

fn add_argument<'a>(
    app: &App,
    id: DeviceId,
    entry: &EntryKey,
    fields: &[FieldDef],
    location: View,
) -> Element<'a, Message> {
    let edit = DefinitionEdit::AddField {
        entry: entry.clone(),
        value_type: FieldType::Float,
    };
    app.controls().button(
        Control::new(
            ControlId::action(location, "target-add-argument", ControlOwner::Device(id)),
            Id::SurfaceFieldAdd,
            Button {
                face: Face::Text("+ Arg".into()),
                latched: false,
            },
        )
        .enabled(fields.len() < FieldDef::MAX_ARGUMENTS),
        msg(Action::Definition(id, edit)),
    )
}

/// The selected variable: its Name, which renames it and rewrites its braces in the Target Path, its
/// Values (`0..48`, or `strings, brass, all`) and Delete, then the messages it fills.
fn of_variable<'a>(
    app: &'a App,
    id: DeviceId,
    variable: &'a PathVariable,
    subject: &Subject,
    location: View,
) -> Element<'a, Message> {
    let field = |field, help, stored: &'a str, hint| {
        let key = (DraftKey::Surface(id, field), help);
        typed(
            app,
            app.controls().about(subject),
            location,
            key,
            stored,
            hint,
        )
    };
    let name = field(
        SurfaceField::VariableName,
        Id::SurfaceVariableName,
        &variable.name,
        "var",
    );
    let values_key = DraftKey::Surface(id, SurfaceField::VariableValues);
    let stored = variable.values.text();
    let shown = app.drafts.values.get(&values_key).unwrap_or(&stored);
    let values = app.controls().about(subject).text(
        Control::new(
            ControlId::field(location, values_key),
            Id::SurfaceVariableValues,
            TextKind {
                placeholder: "0..3".into(),
            },
        )
        .role(SizeRole::Fill)
        .invalid(app.drafts.errors.contains_key(&values_key)),
        shown,
        move |v| msg(Action::Draft(values_key, v)),
        msg(Action::Submit(values_key)),
    );
    let head = row![
        first(app, ("Name", NAME_LABEL_WIDTH, NAME_WIDTH), name),
        first(app, ("Values", VALUES_LABEL_WIDTH, VALUES_WIDTH), values),
        Space::new().width(Length::Fill),
        delete(app, id, location),
    ]
    .spacing(2.0 * detail::CONTROL_GAP)
    .align_y(iced::Alignment::Center);
    let (fills, rows): (String, Vec<Row>) = match surface(app, id) {
        Some((_, surface)) => (
            super::message::fills(surface, variable),
            overview::rows(surface, Some(variable)),
        ),
        None => Default::default(),
    };
    let end = if rows.is_empty() { "." } else { ":" };
    let placed = surface(app, id).is_some_and(|(_, s)| super::is_placed(s, &variable.key));
    let take_out = app.controls().about(subject).button(
        Control::new(
            ControlId::action(location, "target-take-out", ControlOwner::Device(id)),
            Id::SurfaceTakeOutOfPath,
            Button {
                face: Face::Text("Remove from Path".into()),
                latched: false,
            },
        )
        .enabled(placed),
        msg(Action::TakeOutOfPath(id, variable.key.clone())),
    );
    let says = row![
        words(app, format!("One value, shared. It {fills}{end}")),
        Space::new().width(Length::Fill),
        take_out,
    ]
    .align_y(iced::Alignment::Center);
    column![head, says, overview::view(app, id, rows),]
        .spacing(detail::CONTROL_GAP)
        .into()
}
