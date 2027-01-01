//! A Command-click on a control while the Mod tab shows (Ctrl off the Mac): the tab's modulator moves that control too.
//! It never plays the control, and it always answers in the status bar (2027-01-01): what it did, or what stood in the
//! way.
use super::lines::Key;
use super::{Action, Subject, is_modulator, join, lines, msg, select_row, subject};
use crate::app::App;
use crate::control::map_layer::{Adds, Hit};
use crate::focus::Focus;
use crate::messages::Message;
use crate::modulation_names as names;
use crate::sidebar::{ColumnView, shows};
use crate::status::Severity;
use iced::keyboard::Modifiers;
use qtable_engine::model::{
    Control, ControlRef, DeviceId, DeviceKind, DeviceRef, FieldRef, Handle, ParameterKind, Project,
    TARGET_PATH,
};

/// What a control is called that holds no number.
pub(crate) const TEXT: &str = "text";
pub(crate) const WHOLE_COLOUR: &str = "a colour sent as one value";

/// What a press on `hit` is to the tab, if anything.
pub(crate) fn picked(app: &App, hit: Hit<'_>, modifiers: Modifiers) -> Option<Message> {
    if !modifiers.command() || !shows(app, ColumnView::Modulation) {
        return None;
    }
    if let Hit::Control(control) = hit
        && !on_a_device(control)
    {
        return None;
    }
    Some(msg(match what(app, hit) {
        Ok((modulator, target)) => Action::Pick(modulator, target),
        Err(why) => Action::CannotPick(why),
    }))
}

/// Whether a Command-click on a control would have the tab's modulator move it, for the frame under the pointer. None
/// with no modulator in the tab, and for a control that has another use for the key.
pub(crate) fn adds(app: &App) -> Option<Adds<'_>> {
    let about_one =
        shows(app, ColumnView::Modulation) && matches!(subject(app), Subject::Modulator(_));
    about_one.then(|| Box::new(|hit: Hit<'_>| would_add(app, hit)) as Adds<'_>)
}

fn would_add(app: &App, hit: Hit<'_>) -> Option<bool> {
    if let Hit::Control(control) = hit
        && !on_a_device(control)
    {
        return None;
    }
    Some(what(app, hit).is_ok())
}

/// Whether `control` is one of a device's. The grid's and the window's own have uses for the key.
fn on_a_device(control: &ControlRef) -> bool {
    match control {
        ControlRef::Argument(_)
        | ControlRef::Handle { .. }
        | ControlRef::Event { .. }
        | ControlRef::EventList { .. }
        | ControlRef::EventArgument { .. }
        | ControlRef::SendAll { .. } => true,
        ControlRef::ClipSlot { .. }
        | ControlRef::Scene(_)
        | ControlRef::TrackSelect(_)
        | ControlRef::SceneNavigation(_)
        | ControlRef::TrackStop(_)
        | ControlRef::TrackActivator(_)
        | ControlRef::TrackSolo(_)
        | ControlRef::Transport(_) => false,
    }
}

/// The modulator to add what was `hit` to and the number it stands for, or why there is none.
fn what(app: &App, hit: Hit<'_>) -> Result<(DeviceId, FieldRef), String> {
    let Subject::Modulator(modulator) = subject(app) else {
        return Err(if app.sidebar.modulation.held.is_some() {
            "Hold is on. Switch it off and select an LFO, then \u{2318}-click a control to add it."
        } else {
            "Select an LFO, then \u{2318}-click a control to add it."
        }
        .into());
    };
    let cannot = |what: &str| {
        let modulator = a_modulator(app.project(), modulator);
        format!("{modulator} can't move {what}.")
    };
    let control = match hit {
        Hit::Control(control) => control,
        Hit::Other(what) => return Err(cannot(what)),
        Hit::Between([one, other]) => {
            return Err(format!(
                "\u{2318}-click the {one} or the {other} number to add it."
            ));
        }
    };
    let project = app.project();
    let target = match control {
        ControlRef::Argument(target) => target,
        ControlRef::Handle { control, .. } if !project.is_modulation_target(control) => control,
        ControlRef::Handle { handle, .. } => {
            return Err(match handle {
                Handle::Chip(_) => cannot("a colour's chips"),
                _ => "Right-click the colour to choose which part of it to modulate.".into(),
            });
        }
        ControlRef::EventArgument { .. } => return Err(cannot("an event's value")),
        _ => return Err(cannot("a button")),
    };
    if project.is_modulation_target(target) {
        return Ok((modulator, target.clone()));
    }
    Err(cannot(kind(project, target)))
}

/// What a sentence about the modulator begins with.
fn a_modulator(project: &Project, modulator: DeviceId) -> &'static str {
    match project.device(modulator).map(|(_, device)| &device.kind) {
        Some(DeviceKind::Lfo(_)) => "An LFO",
        _ => "A modulator",
    }
}

/// What `target`, which no modulator moves, is.
fn kind(project: &Project, target: &FieldRef) -> &'static str {
    let DeviceRef::Chain(device) = target.parameter.device;
    if is_modulator(project, device) {
        return "a modulator's number";
    }
    if target.parameter.key.0 == TARGET_PATH {
        return "a path variable";
    }
    let Some(field) = project.field(target) else {
        return "this control";
    };
    match (field.control, &field.spec.kind) {
        (Control::Toggle, _) => "a switch",
        (Control::Enum, _) | (_, ParameterKind::Enum(_)) => "a list",
        (Control::Text, _) => TEXT,
        (Control::Colour, _) => WHOLE_COLOUR,
        _ => "this control",
    }
}

/// Has `modulator` move `target` too, or selects the row by which it does.
pub(super) fn pick(app: &mut App, modulator: DeviceId, target: FieldRef) {
    app.control_focus.clear();
    app.focus = Focus::Browser;
    let held = row_of(app.project(), modulator, &target);
    let verb = match held {
        Some((row, _)) => {
            select_row(app, Key::Join(modulator, row));
            "already moves"
        }
        None => {
            join(app, Key::add(modulator, target.clone()));
            "now moves"
        }
    };
    // A refused edit has said why.
    let Some((_, depth)) = row_of(app.project(), modulator, &target) else {
        return;
    };
    let project = app.project();
    let home = target.parameter.track;
    let control = names::control(project, home, &target).short;
    let modulator = lines::called(app, &Subject::Modulator(modulator)).unwrap_or_default();
    let says = match held {
        Some(_) => format!("{modulator} {verb} {control}."),
        None => format!("{modulator} {verb} {control}, {depth}."),
    };
    app.status.show(says, Severity::Plain);
}

/// The row of `modulator` that moves `target`, and how its Depth reads.
fn row_of(project: &Project, modulator: DeviceId, target: &FieldRef) -> Option<(u32, String)> {
    let mut rows = lines::rows(project, modulator).iter();
    let row = rows.find(|row| row.target == *target)?;
    Some((row.id, names::depth(row, row.depth)))
}
