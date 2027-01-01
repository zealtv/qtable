//! One dispatch for the closed set of stored device kinds.
use super::{
    delivery_face, lfo_face, monitor_face, particles_face, remap_face, surface_face, triggers_face,
};
use crate::{app::App, control_focus::View, messages::Message};
use iced::Element;
use qtable_engine::model::{Definitions, Device, DeviceKind};

/// The body of a device. A Surface has the generated face, a Monitor, a Delivery, a Remap, an LFO, the
/// Particles and the Triggers devices their own; a kind with no
/// face of its own (the test kind) shows an empty body, so a kind gets its parameters through
/// the seam alone.
pub(super) fn view<'a>(app: &'a App, device: &'a Device, location: View) -> Element<'a, Message> {
    if matches!(device.kind, DeviceKind::Monitor(_)) {
        return monitor_face::view(app, device, location);
    }
    if matches!(device.kind, DeviceKind::Delivery(_)) {
        return delivery_face::view(app, device, location);
    }
    if device.triggers().is_some() {
        return triggers_face::view(app, device, location);
    }
    if device.particles().is_some() {
        return particles_face::view(app, device, location);
    }
    if matches!(device.kind, DeviceKind::Remap(_)) {
        return remap_face::view(app, device, location);
    }
    if matches!(device.kind, DeviceKind::Lfo(_)) {
        return lfo_face::view(app, device, location);
    }
    match device.surface_view(&app.project().definitions) {
        Some(_) => surface_face::view(app, device, location),
        None => iced::widget::Space::new().into(),
    }
}

pub(crate) fn width(device: &Device, definitions: &Definitions) -> f32 {
    if matches!(device.kind, DeviceKind::Monitor(_)) {
        return monitor_face::width(device);
    }
    if matches!(device.kind, DeviceKind::Delivery(_)) {
        return delivery_face::width(device);
    }
    if device.triggers().is_some() {
        return triggers_face::width(device);
    }
    if device.particles().is_some() {
        return particles_face::width(device);
    }
    if matches!(device.kind, DeviceKind::Remap(_)) {
        return remap_face::width(device);
    }
    if matches!(device.kind, DeviceKind::Lfo(_)) {
        return lfo_face::FACE;
    }
    match device.surface_view(definitions) {
        // Expanding adds the entry editor and the argument inspector left of the face.
        Some(surface) if device.expanded => surface_face::open_width(surface),
        Some(surface) => surface_face::width(surface),
        None => FACELESS_WIDTH,
    }
}

/// The width of a device with no face of its own.
pub(super) const FACELESS_WIDTH: f32 = 120.0;
