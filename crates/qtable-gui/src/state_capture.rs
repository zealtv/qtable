//! Capture to Clip from the GUI (designed and accepted 2026-12-15): the device title bar's
//! "Capture to New Clip", which writes every argument of the selected devices into a new clip,
//! and a control's "Capture to Selected Clip" or "Capture to New Clip", which writes the one
//! argument it drives. The engine resolves each value in force (`Command::CaptureToClip`); this
//! module picks the destination from the grid selection, moves the selection to a new clip, and
//! says what happened in the status bar. (`capture.rs` means screenshot hooks, hence the name.)
use crate::app::App;
use crate::info::Id;
use crate::status::Severity;
use qtable_engine::edit::{CaptureDestination, EditReport, device_arguments};
use qtable_engine::engine::Command;
use qtable_engine::model::{ArgumentRef, DEVICE_ON, DeviceId, FieldRef, TrackId};

/// The grid's selected slot when it sits on `track`.
fn selected_slot(app: &App, track: TrackId) -> Option<usize> {
    app.selection
        .clip
        .filter(|selected| selected.track == track)
        .map(|selected| selected.slot)
}

fn holds_clips(app: &App, track: TrackId) -> bool {
    app.project()
        .track_capabilities(track)
        .is_some_and(|caps| caps.holds_clips)
}

/// A new clip goes in the selected slot on `track` if it is empty, else in the next empty slot
/// below it; with the selection elsewhere, in the track's first empty slot; a scene is added at
/// the bottom when there is none (the engine's `CaptureDestination::NewClip` rule).
fn new_clip(app: &App, track: TrackId) -> CaptureDestination {
    CaptureDestination::NewClip {
        from: selected_slot(app, track),
    }
}

// ---- The device row ----

/// The selected devices on `track` that hold something to capture beyond Device On, in chain
/// order, with their arguments. A Monitor (and, later, Triggers) holds nothing more.
fn capturable(app: &App, track: TrackId) -> Vec<(DeviceId, Vec<ArgumentRef>)> {
    let Some(found) = app.project().track(track) else {
        return Vec::new();
    };
    found
        .devices
        .iter()
        .filter(|device| app.selection.devices.contains(&device.id))
        .map(|device| (device.id, device_arguments(app.project(), track, device.id)))
        .filter(|(_, arguments)| {
            arguments
                .iter()
                .any(|argument| argument.parameter.0 != DEVICE_ON)
        })
        .collect()
}

/// Why the device row is disabled, if it is: the strip holds no clips, or no selected device
/// has anything to capture.
fn device_row_blocked(app: &App, track: TrackId) -> Option<Id> {
    if !holds_clips(app, track) {
        Some(Id::CaptureDevicesNoClips)
    } else if capturable(app, track).is_empty() {
        Some(Id::CaptureDevicesNothing)
    } else {
        None
    }
}

/// The device title bar menu's row, acting on the device selection (`device` is the one
/// right-clicked, which the menu has already selected).
pub(crate) fn device_entry(app: &App, device: DeviceId) -> crate::context_menu::Entry {
    let blocked = app
        .project()
        .device(device)
        .map(|(track, _)| track.id)
        .map_or(Some(Id::CaptureDevicesNothing), |track| {
            device_row_blocked(app, track)
        });
    crate::context_menu::command(
        "Capture to New Clip",
        "",
        crate::messages::Message::Device(crate::device_chain::Action::CaptureToNewClip(device)),
        blocked.unwrap_or(Id::CaptureDevices),
        blocked.is_none(),
    )
}

/// "Capture to New Clip" on the device title bar: one new clip holding every argument of each
/// selected device on `device`'s track, Device On and variables included.
pub(crate) fn capture_devices(app: &mut App, device: DeviceId) {
    app.close_overlay();
    let Some(track) = app.project().device(device).map(|(track, _)| track.id) else {
        return;
    };
    if device_row_blocked(app, track).is_some() {
        return;
    }
    let devices = capturable(app, track);
    let names: Vec<String> = devices
        .iter()
        .filter_map(|(id, _)| Some(app.project().device(*id)?.1.name.clone()))
        .collect();
    let arguments: Vec<ArgumentRef> = devices.into_iter().flat_map(|(_, a)| a).collect();
    let count = arguments.len();
    let destination = new_clip(app, track);
    let Some(report) = run(app, track, arguments, destination) else {
        return;
    };
    select_new_clip(app, track, &report);
    let who = match names.as_slice() {
        [one] => one.clone(),
        [first, second] => format!("{first} and {second}"),
        more => format!("{} devices", more.len()),
    };
    app.status.show(
        format!(
            "Captured {who} to a new clip: {count} {}",
            if count == 1 { "value" } else { "values" }
        ),
        Severity::Notice,
    );
}

// ---- The control row ----

/// Where a control's capture goes: the selected clip when it sits on the control's track and
/// holds a clip, else a new clip.
fn control_destination(app: &App, track: TrackId) -> CaptureDestination {
    match selected_slot(app, track) {
        Some(slot) if app.project().clip(track, slot).is_some() => {
            CaptureDestination::Clip { slot }
        }
        _ => new_clip(app, track),
    }
}

