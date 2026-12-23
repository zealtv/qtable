//! The Surface face, and beside it, once expanded, the editor for the entry selected on it.
//! Every change is one `EditSurface`, so nothing here owns
//! model state; the entry selection is GUI state on the chain (`State::entry`).
use crate::app::App;
use crate::drafts::{DefinitionField, DraftKey, SurfaceField};
use iced::Task;
use qtable_engine::edit::{DefinitionEdit, EditReport, ProjectEdit, SurfaceEdit};
use qtable_engine::engine::Command;
use qtable_engine::model::{
    Control as FieldControl, DeviceId, EntryKey, FieldDef, FieldType, OscAddress, OscArgument,
    ParameterDef, PathVariable, RangeEnd, SurfaceView, Track, VariableKey, VariableValues,
    slide_range,
};

pub(super) mod collapsed;
pub(super) mod definitions;
mod groups;
pub(super) mod reorder;
pub(crate) mod shared;
pub(crate) use collapsed::{FaceField, check_exact, keyboard, opens_a_number, reset_face};
pub(super) use collapsed::{column_count, width};
mod view;
pub(super) use view::{EDITOR_WIDTH, view};

#[derive(Debug, Clone)]
pub(crate) enum Action {
    Fold(DeviceId),
    Value(FaceField, f64, bool),
    Exact(FaceField, String),
    CommitExact(FaceField),
    ExactFocusChecked(FaceField, String, u64, bool),
    /// A double click on a Number box: the argument's default, as one edit.
    Reset(FaceField),
    Fire(DeviceId, EntryKey),
    /// Select an entry without arming a drag (the capture harness and tests; the face uses `Grab`).
    #[cfg(any(test, feature = "dev-hooks"))]
    Select(DeviceId, EntryKey),
    /// A press on a title strip while expanded: selects the entry and arms a reorder drag.
    Grab(DeviceId, EntryKey),
    /// A press on a VARIABLES cell's title while expanded: selects the variable.
    SelectVariable(DeviceId, VariableKey),
    /// + Var: declare a variable and place it at the end of the Target Path.
    AddVariable(DeviceId),
    /// Where the dragged entry would land now (`reorder`).
    ReorderOver(Option<reorder::Landing>),
    /// The release: the move, as one edit, if the drag lands anywhere.
    ReorderDrop,
    ReorderCancel,
    /// Choose the field tab the editor shows for the selected entry.
    SelectField(DeviceId, qtable_engine::model::FieldKey),
    /// Delete the device's selected entry.
    Remove(DeviceId),
    /// Turn the Surface's Send at Play on or off.
    SendAtPlay(DeviceId, bool),
    /// Add an event, or a parameter when `true`.
    Add(DeviceId, bool),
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

/// The variable whose uses the face lights: the selected one while expanded. Collapsed, where a
/// title selects nothing, it is the one whose box was clicked last and still has the focus.
pub(super) fn lit_variable<'a>(
    app: &App,
    device: &qtable_engine::model::Device,
    surface: SurfaceView<'a>,
) -> Option<&'a PathVariable> {
    if device.expanded {
        return surface.variable(&selected_variable(app, device.id)?);
    }
    match app.control_focus.current()?.field_key()? {
        DraftKey::Surface(id, SurfaceField::Variable(index)) if id == device.id => {
            surface.variables().get(index)
        }
        _ => None,
    }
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
        app.device_chain.field.remove(&id);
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

/// The selected entry and the field its editor tab shows: the chosen tab, else the first.
pub(super) fn edited_field(
    app: &App,
    id: DeviceId,
) -> Option<(EntryKey, qtable_engine::model::FieldKey)> {
    let key = selected(app, id)?;
    let found = entry(surface(app, id)?.1, &key)?;
    let fields = entry_fields(&found);
    let chosen = app
        .device_chain
        .field
        .get(&id)
        .and_then(|k| fields.iter().find(|f| &f.key == k))
        .or_else(|| fields.first())?;
    Some((key, chosen.key.clone()))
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
        app.device_chain.field.remove(&id);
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

/// Expanded, selects an argument's entry and its inspector tab, as the face's controls do on a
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
    if app.device_chain.field.get(&id) != Some(field) {
        forget_fields(app, id);
    }
    app.device_chain.field.insert(id, field.clone());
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
        app.device_chain.field.remove(&id);
        forget_fields(app, id);
    }
    if app.device_chain.variable.remove(&id).is_some() {
        forget_fields(app, id);
    }
}

