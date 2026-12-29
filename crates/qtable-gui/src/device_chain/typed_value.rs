//! A dial or slider being typed at: the number field over the number alone, and the control behind
//! it, still at its value until the typing lands, as Live 12 shows a dial (observed 2026-12-23).
//! A click on the control behind lands the typing, as any click away does, and keeps the control
//! selected for the next number.
use crate::app::App;
use crate::control::{ControlKind, Dial, SizeRole, Slider, State, dial, slider, widgets::Controls};
use crate::drafts::{Control, ControlId, DraftKey, ParticlesField};
use crate::messages::Message;
use crate::style::detail;
use iced::widget::{container, mouse_area, stack, text};
use iced::{Element, Length, Size, Task};

/// The height of the field over a number.
const FIELD: f32 = dial::VALUE_HEIGHT;

/// Whether `control` is a slider or dial, which keeps its selection and its keys when a press lands
/// what is typed over it. The field there is a number box that goes by the control's own id.
pub(crate) fn is_under(app: &App, control: ControlId) -> bool {
    control.field_key().is_some_and(|draft| slides(app, draft))
        || super::surface_face::xy::is_pad(app, control)
}

/// Whether `draft` is typed over a slider or dial.
pub(crate) fn slides(app: &App, draft: DraftKey) -> bool {
    match draft {
        DraftKey::Particles(_, ParticlesField::Parameter(parameter)) => {
            super::particles_face::typed_over(parameter)
        }
        draft => super::surface_face::collapsed::slides(app, draft),
    }
}

/// Opens the field over `control` with the character typed at it. The value waits for Return or a
/// click away.
pub(crate) fn open(app: &mut App, control: ControlId, text: String) -> Task<Message> {
    match control.field_key() {
        Some(draft @ DraftKey::Particles(..)) => super::particles_face::open(app, draft, text),
        Some(draft) => super::surface_face::collapsed::open(app, draft, text),
        None => super::surface_face::xy::open(app, control, text),
    }
}

const fn role(size: Size) -> SizeRole {
    SizeRole::Fixed {
        width: size.width,
        height: size.height,
    }
}

/// How far the field covers a small knob beside its number, which leaves too little to type in. The rest
/// of the knob can still be clicked.
const OVER_KNOB: f32 = 12.0;

/// The number field over a dial that takes `area`: the number's place there, clear of the knob but for
/// `OVER_KNOB`.
fn dial_field(area: Size, form: dial::Form) -> iced::Rectangle {
    let (knob, value) = dial::parts(iced::Rectangle::with_size(area), form);
    if form == dial::Form::Beside {
        return iced::Rectangle {
            x: value.x - OVER_KNOB,
            width: value.width + OVER_KNOB,
            ..value
        };
    }
    let width = value.width.min(detail::DEVICE_NUMBER_WIDTH);
    let under = form == dial::Form::Under || value.y >= knob.y + knob.height;
    let aside = if under {
        (value.width - width) / 2.0
    } else {
        0.0
    };
    iced::Rectangle {
        x: value.x + aside,
        width,
        ..value
    }
}

pub(super) fn dial_role(area: Size, form: dial::Form) -> SizeRole {
    role(dial_field(area, form).size())
}

/// The number field over a slider that takes `area`: its right half, inside its edge, so its bar shows
/// round the field.
pub(super) fn slider_role(area: Size) -> SizeRole {
    let width = detail::DEVICE_NUMBER_WIDTH.min(area.width - 6.0);
    role(Size::new(width, FIELD))
}

/// Takes the press, which would otherwise reach the device's frame and deselect the control.
fn behind<'a, K: ControlKind + 'a>(
    controls: Controls<'_, DraftKey>,
    control: Control<K>,
) -> Element<'a, Message> {
    let selected = Message::ControlFocused(control.id);
    mouse_area(controls.canvas(control, None))
        .on_press(selected)
        .into()
}

/// `field` in the number's place on `control`, `area` large, which draws no number of its own.
pub(super) fn over_dial<'a>(
    controls: Controls<'_, DraftKey>,
    control: Control<Dial>,
    area: Size,
    field: Element<'a, Message>,
) -> Element<'a, Message> {
    let place = dial_field(area, control.kind.form);
    let padding = iced::Padding::ZERO.left(place.x).top(place.y);
    stack![
        behind(controls, control.role(role(area))),
        container(field)
            .width(area.width)
            .height(area.height)
            .padding(padding),
    ]
    .into()
}

/// `field` at the right of `control`, `area` large, where its number was, and `label` at the left.
pub(super) fn over_slider<'a>(
    controls: Controls<'_, DraftKey>,
    control: Control<Slider>,
    area: Size,
    label: String,
    field: Element<'a, Message>,
) -> Element<'a, Message> {
    let name = controls
        .readout(label, State::default())
        .wrapping(text::Wrapping::None);
    let raised = iced::Padding::ZERO.bottom(2.0);
    let name = container(name)
        .width(Length::Fill)
        .padding(raised)
        .clip(true);
    stack![
        behind(controls, control.role(role(area))),
        container(iced::widget::row![name, field].align_y(iced::Alignment::Center))
            .width(area.width)
            .height(area.height)
            .padding(iced::Padding::ZERO.left(slider::NAME_INSET).right(2.0))
            .align_y(iced::Alignment::Center),
    ]
    .into()
}
