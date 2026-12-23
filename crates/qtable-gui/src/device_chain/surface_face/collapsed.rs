//! Generated controls in whole-entry columns; the title strip selects an entry while expanded.
use super::{Action, edit, groups, run, surface};
use crate::app::App;
use crate::control::device_layout;
use crate::control::{self, Dropdown, Number, SizeRole, Text, Toggle, ValueFormat};
use crate::control_focus::View;
use crate::device_chain::typed_value;
use crate::drafts::{Control, ControlId, DraftKey, SurfaceField};
use crate::info::{EntryRef, Help, Id, Subject};
use crate::messages::Message;
use crate::parameter_gesture;
use crate::style::detail;
use iced::widget::{column, container, mouse_area, row, scrollable, text};
use iced::{Element, Length, Task};
use qtable_engine::edit::{ProjectEdit, SurfaceEdit};
use qtable_engine::model::{
    Control as Kind, ControlRef, Device, DeviceId, DeviceRef, EntryKey, EventRef, FieldDef,
    FieldRef, FieldType, ParameterKey, ParameterRef, PathVariable, SurfaceView, TARGET_PATH,
};
use std::borrow::Cow;

/// Room for cells below the headings.
const HEIGHT: f32 =
    detail::DEVICE_BODY_HEIGHT - 2.0 * detail::DEVICE_BODY_INSET - detail::DEVICE_HEADING;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FaceField {
    pub device: DeviceId,
    pub entry: EntryKey,
    pub field: qtable_engine::model::FieldKey,
    pub parameter: bool,
}

/// The text a Text argument's box shows: the value the Surface holds, else the argument's default.
pub(super) fn stored_text(app: &App, key: &FaceField, field: &FieldDef) -> String {
    surface(app, key.device)
        .map(|(_, t)| t.text(&key.entry, field))
        .unwrap_or_default()
}

#[derive(Default)]
pub(crate) struct State {
    pub exact: Option<(FaceField, String)>,
    pub error: bool,
}

/// Whether a face field is a variable's control (`TARGET_PATH`, keyed by the variable).
fn is_variable(key: &FaceField) -> bool {
    key.parameter && key.entry.0 == TARGET_PATH
}

/// The variable behind a face field of the VARIABLES section.
fn variable<'a>(app: &'a App, key: &FaceField) -> Option<&'a PathVariable> {
    let (_, t) = surface(app, key.device)?;
    is_variable(key)
        .then(|| t.variables().iter().find(|v| v.key.0 == key.field.0))
        .flatten()
}

/// The definition behind a face control; None once it has gone, as when its argument takes a
/// variable.
pub(super) fn fields<'a>(app: &'a App, key: &FaceField) -> Option<Cow<'a, FieldDef>> {
    if is_variable(key) {
        return variable(app, key).map(|v| Cow::Owned(v.field_def()));
    }
    let (_, t) = surface(app, key.device)?;
    let fields = if key.parameter {
        &t.parameters().iter().find(|p| p.key == key.entry)?.fields
    } else {
        &t.events().iter().find(|e| e.key == key.entry)?.fields
    };
    fields
        .iter()
        .find(|f| f.key == key.field && f.has_control())
        .map(Cow::Borrowed)
}

/// The face control's spec, named as its label reads, so a range refusal names the argument.
fn named_spec(app: &App, key: &FaceField) -> Option<qtable_engine::model::ParameterSpec> {
    if is_variable(key) {
        return variable(app, key).map(PathVariable::spec);
    }
    let (_, t) = surface(app, key.device)?;
    if key.parameter {
        let p = t.parameters().iter().find(|p| p.key == key.entry)?;
        p.field_spec(p.fields.iter().position(|f| f.key == key.field)?)
    } else {
        let e = t.events().iter().find(|e| e.key == key.entry)?;
        e.field_spec(e.fields.iter().position(|f| f.key == key.field)?)
    }
}

fn reference(app: &App, key: &FaceField) -> Option<FieldRef> {
    Some(FieldRef {
        parameter: ParameterRef {
            track: app.project().device(key.device)?.0.id,
            device: DeviceRef::Chain(key.device),
            key: ParameterKey(key.entry.0.clone()),
        },
        field: key.field.clone(),
    })
}

/// The face control's On Release hold, if one is in progress.
#[cfg(test)]
pub(crate) fn held(app: &App, key: &FaceField) -> Option<f64> {
    app.parameter_gesture.held(&reference(app, key)?)
}

/// The face control a held Surface argument belongs to.
fn face_key(app: &App, field: &FieldRef) -> Option<FaceField> {
    let DeviceRef::Chain(device) = field.parameter.device;
    (app.project().device(device)?.0.id == field.parameter.track).then(|| FaceField {
        device,
        entry: EntryKey(field.parameter.key.0.clone()),
        field: field.field.clone(),
        parameter: true,
    })
}

/// Clears the face's own state and the Surface holds it showed, as a fold, a definition edit,
/// Escape or a vanished field does. The Mixer's hold is not the face's to drop.
pub(crate) fn reset_face(app: &mut App) {
    app.device_chain.face = Default::default();
    app.parameter_gesture.end_chain();
}

/// Choosing from the face: the device, and while expanded the argument's entry and tab too, or
/// for a VARIABLES control its variable, the editor's third kind of selection.
fn choose_argument(app: &mut App, key: &FaceField) {
    choose(app, key.device);
    if !is_variable(key) {
        super::select_argument(app, key.device, &key.entry, &key.field);
        return;
    }
    let expanded = app
        .project()
        .device(key.device)
        .is_some_and(|(_, device)| device.expanded);
    let variable = qtable_engine::model::VariableKey(key.field.0.clone());
    if expanded && super::selected_variable(app, key.device).as_ref() != Some(&variable) {
        super::set_variable(app, key.device, variable);
    }
}

fn choose(app: &mut App, device: DeviceId) {
    app.selection.devices = vec![device];
    app.selection.device_anchor = Some(device);
    crate::detail_switch::focus(app, crate::detail_switch::View::Devices);
}

/// Return the argument to its default as a release: one edit, and no hold or typed draft left.
pub(super) fn reset(app: &mut App, key: FaceField) {
    // A variable returns to its first value, the spec's default: its argument's default is
    // an i32, which a range above 2^31 can't hold.
    let default = match variable(app, &key) {
        Some(variable) => Some(variable.spec().default),
        None => fields(app, &key).map(|f| f.default_value()),
    };
    let Some(default) = default else {
        return;
    };
    if app
        .device_chain
        .face
        .exact
        .as_ref()
        .is_some_and(|(k, _)| k == &key)
    {
        app.device_chain.face.exact = None;
        app.device_chain.face.error = false;
    }
    value(app, key, default, true);
}

