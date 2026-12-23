//! The expanded Surface: entry editor, argument inspector, then the generated face.
use super::{Action, Entry, entry, selected, surface};
use crate::app::App;
use crate::control::path_field::Prefix;
use crate::control::rule::{Axis, Level, rule};
use crate::control::{Button, Dropdown, Face, PathField, SizeRole, State, Text as TextKind};
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{Control, ControlId, DraftKey, SurfaceField};
use crate::info::{EntryRef, Id, Subject};
use crate::messages::{EditMessage, Message};
use crate::style::detail;
use iced::widget::{Column, Space, column, container, row, text};
use iced::{Element, Length};
use qtable_engine::model::{
    Device, DeviceId, EntryKey, OscAddress, PathLevel, PathVariable, SendMode, SurfaceView,
    TARGET_PATH, Track,
};

/// The combined entry editor and argument inspector width, including the divider between them.
/// The face sits right of both, after a second divider that the device's width adds.
pub(in crate::device_chain) const EDITOR_WIDTH: f32 = ENTRY_WIDTH + 1.0 + INSPECTOR_WIDTH;
/// The entry editor column, padding included.
pub(super) const ENTRY_WIDTH: f32 = 270.0;
/// The argument inspector: its pairs of 56 px labels and 72 px choices need a 260 px row.
pub(super) const INSPECTOR_WIDTH: f32 = 284.0;
/// Label column of the entry editor; wide enough for "Target Path" and "Param Path".
const ENTRY_LABEL_WIDTH: f32 = 64.0;
/// The label column inside the dependants bracket, shorter by the bracket's indent so the
/// entry's fields start where Target Path's does.
const BRACKETED_LABEL_WIDTH: f32 =
    ENTRY_LABEL_WIDTH - crate::control::device_layout::DEPENDANTS_INDENT;

pub(super) fn msg(action: Action) -> Message {
    Message::Device(crate::device_chain::Action::Surface(action))
}

/// A 1 px vertical rule between two areas of the expanded Surface.
fn divider<'a>(app: &App) -> Element<'a, Message> {
    rule(&app.theme, Axis::Vertical, Level::Deep)
}

pub(in crate::device_chain) fn view<'a>(
    app: &'a App,
    device: &'a Device,
    location: View,
) -> Element<'a, Message> {
    let face = super::collapsed::view(app, device, location);
    if !device.expanded {
        return face;
    }
    let Some((track, surface)) = surface(app, device.id) else {
        return face;
    };
    let chosen = selected(app, device.id);
    let found = chosen
        .as_ref()
        .and_then(|k| entry(surface, k).map(|e| (k, e)));
    // A selected variable shows its Name and Values; the argument inspector stays empty.
    let variable = super::selected_variable(app, device.id)
        .and_then(|key| surface.variable(&key))
        .filter(|_| found.is_none());
    let entries = entries(
        app,
        device,
        track,
        surface,
        (found.as_ref(), variable),
        location,
    );
    let inspector = match found {
        Some((key, found)) => inspector(app, device.id, key, found, location),
        None => Space::new().into(),
    };
    // Both editors hold still at the device's left; only the face, the thing they generate,
    // grows or shrinks at the right as arguments come and go (decided 2026-12-19: with the
    // inspector after the face it jumped a column sideways when an argument repacked the face).
    row![
        container(entries)
            .width(ENTRY_WIDTH)
            .height(Length::Fill)
            .padding(detail::PANEL_INSET),
        divider(app),
        container(inspector)
            .width(INSPECTOR_WIDTH)
            .height(Length::Fill)
            .padding(detail::PANEL_INSET),
        divider(app),
        container(face).width(super::collapsed::width(surface)),
    ]
    .into()
}

/// How the entry editor's rows stand: the height of one with an inline label, and the gap between
/// two rows.
#[derive(Clone, Copy)]
struct Rows {
    height: f32,
    gap: f32,
}

impl Rows {
    const USUAL: Self = Self {
        height: detail::INLINE_ROW_HEIGHT,
        gap: detail::CONTROL_GAP,
    };
    /// Seven rows in 152 px.
    const CLOSE: Self = Self {
        height: detail::CONTROL_HEIGHT,
        gap: detail::DEVICE_ROW_GAP,
    };
}

