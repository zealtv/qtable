//! The Particles device's face (designed 2026-12-03): the
//! device's parameters round a picture of its points, and, once open, an editor left of it for
//! the settings the generator reads once when it is built (bounds and units, seed, id offset, the
//! message form) and for the three message templates.
//!
//! Nothing here owns model state. A parameter changes through `ProjectEdit::SetParameter`, as a
//! Surface's does (so envelopes, mappings and the automation marks work unchanged); a setting or a
//! template changes through one `ProjectEdit::SetParticles` that carries the whole settings, built
//! by `change::apply` from the stored ones, so a rejected edit leaves the device as it was and the
//! status bar says why (errors are reported only in the status bar). Text fields keep their draft
//! in `app.drafts` under `DraftKey::Particles`, like any other field, and land on Return or blur.
//!
//! The picture draws the points the engine's generator thread offers (`points`: one
//! watch held while the set has a Particles device, each shown stream read on the GUI's tick) in
//! the control layer's points display, with a cross and a ring from the values the controls show. A
//! hand can move both there (`handle`), and pointing at a point reads its message on the line at the
//! face's foot (`foot`).
//!
//! The face is the picture and three columns, Space, Points and Motion (`layout::parts`). Motion's tabs
//! choose the mode; its dials are the chosen mode's, and in Orbit Space holds Orbit's own ring and
//! centre. The other modes' parameters stay in the model, the envelopes and the mappings, which reach
//! them whatever the face shows. Ranges come from the model (`ParticleParameter::spec(bounds)`), so they
//! follow the bounds without this module knowing how.
use crate::app::App;
use crate::control::points_display::{Drag, Handle, Moved};
use crate::drafts::{ControlId, DraftKey, ParticlesField};
use iced::Task;
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::Command;
use qtable_engine::model::{
    DeviceId, DeviceRef, FieldKey, FieldRef, ParameterKey, ParameterRef, ParticleMotion,
    ParticleOutput, ParticleParameter, ParticlesDevice, ParticlesSettings, TrackId,
};
use std::collections::HashMap;

pub(crate) mod change;
mod display;
mod editor;
mod foot;
pub(super) mod layout;
pub(super) mod messages;
pub(crate) mod points;
pub(super) mod readout;
mod view;
pub(super) use view::{view, width};

/// How many columns the face lays out: what the status bar's device thumbnail draws.
pub(in crate::device_chain) fn column_count() -> usize {
    layout::COLUMNS
}

#[cfg(test)]
mod cost_tests;
#[cfg(test)]
mod editor_tests;
#[cfg(test)]
mod face_tests;
#[cfg(test)]
mod picture_tests;
#[cfg(test)]
mod tests;

/// The key of the one field a Particles parameter has.
const VALUE: &str = "value";

#[derive(Default)]
pub(crate) struct State {
    /// The part of a message chosen on each open editor's display, whose settings show under it. Never saved.
    pub part: HashMap<DeviceId, (ParticleOutput, messages::Part)>,
    /// The point under the pointer on a display, by its slot. Never saved.
    pub pointed: Option<(DeviceId, usize)>,
    /// The handle a drag on a display moves, so the controls it stands for show it. Never saved.
    pub held: Option<(DeviceId, Handle)>,
}

#[derive(Debug, Clone)]
pub(crate) enum Action {
    /// A parameter's control published a value: `true` for the final one of a gesture.
    Value(DeviceId, ParticleParameter, f64, bool),
    /// Count one down or up, from the key beside the number `ControlId` names.
    Step(DeviceId, ControlId, bool),
    /// A hand on the display's cross or ring.
    Handle(DeviceId, Drag),
    /// The pointer came onto a point of the display, by its slot, or left it.
    Point(DeviceId, Option<usize>),
    /// A text field's new text, as typed: a draft, not yet an edit.
    Draft(DraftKey, String),
    /// Return in a text field, or a nudge: lands the draft.
    Submit(DraftKey),
    /// A change of the device's settings made in one gesture (a pick, a switch, a button).
    Change(DeviceId, change::Change),
    /// Choose a part of a message on the editor's display.
    Choose(DeviceId, ParticleOutput, messages::Part),
}

pub(super) fn msg(action: Action) -> crate::messages::Message {
    crate::messages::Message::Device(super::Action::Particles(action))
}

