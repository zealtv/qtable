//! The Surface face, and beside it, once expanded, the editor for the entry selected on it.
//! Every change is one `EditSurface`, so nothing here owns
//! model state; the entry selection is GUI state on the chain (`State::entry`).
use crate::app::App;
use crate::device_chain::foot_line::{self, Touched};
use crate::device_chain::reorder;
use crate::drafts::{DefinitionField, DraftKey, SurfaceField};
use iced::Task;
use qtable_engine::edit::{DefinitionEdit, EditReport, ProjectEdit, SurfaceEdit};
use qtable_engine::engine::Command;
use qtable_engine::model::{
    Control as FieldControl, DeviceId, EntryKey, FieldDef, FieldType, OscAddress, OscArgument,
    ParameterDef, RangeEnd, Rgba, SurfaceView, Track, VariableKey, VariableValues, slide_range,
};

pub(super) mod collapsed;
pub(crate) mod colour;
pub(super) mod definitions;
pub(crate) mod display;
pub(crate) mod entry_menu;
mod grid;
mod groups;
pub(in crate::device_chain) mod landings;
mod marks;
pub(crate) mod message;
mod overview;
mod panel;
pub(crate) mod shared;
pub(crate) use collapsed::{FaceField, check_exact, reset_face};
pub(super) use collapsed::{column_count, width};
mod span;
mod view;
pub(super) use collapsed::remap_variable;
pub(crate) mod xy;
#[cfg(test)]
pub(super) use view::EDITOR_WIDTH;
pub(super) use view::{open_width, view};

#[derive(Debug, Clone)]
pub(crate) enum Action {
    Value(FaceField, f64, bool),
    Exact(FaceField, String),
    CommitExact(FaceField),
    ExactFocusChecked(FaceField, String, u64, bool),
    /// What a hand on an XY pad sets, named by the pad's first argument; the end of it when `true`.
    Place(FaceField, crate::control::xy_pad::Set, bool),
    /// What a hand on a span sets, named by its low argument; the end of it when `true`.
    Span(FaceField, crate::control::span::Set, bool),
    /// A press on a span: the argument at the end it took, or low's where it took both.
    TakeEnd(FaceField),
    /// What a hand on a colour's field or strip sets, and on its chips; named by its first argument.
    Pick(FaceField, crate::control::colour::Picked),
    Chip(FaceField, crate::control::colour::Chipped),
    /// Give a chip the colour of now, or, when `false`, none.
    KeepChip(FaceField, usize, bool),
    /// A press on a swatch's bar: its picker, which opens once the bar's place is known.
    OpenPicker(FaceField, crate::drafts::ControlId),
    PickerAt(FaceField, Option<iced::Rectangle>),
    /// A double click on a Number box: the argument's default, as one edit.
    Reset(FaceField),
    /// A press on a variable's `−`, or on its `+` when `true`: the value before or after, and the number
    /// it steps takes the keyboard.
    Step(FaceField, crate::drafts::ControlId, bool),
    Fire(DeviceId, EntryKey),
    /// A right click on an entry's cell, where no control has a menu of its own.
    Menu(DeviceId, EntryKey),
    /// Rename and Delete on that menu, whether or not the entry is selected.
    Rename(DeviceId, EntryKey),
    RemoveEntry(DeviceId, EntryKey),
    /// Select an entry without arming a drag: a click on its line in the list of messages.
    Select(DeviceId, EntryKey),
    /// A press on an entry's name while expanded: selects the entry and arms a reorder drag.
    Grab(DeviceId, EntryKey),
    /// The second press of a double click there: `Grab`, and a field in place of the name if the
    /// pointer is released where it is. A tap and then a drag still drags.
    GrabAgain(DeviceId, EntryKey),
    /// A press on a VARIABLES cell's title while expanded: selects the variable.
    SelectVariable(DeviceId, VariableKey),
    /// + Var: declare a variable and place it at the end of the Target Path.
    AddVariable(DeviceId),
    /// Remove from Path: the variable's braces go, and the variable stays.
    TakeOutOfPath(DeviceId, VariableKey),
    /// Where the dragged entry would land now (`reorder`).
    ReorderOver(Option<reorder::Landing>),
    /// The release: the move, as one edit, if the drag lands anywhere.
    ReorderDrop,
    ReorderCancel,
    /// Choose the part of the selected entry's message the editor shows.
    SelectPart(DeviceId, display::Part),
    /// Delete the device's selected entry.
    Remove(DeviceId),
    /// Turn the Surface's Send at Play on or off.
    SendAtPlay(DeviceId, bool),
    /// Add an event, or a parameter when `true`.
    Add(DeviceId, bool),
    /// Add a parameter that has this control.
    AddWith(DeviceId, definitions::ControlChoice),
    Draft(DraftKey, String),
    Submit(DraftKey),
    ToggleAbsolute(DeviceId),
    Definition(DeviceId, DefinitionEdit),
    /// Make Unique: a definition of its own for this Surface.
    MakeUnique(DeviceId),
    /// Use Definition…: opens the list of definitions.
    ChooseDefinition(DeviceId),
    /// A choice from that list.
    UseDefinition(DeviceId, qtable_engine::model::DefinitionId),
}

