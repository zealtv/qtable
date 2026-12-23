//! A dial or slider being typed at: the number field over the number alone, and the control behind
//! it, still at its value until the typing lands, as Live 12 shows a dial (observed 2026-12-23).
//! A click on the control behind lands the typing, as any click away does, and keeps the control
//! selected for the next number.
use crate::app::App;
use crate::control::{ControlKind, Dial, SizeRole, Slider, State, dial, widgets::Controls};
use crate::drafts::{Control, ControlId, DraftKey, ParticlesField};
use crate::messages::Message;
use crate::style::detail;
use iced::widget::{container, mouse_area, stack, text};
use iced::{Element, Length};

/// The number's place under a dial's knob, clear of the arc.
const DIAL_FIELD: iced::Size = iced::Size::new(dial::WIDTH - 4.0, 16.0);
/// The right half of a slider, inside its edge, so its bar shows round the field.
const SLIDER_FIELD: iced::Size = iced::Size::new(detail::DEVICE_NUMBER_WIDTH, 16.0);

/// Whether `control` is a slider or dial, which keeps its selection and its keys when a press lands
/// what is typed over it. The field there is a number box that goes by the control's own id.
pub(crate) fn is_under(app: &App, control: ControlId) -> bool {
    match control.field_key() {
        Some(DraftKey::Particles(_, ParticlesField::Parameter(parameter))) => {
            super::particles_face::typed_over(parameter)
        }
        Some(draft) => super::surface_face::collapsed::slides(app, draft),
        None => false,
    }
}

const fn role(size: iced::Size) -> SizeRole {
    SizeRole::Fixed {
        width: size.width,
        height: size.height,
    }
}

/// The number field's size over a dial or a slider.
pub(super) const fn field_role(dial: bool) -> SizeRole {
    role(if dial { DIAL_FIELD } else { SLIDER_FIELD })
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

/// `field` in the number's place under `control`, which draws no number of its own.
pub(super) fn over_dial<'a>(
    controls: Controls<'_, DraftKey>,
    control: Control<Dial>,
    field: Element<'a, Message>,
) -> Element<'a, Message> {
    stack![
        behind(controls, control),
        container(field)
            .width(dial::WIDTH)
            .height(dial::HEIGHT)
            .padding(iced::Padding::ZERO.bottom(1.0))
            .align_x(iced::Alignment::Center)
            .align_y(iced::Alignment::End),
    ]
    .into()
}

/// `field` at the right of `control`, where its number was, and `label` at the left.
pub(super) fn over_slider<'a>(
    controls: Controls<'_, DraftKey>,
    control: Control<Slider>,
    label: String,
    field: Element<'a, Message>,
) -> Element<'a, Message> {
    let name = controls
        .readout(label, State::default())
        .wrapping(text::Wrapping::None);
    let name = container(name).width(Length::Fill).clip(true);
    stack![
        behind(controls, control),
        container(iced::widget::row![name, field].align_y(iced::Alignment::Center))
            .width(detail::DEVICE_CONTROL_WIDTH)
            .height(detail::CONTROL_HEIGHT)
            .padding(iced::Padding::ZERO.left(4.0).right(2.0))
            .align_y(iced::Alignment::Center),
    ]
    .into()
}