pub(crate) fn update(app: &mut App, action: Action) -> Task<crate::messages::Message> {
    match action {
        Action::Value(device, parameter, value, release) => {
            touched(app, device, parameter);
            set_value(app, device, parameter, value, release);
        }
        Action::Step(device, number, up) => {
            touched(app, device, ParticleParameter::Count);
            step(app, device, number, up);
        }
        Action::Handle(device, drag) => handle(app, device, drag),
        Action::Point(device, slot) => points::point(app, device, slot),
        Action::Draft(key, text) => {
            app.drafts.values.insert(key, text);
            app.drafts.errors.remove(&key);
        }
        Action::Submit(key) => submit(app, key),
        Action::Change(device, change) => {
            choose(app, device);
            change_settings(app, device, &change);
        }
        Action::Choose(device, output, part) => {
            choose(app, device);
            choose_part(app, device, output, part);
        }
    }
    Task::none()
}

/// The device is the one selected, as a click on its face makes it.
fn choose(app: &mut App, device: DeviceId) {
    app.selection.devices = vec![device];
    app.selection.device_anchor = Some(device);
    crate::detail_switch::focus(app, crate::detail_switch::View::Devices);
}

/// Count one down or up from what it shows, as one edit. Its number takes the keyboard. A number still
/// being typed has landed by now, as on any press; one that was refused goes, with its error.
fn step(app: &mut App, device: DeviceId, number: ControlId, up: bool) {
    let Some((track, particles)) = particles_of(app, device) else {
        return;
    };
    let count = ParticleParameter::Count;
    let spec = count.spec(&particles.settings.bounds);
    let now = shown(app, track, device, particles, count);
    let next = crate::control::Nudge::from_spec(&spec).next(now, up, false);
    if next == now {
        app.drafts.forget(DraftKey::Particles(
            device,
            ParticlesField::Parameter(count),
        ));
        choose(app, device);
    } else {
        set_value(app, device, count, next, true);
    }
    app.control_focus.claim(number);
}

/// Selection for a control that took focus: the same as a press on it.
pub(crate) fn focused(app: &mut App, device: DeviceId, field: ParticlesField) {
    choose(app, device);
    if let ParticlesField::Parameter(parameter) = field {
        touched(app, device, parameter);
    }
}

/// A hand on the face lets go of the chosen part of a message, so that Delete doesn't take an argument the
/// hand has left. The editor's own controls keep it, Rate and Keep-alive among them.
fn touched(app: &mut App, device: DeviceId, parameter: ParticleParameter) {
    if layout::OUTPUT
        .iter()
        .all(|part| part.parameter != parameter)
    {
        clear_part(app, device);
    }
}

/// Runs one change from the editor. An argument added is the one shown next; one removed hands over to its
/// neighbour (`messages::chosen`).
fn change_settings(app: &mut App, device: DeviceId, change: &change::Change) {
    use change::Change;
    let landed = edit_settings(app, device, None, |settings| {
        change::apply(settings, change)
    });
    if !landed {
        return;
    }
    // An argument's draft goes by its place, which now holds another argument, or another kind of value.
    if let Change::On(..) | Change::Source(..) | Change::Type(..) | Change::Remove(..) = change {
        forget_drafts(app, device);
    }
    if let Change::Add(output) = *change {
        let arguments = particles_of(app, device)
            .and_then(|(_, particles)| particles.settings.template(output))
            .map_or(0, |template| template.arguments.len());
        if let Some(last) = arguments.checked_sub(1) {
            choose_part(app, device, output, messages::Part::Argument(last));
        }
    }
}

/// Shows the settings of a part of a message. What was typed, and refused, in another's goes.
fn choose_part(app: &mut App, device: DeviceId, output: ParticleOutput, part: messages::Part) {
    let before = app
        .device_chain
        .particles
        .part
        .insert(device, (output, part));
    if before != Some((output, part)) {
        forget_drafts(app, device);
    }
    app.control_focus.clear();
}

/// No part of a message is chosen: the device itself is, by its title or its face.
pub(super) fn clear_part(app: &mut App, device: DeviceId) {
    if app.device_chain.particles.part.remove(&device).is_some() {
        forget_drafts(app, device);
    }
}

/// Drops the drafts of the messages' addresses and constants.
fn forget_drafts(app: &mut App, device: DeviceId) {
    let of_a_message = |key: &DraftKey| match key {
        DraftKey::Particles(on, ParticlesField::Address(_) | ParticlesField::Constant(..)) => {
            *on == device
        }
        _ => false,
    };
    app.drafts.values.retain(|key, _| !of_a_message(key));
    app.drafts.errors.retain(|key, _| !of_a_message(key));
}