pub(super) fn value(app: &mut App, key: FaceField, value: f64, release: bool) {
    let Some(field) = fields(app, &key).map(Cow::into_owned) else {
        return;
    };
    let field = &field;
    let spec = named_spec(app, &key).unwrap_or_else(|| field.spec());
    let value = match spec.check(value) {
        Ok(value) => value,
        Err(error) => {
            app.status.show_error(error);
            return;
        }
    };
    if key.parameter {
        let reference = reference(app, &key).unwrap();
        let send = if release {
            parameter_gesture::release(app, &reference, value)
        } else {
            parameter_gesture::drag(app, &reference, value)
        };
        if send.is_some() {
            run(
                app,
                ProjectEdit::SetParameter {
                    target: reference.parameter,
                    values: vec![(reference.field, value)],
                },
            );
        }
    } else {
        let argument = argument(field, value);
        let current = surface(app, key.device).map_or_else(
            || field.current_argument(None),
            |(_, t)| t.current_argument(&key.entry, field),
        );
        if argument != current {
            run(
                app,
                edit(
                    key.device,
                    SurfaceEdit::SetFieldValue {
                        entry: key.entry.clone(),
                        field: key.field.clone(),
                        value: argument,
                    },
                ),
            );
        }
    }
    choose_argument(app, &key);
}

fn argument(field: &FieldDef, value: f64) -> qtable_engine::model::OscArgument {
    field.argument_at(value)
}

/// Query after a mouse release has reached the text input. Match the captured draft and
/// project generation on reply, just as other pending fields and device renames do.
pub(crate) fn check_exact(app: &App) -> Task<Message> {
    let Some((field, text)) = app.device_chain.face.exact.clone() else {
        return Task::none();
    };
    let generation = app.project_generation;
    crate::field_focus::check_widget_focus(iced::widget::Id::new("target-face-exact")).map(
        move |focused| {
            super::view::msg(Action::ExactFocusChecked(
                field.clone(),
                text.clone(),
                generation,
                focused,
            ))
        },
    )
}

pub(super) fn commit(app: &mut App, submitted: &FaceField) {
    let Some((key, text)) = app.device_chain.face.exact.clone() else {
        return;
    };
    if &key != submitted {
        return;
    }
    let Some(field) = fields(app, &key).map(Cow::into_owned) else {
        return;
    };
    let field = &field;
    let slides = typed_over(field.control);
    if slides && text.trim().is_empty() {
        // Nothing typed puts the control's value back, as an empty number box does.
        app.device_chain.face.exact = None;
        app.device_chain.face.error = false;
        return;
    }
    let built = if field.control == Kind::Text {
        Ok(edit(
            key.device,
            SurfaceEdit::SetFieldValue {
                entry: key.entry.clone(),
                field: key.field.clone(),
                value: qtable_engine::model::OscArgument::String(text.clone()),
            },
        ))
    } else {
        let spec = named_spec(app, &key).unwrap_or_else(|| field.spec());
        spec.parse_to_nearest(&text).map(|value| {
            if key.parameter {
                let reference = reference(app, &key).unwrap();
                ProjectEdit::SetParameter {
                    target: reference.parameter,
                    values: vec![(reference.field, value)],
                }
            } else {
                edit(
                    key.device,
                    SurfaceEdit::SetFieldValue {
                        entry: key.entry.clone(),
                        field: key.field.clone(),
                        value: argument(field, value),
                    },
                )
            }
        })
    };
    let ok = match built {
        Ok(edit) => run(app, edit).is_some(),
        Err(error) => {
            app.status.show_error(error);
            false
        }
    };
    app.device_chain.face.error = !ok;
    if ok {
        app.device_chain.face.exact = None;
        if let Some(reference) = key.parameter.then(|| reference(app, &key)).flatten() {
            app.parameter_gesture.end(&reference);
        }
    }
    // Exact entry selected its argument when typing began. A blur commit must keep
    // the selection established by the outside click.
}

/// Commits as a click away does. A slider or dial that refuses the text shows its value again, and
/// the status bar says which control refused it; only Return keeps the text to be put right.
pub(super) fn leave(app: &mut App, key: &FaceField) {
    commit(app, key);
    let slides = fields(app, key).is_some_and(|field| typed_over(field.control));
    if !slides || !app.device_chain.face.error {
        return;
    }
    app.device_chain.face = State::default();
    let name = named_spec(app, key).map(|spec| spec.name.into_owned());
    if let (Some(name), Some(error)) = (name, app.status.message().map(str::to_owned)) {
        app.status.show_error(format!("{name}: {error}"));
    }
}

/// Whether typing opens a field over this control, which otherwise shows none.
fn typed_over(control: Kind) -> bool {
    matches!(control, Kind::Slider | Kind::Dial)
}

/// The names of an event's Text arguments that would send empty text although the receiver
/// gave them no default: an imported string field with no `VALUE` and no `VALS` starts as `""`
/// (`SeedSource::Synthesized`), which a receiver such as bopOS refuses (observed 2026-12-08).
/// A field the receiver did give a value, one typed by hand, and one holding text are left out.
pub(super) fn empty_imported_texts(app: &App, device: DeviceId, key: &EntryKey) -> Vec<String> {
    let Some((_, t)) = surface(app, device) else {
        return Vec::new();
    };
    let Some(event) = t.event(key) else {
        return Vec::new();
    };
    event
        .fields
        .iter()
        .enumerate()
        .filter(|(_, field)| {
            field.has_control()
                && field.value_type == FieldType::String
                && field.control == Kind::Text
                && field.source.as_ref().is_some_and(|source| {
                    source.seed_source == qtable_engine::model::SeedSource::Synthesized
                })
                && t.text(key, field).is_empty()
        })
        .map(|(position, field)| field.display_name(position).into_owned())
        .collect()
}

pub(super) fn fire(app: &mut App, device: DeviceId, key: EntryKey) {
    let Some((track, _)) = app.project().device(device) else {
        return;
    };
    let track = track.id;
    choose(app, device);
    if app
        .project()
        .device(device)
        .is_some_and(|(_, d)| d.expanded)
    {
        super::set_entry(app, device, key.clone());
    }
    let empty = empty_imported_texts(app, device, &key);
    crate::edit_actions::execute(
        app,
        qtable_engine::engine::Command::FireEvent {
            track,
            event: qtable_engine::model::EventRef { device, key },
        },
    );
    // Say so as the empty text goes (the event still fires, since another receiver may take it),
    // after the send has cleared the bar's transient messages and unless it reported an error.
    if !empty.is_empty() && app.status.severity() != crate::status::Severity::Error {
        app.status.show(
            format!(
                "Sent empty text for {}: the receiver gave no default. Type some before firing.",
                empty.join(", ")
            ),
            crate::status::Severity::Notice,
        );
    }
}

pub(super) fn reconcile(app: &mut App) {
    let valid = |key: &FaceField| {
        app.project()
            .device(key.device)
            .is_some_and(|(track, _)| super::super::shown_track(app) == Some(track.id))
            && fields(app, key).is_some()
            && crate::detail_switch::shows(app, crate::detail_switch::View::Devices)
    };
    if app
        .device_chain
        .face
        .exact
        .as_ref()
        .is_some_and(|(k, _)| !valid(k))
        || app
            .parameter_gesture
            .chain_fields()
            .any(|field| face_key(app, field).is_none_or(|k| !valid(&k)))
    {
        reset_face(app);
        app.control_focus.clear();
    }
}