/// The entry editor column: the Target Path, the adds, then the selected entry's Name, Path
/// and Send Mode, or the selected variable's Name and Values. At the foot, below the entry's
/// bracket, Send at Play (the Surface's own switch) stands beside Delete.
/// Inline labels keep six rows in the 153 px between the insets; the Definition row of a shared
/// definition is a seventh, so they then stand closer (`Rows::CLOSE`). The width leaves room for
/// the parent path beside Absolute.
fn entries<'a>(
    app: &'a App,
    device: &'a Device,
    track: &'a Track,
    surface: SurfaceView<'a>,
    (found, variable): (Option<&(&EntryKey, Entry<'a>)>, Option<&'a PathVariable>),
    location: View,
) -> Element<'a, Message> {
    let id = device.id;
    let controls = app.controls();
    let state = State::default();
    let path_key = DraftKey::Surface(id, SurfaceField::Path);
    let path_text = app
        .drafts
        .values
        .get(&path_key)
        .cloned()
        .unwrap_or_else(|| surface.path().as_str().to_owned());
    let path = controls.inline(
        "Target Path",
        ENTRY_LABEL_WIDTH,
        state,
        controls.path(
            Control::new(
                ControlId::field(location, path_key),
                Id::TargetPath,
                PathField {
                    placeholder: "",
                    prefix: Prefix::of(app.project(), track.id, PathLevel::Under, false),
                    absolute: None,
                    subject: Subject::TargetPath(track.id, id),
                },
            )
            .invalid(app.drafts.errors.contains_key(&path_key)),
            &path_text,
            move |v| msg(Action::Draft(path_key, v)),
            msg(Action::Submit(path_key)),
            Message::Edit(EditMessage::FocusField(path_key)),
            None,
        ),
    );
    let definition = definition_row(app, id, location);
    let rows = if definition.is_some() {
        Rows::CLOSE
    } else {
        Rows::USUAL
    };
    let path = path.height(rows.height);
    let button = |label: &'static str, name: &'static str, help: Id, action: Action, on: bool| {
        controls.button(
            Control::new(
                ControlId::action(location, name, ControlOwner::Device(id)),
                help,
                Button {
                    face: Face::Text(label.into()),
                    latched: false,
                },
            )
            .role(SizeRole::Fill)
            .enabled(on),
            msg(action),
        )
    };
    let adds = row![
        button(
            "+ Event",
            "target-add-event",
            Id::SurfaceAddEvent,
            Action::Add(id, false),
            true
        ),
        button(
            "+ Param",
            "target-add-parameter",
            Id::SurfaceAddParameter,
            Action::Add(id, true),
            true
        ),
        button(
            "+ Var",
            "target-add-variable",
            Id::SurfaceAddVariable,
            Action::AddVariable(id),
            true
        ),
    ]
    .spacing(detail::CONTROL_GAP);
    let mut body = column![adds].spacing(rows.gap);
    if let Some((key, found)) = found {
        body = properties(app, track, id, key, *found, location, rows, body);
    } else if let Some(variable) = variable {
        body = variable_properties(app, track, id, variable, location, rows, body);
    } else {
        body = body.push(
            text("Select an event, parameter or variable on the face, or add one")
                .size(detail::TEXT_SIZE)
                .color(app.theme.text_disabled),
        );
    }
    let attached = found.is_none_or(|(_, entry)| match entry {
        Entry::Event(e) => matches!(e.path, OscAddress::Relative(_)),
        Entry::Parameter(p) => matches!(p.path, OscAddress::Relative(_)),
    });
    let send_at_play = surface.instance.send_at_play;
    let foot = row![
        controls.button(
            Control::new(
                ControlId::action(location, "surface-send-at-play", ControlOwner::Device(id)),
                Id::SurfaceSendAtPlay,
                Button {
                    face: Face::Text("Send at Play".into()),
                    latched: true,
                },
            )
            .role(SizeRole::Fill)
            .lit(send_at_play),
            msg(Action::SendAtPlay(id, !send_at_play)),
        ),
        button(
            "Delete",
            "target-delete-entry",
            Id::SurfaceDeleteEntry,
            Action::Remove(id),
            found.is_some() || variable.is_some(),
        ),
    ]
    .spacing(detail::CONTROL_GAP);
    column![]
        .push(definition)
        .push(path)
        .push(crate::control::device_layout::dependants(
            app.theme, attached, body,
        ))
        .push(foot)
        .spacing(rows.gap)
        .into()
}