/// The reference the seam knows a parameter by.
pub(crate) fn reference(
    track: TrackId,
    device: DeviceId,
    parameter: ParticleParameter,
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

/// A drag of the cross or the ring sets the parameters it stands for, as their own controls do: the
/// same edits, so an envelope on one is overridden as by its slider, and one undo step, press to
/// release. An axis the drag hasn't moved is left alone, so an envelope on it goes on.
fn handle(app: &mut App, device: DeviceId, drag: Drag) {
    app.device_chain.particles.held = None;
    if app.map_mode.on {
        return;
    }
    clear_part(app, device);
    let Some((track, particles)) = particles_of(app, device) else {
        return;
    };
    let motion = shown_motion(app, track, device, particles);
    let [x, y, radius] = points::guided(motion);
    let bounds = particles.settings.bounds;
    let moved = |moved: Moved| match moved {
        Moved::Centre { x: across, y: down } => vec![(x, across), (y, down)],
        Moved::Ring { radius: out } => vec![(radius, Some(out))],
    };
    let default = |parameter: ParticleParameter| (parameter, Some(parameter.spec(&bounds).default));
    let (values, release) = match drag {
        Drag::Taken => (Vec::new(), false),
        Drag::To(to) => (moved(to), false),
        Drag::Ended(at) => (moved(at), true),
        Drag::Reset(Handle::Centre) => (vec![default(x), default(y)], true),
        Drag::Reset(Handle::Ring) => (vec![default(radius)], true),
    };
    let held = match drag {
        Drag::To(Moved::Centre { .. }) => Some(Handle::Centre),
        Drag::To(Moved::Ring { .. }) => Some(Handle::Ring),
        Drag::Taken | Drag::Ended(_) | Drag::Reset(_) => None,
    };
    app.device_chain.particles.held = held.map(|handle| (device, handle));
    choose(app, device);
    for (parameter, value) in values {
        if let Some(value) = value {
            let spec = parameter.spec(&bounds);
            let value = value.max(spec.min).min(spec.max);
            set_value(app, device, parameter, value, release);
        }
    }
}

/// The motion mode the face shows, so an envelope on Motion moves everything that follows it.
fn shown_motion(
    app: &App,
    track: TrackId,
    device: DeviceId,
    particles: &ParticlesDevice,
) -> ParticleMotion {
    let motion = ParticleParameter::Motion;
    ParticleMotion::from_value(shown(app, track, device, particles, motion))
}

/// The value the control of `parameter` shows: an envelope's or a hand's while one plays, else the stored one.
fn shown(
    app: &App,
    track: TrackId,
    device: DeviceId,
    particles: &ParticlesDevice,
    parameter: ParticleParameter,
) -> f64 {
    let field = reference(track, device, parameter);
    crate::parameter_gesture::shown_value(app, &field)
        .unwrap_or_else(|| particles.values.get(parameter))
}

fn set_value(
    app: &mut App,
    device: DeviceId,
    parameter: ParticleParameter,
    value: f64,
    release: bool,
) {
    let Some((track, particles)) = particles_of(app, device) else {
        return;
    };
    let spec = parameter.spec(&particles.settings.bounds);
    let value = match spec.check(value) {
        Ok(value) => value,
        Err(error) => {
            app.status.show_error(error);
            return;
        }
    };
    let field = reference(track, device, parameter);
    if release {
        app.drafts.forget(DraftKey::Particles(
            device,
            ParticlesField::Parameter(parameter),
        ));
    }
    let send = if release {
        crate::parameter_gesture::release(app, &field, value)
    } else {
        crate::parameter_gesture::drag(app, &field, value)
    };
    if send.is_some() {
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::SetParameter {
                target: field.parameter,
                values: vec![(field.field, value)],
            }),
        );
    }
    choose(app, device);
}

/// The track a Particles device sits on and its stored shape.
pub(super) fn particles_of(app: &App, device: DeviceId) -> Option<(TrackId, &ParticlesDevice)> {
    let (track, device) = app.project().device(device)?;
    Some((track.id, device.particles()?))
}

/// Runs one `SetParticles` built from the stored settings. A rejected change leaves the device as
/// it was and goes to the status bar, with `draft` (if any) marked invalid.
fn edit_settings(
    app: &mut App,
    device: DeviceId,
    draft: Option<DraftKey>,
    change: impl FnOnce(&mut ParticlesSettings) -> Result<(), String>,
) -> bool {
    let Some((_, particles)) = particles_of(app, device) else {
        return false;
    };
    let mut settings = particles.settings.clone();
    if let Err(error) = change(&mut settings) {
        app.status.show_error(error.clone());
        if let Some(key) = draft {
            app.drafts.errors.insert(key, error);
        }
        return false;
    }
    if settings == particles.settings {
        if let Some(key) = draft {
            app.drafts.forget(key);
        }
        return true;
    }
    crate::edit_actions::run_edit_report(
        app,
        Command::Edit(ProjectEdit::SetParticles { device, settings }),
        draft,
    )
    .is_some()
}