/// The rows of controls, as places among `fields`. An argument that takes a variable has left the
/// face, where the variable's one control under VARIABLES stands for it (decided 2026-12-23).
/// Neighbouring dials share a row; other controls retain their full column width.
fn field_rows(fields: &[FieldDef]) -> Vec<Vec<usize>> {
    let mut own = (0..fields.len())
        .filter(|&position| fields[position].has_control())
        .peekable();
    let dial = |position: usize| fields[position].control == Kind::Dial;
    let mut rows = Vec::new();
    while let Some(first) = own.next() {
        let second = own.next_if(|&next| dial(first) && dial(next));
        rows.push(std::iter::once(first).chain(second).collect());
    }
    rows
}

/// The title strip already names a parameter's only control, so that carries no label.
fn labelled(fields: &[FieldDef], parameter: bool) -> bool {
    !(parameter && FieldDef::only_control(fields).is_some())
}

/// Number box, Text and Enum carry their label in a row above; a Toggle, Slider and
/// action name themselves, and a Dial draws its label inside its cell.
pub(super) fn label_row(control: Kind) -> bool {
    matches!(control, Kind::NumberBox | Kind::Text | Kind::Enum)
}

fn field_height(fields: &[FieldDef], parameter: bool) -> f32 {
    let rows = field_rows(fields);
    let labelled = labelled(fields, parameter);
    rows.iter()
        .map(|r| match fields[r[0]].control {
            Kind::Dial => crate::control::dial::HEIGHT,
            control if labelled && label_row(control) => detail::DEVICE_LABELLED_ROW,
            _ => detail::CONTROL_HEIGHT,
        })
        .sum::<f32>()
        + rows.len().saturating_sub(1) as f32 * detail::DEVICE_ROW_GAP
}

/// A cell: its edge, an 18 px title strip, then its fields' controls; the strip alone where no
/// field has one.
fn cell_height(fields: &[FieldDef], parameter: bool) -> f32 {
    2.0 * detail::DEVICE_CELL_EDGE
        + detail::DEVICE_CELL_STRIP
        + if !fields.iter().any(FieldDef::has_control) {
            0.0
        } else {
            detail::DEVICE_ROW_GAP + field_height(fields, parameter) + detail::DEVICE_CELL_PADDING
        }
}

/// One cell of the face: an event or a parameter, by its place in the definition's list, or a
/// variable, by its place in the Surface's.
#[derive(Clone, Copy)]
enum Cell {
    Entry { parameter: bool, index: usize },
    Variable(usize),
}

/// A heading and the cells under it, packed into columns of whole cells.
struct Section {
    heading: String,
    /// The group's segments, for short titles; empty when the face keeps EVENTS and PARAMETERS.
    segments: Vec<String>,
    cells: Vec<Cell>,
    sizes: Vec<f32>,
    columns: Vec<std::ops::Range<usize>>,
}

impl Section {
    fn new(
        heading: String,
        segments: Vec<String>,
        surface: SurfaceView<'_>,
        cells: Vec<Cell>,
    ) -> Self {
        let sizes: Vec<f32> = cells
            .iter()
            .map(|c| match *c {
                Cell::Entry {
                    parameter: true,
                    index,
                } => cell_height(&surface.parameters()[index].fields, true),
                Cell::Entry {
                    parameter: false,
                    index,
                } => cell_height(&surface.events()[index].fields, false),
                Cell::Variable(index) => {
                    cell_height(&[surface.variables()[index].field_def()], true)
                }
            })
            .collect();
        let columns = columns(&sizes);
        Self {
            heading,
            segments,
            cells,
            sizes,
            columns,
        }
    }

    /// The section's width: its columns, any scroll gutters and the gaps between them.
    fn span(&self) -> f32 {
        let count = self.columns.len() as f32;
        let scrolling = self
            .columns
            .iter()
            .filter(|r| is_tall(&self.sizes, r))
            .count() as f32;
        count * detail::DEVICE_CELL_WIDTH
            + scrolling * detail::DEVICE_SCROLL_GUTTER
            + (count - 1.0) * detail::CONTROL_GAP
    }
}

/// Ranges of whole blocks, packed into the fixed body. Tall sections stand alone.
fn columns(heights: &[f32]) -> Vec<std::ops::Range<usize>> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut used = 0.0;
    for (index, height) in heights.iter().enumerate() {
        if index > start && used + detail::CONTROL_GAP + height > HEIGHT {
            result.push(start..index);
            start = index;
            used = 0.0;
        }
        used += if index > start {
            detail::CONTROL_GAP
        } else {
            0.0
        } + height;
    }
    result.push(start..heights.len());
    result
}

/// A column holding one block taller than the body scrolls on its own.
fn is_tall(sizes: &[f32], range: &std::ops::Range<usize>) -> bool {
    range.len() == 1 && sizes[range.start] > HEIGHT
}

/// The face's sections. A Surface whose entries share one parent has Events and Parameters
/// (Events flow in columns extending right; Parameters always start a new column). Otherwise
/// each group of `groups::derive` has a heading, with its events and then its parameters flowing
/// together in columns.
fn sections(surface: SurfaceView<'_>) -> Vec<Section> {
    let cells = |parameter: bool, indices: &mut dyn Iterator<Item = usize>| -> Vec<Cell> {
        indices
            .map(|index| Cell::Entry { parameter, index })
            .collect()
    };
    // VARIABLES leads, one cell per variable, while the Surface declares one.
    let variables = (!surface.variables().is_empty()).then(|| {
        let cells = (0..surface.variables().len()).map(Cell::Variable).collect();
        Section::new("VARIABLES".into(), Vec::new(), surface, cells)
    });
    let mut result: Vec<Section> = variables.into_iter().collect();
    result.extend(entry_sections(surface, cells));
    result
}

/// The sections of the entries, after any VARIABLES section.
fn entry_sections(
    surface: SurfaceView<'_>,
    cells: impl Fn(bool, &mut dyn Iterator<Item = usize>) -> Vec<Cell>,
) -> Vec<Section> {
    let Some(groups) = groups::derive(surface) else {
        let mut result = Vec::new();
        if !surface.events().is_empty() {
            let events = cells(false, &mut (0..surface.events().len()));
            result.push(Section::new("EVENTS".into(), Vec::new(), surface, events));
        }
        if !surface.parameters().is_empty() {
            let parameters = cells(true, &mut (0..surface.parameters().len()));
            result.push(Section::new(
                "PARAMETERS".into(),
                Vec::new(),
                surface,
                parameters,
            ));
        }
        return result;
    };
    groups
        .into_iter()
        .map(|g| {
            let mut all = cells(false, &mut g.events.iter().copied());
            all.extend(cells(true, &mut g.parameters.iter().copied()));
            Section::new(g.heading, g.segments, surface, all)
        })
        .collect()
}

