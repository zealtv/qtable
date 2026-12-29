//! The line at the foot of the closed face: the entry under the pointer (`hover`), else the one last
//! touched, by name, and its message as sent now, a box per argument (decided 2026-12-23). It reads
//! and never sends.
//!
//! "Last touched" is view state, one per device, never saved: a press, drag, typed value or
//! fired pad on the face. What moves a control from elsewhere (a controller, an envelope, a clip)
//! isn't a touch, though the line shows the value it gives. The line is apart from how the face draws
//! its cells: it asks only which entry was touched and what the controls show.
use super::{overview, surface};
use crate::app::App;
use crate::control::device_layout;
use crate::control::path_readout::{Boxed, Note, Sends};
use crate::control::steady::Room;
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{ControlId, SurfaceField};
use crate::info::{EntryRef, Id, Subject};
use crate::inspector::message_line::{self, Argument, ArgumentInk, Line, Value};
use crate::messages::Message;
use crate::style::detail;
use iced::Element;
use iced::widget::{container, text};
use qtable_engine::model::{
    Device, DeviceId, EntryKey, FieldKey, PathValue, PathVariable, SurfaceView, TARGET_PATH,
    TrackId, VariableKey,
};

/// The line's height, which the face's cells leave free whether the editor is open or closed, so
/// opening it moves no cell.
pub(super) const HEIGHT: f32 = device_layout::FOOT_HEIGHT;

/// What was last touched on a face.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Touched {
    Entry(EntryKey),
    Variable(VariableKey),
}

impl Touched {
    /// The owner of the face control `field` of `entry`: a variable's control is keyed under the
    /// Target Path.
    pub(super) fn of(entry: &EntryKey, field: &FieldKey) -> Self {
        if entry.0 == TARGET_PATH {
            Self::Variable(VariableKey(field.0.clone()))
        } else {
            Self::Entry(entry.clone())
        }
    }
}

pub(in crate::device_chain) fn touch(app: &mut App, device: DeviceId, touched: Touched) {
    app.device_chain.touched.insert(device, touched);
}

/// The press of a face control, named as its control id names it.
pub(crate) fn pressed(app: &mut App, device: DeviceId, field: SurfaceField) {
    let Some((_, surface)) = surface(app, device) else {
        return;
    };
    let touched = match field {
        SurfaceField::Face(true, index, _) => {
            (surface.parameters().get(index)).map(|parameter| Touched::Entry(parameter.key.clone()))
        }
        SurfaceField::Face(false, index, _) => {
            (surface.events().get(index)).map(|event| Touched::Entry(event.key.clone()))
        }
        SurfaceField::Variable(index) => {
            (surface.variables().get(index)).map(|v| Touched::Variable(v.key.clone()))
        }
        _ => None,
    };
    if let Some(touched) = touched {
        touch(app, device, touched);
    }
}

/// Forgets the touches of devices the set no longer has.
pub(super) fn reconcile(app: &mut App) {
    let mut touched = std::mem::take(&mut app.device_chain.touched);
    touched.retain(|id, _| app.project().device(*id).is_some());
    app.device_chain.touched = touched;
}

/// The value the control of `field` shows, wherever it comes from.
fn shown(
    app: &App,
    track: TrackId,
    device: DeviceId,
    entry: &EntryKey,
    field: &FieldKey,
) -> Option<f64> {
    let reference = super::collapsed::field_ref(track, device, entry, field);
    crate::parameter_gesture::shown_value(app, &reference)
}

/// The message of `entry` as sent now, with the values its controls show.
pub(super) fn of_entry(
    app: &App,
    track: TrackId,
    surface: SurfaceView<'_>,
    entry: &EntryKey,
) -> Option<Line> {
    let in_force =
        |entry: &EntryKey, field: &FieldKey| shown(app, track, surface.id(), entry, field);
    message_line::of_entry(app.project(), track, surface, entry, in_force)
}