/// The name of the number box `key` is, for a refusal that gives up its text, or None for a field
/// that takes text.
pub(crate) fn number_box_name(app: &App, key: DraftKey) -> Option<String> {
    let DraftKey::Particles(device, field) = key else {
        return None;
    };
    let (_, particles) = particles_of(app, device)?;
    change::number_box_name(&particles.settings, field)
}

/// Whether typing opens a field over this parameter's control: a slider or dial shows none otherwise.
pub(super) fn typed_over(parameter: ParticleParameter) -> bool {
    use layout::Draw;
    matches!(
        layout::draw(parameter),
        Draw::Slider | Draw::Dial | Draw::SmallDial
    )
}

/// Opens the field over the slider `draft` names, holding only `text`, as on a Surface's face.
pub(super) fn open(app: &mut App, draft: DraftKey, text: String) -> Task<crate::messages::Message> {
    let DraftKey::Particles(device, _) = draft else {
        return Task::none();
    };
    let shown = particles_of(app, device).map(|(track, _)| track);
    if shown.is_none() || super::shown_track(app) != shown || app.drafts.values.contains_key(&draft)
    {
        return Task::none();
    }
    // Through the router, which makes the draft the pending field a click away commits.
    let drafted = crate::update::update(app, msg(Action::Draft(draft, text)));
    let id = draft.input_id();
    let focus = iced::widget::operation::focus(id.clone())
        .chain(iced::widget::operation::move_cursor_to_end(id));
    Task::batch([drafted, focus])
}

/// Lands a text field's draft as one edit; a rejected draft stays for correction.
pub(crate) fn submit(app: &mut App, key: DraftKey) {
    let DraftKey::Particles(device, field) = key else {
        return;
    };
    let Some(text) = app.drafts.values.get(&key).cloned() else {
        return;
    };
    if text.trim().is_empty() && number_box_name(app, key).is_some() {
        // An empty number box puts the stored value back, with no error.
        app.drafts.forget(key);
        return;
    }
    match field {
        ParticlesField::Parameter(parameter) => {
            submit_parameter(app, key, device, parameter, &text)
        }
        _ => {
            let before = particles_of(app, device).map(|(_, p)| p.settings.bounds);
            let landed = edit_settings(app, device, Some(key), |settings| {
                change::apply_text(settings, field, &text)
            });
            // After the edit, which clears the status bar's transient text on landing.
            let after = particles_of(app, device).map(|(_, p)| p.settings.bounds);
            if let (true, Some(before), Some(after)) = (landed, before, after)
                && let Some(notice) = change::slid_notice(field, &before, &after)
            {
                app.status.show(notice, crate::status::Severity::Notice);
            }
        }
    }
}

fn submit_parameter(
    app: &mut App,
    key: DraftKey,
    device: DeviceId,
    parameter: ParticleParameter,
    text: &str,
) {
    let Some((track, particles)) = particles_of(app, device) else {
        return;
    };
    let field = reference(track, device, parameter);
    let spec = parameter.spec(&particles.settings.bounds);
    let value = match spec.parse_to_nearest(text) {
        Ok(value) => value,
        Err(error) => {
            app.status.show_error(error.clone());
            app.drafts.errors.insert(key, error);
            return;
        }
    };
    let edited = crate::edit_actions::run_edit_report(
        app,
        Command::Edit(ProjectEdit::SetParameter {
            target: field.parameter.clone(),
            values: vec![(field.field.clone(), value)],
        }),
        Some(key),
    )
    .is_some();
    if edited {
        app.parameter_gesture.end(&field);
    }
}

/// Clears what the face holds when it can no longer be shown: an On Release hold on a parameter
/// of a device that is gone, drafts of fields that vanished.
pub(crate) fn reconcile(app: &mut App) {
    let gone: Vec<DraftKey> = app
        .drafts
        .values
        .keys()
        .chain(app.drafts.errors.keys())
        .filter(|key| match key {
            DraftKey::Particles(device, _) => particles_of(app, *device).is_none(),
            _ => false,
        })
        .copied()
        .collect();
    for key in gone {
        app.drafts.forget(key);
    }
    let devices: Vec<DeviceId> = app.device_chain.particles.part.keys().copied().collect();
    let pointed = app.device_chain.particles.pointed;
    if pointed.is_some_and(|(device, _)| particles_of(app, device).is_none()) {
        app.device_chain.particles.pointed = None;
    }
    for device in devices {
        if particles_of(app, device).is_none() {
            app.device_chain.particles.part.remove(&device);
        }
    }
}
