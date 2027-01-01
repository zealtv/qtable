//! The left column's Mod tab: what modulators move, asked from either end, and where a control is joined to one
//! (designed 2026-12-31).
//!
//! It is about one thing (`subject`): a modulator, and the list is what it moves and what it could; a control,
//! and it is what moves that and what could; neither, and it is every modulation of the set. A control goes with the
//! selection. **A modulator stays** (2027-01-01) while clips are fired, other things are selected and controls are
//! played, so that a Command-click adds to it each time; `let_go` and `selected` say what ends that. It is no mode: it
//! catches no click and changes no other view, so the set plays and is played on beside it. A join is a row on
//! the modulator (`ModulationEdit`), so the tab keeps nothing of its own but its place.
//!
//! `lines` says what the list holds, worked out once for each change of the set or the subject (`follow`), and
//! `view` draws the lines in sight. `inspector` holds the settings of the selected row, under the list.
use super::{ColumnView, msg as sidebar_msg};
use crate::app::App;
use crate::device_chain::lfo_face;
use crate::focus::Focus;
use crate::messages::Message;
use iced::Task;
use lines::{Key, Lines};
use qtable_engine::edit::{ModulationEdit, ProjectEdit};
use qtable_engine::engine::Command;
use qtable_engine::model::{
    ControlRef, DeviceId, DeviceRef, DeviceRole, FieldRef, Project, SceneId, TrackId,
};
use std::cell::Cell;

mod inspector;
mod lines;
pub(crate) mod pick;
mod view;
pub(crate) use pick::{adds, picked};
pub(super) use view::view;

#[cfg(test)]
pub(crate) mod pick_tests;
#[cfg(test)]
mod stays_tests;
#[cfg(test)]
mod task_tests;
#[cfg(test)]
pub(crate) mod tests;

/// How many of the controls touched last are kept. The list shows the first few that are free.
const TOUCHED: usize = 16;

/// What the list is about.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) enum Subject {
    Modulator(DeviceId),
    /// A control, by the first of the numbers it plays.
    Control(FieldRef),
    #[default]
    Everything,
}

/// The part of the selection that says which control or device it is on.
#[derive(Debug, Clone, Default, PartialEq)]
struct Selected {
    track: Option<TrackId>,
    devices: Vec<DeviceId>,
    clip: Option<crate::grid::Selection>,
    scene: Option<SceneId>,
}

