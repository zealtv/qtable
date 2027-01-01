//! The LFO's face (designed 2026-12-31): its wave with a dot where that stands, how fast it goes, and a row for
//! each number it moves. It has no open part (decided 2027-01-01): the settings of a row are in the Mod tab, which a
//! click on the row's bar opens on it, and the key on the title on the LFO.
//!
//! **A row's bar stays with what sets the control**, a hand or a lane, as the control's own does. The movement is
//! drawn over it: a band for how far this LFO takes it, and a line where it stands now, which adds up every
//! modulator that moves it (`Snapshot::modulated`). The dot is the scheduler's own place on the wave
//! (`Snapshot::waves`), so nothing here keeps time.
//!
//! The wave, its rates, Phase and each Depth are parameters, set as any device's are, so lanes and mappings move
//! them too. Sync, and a row's Polarity, Curve and On, are settings, set by `ModulationEdit`.
use crate::app::App;
use crate::context_menu::{Entry, MenuTarget};
use crate::drafts::{DraftKey, LfoField};
use crate::info::Id;
use crate::messages::Message;
use crate::modulation_marks::own;
use qtable_engine::edit::{ModulationEdit, ProjectEdit};
use qtable_engine::engine::Command;
use qtable_engine::model::{
    ArgumentRef, DeviceId, DeviceKind, DeviceRef, FieldRef, LfoDevice, LfoParameter, LfoSync,
    LfoWave, ModulationRow, ParameterKey, ParameterSpec, Polarity, Project, TrackId,
};

mod display;
mod layout;
mod readout;
mod view;

pub(super) use layout::FACE;
pub(crate) use view::Settings;
pub(super) use view::view;

#[cfg(test)]
pub(crate) mod tests;

#[derive(Default)]
pub(crate) struct State {
    /// The row under the pointer, by its id: the foot line says why it moves nothing, where it doesn't.
    pointed: Option<(DeviceId, u32)>,
}

#[derive(Debug, Clone)]
pub(crate) enum Action {
    Draft(DraftKey, String),
    Submit(DraftKey),
    /// A choice from a parameter's list, or a double-click on its number.
    Set(DeviceId, LfoField, f64),
    Sync(DeviceId, LfoSync),
    Polarity(DeviceId, u32, Polarity),
    /// Switch a row on or off.
    On(DeviceId, u32, bool),
    /// A click on a row's name: go to the control it moves.
    Go(DeviceId, u32),
    /// A click on a row's bar: its settings, in the Mod tab.
    Show(DeviceId, u32),
    /// The pointer came onto a row, or left it.
    Point(DeviceId, u32, bool),
    /// A right click on a row.
    Menu(DeviceId, u32),
    Remove(DeviceId, u32),
}

pub(super) fn msg(action: Action) -> Message {
    Message::Device(super::Action::Lfo(action))
}

/// The device's track and settings, while it is an LFO.
pub(crate) fn lfo_of(project: &Project, device: DeviceId) -> Option<(TrackId, &LfoDevice)> {
    let (track, device) = project.device(device)?;
    match &device.kind {
        DeviceKind::Lfo(lfo) => Some((track.id, lfo)),
        _ => None,
    }
}

/// The key and spec of the parameter `field` stands for; None for a row's Curve, which is none, and for a row
/// that has gone.
fn parameter(lfo: &LfoDevice, field: LfoField) -> Option<(ParameterKey, ParameterSpec)> {
    match field {
        LfoField::Parameter(parameter) => {
            Some((ParameterKey(parameter.key().into()), parameter.spec()))
        }
        LfoField::Depth(row) => {
            let row = lfo.row(row)?;
            Some((row.depth_key(), row.depth_spec()))
        }
        LfoField::Curve(_) => None,
    }
}

/// A parameter as it stands: a lane's or a hand's while one has it, else the stored one.
fn shown(app: &App, track: TrackId, device: DeviceId, lfo: &LfoDevice, field: LfoField) -> f64 {
    let stored = || match field {
        LfoField::Parameter(parameter) => lfo.value(parameter),
        LfoField::Depth(row) => lfo.row(row).map_or(0.0, |row| row.depth),
        LfoField::Curve(row) => lfo.row(row).map_or(0.0, |row| row.curve),
    };
    parameter(lfo, field)
        .and_then(|(key, _)| crate::parameter_gesture::shown_value(app, &own(track, device, key)))
        .unwrap_or_else(stored)
}

