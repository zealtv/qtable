//! One dispatch for the closed set of stored device kinds.
use super::{monitor_face, particles_face, target_face};
use crate::{app::App, control_focus::View, messages::Message};
use iced::Element;
use qtable_engine::model::{Definitions, Device, DeviceKind};

/// The body of a device. A Target has the generated face, a Monitor and the Particles device their
/// own; a kind with no
/// face of its own (the test kind) shows an empty body, so a kind gets its parameters through
/// the seam alone.
pub(super) fn view<'a>(app: &'a App, device: &'a Device, location: View) -> Element<'a, Message> {
    if matches!(device.kind, DeviceKind::Monitor(_)) {
        return monitor_face::view(app, device, location);
    }
    if device.particles().is_some() {
        return particles_face::view(app, device, location);
    }
    match device.target_view(&app.project().definitions) {
        Some(_) => target_face::view(app, device, location),
        None => iced::widget::Space::new().into(),
    }
}

pub(crate) fn width(device: &Device, definitions: &Definitions) -> f32 {
    if matches!(device.kind, DeviceKind::Monitor(_)) {
        return monitor_face::width(device);
    }
    if device.particles().is_some() {
        return particles_face::width(device);
    }
    match device.target_view(definitions) {
        // Expanding adds the entry editor left of the face and argument inspector right.
        Some(target) if device.expanded => {
            target_face::width(target) + 1.0 + target_face::EDITOR_WIDTH
        }
        Some(target) => target_face::width(target),
        None => FACELESS_WIDTH,
    }
}

/// The width of a device with no face of its own.
pub(super) const FACELESS_WIDTH: f32 = 120.0;