/// The control menu's capture row, for the argument `field` (None once the project moved on
/// under the open menu: listed, disabled). None on a track that holds no clips, where the row
/// is left out as Show Envelope is.
pub(crate) fn control_entry(
    app: &App,
    track: TrackId,
    field: Option<&FieldRef>,
) -> Option<crate::context_menu::Entry> {
    if !holds_clips(app, track) {
        return None;
    }
    let (label, info) = match control_destination(app, track) {
        CaptureDestination::Clip { .. } => ("Capture to Selected Clip", Id::CaptureToSelectedClip),
        CaptureDestination::NewClip { .. } => ("Capture to New Clip", Id::CaptureToNewClip),
    };
    Some(crate::context_menu::command(
        label,
        "",
        field.map_or(crate::messages::Message::CloseOverlay, |field| {
            crate::messages::Message::CaptureToClip(field.clone())
        }),
        info,
        field.is_some(),
    ))
}

/// A control's capture: its argument, or every one that a joint control plays, into the selected clip
/// on its track, or a new clip. Over a hand override of the clip that plays there, it also re-enables
/// automation for them, so the control follows the envelopes that now hold the captured values.
pub(crate) fn capture_control(app: &mut App, field: &FieldRef) {
    app.close_overlay();
    let track = field.parameter.track;
    if !holds_clips(app, track) || !app.project().contains_field(field) {
        return;
    }
    let played = crate::parameter_gesture::played_with(app, field);
    let arguments: Vec<_> = played
        .iter()
        .map(|field| ArgumentRef {
            device: field.parameter.device,
            parameter: field.parameter.key.clone(),
            field: field.field.clone(),
        })
        .collect();
    let destination = control_destination(app, track);
    let into = match destination {
        CaptureDestination::Clip { slot } => Some(slot),
        CaptureDestination::NewClip { .. } => None,
    };
    let overridden = (played.iter())
        .any(|field| crate::parameter_gesture::automation_state(app, field).overridden());
    let Some(report) = run(app, track, arguments.clone(), destination) else {
        return;
    };
    let Some(slot) = report.captured_slot else {
        return;
    };
    // The override belongs to the clip playing on the track: once that clip's envelope holds
    // the captured value, following it again changes nothing but the LED.
    let plays_here = app
        .snapshot
        .tracks
        .iter()
        .any(|t| t.id == track && t.playing_slot == Some(slot));
    if overridden && into.is_some() && plays_here {
        crate::edit_actions::execute(
            app,
            Command::ReEnableAutomation {
                fields: Some(played),
            },
        );
    }
    if into.is_none() {
        select_new_clip(app, track, &report);
    }
    let what: Vec<_> = (arguments.iter())
        .map(|argument| captured_text(app, track, slot, argument))
        .collect();
    let what = what.join(" and ");
    let said = match (into, report.replaced_envelopes) {
        (None, _) => format!("Captured {what} to a new clip"),
        (Some(_), 0) => format!("Captured {what} into \"{}\"", clip_name(app, track, slot)),
        (Some(_), _) => format!(
            "Captured {what} into \"{}\", replacing its envelope{}",
            clip_name(app, track, slot),
            if report.replaced_envelopes > 1 {
                "s"
            } else {
                ""
            }
        ),
    };
    app.status.show(said, Severity::Notice);
}

/// "Size 1.20": the argument's name and the value the capture wrote, in its control's form.
fn captured_text(app: &App, track: TrackId, slot: usize, argument: &ArgumentRef) -> String {
    let project = app.project();
    let name = project
        .track(track)
        .map(|t| crate::inspector::lane_model::argument_names(&project.definitions, t, argument).1)
        .unwrap_or_default();
    let value = project
        .clip(track, slot)
        .and_then(|clip| {
            let owner = project.track(track)?;
            clip.lanes
                .iter()
                .filter_map(|l| l.envelope())
                .find_map(|lane| {
                    // A control's one lane holds the argument's value among its others.
                    let numbers = owner
                        .lane_numbers(&project.definitions, &lane.target)
                        .ok()?;
                    let number = numbers.arguments.iter().position(|a| a == argument)?;
                    let sent = numbers.reader(&lane.points).sent_at(lane.points.first()?);
                    sent.get(number).copied()
                })
        })
        .map(|value| {
            use crate::inspector::lane_model::EnvelopeRow;
            EnvelopeRow::argument_text(project, track, argument, value)
        })
        .unwrap_or_default();
    format!("{name} {value}").trim().to_owned()
}

fn clip_name(app: &App, track: TrackId, slot: usize) -> String {
    app.project()
        .clip(track, slot)
        .map(|clip| clip.name.clone())
        .unwrap_or_default()
}

// ---- Shared ----

/// Runs the capture as one undo step; a refusal reads in the status bar.
fn run(
    app: &mut App,
    track: TrackId,
    arguments: Vec<ArgumentRef>,
    destination: CaptureDestination,
) -> Option<EditReport> {
    crate::edit_actions::run_edit_report(
        app,
        Command::CaptureToClip {
            track,
            arguments,
            destination,
        },
        None,
    )
}

/// Moves the grid selection to the clip just made, as a click on it would, while the Detail
/// View stays on the devices, so the next capture goes below it or into it.
fn select_new_clip(app: &mut App, track: TrackId, report: &EditReport) {
    let Some(slot) = report.captured_slot else {
        return;
    };
    let tab = app.selection.inspector_tab;
    // An armed Move Clip would otherwise move the old selection onto the new clip.
    app.selection.move_clip = false;
    crate::update::grid_actions::update(app, crate::grid::Action::Select(track, slot));
    app.selection.inspector_tab = tab;
}

#[cfg(test)]
mod tests;
