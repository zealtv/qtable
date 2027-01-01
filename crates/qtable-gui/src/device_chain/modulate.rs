//! What a control's right-click menu has about modulation, in one block at its end (designed 2027-01-01): Show in Mod;
//! Go to and Remove from, for each modulator that moves it; and **Modulate with**, which lists New LFO, landing
//! straight after the control's device, then each modulator that doesn't move it yet, those on its track first. A
//! control over several numbers, such as a pad, has a list for each of them.
use crate::app::App;
use crate::context_menu::{Entry, MENU_W};
use crate::control::measure::{Face, fit_ellipsis_kept};
use crate::info::Id;
use crate::messages::Message;
use crate::style::detail;
use qtable_engine::edit::{ModulationEdit, ProjectEdit};
use qtable_engine::engine::Command;
use qtable_engine::model::{
    ColourModel, Device, DeviceId, DeviceRef, FieldRef, JointControl, JointKind, NewDevice, Project,
};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone)]
pub(crate) enum Action {
    /// This modulator moves the control too.
    Join(DeviceId, FieldRef),
    /// A new LFO that moves it.
    New(FieldRef),
    /// To this modulator, wherever it is.
    Go(DeviceId),
    /// This row of the modulator goes, and with it the control's movement.
    Remove(DeviceId, u32),
}

fn msg(action: Action) -> Message {
    Message::Device(super::Action::Modulate(action))
}

/// The whole block for the control that plays `played`; none where no modulator can move it, nor does.
pub(crate) fn block(app: &App, played: &[FieldRef]) -> Vec<Entry> {
    let mut rows = vec![Entry::Separator];
    let takes = |target: &&FieldRef| app.project().is_modulation_target(target);
    rows.extend(played.iter().find(takes).map(|target| {
        let show = crate::sidebar::modulation::show(target);
        crate::context_menu::command("Show in Mod", "", show, Id::ShowInMod, true)
    }));
    rows.extend(moved_rows(app, played));
    rows.extend(with_rows(app, played));
    if rows.len() == 1 {
        rows.clear();
    }
    rows
}

/// The lists for the numbers one control plays, `played`; none for a number no modulator can move.
fn with_rows(app: &App, played: &[FieldRef]) -> Vec<Entry> {
    let project = app.project();
    let mut rows = Vec::new();
    for target in played {
        if !project.is_modulation_target(target) {
            continue;
        }
        rows.push(Entry::Heading(headings(project, target).with));
        // First, where a growing list doesn't push it down.
        let new = Action::New(target.clone());
        rows.push(choice("New LFO", new, Id::ModulateWithNew));
        let free = |device: &Device| {
            let mut held = device.kind.modulation().iter();
            held.all(|row| row.target != *target)
        };
        let names = crate::modulation_names::beside(project, target);
        let offered = project.modulators().filter(|(_, device)| free(device));
        let mut offered: Vec<_> = offered.collect();
        offered.sort_by_key(|(track, _)| track.id != target.parameter.track);
        for (_, device) in offered {
            let join = Action::Join(device.id, target.clone());
            rows.push(choice(&names[&device.id], join, Id::ModulateWith));
        }
    }
    rows
}

/// A row on one line of the menu, its name cut short with a mark where it is longer.
fn choice(name: &str, action: Action, info: Id) -> Entry {
    let room = MENU_W - detail::MENU_LABEL_INSET - detail::MENU_SHORTCUT_INSET;
    let face = Face::canvas(detail::TEXT_SIZE as f32);
    Entry::Choice {
        label: fit_ellipsis_kept(name, room, face),
        message: msg(action),
        info,
    }
}

/// What stands over the lists of one number: over those that could move it, and over those that do, which goes
/// without on a control of one number.
struct Headings {
    with: &'static str,
    moved: Option<&'static str>,
}

const ONE: Headings = Headings {
    with: "Modulate with",
    moved: None,
};

macro_rules! headings {
    ($($name:literal),*) => {
        &[$(Headings {
            with: concat!("Modulate ", $name, " with"),
            moved: Some(concat!($name, " is moved by")),
        }),*]
    };
}

