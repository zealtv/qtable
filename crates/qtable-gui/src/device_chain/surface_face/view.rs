//! The expanded Surface: a rail of its own settings, the panel of what is selected, then the generated
//! face.
use super::{Action, Entry, entry, surface};
use crate::app::App;
use crate::control::device_layout::labelled;
use crate::control::path_field::Prefix;
use crate::control::rule::{Axis, Level, rule};
use crate::control::widgets::SPLIT_ARROW;
use crate::control::{Button, Face, PathField, SizeRole, State, Text as TextKind};
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{Control, ControlId, DraftKey, SurfaceField};
use crate::info::{EntryRef, Id, Subject};
use crate::messages::{EditMessage, Message};
use crate::style::detail;
use iced::widget::{Space, column, container, row};
use iced::{Element, Length};
use qtable_engine::model::{Device, DeviceId, EntryKey, OscAddress, SurfaceView, TrackId};

/// The rail's and the panel's width together, with the divider between them. The face stands right of
/// both, after a second divider that the device's width adds.
pub(in crate::device_chain) const EDITOR_WIDTH: f32 = RAIL_WIDTH + 1.0 + PANEL_WIDTH;
/// The rail of what belongs to the Surface itself, padding included.
pub(super) const RAIL_WIDTH: f32 = 126.0;
/// The panel of what is selected, wide enough for a long message on its display.
pub(super) const PANEL_WIDTH: f32 = 520.0;

/// An add button under the open face, where the closed one has its line, without + Param's arrow.
const ADD_WIDTH: f32 = 60.0;

/// The open face's width: its cells, and room for the add buttons under them.
pub(super) fn face_width(surface: SurfaceView<'_>) -> f32 {
    let adds =
        3.0 * ADD_WIDTH + SPLIT_ARROW + 2.0 * detail::CONTROL_GAP + 2.0 * detail::DEVICE_BODY_INSET;
    super::collapsed::width(surface).max(adds)
}

/// The open device's width: the rail, the panel and the face, with a divider between each two.
pub(in crate::device_chain) fn open_width(surface: SurfaceView<'_>) -> f32 {
    EDITOR_WIDTH + 1.0 + face_width(surface)
}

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
    let Some((_, surface)) = surface(app, device.id) else {
        return face;
    };
    // The rail and the panel hold still at the device's left; only the face, the thing they generate,
    // grows or shrinks at the right as arguments come and go (decided 2026-12-19: with the
    // inspector after the face it jumped a column sideways when an argument repacked the face).
    row![
        container(rail(app, device.id, surface, location))
            .width(RAIL_WIDTH)
            .height(Length::Fill)
            .padding(detail::PANEL_INSET),
        divider(app),
        container(super::panel::view(app, device.id, location))
            .width(PANEL_WIDTH)
            .height(Length::Fill)
            .padding(detail::PANEL_INSET),
        divider(app),
        container(face).width(face_width(surface)),
    ]
    .into()
}

/// What belongs to the Surface itself: its Target Path, the definition it shares, and at the foot Send
/// at Play.
fn rail<'a>(
    app: &'a App,
    id: DeviceId,
    surface: SurfaceView<'a>,
    location: View,
) -> Element<'a, Message> {
    let controls = app.controls();
    let send_at_play = surface.instance.send_at_play;
    column![target_path(app, id, surface, location)]
        .push(definition(app, id, location))
        .push(Space::new().height(Length::Fill))
        .push(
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
        )
        .spacing(detail::CONTROL_GAP)
        .into()
}

/// The Target Path. The rail is narrow, so the field holds this path alone: the Paths before it stand
/// in the panel, on the display and on every line of the list. A path longer than the field shows its
/// end, scrolls with the caret while it is edited, and is whole in the panel as it is typed.
fn target_path<'a>(
    app: &'a App,
    id: DeviceId,
    surface: SurfaceView<'a>,
    location: View,
) -> Element<'a, Message> {
    let track = surface_track(app, id);
    let key = DraftKey::Surface(id, SurfaceField::Path);
    let stored = surface.path().as_str();
    let controls = app.controls();
    let field = controls.path(
        Control::new(
            ControlId::field(location, key),
            Id::TargetPath,
            PathField {
                placeholder: "",
                prefix: Prefix::default(),
                absolute: None,
                subject: track.map(|track| Subject::TargetPath(track, id)),
                end_when_idle: true,
                flash: match super::Placed::on(app, id) {
                    Some(super::Wrote::Braces(piece)) => Some(piece.clone()),
                    Some(super::Wrote::Values(..)) | None => None,
                },
            },
        )
        .invalid(app.drafts.errors.contains_key(&key)),
        app.drafts.values.get(&key).map_or(stored, String::as_str),
        move |v| msg(Action::Draft(key, v)),
        msg(Action::Submit(key)),
        Message::Edit(EditMessage::FocusField(key)),
        None,
    );
    labelled(controls, "Target Path", State::default(), field)
}