/// How many columns of cells the face lays out, all sections together; none for an
/// empty face. The status bar's device thumbnail draws that many.
pub(in crate::device_chain) fn column_count(surface: SurfaceView<'_>) -> usize {
    sections(surface).iter().map(|s| s.columns.len()).sum()
}

pub(in crate::device_chain) fn width(surface: SurfaceView<'_>) -> f32 {
    let sections = sections(surface);
    // The empty face's hint text takes one cell's width.
    let cells = if sections.is_empty() {
        detail::DEVICE_CELL_WIDTH
    } else {
        0.0
    };
    cells
        + sections.iter().map(Section::span).sum::<f32>()
        + sections.len().saturating_sub(1) as f32 * detail::CONTROL_GAP
        + 2.0 * detail::DEVICE_BODY_INSET
}

pub(super) fn view<'a>(app: &'a App, device: &'a Device, location: View) -> Element<'a, Message> {
    let (track, surface) = surface(app, device.id).unwrap();
    if surface.events().is_empty()
        && surface.parameters().is_empty()
        && surface.variables().is_empty()
    {
        return container(
            text(if device.expanded {
                "Add events and parameters on the left"
            } else {
                "Expand to add events and parameters"
            })
            .size(detail::TEXT_SIZE)
            .color(app.theme.text_disabled),
        )
        .padding(detail::DEVICE_BODY_INSET)
        .into();
    }
    // An entry of this face dragged by its title strip (`reorder`): known to every cell and the
    // face while expanded, which draw it without changing their widget trees.
    let drag = app
        .device_chain
        .entry_drag
        .as_ref()
        .filter(|drag| device.expanded && drag.device == device.id);
    let moving = drag.filter(|drag| drag.moved);
    let mut dragged_title = None;
    let lit = super::lit_variable(app, device, surface);
    let mut flow = row![].spacing(detail::CONTROL_GAP);
    for section in sections(surface) {
        let span = section.span();
        let mut columns = row![].spacing(detail::CONTROL_GAP);
        for range in section.columns.iter().cloned() {
            let tall = is_tall(&section.sizes, &range);
            let mut blocks = column![]
                .spacing(detail::CONTROL_GAP)
                .width(detail::DEVICE_CELL_WIDTH);
            for cell in section.cells[range].iter().copied() {
                let (parameter, index) = match cell {
                    Cell::Entry { parameter, index } => (parameter, index),
                    Cell::Variable(index) => {
                        blocks = blocks.push(variable_cell(
                            app,
                            device,
                            track.id,
                            &surface.variables()[index],
                            index,
                            location,
                        ));
                        continue;
                    }
                };
                let (key, name, fields, path) = if parameter {
                    let p = &surface.parameters()[index];
                    (
                        &p.key,
                        p.display_name().to_owned(),
                        &p.fields,
                        p.path.text(),
                    )
                } else {
                    let e = &surface.events()[index];
                    (
                        &e.key,
                        track
                            .event_label(
                                &app.project().definitions,
                                &qtable_engine::model::EventRef {
                                    device: device.id,
                                    key: e.key.clone(),
                                },
                            )
                            .into_owned(),
                        &e.fields,
                        e.path.text(),
                    )
                };
                let name = groups::short_title(&name, &section.segments, path);
                let entry = EntryRef::surface(parameter, track.id, device.id, key);
                let subject = Subject::SurfaceEntry(entry.clone());
                let title = device_layout::marked_title(
                    app.theme,
                    name.clone(),
                    crate::device_chain::shown_on(app, device),
                    mark(surface, fields, lit),
                );
                // Expanded, the face doubles as the item list: the title selects the entry,
                // and dragging it reorders the entry.
                let title: Element<'a, Message> = if device.expanded {
                    mouse_area(title)
                        .on_press(super::view::msg(Action::Grab(device.id, key.clone())))
                        .into()
                } else {
                    title
                };
                let mut strip = row![title.info_about(
                    if parameter {
                        Id::SurfaceParameter
                    } else {
                        Id::SurfaceEvent
                    },
                    subject.clone(),
                    Message::Info
                )]
                .align_y(iced::Alignment::Center)
                .height(detail::DEVICE_CELL_STRIP);
                if !parameter {
                    let bang =
                        crate::control::widgets::Controls::new(app.theme, &app.control_focus)
                            .about(&subject)
                            .canvas(
                                Control::new(
                                    ControlId::field_action(
                                        location,
                                        DraftKey::Surface(
                                            device.id,
                                            SurfaceField::Face(false, index, 0),
                                        ),
                                        "fire",
                                    ),
                                    Id::SurfaceFire,
                                    control::Bang::icon(crate::device_chain::shown_on(app, device)),
                                )
                                .drives(ControlRef::Event {
                                    track: track.id,
                                    event: EventRef {
                                        device: device.id,
                                        key: key.clone(),
                                    },
                                })
                                .lit(app.event_feedback.lit(
                                    track.id,
                                    &EventRef {
                                        device: device.id,
                                        key: key.clone(),
                                    },
                                    std::time::Instant::now(),
                                ))
                                .role(SizeRole::Fixed {
                                    width: detail::DEVICE_CELL_STRIP,
                                    height: detail::DEVICE_CELL_STRIP,
                                }),
                                Some(super::view::msg(Action::Fire(device.id, key.clone()))),
                            );
                    strip = strip.push(bang);
                }
                let mut body = column![].spacing(detail::DEVICE_ROW_GAP);
                let rows = field_rows(fields);
                let controlled = !rows.is_empty();
                for positions in rows {
                    let paired = positions.len() > 1;
                    let mut controls =
                        row![].spacing(if paired { 0.0 } else { detail::CONTROL_GAP });
                    for position in positions {
                        let field = &fields[position];
                        let label = if labelled(fields, parameter) {
                            field.display_name(position).into_owned()
                        } else {
                            String::new()
                        };
                        controls = controls.push(control(
                            app,
                            device,
                            FaceField {
                                device: device.id,
                                entry: key.clone(),
                                field: field.key.clone(),
                                parameter,
                            },
                            field,
                            label,
                            location,
                            SurfaceField::Face(parameter, index, position),
                            Subject::SurfaceField(entry.clone(), field.key.clone()),
                        ));
                    }
                    body = body.push(controls);
                }
                let chosen =
                    device.expanded && super::selected(app, device.id).as_ref() == Some(key);
                let block = device_layout::cell_with(
                    app.theme,
                    strip.into(),
                    detail::DEVICE_CELL_WIDTH,
                    Length::Shrink,
                    controlled.then(|| body.into()),
                    chosen,
                );
                let block = if device.expanded {
                    let slot = moving.map(|drag| {
                        if &drag.key == key {
                            dragged_title = Some(name.clone());
                        }
                        let line = drag.over.as_ref().filter(|landing| &landing.beside == key);
                        super::reorder::SlotDrag {
                            accepts: super::reorder::accepts(surface, &drag.key, key),
                            dragged: &drag.key == key,
                            line: line.map(|landing| landing.after),
                            moves: line.is_some_and(|landing| {
                                super::reorder::destination(surface, &drag.key, landing).is_some()
                            }),
                            landing: drag.over.is_some(),
                        }
                    });
                    super::reorder::slot(
                        block,
                        key.clone(),
                        slot,
                        app.theme,
                        super::reorder::Messages::surface(),
                    )
                } else {
                    block
                };
                blocks = blocks.push(block);
            }
            let section: Element<'a, Message> = if tall {
                scrollable(blocks)
                    .direction(scrollable::Direction::Vertical(detail::compact_scrollbar()))
                    .width(detail::DEVICE_CELL_WIDTH + detail::DEVICE_SCROLL_GUTTER)
                    .height(Length::Fill)
                    .into()
            } else {
                container(blocks)
                    .width(detail::DEVICE_CELL_WIDTH)
                    .height(Length::Fill)
                    .into()
            };
            columns = columns.push(section);
        }
        flow = flow.push(
            container(device_layout::section_heading(
                app.theme,
                section.heading,
                columns,
            ))
            .width(span),
        );
    }
    let face = container(flow)
        .padding(detail::DEVICE_BODY_INSET)
        .height(Length::Fill);
    if !device.expanded {
        return face.into();
    }
    let region = drag.map(|drag| (dragged_title.filter(|_| drag.moved), drag.over.is_some()));
    super::reorder::region(face, region, app.theme, super::reorder::Messages::surface())
}