/// An entry of a Surface, found by key.
#[derive(Clone, Copy)]
pub(super) enum Entry<'a> {
    Event(&'a qtable_engine::model::EventDef),
    Parameter(&'a ParameterDef),
}

pub(super) fn surface(app: &App, id: DeviceId) -> Option<(&Track, SurfaceView<'_>)> {
    let (track, device) = app.project().device(id)?;
    Some((track, device.surface_view(&app.project().definitions)?))
}

/// A test's read of the current value the Surface holds for argument `field` of parameter
/// `parameter`, by index: None while it holds none.
#[cfg(test)]
pub(super) fn held(app: &App, id: DeviceId, parameter: usize, field: usize) -> Option<f64> {
    let (_, t) = surface(app, id)?;
    let entry = &t.parameters()[parameter];
    t.current(&entry.key, &entry.fields[field].key)
        .and_then(qtable_engine::model::CurrentValue::number)
}

/// A test's read of the argument parameter `parameter`'s argument `field` sends, by index.
#[cfg(test)]
pub(super) fn held_argument(
    app: &App,
    id: DeviceId,
    parameter: usize,
    field: usize,
) -> qtable_engine::model::OscArgument {
    let (_, t) = surface(app, id).unwrap();
    let entry = &t.parameters()[parameter];
    t.current_argument(&entry.key, &entry.fields[field])
}

pub(super) fn entry<'a>(surface: SurfaceView<'a>, key: &EntryKey) -> Option<Entry<'a>> {
    surface
        .events()
        .iter()
        .find(|e| &e.key == key)
        .map(Entry::Event)
        .or_else(|| {
            surface
                .parameters()
                .iter()
                .find(|p| &p.key == key)
                .map(Entry::Parameter)
        })
}

/// The name entry `key` was given, empty where it goes by its path.
pub(super) fn entry_name<'a>(app: &'a App, id: DeviceId, key: &EntryKey) -> Option<&'a str> {
    match entry(surface(app, id)?.1, key)? {
        Entry::Event(e) => Some(&e.name),
        Entry::Parameter(p) => Some(&p.name),
    }
}

/// Opens a field in place of the name of entry `key` on the face.
pub(super) fn rename(app: &mut App, id: DeviceId, key: EntryKey) -> Task<crate::messages::Message> {
    let Some(name) = entry_name(app, id, &key).map(str::to_owned) else {
        return Task::none();
    };
    super::begin_rename(app, super::Renaming::Entry(id, key), name)
}

/// Names entry `key`, on every Surface that shares the definition; false where that was refused.
/// The name it has already is no edit.
pub(super) fn rename_entry(app: &mut App, id: DeviceId, key: EntryKey, name: String) -> bool {
    if entry_name(app, id, &key) == Some(name.as_str()) {
        return true;
    }
    let edit = define(app, id, DefinitionEdit::SetName { key, name });
    edit.and_then(|edit| run(app, edit)).is_some()
}

/// The selected entry of a device, if the model still has it.
pub(super) fn selected(app: &App, id: DeviceId) -> Option<EntryKey> {
    let key = app.device_chain.entry.get(&id)?;
    entry(surface(app, id)?.1, key).map(|_| key.clone())
}

/// The selected variable of a device, if the model still has it.
pub(super) fn selected_variable(app: &App, id: DeviceId) -> Option<VariableKey> {
    let key = app.device_chain.variable.get(&id)?;
    surface(app, id)?.1.variable(key).map(|_| key.clone())
}

/// Selects the variable, and its device as the only selected one.
pub(super) fn select_variable(app: &mut App, id: DeviceId, key: VariableKey) {
    set_variable(app, id, key);
    app.control_focus.clear();
}

/// `select_variable` without disturbing the face control handling this interaction: the PATH
/// control's press selects its variable, as an argument's press selects its entry.
pub(super) fn set_variable(app: &mut App, id: DeviceId, key: VariableKey) {
    let Some((track, _)) = surface(app, id) else {
        return;
    };
    let track = track.id;
    if app.device_chain.variable.get(&id) != Some(&key) {
        forget_fields(app, id);
    }
    if app.device_chain.entry.remove(&id).is_some() {
        app.device_chain.part.remove(&id);
        forget_fields(app, id);
    }
    app.device_chain.variable.insert(id, key);
    app.device_chain.track = Some(track);
    app.selection.devices = vec![id];
    app.selection.device_anchor = Some(id);
    crate::detail_switch::focus(app, crate::detail_switch::View::Devices);
}

/// The fields of an entry.
pub(super) fn entry_fields<'a>(found: &Entry<'a>) -> &'a [FieldDef] {
    match found {
        Entry::Event(e) => &e.fields,
        Entry::Parameter(p) => &p.fields,
    }
}

/// The selected entry and the argument the editor shows: the chosen one, else the first; None while a
/// piece of the address is chosen.
pub(super) fn edited_field(
    app: &App,
    id: DeviceId,
) -> Option<(EntryKey, qtable_engine::model::FieldKey)> {
    match display::part(app, id)? {
        display::Part::Argument(field) => Some((selected(app, id)?, field)),
        _ => None,
    }
}

/// Shows `part` of the selected entry's message in the editor.
fn select_part(app: &mut App, id: DeviceId, part: display::Part) {
    set_part(app, id, part);
    app.control_focus.clear();
}

/// `select_part`, without disturbing the face control handling this interaction.
fn set_part(app: &mut App, id: DeviceId, part: display::Part) {
    if app.device_chain.part.get(&id) != Some(&part) {
        forget_fields(app, id);
    }
    app.device_chain.part.insert(id, part);
}

/// An entry's own path.
fn entry_path<'a>(found: &Entry<'a>) -> &'a OscAddress {
    match found {
        Entry::Event(e) => &e.path,
        Entry::Parameter(p) => &p.path,
    }
}

fn run(app: &mut App, edit: ProjectEdit) -> Option<EditReport> {
    crate::edit_actions::run_edit_beside_definition(app, Command::Edit(edit), None)
}

/// `run` for a change to the definition Surface `device` uses.
#[cfg(test)]
fn run_definition(app: &mut App, device: DeviceId, edit: DefinitionEdit) -> Option<EditReport> {
    let edit = define(app, device, edit)?;
    run(app, edit)
}