/// The value `variable`'s control shows.
pub(super) fn variable_value(
    app: &App,
    track: TrackId,
    device: DeviceId,
    variable: &PathVariable,
) -> PathValue {
    let own_path = EntryKey(TARGET_PATH.into());
    shown(app, track, device, &own_path, &variable.field_key())
        .map_or_else(|| variable.current(), |n| variable.values.quantise(n))
}

/// What the line reads, and what stands around it; None while the pointer is on no module and nothing
/// the Surface still has was touched.
pub(in crate::device_chain) fn line(app: &App, device: DeviceId) -> Option<(Line, Boxed)> {
    let (track, surface) = surface(app, device)?;
    let track = track.id;
    match super::hover::shown(app, device)? {
        Touched::Entry(key) => {
            let line = of_entry(app, track, surface, key)?;
            let name = match super::entry(surface, key)? {
                super::Entry::Event(e) => &e.name,
                super::Entry::Parameter(p) => &p.name,
            };
            // An entry with no name goes by its path, which the address already shows.
            let name = Some(name.clone()).filter(|name| !name.is_empty());
            let boxed = Boxed {
                name,
                sends: if crate::device_chain::goes_out(app, device) {
                    Sends::Always
                } else {
                    Sends::Never
                },
                ..Boxed::default()
            };
            Some((line, boxed))
        }
        Touched::Variable(key) => {
            let variable = surface.variable(key)?;
            let value = variable_value(app, track, device, variable);
            let boxed = Boxed {
                name: Some(format!("{{ {} }}", variable.name)),
                sends: Sends::Never,
                note: Some(Note::Next(fills(surface, variable))),
                keeps_name: false,
            };
            Some((variable_line(track, device, variable, &value), boxed))
        }
    }
}

/// A variable sends nothing itself: its value alone, with no address.
fn variable_line(
    track: TrackId,
    device: DeviceId,
    variable: &PathVariable,
    value: &PathValue,
) -> Line {
    let entry = EntryRef::surface(true, track, device, &EntryKey(TARGET_PATH.into()));
    Line {
        destinations: Vec::new(),
        piece: None,
        absolute: false,
        arguments: vec![Argument {
            name: variable.name.clone(),
            tag: String::new(),
            value: Value::Line(value.text().into_owned()),
            ink: ArgumentInk::Text,
            variable: None,
            shown: None,
            room: Room::of_variable(&variable.values, None),
        }],
        trigger: None,
        editable: false,
        subject: Some(Subject::SurfaceField(entry, variable.field_key())),
        more_lines: 0,
    }
}

/// How many of the Surface's messages `variable` fills, in their address or an argument.
pub(super) fn fills(surface: SurfaceView<'_>, variable: &PathVariable) -> String {
    let (mut filled, mut all) = (0, 0);
    for entry in overview::entries(surface) {
        all += 1;
        filled += usize::from(overview::filled(surface, variable, &entry));
    }
    let messages = if all == 1 { "message" } else { "messages" };
    format!("fills {filled} of {all} {messages}")
}

pub(super) fn view<'a>(app: &'a App, device: &Device, location: View) -> Element<'a, Message> {
    let owner = ControlOwner::Device(device.id);
    let id = ControlId::action(location, "surface-message", owner);
    display(app, (id, Id::SurfaceMessage), line(app, device.id))
}

/// `line` on a display as wide as the face it stands at the foot of: "Message" while there is none.
pub(in crate::device_chain) fn display<'a>(
    app: &'a App,
    identity: (ControlId, Id),
    line: Option<(Line, Boxed)>,
) -> Element<'a, Message> {
    let theme = app.theme;
    let shown: Element<'a, Message> = match line {
        Some((line, boxed)) => message_line::boxed_readout(&app.controls(), identity, &line, boxed),
        None => container(
            text("Message")
                .size(detail::TEXT_SIZE)
                .color(theme.text_disabled),
        )
        .padding(iced::Padding::ZERO.horizontal(detail::CONTROL_GAP))
        .into(),
    };
    device_layout::foot(theme, shown)
}
