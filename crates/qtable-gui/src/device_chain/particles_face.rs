//! The Particles device's face (designed 2026-12-03): the
//! device's parameters in cells on the device guideline's grid, and, once expanded, an editor for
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
//! The View cell's display draws the points the engine's generator thread offers (`points`: one
//! watch held while the set has a Particles device, each shown stream read on the GUI's tick) in
//! the control layer's points display, with guides from the values the controls show.
//!
//! The face is four cells: Points, Space, Motion and View. The Motion cell shows the chosen
//! mode's parameters as a page and holds its chooser in its title strip; every cell fills the
//! body's height, so choosing a mode moves nothing outside the cell and changes nothing in its
//! size. The other modes' parameters stay in the model, the envelopes and the mappings, which
//! reach them whatever the face shows (`layout::COLUMNS`). Ranges come from the model
//! (`ParticleParameter::spec(bounds)`), so they follow the bounds without this module knowing
//! how.
use crate::app::App;
use crate::drafts::{DraftKey, ParticlesField};
use iced::Task;
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::Command;
use qtable_engine::model::{
    DeviceId, DeviceRef, FieldKey, FieldRef, ParameterKey, ParameterRef, ParticleOutput,
    ParticleParameter, ParticlesSettings, TrackId,
};
use std::collections::HashMap;

pub(crate) mod change;
mod display;
mod editor;
pub(super) mod layout;
pub(crate) mod points;
pub(super) mod readout;
mod view;
pub(super) use view::{view, width};

/// How many columns of cells the face lays out: what the status bar's device thumbnail draws.
pub(in crate::device_chain) fn column_count() -> usize {
    layout::COLUMNS.len()
}

#[cfg(test)]
mod tests;

/// The key of the one field a Particles parameter has.
const VALUE: &str = "value";

#[derive(Default)]
pub(crate) struct State {
    /// The template each device's editor shows; the Update template until another is chosen.
    pub template: HashMap<DeviceId, ParticleOutput>,
}

#[derive(Debug, Clone)]
pub(crate) enum Action {
    /// A parameter's control published a value: `true` for the final one of a gesture.
    Value(DeviceId, ParticleParameter, f64, bool),
    /// A text field's new text, as typed: a draft, not yet an edit.
    Draft(DraftKey, String),
    /// Return in a text field, or a nudge: lands the draft.
    Submit(DraftKey),
    /// A change of the device's settings made in one gesture (a pick, a switch, a button).
    Change(DeviceId, change::Change),
    /// Choose the template the editor shows.
    Template(DeviceId, ParticleOutput),
}

pub(super) fn msg(action: Action) -> crate::messages::Message {
    crate::messages::Message::Device(super::Action::Particles(action))
}

pub(crate) fn update(app: &mut App, action: Action) -> Task<crate::messages::Message> {
    match action {
        Action::Value(device, parameter, value, release) => {
            set_value(app, device, parameter, value, release);
        }
        Action::Draft(key, text) => {
            app.drafts.values.insert(key, text);
            app.drafts.errors.remove(&key);
        }
        Action::Submit(key) => submit(app, key),
        Action::Change(device, change) => {
            choose(app, device);
            edit_settings(app, device, None, |settings| {
                change::apply(settings, &change)
            });
        }
        Action::Template(device, output) => {
            choose(app, device);
            forget_drafts(app, device);
            app.device_chain.particles.template.insert(device, output);
            app.control_focus.clear();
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

/// Selection for a control that took focus: the same as a press on it.
pub(crate) fn focused(app: &mut App, device: DeviceId) {
    choose(app, device);
}

/// Drops the drafts of the editor's rows, which shift under a change of template or arguments.
fn forget_drafts(app: &mut App, device: DeviceId) {
    let editor_row = |key: &DraftKey| matches!(key, DraftKey::Particles(d, ParticlesField::Constant(..)) if *d == device);
    app.drafts.values.retain(|key, _| !editor_row(key));
    app.drafts.errors.retain(|key, _| !editor_row(key));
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
pub(super) fn particles_of(
    app: &App,
    device: DeviceId,
) -> Option<(TrackId, &qtable_engine::model::ParticlesDevice)> {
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

/// Whether typing opens a field over this parameter's control: a slider shows none otherwise.
pub(super) fn typed_over(parameter: ParticleParameter) -> bool {
    use qtable_engine::model::Control;
    matches!(parameter.control(), Control::Slider | Control::Dial)
}

/// A digit, a minus or a point typed at a selected slider opens a field holding only that, as on
/// a Surface's face. The value waits for Return or a click away.
pub(crate) fn keyboard(
    app: &mut App,
    key: &iced::keyboard::Key,
    modifiers: iced::keyboard::Modifiers,
    ignored: bool,
) -> Option<Task<crate::messages::Message>> {
    let text = super::surface_face::opens_a_number(key, modifiers, ignored)?;
    let draft = app.control_focus.current()?.field_key()?;
    let DraftKey::Particles(device, ParticlesField::Parameter(parameter)) = draft else {
        return None;
    };
    let (track, _) = particles_of(app, device)?;
    if !typed_over(parameter)
        || app.drafts.values.contains_key(&draft)
        || super::shown_track(app) != Some(track)
    {
        return None;
    }
    // Through the router, which makes the draft the pending field a click away commits.
    let drafted = crate::update::update(app, msg(Action::Draft(draft, text.to_string())));
    let id = draft.input_id();
    let focus = iced::widget::operation::focus(id.clone())
        .chain(iced::widget::operation::move_cursor_to_end(id));
    Some(Task::batch([drafted, focus]))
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
    let devices: Vec<DeviceId> = app
        .device_chain
        .particles
        .template
        .keys()
        .copied()
        .collect();
    for device in devices {
        if particles_of(app, device).is_none() {
            app.device_chain.particles.template.remove(&device);
        }
    }
}