impl Selected {
    fn of(app: &App) -> Self {
        Self {
            track: crate::device_chain::chain_track(app),
            devices: app.selection.devices.clone(),
            clip: app.selection.clip,
            scene: app.selection.scene,
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    /// What was selected, pressed or asked for last: a modulator until something lets go of it, a control while the
    /// selection stays as it was then.
    asked_for: Option<Subject>,
    selected: Selected,
    /// Devices were selected while the tab was away, and nothing was asked of it since.
    selected_away: bool,
    /// What Hold keeps the list on.
    held: Option<Subject>,
    /// Only rows with this text in them show.
    filter: String,
    /// The controls pressed last, the latest first.
    touched: Vec<FieldRef>,
    /// The devices whose controls show one by one under their row.
    opened: Vec<DeviceId>,
    /// The selected row.
    row: Option<Key>,
    /// The selected row is to come into sight.
    reveals: bool,
    /// What the list holds, and what that was worked out from.
    lines: Lines,
    asked: Option<Asked>,
    /// How far the list is scrolled, and how tall the part in sight is, which the view writes.
    place: super::Place,
    room: Cell<f32>,
}

/// Everything the list is worked out from: while none of it changes the list stays.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    subject: Subject,
    revision: u64,
    /// The track in view, whose controls come first.
    track: Option<TrackId>,
    touched: Vec<FieldRef>,
    opened: Vec<DeviceId>,
    /// In lower case, with no space round it.
    filter: String,
}

#[derive(Debug, Clone)]
pub(crate) enum Action {
    /// A press landed on the control of this number.
    Pressed(FieldRef),
    /// A press on a row: it is selected, and Device View goes to the control of a modulation.
    Select(Key),
    /// A double click on a row to add.
    Join(Key),
    /// A Command-click on a control, for this modulator to move.
    Pick(DeviceId, FieldRef),
    /// One that can't be that, and why.
    CannotPick(String),
    /// Show in Mod, in the menu of the control of this number.
    Show(FieldRef),
    /// The key on this modulator's title.
    About(DeviceId),
    Hold,
    /// The × on the title: the list is about every modulation again.
    LetGo,
    /// The filter's text, as typed: it filters at once.
    Filter(String),
    /// Return in the filter.
    Nothing,
    /// The triangle of a device's row.
    Open(DeviceId, bool),
    /// What a control in the inspector does to its row.
    Setting(lfo_face::Action),
    /// The inspector's ×.
    Remove(DeviceId, u32),
    Scrolled(f32),
}

fn msg(action: Action) -> Message {
    sidebar_msg(super::Action::Modulation(action))
}

/// What the window says of a press on a control: nothing of a slot or a switch, which no modulator moves.
pub(crate) fn pressed(control: ControlRef) -> Option<Message> {
    match control {
        ControlRef::Argument(target) => Some(msg(Action::Pressed(target))),
        _ => None,
    }
}

impl Action {
    /// Return on a row, or a double click on one to add: go to what is moved, or join what isn't.
    fn on_return(row: &Key) -> Self {
        match row {
            Key::Join(..) => Self::Select(row.clone()),
            row => Self::Join(row.clone()),
        }
    }
}

/// The control the selected row is about, by every number it plays: the window has a frame round it.
pub(crate) fn framed(app: &App) -> Vec<ControlRef> {
    if !super::shows(app, ColumnView::Modulation) {
        return Vec::new();
    }
    let target = match app.sidebar.modulation.row.as_ref() {
        Some(Key::Join(device, id)) => {
            let mut rows = lines::rows(app.project(), *device).iter();
            rows.find(|row| row.id == *id).map(|row| &row.target)
        }
        Some(Key::Add { target, .. } | Key::New(target)) => Some(target),
        Some(Key::All { .. }) | None => None,
    };
    let played = target.map(|target| crate::parameter_gesture::played_with(app, target));
    let played = played.unwrap_or_default().into_iter();
    played.map(ControlRef::Argument).collect()
}

/// Opens the tab on the control of `target`, by its menu's Show in Mod or a click on its sine.
pub(crate) fn show(target: &FieldRef) -> Message {
    msg(Action::Show(target.clone()))
}

/// Opens the tab on `modulator`, by the key on its title.
pub(crate) fn show_modulator(modulator: DeviceId) -> Message {
    msg(Action::About(modulator))
}

/// Opens the tab on `modulator`, and on one of its rows.
pub(crate) fn open(app: &mut App, modulator: DeviceId, row: Option<u32>) {
    app.close_overlay();
    super::show(app, ColumnView::Modulation);
    app.focus = Focus::Browser;
    app.sidebar.modulation.held = None;
    about(app, modulator);
    if let Some(row) = row {
        // It may be filtered out.
        app.sidebar.modulation.filter.clear();
        select_row(app, Key::Join(modulator, row));
    }
}

pub(crate) fn is_modulator(project: &Project, device: DeviceId) -> bool {
    let held = project.device(device);
    held.is_some_and(|(_, held)| held.kind.capabilities().role == DeviceRole::Modulator)
}

impl Subject {
    /// Whether the set still has it, and as what it was.
    fn stands(&self, project: &Project) -> bool {
        match self {
            Self::Modulator(device) => is_modulator(project, *device),
            Self::Control(target) => project.is_modulation_target(target),
            Self::Everything => true,
        }
    }
}

/// What the list is about: what Hold keeps, else what was asked for last. A control is that only while Device View has
/// the keys.
fn subject(app: &App) -> Subject {
    let state = &app.sidebar.modulation;
    if let Some(held) = &state.held {
        return held.clone();
    }
    let asked = state.asked_for.as_ref();
    let stays = |asked: &&Subject| match asked {
        Subject::Control(_) => app.sidebar.by_device,
        Subject::Modulator(_) | Subject::Everything => true,
    };
    let asked = asked.filter(stays);
    let asked = asked.filter(|asked| asked.stands(app.project()));
    asked.cloned().unwrap_or_default()
}

/// The modulator the list is about, while the tab shows: the tracks that hold something it moves say so.
pub(crate) fn shown_modulator(app: &App) -> Option<DeviceId> {
    let shown = super::shows(app, ColumnView::Modulation).then(|| subject(app));
    match shown? {
        Subject::Modulator(device) => Some(device),
        _ => None,
    }
}

/// The same for a control.
#[cfg(test)]
pub(crate) fn shown_control(app: &App) -> Option<FieldRef> {
    let shown = super::shows(app, ColumnView::Modulation).then(|| subject(app));
    match shown? {
        Subject::Control(target) => Some(target),
        _ => None,
    }
}

/// Keeps the list on `subject` with the selection as it now is.
fn keep(app: &mut App, subject: Subject) {
    app.sidebar.modulation.selected = Selected::of(app);
    app.sidebar.modulation.asked_for = Some(subject);
    app.sidebar.modulation.selected_away = false;
}

/// The list is about `modulator` from here on, unless Hold keeps it on something else.
pub(crate) fn about(app: &mut App, modulator: DeviceId) {
    keep(app, Subject::Modulator(modulator));
}

/// The selection has left the control asked for last. A modulator stays.
fn let_go(app: &mut App) {
    let asked = &mut app.sidebar.modulation.asked_for;
    asked.take_if(|asked| !matches!(asked, Subject::Modulator(_)));
}

/// A click on `device` itself has selected it, or with the modifier keys added it or taken it out. A modulator is what
/// the list is about then. Another device's title ends what it was about, unless that modulator is still selected with
/// it; the ground of its face, which a hand hits beside a control, doesn't.
pub(crate) fn selected(app: &mut App, device: DeviceId, by_title: bool) {
    let devices = &app.selection.devices;
    if is_modulator(app.project(), device) && devices.contains(&device) {
        about(app, device);
        return;
    }
    let_go(app);
    let asked = &mut app.sidebar.modulation.asked_for;
    asked.take_if(|asked| match asked {
        Subject::Modulator(held) => by_title && !app.selection.devices.contains(held),
        _ => false,
    });
}

/// The one modulator that is selected, and nothing with it.
fn selected_modulator(app: &App) -> Option<DeviceId> {
    match app.selection.devices[..] {
        [one] if is_modulator(app.project(), one) => Some(one),
        _ => None,
    }
}

/// Selects the row `key` from outside the list, which scrolls to it.
fn select_row(app: &mut App, key: Key) {
    app.sidebar.modulation.row = Some(key);
    app.sidebar.modulation.reveals = true;
}

/// A press on the control of `target`. A modulator's own number says nothing here: it selects its device, or it is the
/// tab's. While the list is about a modulator it stays so, and the row of a control which that moves is selected.
fn press(app: &mut App, target: FieldRef) {
    let DeviceRef::Chain(device) = target.parameter.device;
    if is_modulator(app.project(), device) {
        return;
    }
    if !app.project().is_modulation_target(&target) {
        let_go(app);
        return;
    }
    let mut played = crate::parameter_gesture::played_with(app, &target);
    if let Subject::Modulator(modulator) = subject(app) {
        let rows = lines::rows(app.project(), modulator);
        let row_of = |target: &FieldRef| rows.iter().find(|row| row.target == *target);
        let row = row_of(&target).or_else(|| played.iter().find_map(row_of));
        if let Some(row) = row.map(|row| row.id) {
            select_row(app, Key::Join(modulator, row));
        }
    }
    let first = played.swap_remove(0);
    let state = &mut app.sidebar.modulation;
    state.touched.retain(|held| *held != first);
    state.touched.insert(0, first.clone());
    state.touched.truncate(TOUCHED);
    if !matches!(state.asked_for, Some(Subject::Modulator(_))) {
        state.asked_for = Some(Subject::Control(first));
    }
}

/// After every message: the control goes with the selection, and the list keeps up while it shows.
pub(super) fn follow(app: &mut App) -> Task<Message> {
    let asked = app.sidebar.modulation.asked_for.as_ref();
    if asked.is_some_and(|asked| !asked.stands(app.project())) {
        app.sidebar.modulation.asked_for = None;
    }
    let shows = super::shows(app, ColumnView::Modulation);
    let now = Selected::of(app);
    let devices_changed = now.devices != app.sidebar.modulation.selected.devices;
    if now != app.sidebar.modulation.selected {
        app.sidebar.modulation.selected = now;
        let_go(app);
    }
    // A modulator that comes to be selected in any way is what the list is about: a copy, a pasted one, one whose face
    // was turned. One selected while the tab was away is what the hand was on last.
    let state = &mut app.sidebar.modulation;
    state.selected_away |= devices_changed && !shows;
    if shows
        && (std::mem::take(&mut state.selected_away) || devices_changed)
        && let Some(modulator) = selected_modulator(app)
    {
        about(app, modulator);
    }
    let held = app.sidebar.modulation.held.as_ref();
    if held.is_some_and(|held| !held.stands(app.project())) {
        app.sidebar.modulation.held = None;
    }
    let mut to = app.sidebar.modulation.place.follow(shows);
    if !shows {
        return Task::none();
    }
    let subject = subject(app);
    let state = &app.sidebar.modulation;
    let asked = Asked {
        subject,
        revision: app.project_revision(),
        track: state.selected.track,
        touched: state.touched.clone(),
        opened: state.opened.clone(),
        filter: state.filter.trim().to_lowercase(),
    };
    if state.asked.as_ref() != Some(&asked) {
        let room = state.room.get();
        let lines = lines::of(app, &asked);
        let only = match &asked.subject {
            Subject::Control(target) => lines::only_join(app, target),
            _ => None,
        };
        let state = &mut app.sidebar.modulation;
        let before = state.asked.replace(asked);
        let now = state.asked.as_ref();
        let same = |of: fn(&Asked) -> (&Subject, &str)| before.as_ref().map(of) == now.map(of);
        // Unless the row was asked for with the subject.
        if !same(|asked| (&asked.subject, "")) && !state.reveals {
            state.row = None;
        }
        if !same(|asked| (&asked.subject, &asked.filter)) {
            to = Some(0.0);
        } else if let Some((top, height)) = lines.joined_since(&state.lines) {
            let offset = to.unwrap_or(state.place.offset);
            to = crate::control::viewport::reveal(top, height, offset, room).or(to);
        }
        if state
            .row
            .as_ref()
            .is_some_and(|row| lines.place(row).is_none())
        {
            state.row = None;
        }
        // The only modulation of a control is selected, so that its Depth is there at once.
        if state.row.is_none() {
            state.row = only.filter(|row| lines.place(row).is_some());
        }
        state.lines = lines;
    }
    let state = &mut app.sidebar.modulation;
    if std::mem::take(&mut state.reveals)
        && let Some(place) = state.row.as_ref().and_then(|row| state.lines.place(row))
    {
        let (top, height) = state.lines.span(place);
        let offset = to.unwrap_or(state.place.offset);
        to = crate::control::viewport::reveal(top, height, offset, state.room.get()).or(to);
    }
    to.map_or_else(Task::none, |offset| scroll(app, offset))
}

fn scroll(app: &mut App, offset: f32) -> Task<Message> {
    app.sidebar.modulation.place.offset = offset;
    super::scroll_to(view::rows_id(), offset)
}

pub(super) fn update(app: &mut App, action: Action) {
    match action {
        Action::Pressed(target) => press(app, target),
        Action::Select(key) => {
            app.control_focus.clear();
            select(app, key);
        }
        Action::Join(key) => join(app, key),
        Action::Pick(device, target) => pick::pick(app, device, target),
        Action::CannotPick(why) => app.status.show(why, crate::status::Severity::Notice),
        Action::Show(target) => {
            app.close_overlay();
            super::show(app, ColumnView::Modulation);
            app.focus = Focus::Browser;
            app.sidebar.by_device = true;
            app.sidebar.modulation.held = None;
            keep(app, Subject::Control(target));
        }
        Action::About(modulator) => open(app, modulator, None),
        Action::Hold => {
            let held = &app.sidebar.modulation.held;
            let held = held.is_none().then(|| subject(app));
            app.sidebar.modulation.held = held;
        }
        Action::LetGo => {
            app.control_focus.clear();
            app.focus = Focus::Browser;
            app.sidebar.modulation.held = None;
            app.sidebar.modulation.asked_for = None;
        }
        Action::Filter(filter) => app.sidebar.modulation.filter = filter,
        Action::Nothing => {}
        Action::Open(device, open) => {
            app.focus = Focus::Browser;
            let opened = &mut app.sidebar.modulation.opened;
            opened.retain(|held| *held != device);
            if open {
                opened.push(device);
            }
        }
        Action::Setting(action) => lfo_face::perform(app, action),
        Action::Remove(device, row) => {
            app.focus = Focus::Browser;
            remove(app, device, row);
        }
        Action::Scrolled(offset) => app.sidebar.modulation.place.offset = offset,
    }
}

/// Selects a row by hand, in the list. A modulation's control comes into Device View, and the list stays on what it is
/// about, with the keys.
fn select(app: &mut App, key: Key) {
    if let Key::Join(device, id) = key {
        let mut rows = lines::rows(app.project(), device).iter();
        let target = rows.find(|row| row.id == id).map(|row| row.target.clone());
        if let Some(target) = target {
            let subject = subject(app);
            go_to(app, target);
            keep(app, subject);
        }
    }
    app.sidebar.modulation.row = Some(key);
    app.focus = Focus::Browser;
}

/// Brings the control of `target` into Device View, which scrolls no further than it must. A Surface's editor stays
/// open or shut: its face has the control either way, and a walk down the list would open one after another.
fn go_to(app: &mut App, target: FieldRef) {
    let DeviceRef::Chain(device) = target.parameter.device;
    let track = target.parameter.track;
    let Some((_, held)) = app.project().device(device) else {
        return;
    };
    let (surface, open) = (held.is_surface(), held.expanded);
    let mut shut = held.clone();
    shut.expanded = false;
    let face = crate::device_chain::width(&shut, &app.project().definitions);
    let in_view = crate::device_chain::shown_track(app) == Some(track);
    if surface && !open {
        crate::browser::select_device(app, track, device);
    } else {
        lfo_face::go(app, target);
    }
    if surface && open {
        // Its face stands after the editor.
        crate::browser::request_end_reveal(app, device, face);
    } else if in_view {
        crate::browser::request_reveal_if_hidden(app, device);
    }
}

/// Joins what a row under Add stands for, as one edit. The one modulation it made is then selected.
fn join(app: &mut App, key: Key) {
    let (edit, target) = match key {
        Key::Join(..) => return,
        Key::Add { device, target, .. } => {
            let edit = ModulationEdit::AddRow(target.clone());
            (Some((device, edit)), Some(target))
        }
        Key::New(target) => (None, Some(target)),
        Key::All { device, of } => {
            let free = lines::free(app.project(), device, of);
            (Some((device, ModulationEdit::AddRows(free))), None)
        }
    };
    let rows = |app: &App| -> Vec<(DeviceId, u32, FieldRef)> {
        let modulators = app.project().modulators();
        let rows = modulators.flat_map(|(_, device)| {
            let rows = device.kind.modulation().iter();
            rows.map(|row| (device.id, row.id, row.target.clone()))
        });
        rows.collect()
    };
    let before = rows(app);
    let done = match (edit, &target) {
        (Some((device, edit)), _) => {
            let edit = ProjectEdit::EditModulation { device, edit };
            crate::edit_actions::run_edit(app, Command::Edit(edit))
        }
        (None, Some(target)) => crate::device_chain::modulate::add(app, target.clone()),
        (None, None) => false,
    };
    if !done {
        return;
    }
    let made = rows(app)
        .into_iter()
        .find(|row| target.as_ref() == Some(&row.2) && !before.contains(row));
    app.sidebar.modulation.row = made.map(|(device, row, _)| Key::Join(device, row));
}

fn remove(app: &mut App, device: DeviceId, row: u32) {
    let edit = ModulationEdit::RemoveRow(row);
    let edit = ProjectEdit::EditModulation { device, edit };
    if crate::edit_actions::run_edit(app, Command::Edit(edit)) {
        app.sidebar.modulation.row = None;
    }
}

/// A key the tab takes while the column has the keys: Some, or None when the key isn't the tab's.
pub(crate) fn keyboard(
    app: &mut App,
    key: &iced::keyboard::Key,
    repeat: bool,
    ignored: bool,
) -> Option<Task<Message>> {
    use iced::keyboard::{Key as Pressed, key::Named};
    if !ignored || app.focus != Focus::Browser || !super::shows(app, ColumnView::Modulation) {
        return None;
    }
    let Pressed::Named(key) = key else {
        return None;
    };
    // A number box or a key of the inspector may be the selected control, and then the arrows are not the list's.
    let control = app.control_focus.current();
    let in_list = control.is_none_or(|id| id.view() != crate::control_focus::View::Modulation);
    let row = app.sidebar.modulation.row.clone();
    match (key, row) {
        (Named::Delete | Named::Backspace, Some(Key::Join(device, row))) if !repeat => {
            remove(app, device, row);
        }
        (Named::Delete | Named::Backspace, _) => {}
        (Named::Enter, Some(row)) if in_list && !repeat => update(app, Action::on_return(&row)),
        (Named::ArrowRight | Named::ArrowLeft, Some(Key::All { of, .. })) if in_list => {
            let open = matches!(key, Named::ArrowRight);
            update(app, Action::Open(of, open));
        }
        (Named::ArrowUp | Named::ArrowDown, row) if in_list => {
            return Some(step(app, row, matches!(key, Named::ArrowDown)));
        }
        (Named::Enter | Named::ArrowUp | Named::ArrowDown, _) => {}
        _ => return None,
    }
    Some(Task::none())
}

/// Selects the row after or before the selected one as a click on it does, stopping at the ends, and brings it into
/// sight.
fn step(app: &mut App, row: Option<Key>, down: bool) -> Task<Message> {
    let lines = &app.sidebar.modulation.lines;
    let next = lines.step(row.as_ref(), down);
    let Some((place, key)) = next.and_then(|place| Some((place, lines.key(place)?.clone()))) else {
        return Task::none();
    };
    if row.as_ref() != Some(&key) {
        select(app, key);
    }
    let state = &app.sidebar.modulation;
    let (top, height) = state.lines.span(place);
    let room = state.room.get();
    match crate::control::viewport::reveal(top, height, state.place.offset, room) {
        Some(offset) => scroll(app, offset),
        None => Task::none(),
    }
}