fn surface_track(app: &App, id: DeviceId) -> Option<TrackId> {
    surface(app, id).map(|(track, _)| track.id)
}

/// The definition's name, which renames it for every Surface that uses it, under how many Surfaces do.
/// It shows only while other Surfaces use the definition: a sole user's definition has nothing to say
/// beside the device's own title.
fn definition<'a>(app: &'a App, id: DeviceId, location: View) -> Option<Element<'a, Message>> {
    let controls = app.controls();
    let header = super::shared::header(app, id).filter(super::shared::Header::is_shared)?;
    let key = DraftKey::Surface(id, SurfaceField::DefinitionName);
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
        app.drafts.values.get(&key).unwrap_or(&header.name),
        move |v| msg(Action::Draft(key, v)),
        msg(Action::Submit(key)),
    );
    Some(labelled(controls, header.label(), State::default(), field))
}

/// The buttons + Event, + Param and + Var, under the open face and as high as the closed one's line. + Param ends in
/// an arrow that lists the controls a parameter can have (decided 2026-12-30).
pub(super) fn adds<'a>(app: &'a App, id: DeviceId, location: View) -> Element<'a, Message> {
    let button = |label: &'static str, name: &'static str, help: Id| {
        Control::new(
            ControlId::action(location, name, ControlOwner::Device(id)),
            help,
            Button {
                face: Face::Text(label.into()),
                latched: false,
            },
        )
        .role(SizeRole::Row {
            height: super::message::HEIGHT,
        })
    };
    let event = app.controls().button(
        button("+ Event", "target-add-event", Id::SurfaceAddEvent),
        msg(Action::Add(id, false)),
    );
    let parameter = app.controls().split_button(
        button("+ Param", "target-add-parameter", Id::SurfaceAddParameter),
        msg(Action::Add(id, true)),
        super::definitions::new_parameter(id, ADD_WIDTH + SPLIT_ARROW),
    );
    let variable = app.controls().button(
        button("+ Var", "target-add-variable", Id::SurfaceAddVariable),
        msg(Action::AddVariable(id)),
    );
    row![
        container(event).width(ADD_WIDTH),
        parameter,
        container(variable).width(ADD_WIDTH),
    ]
    .spacing(detail::CONTROL_GAP)
    .into()
}

/// The selected entry's own path, with Absolute: its parents stand before it on the display.
pub(super) fn own_path<'a>(
    app: &'a App,
    id: DeviceId,
    key: &EntryKey,
    location: View,
) -> Option<Element<'a, Message>> {
    let (track, surface) = surface(app, id)?;
    let found = entry(surface, key)?;
    let parameter = matches!(found, Entry::Parameter(_));
    let (absolute, stored) = match super::entry_path(&found) {
        OscAddress::Absolute(text) => (true, text),
        OscAddress::Relative(text) => (false, text),
    };
    let path_key = DraftKey::Surface(id, SurfaceField::EntryPath);
    let text = app.drafts.values.get(&path_key).unwrap_or(stored);
    let controls = app.controls();
    let field = controls.path(
        Control::new(
            ControlId::field(location, path_key),
            Id::SurfaceEntryPath,
            PathField {
                placeholder: "/path",
                prefix: Prefix::default(),
                absolute: Some(absolute),
                subject: Subject::SurfaceEntry(EntryRef::surface(parameter, track.id, id, key)),
                end_when_idle: false,
                flash: None,
            },
        )
        .invalid(app.drafts.errors.contains_key(&path_key)),
        text,
        move |v| msg(Action::Draft(path_key, v)),
        msg(Action::Submit(path_key)),
        Message::Edit(EditMessage::FocusField(path_key)),
        Some(msg(Action::ToggleAbsolute(id))),
    );
    let label = if parameter {
        "Param Path"
    } else {
        "Event Path"
    };
    Some(labelled(controls, label, State::default(), field))
}