/// The mark on the title of an entry with the arguments `fields`: None where none of them takes a
/// variable, else whether one takes `lit`. A variable in the Target Path marks nothing, since it
/// reaches every relative entry; an entry's own path holds none.
fn mark(surface: SurfaceView<'_>, fields: &[FieldDef], lit: Option<&PathVariable>) -> Option<bool> {
    let taken = surface.argument_variables(fields);
    (!taken.is_empty()).then(|| lit.is_some_and(|lit| taken.iter().any(|v| v.key == lit.key)))
}

/// A variable's cell in the VARIABLES section: its name on the title strip, and its control, a
/// number box for a lone range or else a dropdown of its values in order, holding the
/// variable's value.
fn variable_cell<'a>(
    app: &'a App,
    device: &'a Device,
    track: qtable_engine::model::TrackId,
    variable: &PathVariable,
    index: usize,
    location: View,
) -> Element<'a, Message> {
    let entry = EntryRef::surface(true, track, device.id, &EntryKey(TARGET_PATH.into()));
    let subject = Subject::SurfaceField(entry, variable.field_key());
    let title = device_layout::marked_title(
        app.theme,
        variable.name.clone(),
        crate::device_chain::shown_on(app, device),
        None,
    );
    // Expanded, the title selects the variable, as an entry's title selects the entry.
    let title: Element<'a, Message> = if device.expanded {
        mouse_area(title)
            .on_press(super::view::msg(Action::SelectVariable(
                device.id,
                variable.key.clone(),
            )))
            .into()
    } else {
        title
    };
    let title = title.info_about(Id::SurfaceVariable, subject.clone(), Message::Info);
    let field = variable.field_def();
    let body = control(
        app,
        device,
        FaceField {
            device: device.id,
            entry: EntryKey(TARGET_PATH.into()),
            field: variable.field_key(),
            parameter: true,
        },
        &field,
        String::new(),
        location,
        SurfaceField::Variable(index),
        subject,
    );
    let chosen =
        device.expanded && super::selected_variable(app, device.id).as_ref() == Some(&variable.key);
    device_layout::cell_with(
        app.theme,
        title,
        detail::DEVICE_CELL_WIDTH,
        Length::Shrink,
        Some(body),
        chosen,
    )
}