fn edit(device: DeviceId, edit: SurfaceEdit) -> ProjectEdit {
    ProjectEdit::EditSurface { device, edit }
}

/// A change to the definition Surface `device` uses, which every Surface that shares it sees.
/// None when the device isn't a Surface.
fn define(app: &App, device: DeviceId, edit: DefinitionEdit) -> Option<ProjectEdit> {
    ProjectEdit::edit_definition_of(app.project(), device, edit)
}

/// The fields above the entry editor, which an entry selection doesn't touch.
fn is_header(field: SurfaceField) -> bool {
    matches!(field, SurfaceField::Path | SurfaceField::DefinitionName)
}

fn forget_fields(app: &mut App, id: DeviceId) {
    app.drafts
        .values
        .retain(|key, _| !matches!(key, DraftKey::Surface(d, f) if *d == id && !is_header(*f)));
    app.drafts
        .errors
        .retain(|key, _| !matches!(key, DraftKey::Surface(d, f) if *d == id && !is_header(*f)));
}

/// Selects the entry, and its device as the only selected one.
pub(super) fn select_entry(app: &mut App, id: DeviceId, key: EntryKey) {
    set_entry(app, id, key);
    app.control_focus.clear();
}

/// Shared selection state, without disturbing the face control handling this interaction.
fn set_entry(app: &mut App, id: DeviceId, key: EntryKey) {
    let Some((track, _)) = surface(app, id) else {
        return;
    };
    let track = track.id;
    if app.device_chain.entry.get(&id) != Some(&key) {
        forget_fields(app, id);
        app.device_chain.part.remove(&id);
    }
    if app.device_chain.variable.remove(&id).is_some() {
        forget_fields(app, id);
    }
    app.device_chain.entry.insert(id, key);
    app.device_chain.track = Some(track);
    app.selection.devices = vec![id];
    app.selection.device_anchor = Some(id);
    crate::detail_switch::focus(app, crate::detail_switch::View::Devices);
}

/// Expanded, selects an argument's entry and its part of the message, as the face's controls do on a
/// press. Collapsed, nothing is selected.
pub(super) fn select_argument(
    app: &mut App,
    id: DeviceId,
    key: &EntryKey,
    field: &qtable_engine::model::FieldKey,
) {
    let expanded = app
        .project()
        .device(id)
        .is_some_and(|(_, device)| device.expanded);
    if !expanded {
        return;
    }
    if selected(app, id).as_ref() == Some(key)
        && edited_field(app, id).is_some_and(|(_, shown)| &shown == field)
    {
        return;
    }
    set_entry(app, id, key.clone());
    set_part(app, id, display::Part::Argument(field.clone()));
}

/// The entry and argument behind a face control, found by the indices its control id carries.
pub(crate) fn select_face_control(
    app: &mut App,
    id: DeviceId,
    parameter: bool,
    index: usize,
    position: usize,
) {
    let Some((_, surface)) = surface(app, id) else {
        return;
    };
    let found = if parameter {
        surface
            .parameters()
            .get(index)
            .map(|p| (p.key.clone(), p.fields.get(position)))
    } else {
        surface
            .events()
            .get(index)
            .map(|e| (e.key.clone(), e.fields.get(position)))
    };
    if let Some((key, Some(field))) = found {
        let field = field.key.clone();
        select_argument(app, id, &key, &field);
    }
}

/// Clicking the title bar leaves the entry, so Delete acts on the device again.
pub(super) fn clear_entry(app: &mut App, id: DeviceId) {
    if app.device_chain.entry.remove(&id).is_some() {
        app.device_chain.part.remove(&id);
        forget_fields(app, id);
    }
    if app.device_chain.variable.remove(&id).is_some() {
        forget_fields(app, id);
    }
}

/// Drops selections the model no longer has, after every update.
pub(super) fn reconcile(app: &mut App) {
    collapsed::reconcile(app);
    message::reconcile(app);
    crate::device_chain::hover::reconcile(app);
    landings::reconcile(app);
    let ids: Vec<_> = app.device_chain.entry.keys().copied().collect();
    for id in ids {
        if selected(app, id).is_none() {
            app.device_chain.entry.remove(&id);
            app.device_chain.part.remove(&id);
            forget_fields(app, id);
        }
    }
    let ids: Vec<_> = app.device_chain.variable.keys().copied().collect();
    for id in ids {
        if selected_variable(app, id).is_none() {
            app.device_chain.variable.remove(&id);
            forget_fields(app, id);
        }
    }
    display::reconcile(app);
}

/// What the editor just wrote for the hand to notice, and when: it flashes there.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Placed {
    pub device: DeviceId,
    pub what: Wrote,
    pub at: std::time::Instant,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Wrote {
    /// By + Var in a Target Path: the braces with the variable's name in them.
    Braces(String),
    /// The values a control chosen for an entry's argument added to its message.
    Values(EntryKey, Vec<qtable_engine::model::FieldKey>),
}

impl Placed {
    /// How long it flashes: longer than a pad, since the eye is on the button at the other end of the editor.
    const FLASH: std::time::Duration = std::time::Duration::from_millis(600);

    pub(crate) fn lit(&self, now: std::time::Instant) -> bool {
        now < self.at + Self::FLASH
    }

    /// What flashes now on Surface `device`.
    fn on(app: &App, device: DeviceId) -> Option<&Wrote> {
        let placed = app.device_chain.placed.as_ref()?;
        (placed.device == device && placed.lit(std::time::Instant::now())).then_some(&placed.what)
    }
}