/// A row's Depth as it stands, a lane's or a hand's while one has it.
pub(crate) fn depth(app: &App, device: DeviceId, row: u32) -> f64 {
    let held = lfo_of(app.project(), device);
    held.map_or(0.0, |(track, lfo)| {
        shown(app, track, device, lfo, LfoField::Depth(row))
    })
}

/// What its wave is called.
pub(crate) fn wave(app: &App, device: DeviceId) -> Option<&'static str> {
    let (track, lfo) = lfo_of(app.project(), device)?;
    let wave = LfoField::Parameter(LfoParameter::Wave);
    let wave = LfoWave::at_index(shown(app, track, device, lfo, wave));
    Some(wave.label())
}

/// Which of its two rates the wave goes by.
fn rate(sync: LfoSync) -> LfoParameter {
    match sync {
        LfoSync::Clip | LfoSync::Set => LfoParameter::Rate,
        LfoSync::Free => LfoParameter::FreeRate,
    }
}

// ---- edits ----

fn edit(device: DeviceId, edit: ModulationEdit) -> Command {
    Command::Edit(ProjectEdit::EditModulation { device, edit })
}

pub(crate) fn update(app: &mut App, action: Action) {
    match action {
        Action::Set(device, ..)
        | Action::Sync(device, _)
        | Action::Polarity(device, ..)
        | Action::On(device, ..)
        | Action::Show(device, _)
        | Action::Menu(device, _) => choose(app, device),
        _ => {}
    }
    perform(app, action);
}

/// What `action` does to the set, wherever it was asked for: the device needn't be the one selected.
pub(crate) fn perform(app: &mut App, action: Action) {
    match action {
        Action::Draft(key, text) => {
            app.drafts.values.insert(key, text);
            app.drafts.errors.remove(&key);
        }
        Action::Submit(key) => submit(app, key),
        Action::Set(device, field, value) => {
            app.drafts.forget(DraftKey::Lfo(device, field));
            match field {
                LfoField::Curve(row) => {
                    change_row(app, device, row, None, |row| row.curve = value);
                }
                _ => set(app, device, field, value),
            }
        }
        Action::Sync(device, sync) => {
            crate::edit_actions::run_edit(app, edit(device, ModulationEdit::SetSync(sync)));
        }
        Action::Polarity(device, row, polarity) => {
            change_row(app, device, row, None, |row| row.polarity = polarity);
        }
        Action::On(device, row, on) => {
            app.close_overlay();
            change_row(app, device, row, None, |row| row.on = on);
        }
        Action::Go(device, row) => {
            let row = lfo_of(app.project(), device).and_then(|(_, lfo)| lfo.row(row));
            if let Some(target) = row.map(|row| row.target.clone()) {
                go(app, target);
            }
        }
        Action::Show(device, row) => crate::sidebar::modulation::open(app, device, Some(row)),
        Action::Point(device, row, on) => {
            let pointed = &mut app.device_chain.lfo.pointed;
            if on {
                *pointed = Some((device, row));
            } else if *pointed == Some((device, row)) {
                // The row it left for may have said so first.
                *pointed = None;
            }
        }
        Action::Menu(device, row) => {
            super::entry_menu::open(app, MenuTarget::LfoRow(device, row));
        }
        Action::Remove(device, row) => {
            app.close_overlay();
            crate::edit_actions::run_edit(app, edit(device, ModulationEdit::RemoveRow(row)));
        }
    }
}

/// The device is the one selected, as a click on its face makes it.
pub(crate) fn choose(app: &mut App, device: DeviceId) {
    app.selection.devices = vec![device];
    app.selection.device_anchor = Some(device);
    crate::detail_switch::focus(app, crate::detail_switch::View::Devices);
}

/// Shows the control `target` names: its device, selected and open on its own track, and there its entry.
pub(crate) fn go(app: &mut App, target: FieldRef) {
    if !app.project().contains_field(&target) {
        return;
    }
    let track = target.parameter.track;
    let DeviceRef::Chain(device) = target.parameter.device;
    crate::browser::select_device(app, track, device);
    let held = app.project().device(device);
    if held.is_some_and(|(_, held)| held.is_surface()) {
        let argument = ArgumentRef {
            device: target.parameter.device,
            parameter: target.parameter.key,
            field: target.field,
        };
        super::go_to_argument(app, track, &argument);
    } else if held.is_some_and(|(_, held)| !held.expanded) {
        let expanded = true;
        let open = ProjectEdit::SetDeviceExpanded { device, expanded };
        crate::edit_actions::run_edit(app, Command::Edit(open));
    }
}