#[derive(Clone, PartialEq)]
struct OptionLabel(usize, String);
impl std::fmt::Display for OptionLabel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// The dropdown lists bare option labels; the field's name sits above it.
fn option_labels(field: &FieldDef) -> Vec<OptionLabel> {
    field
        .options
        .iter()
        .enumerate()
        .map(|(i, o)| OptionLabel(i, o.label.clone()))
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn control<'a>(
    app: &'a App,
    device: &Device,
    key: FaceField,
    field: &FieldDef,
    label: String,
    location: View,
    draft: SurfaceField,
    subject: Subject,
) -> Element<'a, Message> {
    let dial = field.control == Kind::Dial;
    let (width, height) = if dial {
        (crate::control::dial::WIDTH, crate::control::dial::HEIGHT)
    } else if field.control == Kind::NumberBox {
        (detail::DEVICE_NUMBER_WIDTH, detail::CONTROL_HEIGHT)
    } else {
        (detail::DEVICE_CONTROL_WIDTH, detail::CONTROL_HEIGHT)
    };
    let id = ControlId::field(location, DraftKey::Surface(key.device, draft));
    let stored = match variable(app, &key) {
        Some(variable) => variable.control_number(),
        None => surface(app, key.device).map_or_else(
            || field.default_value(),
            |(_, t)| t.number(&key.entry, field),
        ),
    };
    let value = if key.parameter {
        reference(app, &key)
            .and_then(|reference| parameter_gesture::shown_value(app, &reference))
            .unwrap_or(stored)
    } else {
        stored
    };
    // A deactivated device stays editable; its controls draw in their inactive colours.
    let inactive = !crate::device_chain::shown_on(app, device);
    let controls = app.controls().about(&subject);
    // A numeric argument is what a controller can drive, on a parameter and on an event alike
    // (an event's sets the value its Bang sends and sends nothing itself); a text argument is
    // not.
    let drives = (field.control != Kind::Text)
        .then(|| {
            if key.parameter {
                reference(app, &key).map(ControlRef::Argument)
            } else {
                Some(ControlRef::EventArgument {
                    track: app.project().device(key.device)?.0.id,
                    event: EventRef {
                        device: key.device,
                        key: key.entry.clone(),
                    },
                    field: key.field.clone(),
                })
            }
        })
        .flatten();
    let exact = app
        .device_chain
        .face
        .exact
        .as_ref()
        .filter(|(k, _)| k == &key);
    let help = if field.control == Kind::Text {
        Id::SurfaceText
    } else if exact.is_some() {
        Id::SurfaceNumber
    } else {
        match field.control {
            Kind::Toggle => Id::SurfaceToggle,
            Kind::Enum => Id::SurfaceEnum,
            Kind::NumberBox => Id::SurfaceNumber,
            Kind::Text => Id::SurfaceText,
            Kind::Slider | Kind::Dial => Id::SurfaceValue,
        }
    };
    // A label keeps its ink in an inactive device, as in Live: only a control that is itself
    // disabled would dim it, and no face control is.
    let label_state = control::State::default();
    let caption = (label_row(field.control) && !label.is_empty()).then(|| label.clone());
    let widget = if exact.is_some() || matches!(field.control, Kind::NumberBox | Kind::Text) {
        let stored = if field.control == Kind::Text {
            stored_text(app, &key, field)
        } else {
            display(field, value)
        };
        let draft_text = exact.map(|(_, s)| s.as_str()).unwrap_or(&stored);
        let draft_key = key.clone();
        let on_input = move |s| super::view::msg(Action::Exact(draft_key.clone(), s));
        let on_submit = super::view::msg(Action::CommitExact(key.clone()));
        let invalid = exact.is_some() && app.device_chain.face.error;
        // Active exact drafts share an id for blur queries and the canvas-to-input handoff.
        let exact_id = exact
            .is_some()
            .then(|| iced::widget::Id::new("target-face-exact"));
        let input = if field.control == Kind::Text {
            let text = Control::new(
                id,
                help,
                Text {
                    placeholder: "".into(),
                },
            )
            .role(SizeRole::Fill)
            .inactive(inactive)
            .invalid(invalid)
            .input_id(exact_id);
            controls.text(text, draft_text, on_input, on_submit)
        } else {
            let number = Control::new(id, help, Number::new(""))
                .drives_when(drives.clone())
                .nudge(
                    if field.range.is_some() || field.value_type == FieldType::Int {
                        crate::control::Nudge::from_spec(&field.spec())
                    } else {
                        crate::control::Nudge::FLOAT
                    },
                )
                .role(if typed_over(field.control) {
                    typed_value::field_role(dial)
                } else {
                    SizeRole::Fill
                })
                .inactive(inactive)
                .invalid(invalid)
                .input_id(exact_id);
            let reset = super::view::msg(Action::Reset(key.clone()));
            controls.number(number, draft_text, on_input, on_submit, Some(reset))
        };
        let spec = field.spec();
        let fraction = (value - spec.min) / (spec.max - spec.min);
        match field.control {
            Kind::Dial => {
                let value = String::new();
                let behind = crate::control::Dial {
                    fraction,
                    label,
                    value,
                };
                let behind = Control::new(id, help, behind).inactive(inactive);
                typed_value::over_dial(controls, behind, input)
            }
            Kind::Slider => {
                let behind = crate::control::Slider {
                    fraction,
                    label: String::new(),
                };
                let behind = Control::new(id, help, behind).inactive(inactive);
                typed_value::over_slider(controls, behind, label, input)
            }
            _ => input,
        }
    } else {
        match field.control {
            Kind::Toggle => controls.toggle(
                Control::new(
                    id,
                    help,
                    Toggle {
                        label: toggle_label(field, label, value),
                    },
                )
                .drives_when(drives.clone())
                .role(SizeRole::Fill)
                .inactive(inactive)
                .lit(value != 0.0),
                super::view::msg(Action::Value(
                    key.clone(),
                    if value == 0.0 { 1.0 } else { 0.0 },
                    true,
                )),
            ),
            Kind::Enum => {
                let options = option_labels(field);
                let selected = options.get(value.round() as usize).cloned();
                let key = key.clone();
                controls.dropdown(
                    Control::new(id, help, Dropdown)
                        .drives_when(drives.clone())
                        .role(SizeRole::Fill),
                    options,
                    selected,
                    move |option| {
                        super::view::msg(Action::Value(key.clone(), option.0 as f64, true))
                    },
                )
            }
            Kind::Dial => {
                let spec = field.spec();
                let (min, max) = (spec.min, spec.max);
                let drag = key.clone();
                let release = key.clone();
                controls.dial(
                    Control::new(
                        id,
                        help,
                        crate::control::Dial {
                            fraction: (value - min) / (max - min),
                            label,
                            value: display(field, value),
                        },
                    )
                    .drives_when(drives.clone())
                    .inactive(inactive)
                    .default_to((field.default_value() - min) / (max - min))
                    .nudge(crate::control::Nudge::from_spec(&spec).fraction()),
                    move |fraction| {
                        super::view::msg(Action::Value(
                            drag.clone(),
                            min + fraction * (max - min),
                            false,
                        ))
                    },
                    move |fraction| {
                        super::view::msg(Action::Value(
                            release.clone(),
                            min + fraction * (max - min),
                            true,
                        ))
                    },
                )
            }
            Kind::Slider => {
                let spec = field.spec();
                let (min, max) = (spec.min, spec.max);
                let drag = key.clone();
                let release = key.clone();
                controls.slider(
                    Control::new(
                        id,
                        help,
                        crate::control::Slider {
                            fraction: (value - min) / (max - min),
                            label: if label.is_empty() {
                                display(field, value)
                            } else {
                                format!("{label} {}", display(field, value))
                            },
                        },
                    )
                    .drives_when(drives.clone())
                    .inactive(inactive)
                    .default_to((field.default_value() - min) / (max - min))
                    .nudge(crate::control::Nudge::from_spec(&spec).fraction()),
                    move |fraction| {
                        super::view::msg(Action::Value(
                            drag.clone(),
                            min + fraction * (max - min),
                            false,
                        ))
                    },
                    move |fraction| {
                        super::view::msg(Action::Value(
                            release.clone(),
                            min + fraction * (max - min),
                            true,
                        ))
                    },
                )
            }
            Kind::NumberBox | Kind::Text => unreachable!(),
        }
    };
    // Keep the same tree on both sides of selection: swapping Container for Stack here
    // discards the canvas drag or text input state after the very first press.
    let edited = device.expanded
        && super::edited_field(app, device.id)
            .is_some_and(|(entry, field)| entry == key.entry && field == key.field);
    // Control focus already identifies this argument. Leave the editor-selection edge to
    // arguments selected from the editor, so it cannot paint a box over focused brackets.
    let selection_edge = edited && !app.control_focus.has(id);
    let colour = app.theme.selection_background;
    let control: Element<'a, Message> = iced::widget::stack![
        container(widget).width(width).height(height),
        container(iced::widget::Space::new())
            .width(width)
            .height(height)
            .style(move |_| container::Style {
                border: iced::Border {
                    color: colour,
                    width: if selection_edge {
                        detail::DEVICE_CELL_EDGE
                    } else {
                        0.0
                    },
                    ..Default::default()
                },
                ..Default::default()
            }),
    ]
    .into();
    let control = if key.parameter {
        parameter_gesture::menu(app, control, &subject)
    } else {
        control
    };
    match caption {
        // One placement for Number box, Text and Enum: above, left-aligned, in a 14 px row.
        Some(caption) => container(device_layout::labelled(
            controls,
            caption,
            label_state,
            control,
        ))
        .width(width)
        .into(),
        None => control,
    }
}

fn toggle_label(field: &FieldDef, label: String, value: f64) -> String {
    if !field.name.is_empty() && !label.is_empty() {
        label
    } else if value == 0.0 {
        "Off".into()
    } else {
        "On".into()
    }
}

fn display(field: &FieldDef, value: f64) -> String {
    ValueFormat::field(field).display(value)
}

/// The character that opens a field over a selected slider or dial: a digit, a minus or a point
/// no widget took.
pub(crate) fn opens_a_number(
    key: &iced::keyboard::Key,
    modifiers: iced::keyboard::Modifiers,
    ignored: bool,
) -> Option<&str> {
    ignored
        .then(|| crate::control::adjustment::opens_a_number(key, modifiers))
        .flatten()
}

