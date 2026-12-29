//! The Delivery's face (designed 2026-12-29): a key for Changes Only and one for Resend, the Send All pad, and a
//! line at the foot with how many messages came in and went out in the last second. Open, a rail holds what it
//! acts on and what it does with hits, and a panel what counts as a repeat, when one passes again, and how often
//! and how far apart a value is said.
//!
//! The switches and their numbers are parameters: a hand sets them through `ProjectEdit::SetParameter`, as on
//! any face, so lanes, mappings and the automation marks work. The rest is settings, which one
//! `ProjectEdit::SetDelivery` replaces whole.
//!
//! What the foot line counts and the Messages field lists is what reached the device at its place in the chain
//! (`Engine::flow`, `Engine::passing`), read on the GUI's tick.
use crate::app::App;
use crate::control::pick_field::Passing;
use crate::drafts::{DeliveryField, DraftKey};
use crate::messages::Message;
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::Command;
use qtable_engine::model::{
    DeliveryDevice, DeliveryHits, DeliveryParameter, DeliverySettings, DeviceId, DeviceKind,
    DeviceRef, EntryKey, EventRef, FieldKey, FieldRef, ParameterKey, ParameterRef, Pick, Project,
    TrackId,
};
use qtable_engine::sent::Flow;
use std::collections::HashMap;

mod view;
pub(super) use view::{view, width};

#[cfg(test)]
mod tests;

/// The key of the one field a parameter has.
const VALUE: &str = "value";

/// What each Delivery of the shown track last met.
#[derive(Default)]
pub(crate) struct State {
    feeds: HashMap<DeviceId, Feed>,
}

#[derive(Default)]
struct Feed {
    /// Every address that reached the device, the newest first, while it is open.
    passing: Vec<Passing>,
    /// None while nothing has reached it.
    flow: Option<Flow>,
}

#[derive(Debug, Clone)]
pub(crate) enum Action {
    Draft(DraftKey, String),
    Submit(DraftKey),
    /// An address of the Messages field's list.
    Choose(DeviceId, String),
    Hits(DeviceId, DeliveryHits),
    /// A key pressed, or a number's double-click: the value it takes.
    Set(DeviceId, DeliveryParameter, f64),
    SendAll(DeviceId),
}

pub(super) fn msg(action: Action) -> Message {
    Message::Device(super::Action::Delivery(action))
}

/// The device's track and settings, while it is a Delivery.
pub(crate) fn delivery_of(
    project: &Project,
    device: DeviceId,
) -> Option<(TrackId, &DeliveryDevice)> {
    let (track, device) = project.device(device)?;
    match &device.kind {
        DeviceKind::Delivery(delivery) => Some((track.id, delivery)),
        _ => None,
    }
}

/// The reference the seam knows a parameter by.
pub(crate) fn reference(
    track: TrackId,
    device: DeviceId,
    parameter: DeliveryParameter,
) -> FieldRef {
    FieldRef {
        parameter: ParameterRef {
            track,
            device: DeviceRef::Chain(device),
            key: ParameterKey(parameter.key().into()),
        },
        field: FieldKey(VALUE.into()),
    }
}

/// A parameter as it stands: a lane's or a hand's while one has it, else the stored one.
fn shown(
    app: &App,
    (track, delivery): (TrackId, &DeliveryDevice),
    device: DeviceId,
    parameter: DeliveryParameter,
) -> f64 {
    crate::parameter_gesture::shown_value(app, &reference(track, device, parameter))
        .unwrap_or_else(|| delivery.value(parameter))
}

/// What the light of the Send All pad goes by.
pub(crate) fn send_all_event(device: DeviceId) -> EventRef {
    EventRef {
        device,
        key: EntryKey("send-all".into()),
    }
}

// ---- what passes ----

/// On the GUI's tick: read what reached each Delivery of the shown track, while it is on.
pub(crate) fn poll(app: &mut App) {
    let shown = super::shown_track(app).and_then(|id| app.project().track(id));
    let on: Vec<_> = shown.map_or_else(Vec::new, |track| {
        (track.devices.iter())
            .filter(|device| matches!(device.kind, DeviceKind::Delivery(_)))
            .filter(|device| super::shown_on(app, device))
            .map(|device| (device.id, device.expanded))
            .collect()
    });
    for (device, open) in on {
        let flow = app.engine.flow(device);
        let passing = if open {
            app.engine.passing(device)
        } else {
            Vec::new()
        };
        take(app, device, flow, &passing);
    }
}

/// Take in what has passed `device`.
pub(crate) fn take(
    app: &mut App,
    device: DeviceId,
    flow: Option<Flow>,
    passing: &[qtable_engine::sent::Passing],
) {
    let passing = passing.iter().map(|passing| Passing {
        address: passing.address.clone(),
        arguments: super::monitor_face::args_text(&passing.args),
    });
    let feed = Feed {
        passing: passing.collect(),
        flow,
    };
    app.device_chain.delivery.feeds.insert(device, feed);
}

impl State {
    fn passing(&self, device: DeviceId) -> &[Passing] {
        self.feeds.get(&device).map_or(&[], |feed| &feed.passing)
    }

    fn flow(&self, device: DeviceId) -> Option<Flow> {
        self.feeds.get(&device)?.flow
    }