/// The + Var button: a variable named `var` (or `var2`, `var3`… while that name is taken) with values
/// `0..3`, appended to the Target Path as `/{var}`, and selected; one edit, one undo step
/// (decided 2026-12-09), so the path shows the syntax and the variable works at once. The new
/// braces flash in the path, and the status bar says where they are (decided 2026-12-28).
fn add_variable(app: &mut App, id: DeviceId) {
    let Some((_, view)) = surface(app, id) else {
        return;
    };
    let before: Vec<_> = view.variables().iter().map(|v| v.key.clone()).collect();
    let taken = |name: &str| view.variables().iter().any(|v| v.name == name);
    let name = std::iter::once("var".to_owned())
        .chain((2..).map(|n| format!("var{n}")))
        .find(|name| !taken(name))
        .expect("a free name");
    let piece = format!("{{{name}}}");
    let added = SurfaceEdit::AddVariable {
        name,
        values: VariableValues::range(0, 3),
    };
    if run(app, edit(id, added)).is_none() {
        return;
    }
    let key = surface(app, id).and_then(|(_, t)| {
        t.variables()
            .iter()
            .find(|v| !before.contains(&v.key))
            .map(|v| v.key.clone())
    });
    if let Some(key) = key {
        select_variable(app, id, key);
    }
    app.status.show(
        format!("Added {piece} to the end of the Target Path"),
        crate::status::Severity::Notice,
    );
    app.device_chain.placed = Some(Placed {
        device: id,
        what: Wrote::Braces(piece),
        at: std::time::Instant::now(),
    });
}

/// Says that choosing a control of `kind` added values to `entry`, whose arguments were `before`: in the
/// status bar, with what the edit itself had to say, and by a flash on the new values (accepted 2026-12-29).
fn show_added(
    app: &mut App,
    id: DeviceId,
    key: EntryKey,
    kind: qtable_engine::model::JointKind,
    before: &[qtable_engine::model::FieldKey],
) {
    let Some(Entry::Parameter(parameter)) = surface(app, id).and_then(|(_, t)| entry(t, &key))
    else {
        return;
    };
    let fields = parameter.fields.iter().map(|field| &field.key);
    let added: Vec<_> = fields.filter(|k| !before.contains(k)).cloned().collect();
    if added.is_empty() {
        return;
    }
    let values = if added.len() == 1 { "value" } else { "values" };
    let mut said = format!(
        "{} added {} {values}: {} now sends {}",
        kind.name(),
        added.len(),
        parameter.path.text(),
        parameter.fields.len()
    );
    if let Some(more) = app.status.message() {
        said = format!("{said}. {more}");
    }
    app.status.show(said, crate::status::Severity::Notice);
    app.device_chain.placed = Some(Placed {
        device: id,
        what: Wrote::Values(key, added),
        at: std::time::Instant::now(),
    });
}

/// Whether the Target Path holds the variable's braces.
fn is_placed(surface: SurfaceView<'_>, key: &VariableKey) -> bool {
    surface.placed_variables().iter().any(|v| v.key == *key)
}

/// Takes the variable's braces out of the Target Path and keeps the variable. False where the path
/// doesn't hold them.
fn take_out_of_path(app: &mut App, id: DeviceId, key: VariableKey) -> bool {
    let Some(name) = surface(app, id)
        .filter(|(_, surface)| is_placed(*surface, &key))
        .and_then(|(_, surface)| surface.variable(&key).map(|v| v.name.clone()))
    else {
        return false;
    };
    if run(app, edit(id, SurfaceEdit::TakeVariableOutOfPath(key))).is_some() {
        app.status.show(
            format!("Removed {{{name}}} from the Target Path; the variable stays"),
            crate::status::Severity::Notice,
        );
        super::reconcile(app);
    }
    true
}

/// Delete on a selected variable: the variable and its braces go, and hits that pinned it
/// follow again; the status bar says how many.
fn remove_variable(app: &mut App, id: DeviceId, key: VariableKey) -> bool {
    let Some(name) = surface(app, id).and_then(|(_, t)| t.variable(&key).map(|v| v.name.clone()))
    else {
        return false;
    };
    if let Some(report) = run(app, edit(id, SurfaceEdit::RemoveVariable(key))) {
        let hits = report.unpinned_hits;
        let notice = match hits {
            0 => format!("Deleted variable {name}"),
            1 => format!("Deleted variable {name}; 1 hit that pinned it follows again"),
            n => format!("Deleted variable {name}; {n} hits that pinned it follow again"),
        };
        app.status.show(notice, crate::status::Severity::Notice);
        super::reconcile(app);
    }
    true
}

fn free_path(surface: SurfaceView<'_>, base: &str) -> String {
    let used = |text: &str| {
        surface
            .events()
            .iter()
            .map(|e| &e.path)
            .chain(surface.parameters().iter().map(|p| &p.path))
            .any(|path| path.text() == text)
    };
    let mut path = base.to_owned();
    let mut n = 2;
    while used(&path) {
        path = format!("{base}{n}");
        n += 1;
    }
    path
}

/// The buttons that add an event or a parameter.
fn add(app: &mut App, id: DeviceId, parameter: bool) -> Task<crate::messages::Message> {
    match add_entry(app, id, parameter) {
        Some(key) => open_new(app, id, key),
        None => Task::none(),
    }
}

/// The list of + Param: a parameter that has the control `choice`. Both edits go out for the one press, so they
/// are one undo step (`gesture_steps`).
fn add_with(
    app: &mut App,
    id: DeviceId,
    choice: definitions::ControlChoice,
) -> Task<crate::messages::Message> {
    let Some(key) = add_entry(app, id, true) else {
        return Task::none();
    };
    let found = surface(app, id).and_then(|(_, t)| entry(t, &key));
    let edit = found
        .and_then(|found| entry_fields(&found).first())
        .and_then(|field| definitions::first_control(app, id, &key, field, choice))
        .and_then(|edit| define(app, id, edit));
    if let Some(edit) = edit {
        run(app, edit);
    }
    open_new(app, id, key)
}