pub(crate) fn keyboard(
    app: &mut App,
    key: &iced::keyboard::Key,
    modifiers: iced::keyboard::Modifiers,
    ignored: bool,
) -> Option<Task<Message>> {
    if app.device_chain.face.exact.is_some() {
        return None;
    }
    let text = opens_a_number(key, modifiers, ignored)?;
    let draft = app.control_focus.current()?.field_key()?;
    let (key, field) = face_argument(app, draft)?;
    let (track, _) = app.project().device(key.device)?;
    if super::super::shown_track(app) != Some(track.id) {
        return None;
    }
    if !typed_over(field.control) {
        return None;
    }
    let action = Action::Exact(key, text.to_string());
    Some(super::update(app, action))
}

/// The argument whose control on the face `draft` names.
fn face_argument(app: &App, draft: DraftKey) -> Option<(FaceField, &FieldDef)> {
    let DraftKey::Surface(device, SurfaceField::Face(parameter, index, position)) = draft else {
        return None;
    };
    let (_, t) = surface(app, device)?;
    let (entry, fields) = if parameter {
        let p = t.parameters().get(index)?;
        (&p.key, &p.fields)
    } else {
        let e = t.events().get(index)?;
        (&e.key, &e.fields)
    };
    let field = fields.get(position)?;
    let key = FaceField {
        device,
        entry: entry.clone(),
        field: field.key.clone(),
        parameter,
    };
    Some((key, field))
}