    /// How many of the addresses that passed `path` picks; None while it is no path.
    fn picked(&self, device: DeviceId, path: &str) -> Option<usize> {
        let pick = Pick::parse(&Pick::tidy(path)).ok()?;
        let passing = self.passing(device).iter();
        Some(passing.filter(|p| pick.picks(&p.address)).count())
    }
}

// ---- edits ----

pub(crate) fn update(app: &mut App, action: Action) {
    match action {
        Action::Draft(key, text) => {
            app.drafts.values.insert(key, text);
            app.drafts.errors.remove(&key);
        }
        Action::Submit(key) => submit(app, key),
        Action::Choose(device, address) => {
            choose(app, device);
            let messages = DraftKey::Delivery(device, DeliveryField::Messages);
            app.drafts.forget(messages);
            change(app, device, None, |settings| settings.messages = address);
        }
        Action::Hits(device, hits) => {
            choose(app, device);
            change(app, device, None, |settings| settings.hits = hits);
        }
        Action::Set(device, parameter, value) => {
            choose(app, device);
            set(app, device, parameter, value);
        }
        Action::SendAll(device) => {
            choose(app, device);
            crate::edit_actions::execute(app, Command::SendAll { device });
        }
    }
}

/// The device is the one selected, as a click on its face makes it.
pub(crate) fn choose(app: &mut App, device: DeviceId) {
    app.selection.devices = vec![device];
    app.selection.device_anchor = Some(device);
    crate::detail_switch::focus(app, crate::detail_switch::View::Devices);
}

/// One edit of the settings. A refused one leaves `draft` in its field, marked.
fn change(
    app: &mut App,
    device: DeviceId,
    draft: Option<DraftKey>,
    change: impl FnOnce(&mut DeliverySettings),
) {
    let Some((_, delivery)) = delivery_of(app.project(), device) else {
        return;
    };
    let mut settings = delivery.settings();
    change(&mut settings);
    let set = ProjectEdit::SetDelivery { device, settings };
    crate::edit_actions::run_edit_report(app, Command::Edit(set), draft);
}

/// Set a parameter as a hand on any automated control does, taking it from a lane that plays.
fn set(app: &mut App, device: DeviceId, parameter: DeliveryParameter, value: f64) {
    let Some((track, _)) = delivery_of(app.project(), device) else {
        return;
    };
    let field = reference(track, device, parameter);
    app.drafts.forget(DraftKey::Delivery(
        device,
        DeliveryField::Parameter(parameter),
    ));
    if crate::parameter_gesture::release(app, &field, value).is_some() {
        let values = vec![(field.field, value)];
        let target = field.parameter;
        let set = ProjectEdit::SetParameter { target, values };
        crate::edit_actions::run_edit(app, Command::Edit(set));
    }
}

/// What the status bar calls a number box whose refused text is given up.
pub(crate) fn number_box_name(field: DeliveryField) -> Option<String> {
    match field {
        DeliveryField::Messages => None,
        DeliveryField::KeyArguments => Some("Key Arguments".into()),
        DeliveryField::Parameter(parameter) => Some(parameter.spec().name.into_owned()),
    }
}

/// Lands a field's text as one edit. A refused one stays for correction.
pub(crate) fn submit(app: &mut App, key: DraftKey) {
    let DraftKey::Delivery(device, field) = key else {
        return;
    };
    let Some(text) = app.drafts.values.get(&key).cloned() else {
        return;
    };
    if text.trim().is_empty() && field != DeliveryField::Messages {
        // An empty number box puts the stored value back, with no error.
        app.drafts.forget(key);
        return;
    }
    let number = match field {
        DeliveryField::Messages => {
            let messages = Pick::tidy(&text);
            change(app, device, Some(key), |settings| {
                settings.messages = messages
            });
            return;
        }
        DeliveryField::KeyArguments => key_arguments(&text).map(|count| {
            change(app, device, Some(key), |settings| {
                settings.key_arguments = count
            });
        }),
        DeliveryField::Parameter(parameter) => parameter
            .spec()
            .parse_to_nearest(&text)
            .map(|value| set(app, device, parameter, value)),
    };
    if let Err(error) = number {
        app.status.show_error(error.clone());
        app.drafts.errors.insert(key, error);
    }
}

/// A count as it is typed: past the most there may be, it is the most.
fn key_arguments(text: &str) -> Result<u8, String> {
    let most = DeliveryDevice::MAX_KEY_ARGUMENTS;
    let count = text.trim().parse::<u64>();
    let count = count.map_err(|_| format!("Enter a whole number from 0 to {most}"))?;
    Ok(count.min(u64::from(most)) as u8)
}

/// Drops what was typed on a device that has gone, and what it last met.
pub(crate) fn reconcile(app: &mut App) {
    let project = app.engine.project();
    let there = |device: DeviceId| delivery_of(project, device).is_some();
    let feeds = &mut app.device_chain.delivery.feeds;
    feeds.retain(|device, _| there(*device));
    let held = |key: &DraftKey| match key {
        DraftKey::Delivery(device, _) => there(*device),
        _ => true,
    };
    app.drafts.values.retain(|key, _| held(key));
    app.drafts.errors.retain(|key, _| held(key));
}