/// Off or On, and Remove, for the row with this id; none once it has gone.
pub(crate) fn menu_rows(app: &App, device: DeviceId, row: u32) -> Vec<Entry> {
    let held = lfo_of(app.project(), device).and_then(|(_, lfo)| lfo.row(row));
    let Some(held) = held else {
        return Vec::new();
    };
    let entry =
        |label, action, help| crate::context_menu::command(label, "", msg(action), help, true);
    let switch = if held.on { "Off" } else { "On" };
    vec![
        entry(switch, Action::On(device, row, !held.on), Id::LfoRowOn),
        Entry::Separator,
        entry("Remove", Action::Remove(device, row), Id::RemoveLfoRow),
    ]
}

/// Changes a row's settings, all of which one edit carries.
fn change_row(
    app: &mut App,
    device: DeviceId,
    row: u32,
    draft: Option<DraftKey>,
    change: impl FnOnce(&mut ModulationRow),
) -> bool {
    let held = lfo_of(app.project(), device).and_then(|(_, lfo)| lfo.row(row));
    let Some(mut held) = held.cloned() else {
        return false;
    };
    change(&mut held);
    let settings = ModulationEdit::SetRow {
        row,
        polarity: held.polarity,
        curve: held.curve,
        on: held.on,
    };
    crate::edit_actions::run_edit_report(app, edit(device, settings), draft).is_some()
}

/// Sets a parameter as a hand does, taking it from a lane that plays.
fn set(app: &mut App, device: DeviceId, field: LfoField, value: f64) {
    let Some((track, lfo)) = lfo_of(app.project(), device) else {
        return;
    };
    let Some((key, _)) = parameter(lfo, field) else {
        return;
    };
    let field = own(track, device, key);
    if crate::parameter_gesture::release(app, &field, value).is_some() {
        let values = vec![(field.field, value)];
        let target = field.parameter;
        let set = ProjectEdit::SetParameter { target, values };
        crate::edit_actions::run_edit(app, Command::Edit(set));
    }
}

/// What the status bar calls a number box whose refused text is given up.
pub(crate) fn number_box_name(field: LfoField) -> &'static str {
    match field {
        LfoField::Parameter(LfoParameter::Phase) => "Phase",
        LfoField::Parameter(_) => "Rate",
        LfoField::Depth(_) => "Depth",
        LfoField::Curve(_) => "Curve",
    }
}

/// Lands a number box's text as one edit. A refused one stays for correction.
pub(crate) fn submit(app: &mut App, key: DraftKey) {
    let DraftKey::Lfo(device, field) = key else {
        return;
    };
    let Some(text) = app.drafts.values.get(&key).cloned() else {
        return;
    };
    if text.trim().is_empty() {
        // An empty number box puts the stored value back, with no error.
        app.drafts.forget(key);
        return;
    }
    let Some((_, lfo)) = lfo_of(app.project(), device) else {
        return;
    };
    let spec = parameter(lfo, field).map_or_else(readout::curve_spec, |(_, spec)| spec);
    match (spec.parse_to_nearest(&text), field) {
        (Err(error), _) => {
            app.status.show_error(error.clone());
            app.drafts.errors.insert(key, error);
        }
        (Ok(value), LfoField::Curve(row)) => {
            change_row(app, device, row, Some(key), |row| row.curve = value);
        }
        (Ok(value), _) => {
            app.drafts.forget(key);
            set(app, device, field, value);
        }
    }
}

/// Drops what was typed in a field that has gone, and a row under the pointer that has.
pub(crate) fn reconcile(app: &mut App) {
    let project = app.engine.project();
    let row = |device: DeviceId, row: u32| {
        lfo_of(project, device).is_some_and(|(_, lfo)| lfo.row(row).is_some())
    };
    let held = |key: &DraftKey| match *key {
        DraftKey::Lfo(device, LfoField::Parameter(_)) => lfo_of(project, device).is_some(),
        DraftKey::Lfo(device, LfoField::Depth(id) | LfoField::Curve(id)) => row(device, id),
        _ => true,
    };
    app.drafts.values.retain(|key, _| held(key));
    app.drafts.errors.retain(|key, _| held(key));
    let pointed = &mut app.device_chain.lfo.pointed;
    *pointed = pointed.filter(|(device, id)| row(*device, *id));
}