/// The header's width for "used by 12 Surfaces" at the editor's text size.
pub(super) const USED_BY_WIDTH: f32 = 96.0;

/// The header: the definition's name, which renames it for every Surface that uses it, and at
/// its right how many Surfaces do ("used by 3 Surfaces"). It shows only while other Surfaces use
/// the definition: a sole user's definition has nothing to say beside the device's own title.
fn definition_row<'a>(app: &'a App, id: DeviceId, location: View) -> Option<Element<'a, Message>> {
    let controls = app.controls();
    let state = State::default();
    let header = super::shared::header(app, id).filter(super::shared::Header::is_shared)?;
    let key = DraftKey::Surface(id, SurfaceField::DefinitionName);
    let name = app
        .drafts
        .values
        .get(&key)
        .cloned()
        .unwrap_or_else(|| header.name.clone());
    let field = controls.text(
        Control::new(
            ControlId::field(location, key),
            Id::DefinitionName,
            TextKind {
                placeholder: qtable_engine::model::SURFACE_NAME.into(),
            },
        )
        .role(SizeRole::Fill)
        .invalid(app.drafts.errors.contains_key(&key)),
        &name,
        move |v| msg(Action::Draft(key, v)),
        msg(Action::Submit(key)),
    );
    let used_by = container(
        controls
            .readout(header.used_by(), state)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .width(USED_BY_WIDTH)
    .align_x(iced::alignment::Horizontal::Right)
    .clip(true);
    Some(
        controls
            .inline(
                "Definition",
                ENTRY_LABEL_WIDTH,
                state,
                row![field, used_by]
                    .spacing(detail::CONTROL_GAP)
                    .align_y(iced::Alignment::Center),
            )
            .height(Rows::CLOSE.height)
            .into(),
    )
}

/// Pushes the selected entry's Name, Path and (for a parameter) Send Mode onto `body`.
#[allow(clippy::too_many_arguments)]
fn properties<'a>(
    app: &'a App,
    track: &'a Track,
    id: DeviceId,
    key: &EntryKey,
    found: Entry<'a>,
    location: View,
    rows: Rows,
    mut body: Column<'a, Message>,
) -> Column<'a, Message> {
    let controls = app.controls();
    let state = State::default();
    let draft = |field: SurfaceField, stored: String| {
        let key = DraftKey::Surface(id, field);
        (
            key,
            app.drafts.values.get(&key).cloned().unwrap_or(stored),
            app.drafts.errors.contains_key(&key),
        )
    };
    let (name, path, parameter) = match found {
        Entry::Event(e) => (&e.name, &e.path, None),
        Entry::Parameter(p) => (&p.name, &p.path, Some(p)),
    };
    let subject = Subject::SurfaceEntry(EntryRef::surface(parameter.is_some(), track.id, id, key));
    let (name_key, name_text, name_bad) = draft(SurfaceField::Name, name.clone());
    body = body.push(
        controls
            .inline(
                "Name",
                BRACKETED_LABEL_WIDTH,
                state,
                controls.text(
                    Control::new(
                        ControlId::field(location, name_key),
                        Id::SurfaceName,
                        TextKind {
                            placeholder: "Same as path".into(),
                        },
                    )
                    .role(SizeRole::Fill)
                    .invalid(name_bad),
                    &name_text,
                    move |v| msg(Action::Draft(name_key, v)),
                    msg(Action::Submit(name_key)),
                ),
            )
            .height(rows.height),
    );
    let (absolute, text_now) = match path {
        OscAddress::Absolute(t) => (true, t.clone()),
        OscAddress::Relative(t) => (false, t.clone()),
    };
    let (path_key, path_text, path_bad) = draft(SurfaceField::EntryPath, text_now);
    body = body.push(
        controls
            .inline(
                if parameter.is_some() {
                    "Param Path"
                } else {
                    "Event Path"
                },
                BRACKETED_LABEL_WIDTH,
                state,
                controls.path(
                    Control::new(
                        ControlId::field(location, path_key),
                        Id::SurfaceEntryPath,
                        PathField {
                            placeholder: "/path",
                            prefix: Prefix::of(
                                app.project(),
                                track.id,
                                PathLevel::Device(id),
                                absolute,
                            ),
                            absolute: Some(absolute),
                            subject,
                        },
                    )
                    .invalid(path_bad),
                    &path_text,
                    move |v| msg(Action::Draft(path_key, v)),
                    msg(Action::Submit(path_key)),
                    Message::Edit(EditMessage::FocusField(path_key)),
                    Some(msg(Action::ToggleAbsolute(id))),
                ),
            )
            .height(rows.height),
    );
    if let Some(parameter) = parameter {
        let key = key.clone();
        body = body.push(
            controls
                .inline(
                    "Send",
                    BRACKETED_LABEL_WIDTH,
                    state,
                    controls.dropdown(
                        Control::new(
                            ControlId::action(location, "target-send", ControlOwner::Device(id)),
                            Id::SurfaceSend,
                            Dropdown,
                        )
                        .role(SizeRole::Fill),
                        &SendMode::ALL[..],
                        Some(parameter.send_mode),
                        move |mode| {
                            msg(Action::Definition(
                                id,
                                qtable_engine::edit::DefinitionEdit::SetParameterSendMode {
                                    key: key.clone(),
                                    mode,
                                },
                            ))
                        },
                    ),
                )
                .height(rows.height),
        );
    }
    body
}