/// Which of its control's numbers `target` is, where that has several.
fn headings(project: &Project, target: &FieldRef) -> &'static Headings {
    let DeviceRef::Chain(device) = target.parameter.device;
    let place = || {
        let (_, device) = project.device(device)?;
        let surface = device.surface_view(&project.definitions)?;
        let fields = &surface.parameter(&target.parameter.key)?.fields;
        let position = fields.iter().position(|field| field.key == target.field)?;
        let (first, joint) = JointControl::taking(fields, position)?;
        Some((joint.kind, position - first))
    };
    let Some((kind, place)) = place() else {
        return &ONE;
    };
    let headings: &[Headings] = match kind {
        JointKind::Xy => headings!["X", "Y"],
        JointKind::Span => headings!["Low", "High"],
        JointKind::Colour(colour) => match colour.model {
            ColourModel::Rgb => headings!["Red", "Green", "Blue", "Alpha"],
            ColourModel::Hsv => headings!["Hue", "Saturation", "Brightness", "Alpha"],
        },
    };
    headings.get(place).unwrap_or(&ONE)
}

/// What the Info View says of each modulator that holds a number of `played`, one line each: how far it moves the
/// control and, while it does, where the control stands.
pub(crate) fn info_lines(app: &App, played: &[FieldRef]) -> Vec<String> {
    let mut lines = Vec::new();
    for target in played {
        let held = crate::modulation_marks::held(app, target);
        if held.is_empty() {
            continue;
        }
        let project = app.project();
        let names = crate::modulation_names::beside(project, target);
        let moved = headings(project, target).moved.unwrap_or("Moved by");
        let now = crate::modulation_marks::now_to_read(app, target).zip(project.field(target));
        let now = now.map(|(now, field)| format!(" Now {}.", field.spec.format(now)));
        for held in held {
            let name = &names[&held.device];
            let depth = crate::modulation_names::depth(held.row, held.depth);
            lines.push(if held.moves {
                format!("{moved} {name}, {depth}.{}", now.as_deref().unwrap_or(""))
            } else {
                format!("{moved} {name}, {depth}, when it is on.")
            });
        }
    }
    lines
}

/// For each modulator that moves a number of `played`: Go to it, and Remove the control from it.
fn moved_rows(app: &App, played: &[FieldRef]) -> Vec<Entry> {
    let mut rows = Vec::new();
    for target in played {
        let held = crate::modulation_marks::held(app, target);
        if held.is_empty() {
            continue;
        }
        let names = crate::modulation_names::beside(app.project(), target);
        let heading = headings(app.project(), target).moved;
        rows.extend(heading.map(Entry::Heading));
        for held in held {
            let name = &names[&held.device];
            let go = Action::Go(held.device);
            rows.push(choice(&format!("Go to {name}"), go, Id::GoToModulator));
            let remove = Action::Remove(held.device, held.row.id);
            let label = format!("Remove from {name}");
            rows.push(choice(&label, remove, Id::RemoveFromModulator));
        }
    }
    rows
}

pub(super) fn update(app: &mut App, action: Action) {
    app.close_overlay();
    let edit = match action {
        Action::Join(device, target) => ProjectEdit::EditModulation {
            device,
            edit: ModulationEdit::AddRow(target),
        },
        Action::New(target) => {
            add(app, target);
            return;
        }
        Action::Go(device) => {
            if let Some((track, _)) = app.project().device(device) {
                let track = track.id;
                crate::browser::select_device(app, track, device);
                crate::sidebar::modulation::about(app, device);
            }
            return;
        }
        Action::Remove(device, row) => ProjectEdit::EditModulation {
            device,
            edit: ModulationEdit::RemoveRow(row),
        },
    };
    crate::edit_actions::run_edit(app, Command::Edit(edit));
}

/// A new LFO that moves `target`, with the face it is set on in view: it comes with its editor open, which stands
/// before the face and would push that out of sight in a small window. False where the edit is refused.
pub(crate) fn add(app: &mut App, target: FieldRef) -> bool {
    let kind = NewDevice::Lfo;
    let edit = ProjectEdit::AddModulator { target, kind };
    let modulators = |app: &App| -> Vec<_> {
        let modulators = app.project().modulators();
        modulators.map(|(_, device)| device.id).collect()
    };
    let before = modulators(app);
    if !crate::edit_actions::run_edit(app, Command::Edit(edit)) {
        return false;
    }
    let mut made = modulators(app).into_iter();
    if let Some(made) = made.find(|device| !before.contains(device)) {
        crate::browser::request_end_reveal(app, made, super::lfo_face::FACE);
    }
    true
}