/// Drops selections the model no longer has, after every update.
pub(super) fn reconcile(app: &mut App) {
    collapsed::reconcile(app);
    reorder::reconcile(app);
    let ids: Vec<_> = app.device_chain.entry.keys().copied().collect();
    for id in ids {
        if selected(app, id).is_none() {
            app.device_chain.entry.remove(&id);
            app.device_chain.field.remove(&id);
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
}

/// The + Var button: a variable named `var` (or `var2`, `var3`… while that name is taken) with values
/// `0..3`, appended to the Target Path as `/{var}`, and selected; one edit, one undo step
/// (decided 2026-12-09), so the path shows the syntax and the variable works at once.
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

fn add(app: &mut App, id: DeviceId, parameter: bool) {
    let Some((_, surface)) = surface(app, id) else {
        return;
    };
    let before: Vec<_> = surface
        .events()
        .iter()
        .map(|e| e.key.clone())
        .chain(surface.parameters().iter().map(|p| p.key.clone()))
        .collect();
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
    if define(app, id, kind).and_then(|e| run(app, e)).is_none() {
        return;
    }
    let added = surface_keys(app, id)
        .into_iter()
        .find(|k| !before.contains(k));
    if let Some(key) = added {
        select_entry(app, id, key);
    }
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
        Action::Fold(id) => {
            if let Some((_, device)) = app.project().device(id) {
                let expanded = !device.expanded;
                run(
                    app,
                    ProjectEdit::SetDeviceExpanded {
                        device: id,
                        expanded,
                    },
                );
                collapsed::reset_face(app);
                app.control_focus.clear();
            }
        }
        Action::Value(field, value, release) => collapsed::value(app, field, value, release),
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
                });
            app.selection.devices = vec![field.device];
            app.selection.device_anchor = Some(field.device);
            crate::detail_switch::focus(app, crate::detail_switch::View::Devices);
            select_argument(app, field.device, &field.entry, &field.field);
            app.device_chain.face.exact = Some((field, text));
            app.device_chain.face.error = false;
            // Exact entry already contains the character that opened it. Continue typing at
            // its end instead of replacing it with the Number input's focus selection.
            if opening_input {
                let id = iced::widget::Id::new("target-face-exact");
                return iced::widget::operation::focus(id.clone())
                    .chain(iced::widget::operation::move_cursor_to_end(id));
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
        Action::Fire(id, key) => collapsed::fire(app, id, key),
        #[cfg(any(test, feature = "dev-hooks"))]
        Action::Select(id, key) => select_entry(app, id, key),
        Action::Grab(id, key) => reorder::grab(app, id, key),
        Action::ReorderOver(landing) => reorder::over(app, landing),
        Action::ReorderDrop => reorder::drop(app),
        Action::ReorderCancel => reorder::cancel(app),
        Action::SelectField(id, field) => {
            if app.device_chain.field.get(&id) != Some(&field) {
                forget_fields(app, id);
            }
            app.device_chain.field.insert(id, field);
            app.control_focus.clear();
        }
        Action::Remove(id) => {
            if let Some(key) = selected_variable(app, id) {
                remove_variable(app, id, key);
            } else if let Some(key) = selected(app, id) {
                remove_entry(app, id, key);
            }
        }
        Action::Add(id, parameter) => add(app, id, parameter),
        Action::AddVariable(id) => add_variable(app, id),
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
            let path = match entry(t, &key) {
                Some(Entry::Event(e)) => e.path.clone(),
                Some(Entry::Parameter(p)) => p.path.clone(),
                None => return,
            };
            let path = match path {
                OscAddress::Relative(text) => OscAddress::Absolute(text),
                OscAddress::Absolute(text) => OscAddress::Relative(text),
            };
            (id, DefinitionEdit::SetEntryPath { key, path })
        }
        Action::Definition(id, edit) => (id, edit),
        _ => return,
    };
    // The tab follows the edit: a new field opens, a removed one hands over to its neighbour.
    let after = match &edit {
        DefinitionEdit::AddField { .. } => Some(None),
        DefinitionEdit::RemoveField { entry: key, field } => surface(app, id)
            .and_then(|(_, t)| self::entry(t, key))
            .and_then(|found| entry_fields(&found).iter().position(|f| &f.key == field))
            .map(Some),
        _ => None,
    };
    if define(app, id, edit).and_then(|e| run(app, e)).is_some() {
        if let (Some(after), Some(key)) = (after, selected(app, id)) {
            let fields = surface(app, id)
                .and_then(|(_, t)| self::entry(t, &key))
                .map(|found| entry_fields(&found));
            let next = fields.and_then(|f| match after {
                None => f.last(),
                Some(at) => f.get(at.min(f.len().saturating_sub(1))),
            });
            if let Some(next) = next {
                app.device_chain.field.insert(id, next.key.clone());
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
    let path_of = |key: &EntryKey| match entry(surface, key) {
        Some(Entry::Event(e)) => Some(e.path.clone()),
        Some(Entry::Parameter(p)) => Some(p.path.clone()),
        None => None,
    };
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
            let fields = match entry(surface, key) {
                Some(Entry::Event(e)) => &e.fields,
                Some(Entry::Parameter(p)) => &p.fields,
                None => return,
            };
            let Some(field) = fields.get(index) else {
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
mod argument_variable_tests;
#[cfg(test)]
mod path_tests;
#[cfg(test)]
mod shared_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod variable_mark_tests;

pub(super) fn argument(kind: FieldType, text: &str) -> Result<OscArgument, String> {
    match kind {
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