/// Whether `draft` is a slider or dial on the face, which typing opens a field over.
pub(in crate::device_chain) fn slides(app: &App, draft: DraftKey) -> bool {
    face_argument(app, draft).is_some_and(|(_, field)| typed_over(field.control))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The face's measures for a definition held bare, as a device using it would hold it.
    fn measure<T>(
        definition: &qtable_engine::model::DefinitionData,
        measure: impl FnOnce(SurfaceView<'_>) -> T,
    ) -> T {
        let mut definitions = qtable_engine::model::Definitions::default();
        let id = definitions.add(definition.clone());
        let device = Device::new(
            DeviceId(1),
            qtable_engine::model::DeviceKind::Surface(qtable_engine::model::SurfaceDevice::new(id)),
        );
        measure(device.surface_view(&definitions).unwrap())
    }
    /// The cell heights, section by section.
    fn heights_of(surface: &qtable_engine::model::DefinitionData) -> Vec<f32> {
        measure(surface, |t| {
            sections(t).into_iter().flat_map(|s| s.sizes).collect()
        })
    }
    fn sections_of(
        surface: &qtable_engine::model::DefinitionData,
    ) -> Vec<(String, Vec<std::ops::Range<usize>>)> {
        measure(surface, |t| {
            sections(t)
                .into_iter()
                .map(|s| (s.heading, s.columns))
                .collect()
        })
    }
    fn width_of(surface: &qtable_engine::model::DefinitionData) -> f32 {
        measure(surface, width)
    }
    #[test]
    fn unnamed_toggles_show_state_and_named_toggles_keep_their_label() {
        for value_type in [FieldType::Bool, FieldType::Int, FieldType::Float] {
            let mut field = FieldDef::new(
                qtable_engine::model::FieldKey("f2".into()),
                value_type,
                true,
            );
            field.control = Kind::Toggle;
            assert_eq!(toggle_label(&field, "2".into(), 0.0), "Off");
            assert_eq!(toggle_label(&field, "2".into(), 1.0), "On");
            field.name = "Enabled".into();
            assert_eq!(toggle_label(&field, "Enabled".into(), 0.0), "Enabled");
            assert_eq!(toggle_label(&field, "Enabled".into(), 1.0), "Enabled");
            // A one-field parameter passes no label: its title strip names it.
            assert_eq!(toggle_label(&field, String::new(), 1.0), "On");
        }
    }

    #[test]
    fn enums_add_a_label_row_except_in_one_field_parameters() {
        let mut field = FieldDef::new(
            qtable_engine::model::FieldKey("f3".into()),
            FieldType::String,
            true,
        );
        field.control = Kind::Enum;
        field.name = "Shape".into();
        field.options = vec![qtable_engine::model::EnumOption {
            label: "Wide".into(),
            value: qtable_engine::model::OscArgument::String("Wide".into()),
        }];
        let texts: Vec<_> = option_labels(&field)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(texts, ["Wide"]);
        let one = [field.clone()];
        assert!(!labelled(&one, true));
        assert!(labelled(&one, false));
        assert_eq!(field_height(&one, true), detail::CONTROL_HEIGHT);
        assert_eq!(field_height(&one, false), detail::DEVICE_LABELLED_ROW);
        let two = [field.clone(), field];
        assert!(labelled(&two, true));
        assert_eq!(
            field_height(&two, true),
            2.0 * detail::DEVICE_LABELLED_ROW + detail::DEVICE_ROW_GAP
        );
    }

    #[test]
    fn parameters_start_their_own_column_under_their_own_heading() {
        let entry = |key: &str| {
            (
                EntryKey(key.into()),
                qtable_engine::model::OscAddress::Relative(format!("/{key}")),
            )
        };
        let mut surface = qtable_engine::model::DefinitionData::new(
            qtable_engine::model::DefinitionId(0),
            "Target",
        );
        assert!(sections_of(&surface).is_empty());
        let (key, path) = entry("hit");
        surface.events.push(qtable_engine::model::EventDef {
            key,
            name: String::new(),
            path,
            fields: Vec::new(),
            description: String::new(),
            source: None,
            trigger_encoding: Default::default(),
        });
        let only_events = sections_of(&surface);
        assert_eq!(only_events.len(), 1);
        assert_eq!(only_events[0].0, "EVENTS");
        assert_eq!(only_events[0].1, std::slice::from_ref(&(0..1)));
        let events_only_width = width_of(&surface);
        let (key, path) = entry("level");
        surface.parameters.push(qtable_engine::model::ParameterDef {
            key,
            name: String::new(),
            path,
            fields: Vec::new(),
            send_mode: qtable_engine::model::SendMode::default(),
            description: String::new(),
            source: None,
        });
        let both = sections_of(&surface);
        assert_eq!(both.len(), 2);
        assert_eq!(both[0].0, "EVENTS");
        assert_eq!(both[0].1, std::slice::from_ref(&(0..1)));
        assert_eq!(both[1].0, "PARAMETERS");
        // A section's column ranges index its own cells.
        assert_eq!(both[1].1, std::slice::from_ref(&(0..1)));
        // A short event and a short parameter still sit in separate columns.
        assert_eq!(
            width_of(&surface),
            events_only_width + detail::CONTROL_GAP + detail::DEVICE_CELL_WIDTH
        );
    }

    #[test]
    fn event_blocks_have_no_trailing_heading_even_when_the_fields_scroll() {
        let mut surface = qtable_engine::model::DefinitionData::new(
            qtable_engine::model::DefinitionId(0),
            "Target",
        );
        surface.events.push(qtable_engine::model::EventDef {
            key: EntryKey("event".into()),
            name: "Event".into(),
            path: qtable_engine::model::OscAddress::Relative("/event".into()),
            fields: Vec::new(),
            description: String::new(),
            source: None,
            trigger_encoding: Default::default(),
        });
        assert_eq!(heights_of(&surface), [cell_height(&[], false)]);
        assert_eq!(cell_height(&[], false), 20.0);
        surface.events[0].fields = (0..7)
            .map(|i| {
                FieldDef::new(
                    qtable_engine::model::FieldKey(format!("f{i}")),
                    FieldType::Int,
                    false,
                )
            })
            .collect();
        // Seven labelled rows: 7 x 36 px and six 2 px gaps, in a cell with its strip and edges.
        assert_eq!(heights_of(&surface), [289.0]);
        assert_eq!(
            columns(&[heights_of(&surface)[0], detail::CONTROL_HEIGHT]),
            [0..1, 1..2]
        );
    }

    /// A definition holding bopOS `/all`'s shape (tree read 2026-12-09): eight events and seven
    /// parameters in four nodes, `play` with five arguments. Entries carry no names, so titles
    /// read as paths.
    fn all_nodes() -> qtable_engine::model::DefinitionData {
        use qtable_engine::model::{EventDef, FieldKey, OscAddress, ParameterDef};
        let mut surface = qtable_engine::model::DefinitionData::new(
            qtable_engine::model::DefinitionId(0),
            "bopOS",
        );
        let fields = |count: usize, parameter: bool| -> Vec<FieldDef> {
            (0..count)
                .map(|i| FieldDef::new(FieldKey(format!("f{i}")), FieldType::Float, parameter))
                .collect()
        };
        let event = |path: &str, arguments: usize| EventDef {
            key: EntryKey(path.trim_start_matches('/').replace('/', "_")),
            name: String::new(),
            path: OscAddress::Absolute(path.into()),
            fields: fields(arguments, false),
            description: String::new(),
            source: None,
            trigger_encoding: Default::default(),
        };
        let parameter = |path: &str| ParameterDef {
            key: EntryKey(path.trim_start_matches('/').replace('/', "_")),
            name: String::new(),
            path: OscAddress::Absolute(path.into()),
            fields: fields(1, true),
            send_mode: qtable_engine::model::SendMode::default(),
            description: String::new(),
            source: None,
        };
        surface.events = vec![
            event("/all/trig/play", 5),
            event("/all/trig/stop", 0),
            event("/all/tilt/start", 1),
            event("/all/tilt/stop", 0),
            event("/all/bg/start", 1),
            event("/all/bg/stop", 0),
            event("/all/point/start", 2),
            event("/all/point/stop", 0),
        ];
        surface.parameters = [
            "trig/gain",
            "tilt/gain",
            "tilt/slope",
            "tilt/angle",
            "bg/gain",
        ]
        .iter()
        .chain(&["point/gain0", "point/gain1"])
        .map(|p| parameter(&format!("/all/{p}")))
        .collect();
        surface
    }

    #[test]
    fn a_surface_whose_paths_span_nodes_has_a_section_per_node_with_events_then_parameters() {
        let surface = all_nodes();
        let found = measure(&surface, |t| {
            sections(t)
                .into_iter()
                .map(|s| (s.heading, s.cells.len(), s.columns))
                .collect::<Vec<_>>()
        });
        let headings: Vec<&str> = found.iter().map(|(h, _, _)| h.as_str()).collect();
        assert_eq!(headings, ["TRIG", "TILT", "BG", "POINT"]);
        assert_eq!(
            found.iter().map(|(_, n, _)| *n).collect::<Vec<_>>(),
            [3, 5, 3, 4]
        );
        // `play`'s five arguments make it taller than the body, so it stands alone in its column;
        // `stop` and `gain` share the next. A parameter shares a column with an event's cell.
        assert_eq!(found[0].2, [0..1, 1..3]);
        assert_eq!(found[2].2, std::slice::from_ref(&(0..3)));
        // Fifteen cells, 4 sections: no EVENTS or PARAMETERS heading.
        assert!(!headings.contains(&"EVENTS") && !headings.contains(&"PARAMETERS"));
        let columns = measure(&surface, column_count);
        assert_eq!(
            columns,
            found.iter().map(|(_, _, c)| c.len()).sum::<usize>()
        );
        assert!(width_of(&surface) > 4.0 * detail::DEVICE_CELL_WIDTH);
    }

    #[test]
    fn a_surface_whose_paths_share_a_parent_keeps_events_and_parameters() {
        let mut surface = all_nodes();
        for (n, event) in surface.events.iter_mut().enumerate() {
            event.path = qtable_engine::model::OscAddress::Relative(format!("/e{n}"));
        }
        for (n, parameter) in surface.parameters.iter_mut().enumerate() {
            parameter.path = qtable_engine::model::OscAddress::Relative(format!("/p{n}"));
        }
        let found = sections_of(&surface);
        let headings: Vec<&str> = found.iter().map(|(h, _)| h.as_str()).collect();
        assert_eq!(headings, ["EVENTS", "PARAMETERS"]);
        // An event and the parameters below its own address are still one flat Surface.
        surface.events.truncate(1);
        surface.events[0].path = qtable_engine::model::OscAddress::Relative("/kick".into());
        for (n, parameter) in surface.parameters.iter_mut().enumerate() {
            parameter.path = qtable_engine::model::OscAddress::Relative(format!("/kick/p{n}"));
        }
        let headings: Vec<String> = sections_of(&surface).into_iter().map(|(h, _)| h).collect();
        assert_eq!(headings, ["EVENTS", "PARAMETERS"]);
    }

    #[test]
    fn paired_dials_and_mixed_rows_use_their_full_height() {
        let mut fields: Vec<_> = (0..5)
            .map(|i| {
                FieldDef::new(
                    qtable_engine::model::FieldKey(format!("f{i}")),
                    FieldType::Float,
                    true,
                )
            })
            .collect();
        for field in &mut fields {
            field.control = Kind::Dial;
        }
        assert_eq!(field_rows(&fields), [vec![0, 1], vec![2, 3], vec![4]]);
        assert_eq!(field_height(&fields, false), 208.0);
        fields[1].control = Kind::Slider;
        assert_eq!(field_rows(&fields), [vec![0], vec![1], vec![2, 3], vec![4]]);
        assert_eq!(field_height(&fields, false), 230.0);
        assert_eq!(columns(&[field_height(&fields, false), 20.0]), [0..1, 1..2]);
        assert_eq!(
            2.0 * crate::control::dial::WIDTH,
            detail::DEVICE_CONTROL_WIDTH
        );
    }

    #[test]
    fn blocks_wrap_whole_and_tall_sections_stand_alone() {
        assert_eq!(columns(&[20.0, 20.0, 110.0]), [0..2, 2..3]);
        assert_eq!(columns(&[20.0, 400.0, 20.0]), [0..1, 1..2, 2..3]);
        let empty = columns(&[]);
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[0], 0..0);
    }
}