/// Adds an event, or a parameter, on a free path.
fn add_entry(app: &mut App, id: DeviceId, parameter: bool) -> Option<EntryKey> {
    let (_, surface) = surface(app, id)?;
    let before = surface_keys(app, id);
    let path = OscAddress::Relative(free_path(
        surface,
        if parameter { "/param" } else { "/event" },
    ));
    let kind = if parameter {
        DefinitionEdit::AddParameter {
            path,
            name: String::new(),
        }
    } else {
        DefinitionEdit::AddEvent {
            path,
            name: String::new(),
        }
    };
    define(app, id, kind).and_then(|e| run(app, e))?;
    let keys = surface_keys(app, id);
    keys.into_iter().find(|k| !before.contains(k))
}

/// Opens a new entry on its own path with the stand-in one selected, since its path is the first thing to
/// type (decided 2026-12-23).
fn open_new(app: &mut App, id: DeviceId, key: EntryKey) -> Task<crate::messages::Message> {
    select_entry(app, id, key);
    app.device_chain.part.insert(id, display::Part::Own);
    let path = DraftKey::Surface(id, SurfaceField::EntryPath).input_id();
    iced::widget::operation::focus(path.clone()).chain(iced::widget::operation::select_all(path))
}

/// Every entry key in list order: events, then parameters.
pub(super) fn surface_keys(app: &App, id: DeviceId) -> Vec<EntryKey> {
    surface(app, id)
        .map(|(_, t)| {
            t.events()
                .iter()
                .map(|e| e.key.clone())
                .chain(t.parameters().iter().map(|p| p.key.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// Delete on a selected entry; `false` when the selection holds none, so Delete falls
/// through to the device.
pub(super) fn remove_selected(app: &mut App) -> bool {
    if let [id] = app.selection.devices[..]
        && app.project().device(id).is_some_and(|(_, d)| d.expanded)
        && let Some(key) = selected_variable(app, id)
    {
        return remove_variable(app, id, key);
    }
    let Some((id, key)) = selected_of_device(app) else {
        return false;
    };
    // A chosen variable of the address goes from the path; the entry stays.
    if let Some(variable) = display::chosen_variable(app, id) {
        return take_out_of_path(app, id, variable);
    }
    remove_entry(app, id, key)
}

fn remove_entry(app: &mut App, id: DeviceId, key: EntryKey) -> bool {
    let Some((_, surface)) = surface(app, id) else {
        return false;
    };
    let name = match entry(surface, &key) {
        Some(Entry::Event(e)) => e.display_name().to_owned(),
        Some(Entry::Parameter(p)) => p.display_name().to_owned(),
        None => return false,
    };
    if let Some(report) =
        define(app, id, DefinitionEdit::RemoveEntries { keys: vec![key] }).and_then(|e| run(app, e))
    {
        app.drafts.clear_inspector();
        crate::edit_actions::notify_removal(app, &report, &name);
        super::reconcile(app);
    }
    true
}

/// The one selected device and its selected entry.
pub(super) fn selected_of_device(app: &App) -> Option<(DeviceId, EntryKey)> {
    let [id] = app.selection.devices[..] else {
        return None;
    };
    if !app.project().device(id)?.1.expanded {
        return None;
    }
    Some((id, selected(app, id)?))
}

pub(super) fn move_selection(app: &mut App, delta: isize) -> bool {
    let Some((id, key)) = selected_of_device(app) else {
        return false;
    };
    let keys = surface_keys(app, id);
    let Some(at) = keys.iter().position(|k| *k == key) else {
        return false;
    };
    let next = (at as isize + delta).clamp(0, keys.len() as isize - 1) as usize;
    select_entry(app, id, keys[next].clone());
    true
}

/// A whole number in the OSC Int range: a fraction rounds to the nearest (0.5 gives 1), so an
/// Int box takes what a Float box would, without a refusal.
pub(super) fn whole_number(text: &str) -> Result<i32, String> {
    let text = text.trim();
    if let Ok(exact) = text.parse::<i32>() {
        return Ok(exact);
    }
    number(text)
        .ok()
        .map(f64::round)
        .filter(|n| (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(n))
        .map(|n| n as i32)
        .ok_or_else(|| "Expected a whole number in the OSC Int range".into())
}

pub(super) fn number(text: &str) -> Result<f64, String> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("\"{}\" is not a number", text.trim()))
}

/// Commit before a selection change can remove the exact input from the view.
pub(crate) fn commit_exact(app: &mut App) {
    if let Some((field, _)) = app.device_chain.face.exact.clone() {
        collapsed::leave(app, &field);
    }
}

pub(crate) fn update(app: &mut App, action: Action) -> Task<crate::messages::Message> {
    match action {
        Action::Value(field, value, release) => collapsed::value(app, field, value, release),
        Action::Place(field, set, release) => xy::place(app, field, set, release),
        Action::Span(field, set, release) => span::play(app, field, set, release),
        Action::TakeEnd(end) => span::take(app, end),
        Action::Pick(field, picked) => colour::pick(app, &field, picked),
        Action::Chip(field, chipped) => colour::chip(app, &field, chipped),
        Action::KeepChip(field, place, full) => {
            app.close_overlay();
            colour::keep(app, &field, place, full);
        }
        Action::OpenPicker(field, bar) => return colour::open(app, field, bar),
        Action::PickerAt(field, bounds) => colour::anchor(app, &field, bounds),
        Action::Exact(field, text) => {
            // Only the opening character on a canvas control creates a new input.
            // Existing text inputs already have focus and a cursor; a delayed focus
            // task could otherwise blur them after an arrow nudge commits the draft.
            let opening_input = app
                .device_chain
                .face
                .exact
                .as_ref()
                .is_none_or(|(active, _)| active != &field)
                && collapsed::fields(app, &field).is_some_and(|definition| {
                    matches!(
                        definition.control,
                        qtable_engine::model::Control::Slider | qtable_engine::model::Control::Dial
                    )
                })
                && !xy::takes(app, &field);
            app.selection.devices = vec![field.device];
            app.selection.device_anchor = Some(field.device);
            crate::detail_switch::focus(app, crate::detail_switch::View::Devices);
            select_argument(app, field.device, &field.entry, &field.field);
            let touched = Touched::of(&field.entry, &field.field);
            foot_line::touch(app, field.device, touched);
            app.device_chain.face.exact = Some((field, text));
            app.device_chain.face.error = false;
            // Exact entry already contains the character that opened it. Continue typing at
            // its end instead of replacing it with the Number input's focus selection.
            if opening_input {
                return collapsed::type_on();
            }
        }
        Action::CommitExact(field) => collapsed::commit(app, &field),
        Action::ExactFocusChecked(field, text, generation, focused) => {
            if !focused
                && app.project_generation == generation
                && app.device_chain.face.exact.as_ref() == Some(&(field.clone(), text))
            {
                crate::gesture_steps::isolated(app, |app| collapsed::leave(app, &field));
            }
        }
        Action::Reset(field) => collapsed::reset(app, field),
        Action::Step(field, number, up) => {
            collapsed::step(app, field, number, up);
            // The next arrow or digit goes to the number, as after a click on it.
            if let Some(key) = number.field_key() {
                return iced::widget::operation::focus(key.input_id());
            }
        }
        Action::Fire(id, key) => collapsed::fire(app, id, key),
        Action::Select(id, key) => select_entry(app, id, key),
        Action::Grab(id, key) => landings::grab(app, id, key),
        Action::GrabAgain(id, key) => {
            landings::grab(app, id, key);
            reorder::rename_on_release(app);
        }
        Action::ReorderOver(landing) => reorder::over(app, landing),
        Action::ReorderDrop => landings::drop(app),
        Action::ReorderCancel => reorder::cancel(app),
        Action::SelectPart(id, part) => select_part(app, id, part),
        Action::Remove(id) => {
            if let Some(key) = selected_variable(app, id) {
                remove_variable(app, id, key);
            } else if let Some(key) = selected(app, id) {
                remove_entry(app, id, key);
            }
        }
        Action::Menu(id, key) => entry_menu::open(app, id, key),
        Action::Rename(id, key) => {
            app.close_overlay();
            return rename(app, id, key);
        }
        Action::RemoveEntry(id, key) => {
            app.close_overlay();
            remove_entry(app, id, key);
        }
        Action::Add(id, parameter) => return add(app, id, parameter),
        Action::AddWith(id, choice) => return add_with(app, id, choice),
        Action::AddVariable(id) => add_variable(app, id),
        Action::TakeOutOfPath(id, key) => {
            take_out_of_path(app, id, key);
        }
        Action::SelectVariable(id, key) => select_variable(app, id, key),
        Action::Draft(key, value) => {
            app.drafts.values.insert(key, value);
            app.drafts.errors.remove(&key);
        }
        Action::Submit(key) => submit(app, key),
        Action::SendAtPlay(id, on) => {
            let edit = edit(id, SurfaceEdit::SetSendAtPlay(on));
            crate::edit_actions::run_edit(app, Command::Edit(edit));
        }
        Action::MakeUnique(id) => shared::make_unique(app, id),
        Action::ChooseDefinition(id) => shared::choose_definition(app, id),
        Action::UseDefinition(id, definition) => shared::use_definition(app, id, definition),
        action => structure(app, action),
    }
    Task::none()
}

/// The dropdowns, toggles and field buttons: each is one definition edit.
fn structure(app: &mut App, action: Action) {
    let (id, edit) = match action {
        Action::ToggleAbsolute(id) => {
            let Some(key) = selected(app, id) else { return };
            let Some((_, t)) = surface(app, id) else {
                return;
            };
            let Some(found) = entry(t, &key) else { return };
            let path = match entry_path(&found).clone() {
                OscAddress::Relative(text) => OscAddress::Absolute(text),
                OscAddress::Absolute(text) => OscAddress::Relative(text),
            };
            (id, DefinitionEdit::SetEntryPath { key, path })
        }
        Action::Definition(id, edit) => (id, edit),
        _ => return,
    };
    // The part shown follows the edit: a new argument is shown, a removed one hands over to its
    // neighbour.
    let after = match &edit {
        DefinitionEdit::AddField { .. } => Some(None),
        DefinitionEdit::RemoveField { entry: key, field } => surface(app, id)
            .and_then(|(_, t)| self::entry(t, key))
            .and_then(|found| entry_fields(&found).iter().position(|f| &f.key == field))
            .map(Some),
        _ => None,
    };
    let made = match &edit {
        DefinitionEdit::MakeFieldJoint {
            entry: key, kind, ..
        } => surface(app, id)
            .and_then(|(_, t)| self::entry(t, key))
            .map(|found| {
                let fields = entry_fields(&found).iter();
                let before: Vec<_> = fields.map(|field| field.key.clone()).collect();
                (key.clone(), *kind, before)
            }),
        _ => None,
    };
    if define(app, id, edit).and_then(|e| run(app, e)).is_some() {
        if let Some((key, kind, before)) = made {
            show_added(app, id, key, kind, &before);
        }
        if let (Some(after), Some(key)) = (after, selected(app, id)) {
            let fields = surface(app, id)
                .and_then(|(_, t)| self::entry(t, &key))
                .map(|found| entry_fields(&found));
            let next = fields.and_then(|f| match after {
                None => f.last(),
                Some(at) => f.get(at.min(f.len().saturating_sub(1))),
            });
            if let Some(next) = next {
                let part = display::Part::Argument(next.key.clone());
                app.device_chain.part.insert(id, part);
            }
        }
        collapsed::reset_face(app);
        app.control_focus.clear();
        // Definition rows may shift under their drafts.
        forget_fields(app, id);
    }
}

/// Commits a field's draft as one edit; a rejected draft stays for correction.
pub(crate) fn submit(app: &mut App, key: DraftKey) {
    let DraftKey::Surface(id, field) = key else {
        return;
    };
    let draft = key;
    let Some(text) = app.drafts.values.get(&key).cloned() else {
        return;
    };
    if let SurfaceField::Colour(figure) = field {
        colour::submit(app, figure, key, &text);
        return;
    }
    if let SurfaceField::VariableName | SurfaceField::VariableValues = field {
        submit_variable(app, key, id, field, &text);
        return;
    }
    let entry_key = selected(app, id);
    let Some((_, surface)) = surface(app, id) else {
        return;
    };
    let definition = surface.instance.definition;
    let define = |edit| ProjectEdit::EditDefinition { definition, edit };
    let path_of = |key: &EntryKey| entry(surface, key).map(|found| entry_path(&found).clone());
    let mut notice = None;
    let built: Result<Option<ProjectEdit>, String> = match (field, &entry_key) {
        (SurfaceField::Path, _) => Ok(Some(edit(id, SurfaceEdit::SetPath(text)))),
        (SurfaceField::DefinitionName, _) => Ok(Some(define(DefinitionEdit::Rename(text)))),
        (SurfaceField::Name, Some(key)) => Ok(Some(define(DefinitionEdit::SetName {
            key: key.clone(),
            name: text,
        }))),
        (SurfaceField::EntryPath, Some(key)) => Ok(path_of(key).map(|old| {
            let path = match old {
                OscAddress::Relative(_) => OscAddress::Relative(text),
                OscAddress::Absolute(_) => OscAddress::Absolute(text),
            };
            define(DefinitionEdit::SetEntryPath {
                key: key.clone(),
                path,
            })
        })),
        (SurfaceField::Definition(index, property), Some(key)) => {
            let Some(found) = entry(surface, key) else {
                return;
            };
            let Some(field) = entry_fields(&found).get(index) else {
                return;
            };
            if text.trim().is_empty() && number_property(field, property) {
                // An empty number box puts the stored value back, with no error.
                app.drafts.forget(draft);
                return;
            }
            definition_edit(key, field, property, &text).map(|(edit, said)| {
                notice = said;
                Some(define(edit))
            })
        }
        _ => Ok(None),
    };
    match built {
        Ok(Some(edit)) => {
            let landed = crate::edit_actions::run_edit_beside_definition(
                app,
                Command::Edit(edit),
                Some(key),
            );
            // After the edit, which clears the status bar's transient text on landing.
            if let (Some(_), Some(notice)) = (landed, notice) {
                notice_first(app, notice);
            }
        }
        Ok(None) => app.drafts.forget(key),
        Err(error) => {
            app.drafts.errors.insert(key, error.clone());
            app.status.show_error(error);
        }
    }
}

/// Shows `notice`, then what the edit itself reported (a Default or a held value that moved).
fn notice_first(app: &mut App, notice: String) {
    let said = match app.status.message() {
        Some(earlier) if app.status.severity() == crate::status::Severity::Notice => {
            format!("{notice}; {earlier}")
        }
        _ => notice,
    };
    app.status.show(said, crate::status::Severity::Notice);
}

/// Commits the selected variable's Name (a rename, which rewrites its braces in the Target
/// Path) or Values (`0..48`, or names separated by commas) as one edit.
fn submit_variable(app: &mut App, key: DraftKey, id: DeviceId, field: SurfaceField, text: &str) {
    let Some(variable) = selected_variable(app, id) else {
        app.drafts.forget(key);
        return;
    };
    let built = match field {
        SurfaceField::VariableName => Ok(SurfaceEdit::RenameVariable {
            variable,
            name: text.trim().to_owned(),
        }),
        _ => VariableValues::parse(text)
            .map(|values| SurfaceEdit::SetVariableValues { variable, values })
            .map_err(|e| e.0),
    };
    match built {
        Ok(change) => {
            let report = crate::edit_actions::run_edit_beside_definition(
                app,
                Command::Edit(edit(id, change)),
                Some(key),
            );
            // A name arguments take is every sharing Surface's: the rename reached them all.
            if let Some(report) = report.as_ref().filter(|r| r.shared_definition_users > 1)
                && field == SurfaceField::VariableName
            {
                notice_first(
                    app,
                    format!("Renamed on {} Surfaces", report.shared_definition_users),
                );
            }
            // A narrower set unpins the hits whose value it no longer holds.
            match report.map_or(0, |r| r.unpinned_hits) {
                0 => {}
                1 => app.status.show(
                    "1 hit pinned a value outside the new set and follows again",
                    crate::status::Severity::Notice,
                ),
                n => app.status.show(
                    format!("{n} hits pinned a value outside the new set and follow again"),
                    crate::status::Severity::Notice,
                ),
            }
        }
        Err(error) => {
            app.drafts.errors.insert(key, error.clone());
            app.status.show_error(error);
        }
    }
}

#[cfg(test)]
mod add_tests;
#[cfg(test)]
mod argument_variable_tests;
#[cfg(test)]
mod cost_tests;
#[cfg(test)]
mod display_tests;
#[cfg(test)]
mod entry_menu_tests;
#[cfg(test)]
pub(in crate::device_chain) mod message_tests;
#[cfg(test)]
mod panel_tests;
#[cfg(test)]
mod path_tests;
#[cfg(test)]
mod picture_tests;
#[cfg(test)]
mod shared_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod variable_mark_tests;

/// A colour as typed: six or eight hex digits, with their # or without.
pub(crate) fn colour_argument(text: &str) -> Result<Rgba, String> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    Rgba::parse(&format!("#{digits}")).ok_or_else(|| {
        format!("\"{text}\" is not six or eight hex digits, as #FF8800 and #FF8800CC are")
    })
}

pub(super) fn argument(kind: FieldType, text: &str) -> Result<OscArgument, String> {
    match kind {
        FieldType::Colour => colour_argument(text).map(OscArgument::Colour),
        FieldType::String => Ok(OscArgument::String(text.into())),
        FieldType::Bool => match text {
            "true" | "1" => Ok(OscArgument::Bool(true)),
            "false" | "0" => Ok(OscArgument::Bool(false)),
            _ => Err("Expected true or false".into()),
        },
        FieldType::Int => whole_number(text).map(OscArgument::Int),
        FieldType::Float => number(text).and_then(|v| {
            if (v as f32).is_finite() {
                Ok(OscArgument::Float(v as f32))
            } else {
                Err("Number is outside the OSC Float range".into())
            }
        }),
    }
}

/// Whether `property` of `field` is typed into a number box (Min, Max, Threshold, and a Default or
/// option value of a number type), so an empty box means "no change".
fn number_property(field: &FieldDef, property: DefinitionField) -> bool {
    let numeric = matches!(field.value_type, FieldType::Int | FieldType::Float);
    match property {
        DefinitionField::Min | DefinitionField::Max | DefinitionField::Threshold => true,
        DefinitionField::Default | DefinitionField::OptionValue(_) => numeric,
        DefinitionField::Name | DefinitionField::OptionLabel(_) => false,
    }
}

/// The name a refusal of the Surface definition field `key` carries when the box gives up the
/// typed text, if `key` is a number box: "Min", "Default"…
pub(crate) fn number_box_name(app: &App, key: DraftKey) -> Option<&'static str> {
    if let DraftKey::Surface(_, SurfaceField::Colour(figure)) = key {
        return Some(figure.name());
    }
    let DraftKey::Surface(id, SurfaceField::Definition(index, property)) = key else {
        return None;
    };
    let field = surface(app, id)
        .and_then(|(_, t)| entry(t, &selected(app, id)?))
        .and_then(|e| entry_fields(&e).get(index).cloned())?;
    number_property(&field, property).then_some(match property {
        DefinitionField::Min => "Min",
        DefinitionField::Max => "Max",
        DefinitionField::Threshold => "Threshold",
        DefinitionField::Default => "Default",
        _ => "Option value",
    })
}

fn definition_edit(
    entry: &EntryKey,
    field: &FieldDef,
    property: DefinitionField,
    text: &str,
) -> Result<(DefinitionEdit, Option<String>), String> {
    let entry = entry.clone();
    let key = field.key.clone();
    let mut notice = None;
    let edit = match property {
        DefinitionField::Name => DefinitionEdit::SetFieldName {
            entry,
            field: key,
            name: text.into(),
        },
        DefinitionField::Min | DefinitionField::Max => {
            // The typed bound lands; the other slides out of its way, keeping the width.
            let (end, other, other_end) = if property == DefinitionField::Min {
                (RangeEnd::Min, 1, "Max")
            } else {
                (RangeEnd::Max, 0, "Min")
            };
            let was = field.range.unwrap_or([0.0, 1.0]);
            let typed = number(text)?;
            // An Int's bounds are whole numbers: a fraction rounds, as an Int Default does.
            let typed = if field.value_type == FieldType::Int {
                typed.round()
            } else {
                typed
            };
            let range = slide_range(was, end, typed);
            if range[other] != was[other] {
                notice = Some(format!(
                    "{other_end} moved to {}",
                    crate::control::ValueFormat::field_bound(field).display(range[other])
                ));
            }
            DefinitionEdit::SetFieldRange {
                entry,
                field: key,
                range: Some(range),
            }
        }
        DefinitionField::Default => {
            let default = argument(field.value_type, text)?;
            // A Default outside the range lands, and the nearer bound moves out to include it.
            if let Some([min, max]) = field.range
                && !matches!(
                    field.control,
                    FieldControl::Enum | FieldControl::Toggle | FieldControl::Text
                )
            {
                let typed = match default {
                    OscArgument::Int(v) => f64::from(v),
                    OscArgument::Float(v) => f64::from(v),
                    _ => f64::NAN,
                };
                let (end, bound) = if typed < min {
                    ("Min", Some(typed))
                } else if typed > max {
                    ("Max", Some(typed))
                } else {
                    ("", None)
                };
                if let Some(bound) = bound {
                    notice = Some(format!(
                        "{end} moved to {}",
                        crate::control::ValueFormat::field_bound(field).display(bound)
                    ));
                }
            }
            DefinitionEdit::SetFieldDefault {
                entry,
                field: key,
                default,
            }
        }
        DefinitionField::Threshold => DefinitionEdit::SetFieldThreshold {
            entry,
            field: key,
            // Never below none; past the largest Float it stays refused, as Min and Max are.
            threshold: number(text)?.max(0.0),
        },
        DefinitionField::OptionLabel(index) | DefinitionField::OptionValue(index) => {
            let mut options = field.options.clone();
            let option = options.get_mut(index).ok_or("Option no longer exists")?;
            if matches!(property, DefinitionField::OptionLabel(_)) {
                option.label = text.into();
                if field.value_type == FieldType::String {
                    option.value = OscArgument::String(text.into());
                }
            } else {
                option.value = argument(field.value_type, text)?;
            }
            DefinitionEdit::SetFieldOptions {
                entry,
                field: key,
                options,
            }
        }
    };
    Ok((edit, notice))
}