/// Pushes the selected variable's Name and Values onto `body`. The Name renames it and
/// rewrites its braces in the Target Path; Values takes `0..48` or `strings, brass, all`.
#[allow(clippy::too_many_arguments)]
fn variable_properties<'a>(
    app: &'a App,
    track: &'a Track,
    id: DeviceId,
    variable: &'a PathVariable,
    location: View,
    rows: Rows,
    body: Column<'a, Message>,
) -> Column<'a, Message> {
    let controls = app.controls();
    let state = State::default();
    let entry = EntryRef::surface(true, track.id, id, &EntryKey(TARGET_PATH.into()));
    let subject = Subject::SurfaceField(entry, variable.field_key());
    let row = |label: &'static str, field: SurfaceField, help: Id, stored: String, hint: &str| {
        let key = DraftKey::Surface(id, field);
        let value = app.drafts.values.get(&key).cloned().unwrap_or(stored);
        controls
            .inline(
                label,
                BRACKETED_LABEL_WIDTH,
                state,
                controls.about(&subject).text(
                    Control::new(
                        ControlId::field(location, key),
                        help,
                        TextKind {
                            placeholder: hint.to_owned().into(),
                        },
                    )
                    .role(SizeRole::Fill)
                    .invalid(app.drafts.errors.contains_key(&key)),
                    &value,
                    move |v| msg(Action::Draft(key, v)),
                    msg(Action::Submit(key)),
                ),
            )
            .height(rows.height)
    };
    body.push(row(
        "Name",
        SurfaceField::VariableName,
        Id::SurfaceVariableName,
        variable.name.clone(),
        "var",
    ))
    .push(row(
        "Values",
        SurfaceField::VariableValues,
        Id::SurfaceVariableValues,
        variable.values.text(),
        "0..3",
    ))
}

/// The argument inspector: the selected entry's tabs and the chosen argument's properties.
fn inspector<'a>(
    app: &'a App,
    id: DeviceId,
    key: &EntryKey,
    found: Entry<'a>,
    location: View,
) -> Element<'a, Message> {
    let (definitions, mode) = match found {
        Entry::Event(e) => (&e.fields, None),
        Entry::Parameter(p) => (&p.fields, Some(p.send_mode)),
    };
    super::definitions::view(app, id, key, definitions, mode, location)
}
