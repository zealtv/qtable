//! Generated controls, one module per entry and per variable, where `grid` places them. An entry's name
//! stands on its pad or key, or on the line above its controls; while expanded, the name selects the
//! entry, drags it and renames it.
use super::super::placed::Placed;
use super::grid::{self, Cell};
use super::{Action, edit, groups, marks, run, surface};
use crate::app::App;
use crate::control::corner;
use crate::control::device_layout;
use crate::control::pad::{self, Pad, Shape};
use crate::control::toggle_key::{self, ToggleKey, ToggleSwitch};
use crate::control::{self, Dropdown, Number, OptionList, SizeRole, StepKey, Text, ValueFormat};
use crate::control_focus::View;
use crate::device_chain::foot_line::Touched;
use crate::device_chain::hover;
use crate::device_chain::typed_value;
use crate::drafts::{Control, ControlId, DraftKey, SurfaceField};
use crate::info::{EntryRef, Help, Id, Subject};
use crate::messages::Message;
use crate::modulation_marks;
use crate::parameter_gesture;
use crate::sidebar::modulation::pick::{TEXT, WHOLE_COLOUR};
use crate::style::detail;
use iced::widget::{column, container, mouse_area, row, scrollable, text};
use iced::{Element, Length, Point, Rectangle, Size, Task};
use qtable_engine::edit::{ProjectEdit, SurfaceEdit};
use qtable_engine::model::{
    Control as Kind, ControlRef, Device, DeviceId, DeviceRef, EntryKey, EventRef, FieldDef,
    FieldKey, FieldRef, FieldType, JointControl, JointKind, OscArgument, ParameterKey,
    ParameterRef, PathVariable, PickedColour, Rgba, SurfaceView, TARGET_PATH, TrackId, VariableKey,
};
use std::borrow::Cow;

/// Between the cells and what stands under them: as between two rows of cells.
const FOOT_GAP: f32 = detail::CONTROL_GAP;

/// Room for cells below the headings and above the foot and its gap: two rows of 61 px, the
/// height of a cell with one labelled control, and the gap between them.
const HEIGHT: f32 = detail::DEVICE_BODY_HEIGHT
    - 2.0 * detail::DEVICE_BODY_INSET
    - detail::DEVICE_HEADING
    - FOOT_GAP
    - super::message::HEIGHT;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FaceField {
    pub device: DeviceId,
    pub entry: EntryKey,
    pub field: FieldKey,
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
    /// The end of a span last pressed, whose figure the next digit opens.
    pub end: Option<FaceField>,
}

/// Whether a face field is a variable's control (`TARGET_PATH`, keyed by the variable).
fn is_variable(key: &FaceField) -> bool {
    key.parameter && key.entry.0 == TARGET_PATH
}

/// The variable behind a face field of the VARIABLES section, or of a Remap's Send As.
fn variable<'a>(app: &'a App, key: &FaceField) -> Option<&'a PathVariable> {
    let (_, device) = app.project().device(key.device)?;
    let mut variables = device.path_variables().iter();
    variables.find(|v| is_variable(key) && v.key.0 == key.field.0)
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
pub(super) fn named_spec(
    app: &App,
    key: &FaceField,
) -> Option<qtable_engine::model::ParameterSpec> {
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

pub(super) fn reference(app: &App, key: &FaceField) -> Option<FieldRef> {
    let track = app.project().device(key.device)?.0.id;
    Some(field_ref(track, key.device, &key.entry, &key.field))
}

/// The argument `field` of `entry` on the Surface `device`.
pub(super) fn field_ref(
    track: TrackId,
    device: DeviceId,
    entry: &EntryKey,
    field: &FieldKey,
) -> FieldRef {
    FieldRef {
        parameter: ParameterRef {
            track,
            device: DeviceRef::Chain(device),
            key: ParameterKey(entry.0.clone()),
        },
        field: field.clone(),
    }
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

/// Choosing from the face: the device, the line at the foot, and while expanded the argument's entry and
/// its part of the display too, or for a VARIABLES control its variable, the editor's third kind of
/// selection.
pub(super) fn choose_argument(app: &mut App, key: &FaceField) {
    choose(app, key.device);
    // A Remap holds a variable too, and has neither a line of the kind nor an editor to follow it.
    if surface(app, key.device).is_none() {
        return;
    }
    let touched = Touched::of(&key.entry, &key.field);
    crate::device_chain::foot_line::touch(app, key.device, touched);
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

/// `choose_argument` from a control over several arguments, `key` the first of them: that one, unless the
/// editor shows another of them.
pub(super) fn choose_joint(app: &mut App, key: &FaceField) {
    let taken = reference(app, key).map(|first| parameter_gesture::played_with(app, &first));
    let edited = super::edited_field(app, key.device).filter(|(entry, field)| {
        let mut taken = taken.iter().flatten();
        *entry == key.entry && taken.any(|taken| taken.field == *field)
    });
    let edited = edited.map(|(entry, field)| FaceField {
        entry,
        field,
        ..key.clone()
    });
    choose_argument(app, edited.as_ref().unwrap_or(key));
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
    // A key sends as it is pressed, so it is guarded as a pad is (`fire`): a Toggle's, and an Enum's options.
    if matches!(field.control, Kind::Toggle | Kind::Enum) && app.press_doubles_one_on_a_menu() {
        return;
    }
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
        let argument = field.argument_at(value);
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

/// The input of the argument being typed at, shared by them all for the blur query and the hand-over
/// from a control that shows no box.
pub(super) fn exact_input() -> iced::widget::Id {
    iced::widget::Id::new("target-face-exact")
}

/// Gives that input the keyboard, with the caret after the character that opened it.
pub(super) fn type_on() -> Task<Message> {
    iced::widget::operation::focus(exact_input())
        .chain(iced::widget::operation::move_cursor_to_end(exact_input()))
}

/// Query after a mouse release has reached the text input. Match the captured draft and
/// project generation on reply, just as other pending fields and device renames do.
pub(crate) fn check_exact(app: &App) -> Task<Message> {
    let Some((field, text)) = app.device_chain.face.exact.clone() else {
        return Task::none();
    };
    let generation = app.project_generation;
    crate::field_focus::check_widget_focus(exact_input()).map(move |focused| {
        super::view::msg(Action::ExactFocusChecked(
            field.clone(),
            text.clone(),
            generation,
            focused,
        ))
    })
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
    let slides = typed_over(field.control) || super::xy::takes(app, &key);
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
    } else if field.is_colour() && !key.parameter {
        super::colour_argument(&text).map(|colour| {
            edit(
                key.device,
                SurfaceEdit::SetFieldValue {
                    entry: key.entry.clone(),
                    field: key.field.clone(),
                    value: qtable_engine::model::OscArgument::Colour(colour),
                },
            )
        })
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
                        value: field.argument_at(value),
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
    let slides = fields(app, key)
        .is_some_and(|field| typed_over(field.control) || super::xy::takes(app, key));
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
    // The second press of a double click on a menu that closed at the first.
    if app.press_doubles_one_on_a_menu() {
        return;
    }
    let Some((track, _)) = app.project().device(device) else {
        return;
    };
    let track = track.id;
    choose(app, device);
    let touched = Touched::Entry(key.clone());
    crate::device_chain::foot_line::touch(app, device, touched);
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

/// The pad of an event that has controls of its own, under them, at its least.
const PAD_HEIGHT: f32 = 30.0;

/// The line of a name on that pad.
const PAD_NAME: f32 = 15.0;

/// From a pad's or a key's left edge to its name.
const PAD_LEFT: f32 = detail::DEVICE_CELL_EDGE + detail::DEVICE_CELL_PADDING;

/// The height of a module on one row.
pub(super) const KEY_HEIGHT: f32 = (HEIGHT - detail::CONTROL_GAP) / grid::ROWS as f32;

/// The argument of a parameter that is one key: its only control, a Toggle.
fn key_argument(fields: &[FieldDef], parameter: bool) -> Option<usize> {
    FieldDef::only_control(fields)
        .filter(|&position| parameter && fields[position].control == Kind::Toggle)
}

/// The room under a name for what it names, in a module of `size`.
fn body(size: Size) -> Size {
    let edges = 2.0 * detail::DEVICE_CELL_EDGE;
    let name = detail::DEVICE_CELL_STRIP + detail::DEVICE_ROW_GAP;
    Size::new(
        size.width - edges - 2.0 * detail::DEVICE_CELL_PADDING,
        size.height - edges - name - detail::DEVICE_CELL_PADDING,
    )
}

/// How many columns the face lays out; none for an empty face. The status bar's device thumbnail draws
/// that many.
pub(in crate::device_chain) fn column_count(surface: SurfaceView<'_>) -> usize {
    grid::columns(&grid::sections(surface))
}

pub(in crate::device_chain) fn width(surface: SurfaceView<'_>) -> f32 {
    // The empty face's hint text takes one cell's width.
    grid::span(column_count(surface).max(1)) + 2.0 * detail::DEVICE_BODY_INSET
}

pub(super) fn view<'a>(app: &'a App, device: &'a Device, location: View) -> Element<'a, Message> {
    let (track, surface) = surface(app, device.id).unwrap();
    if surface.events().is_empty()
        && surface.parameters().is_empty()
        && surface.variables().is_empty()
    {
        let hint = container(
            text(if device.expanded {
                "Add events and parameters below"
            } else {
                "Expand to add events and parameters"
            })
            .size(detail::TEXT_SIZE)
            .color(app.theme.label_ink),
        )
        .height(Length::Fill);
        return over_the_foot(app, device, hint.into(), location);
    }
    // An entry of this face dragged by its name (`reorder`): known to every cell and the
    // face while expanded, which draw it without changing their widget trees.
    let drag = app
        .device_chain
        .entry_drag
        .as_ref()
        .filter(|drag| device.expanded && drag.device == device.id);
    let moving = drag.filter(|drag| drag.moved);
    let landings = moving.and_then(|drag| super::landings::Landings::of(surface, &drag.key));
    let mut dragged_title = None;
    let lit = super::marks::lit(app, device, surface);
    // Closed, the line at the foot follows the pointer from module to module.
    let module = |block: Element<'a, Message>, what: Touched| {
        if device.expanded {
            block
        } else {
            hover::module(app, block, device.id, what, detail::CONTROL_GAP)
        }
    };
    let messages = crate::device_chain::reorder::Messages::surface();
    let sections = grid::sections(surface);
    let across = |column: usize| column as f32 * (detail::DEVICE_CELL_WIDTH + detail::CONTROL_GAP);
    let mut face = Placed::new(Size::new(
        grid::span(grid::columns(&sections)),
        detail::DEVICE_HEADING + HEIGHT,
    ));
    for section in &sections {
        let left = across(section.column);
        let size = Size::new(grid::span(section.columns), device_layout::HEADING_HEIGHT);
        let heading = device_layout::heading(app.theme, &section.heading, size.width);
        face.push(Rectangle::new(Point::new(left, 0.0), size), heading);
        for (at, module_at) in section.modules.iter().enumerate() {
            let place = module_at.place;
            let size = place.size();
            let down = place.row as f32 * (KEY_HEIGHT + detail::CONTROL_GAP);
            let corner = Point::new(left + across(place.column), detail::DEVICE_HEADING + down);
            let bounds = Rectangle::new(corner, size);
            let (parameter, index) = match module_at.cell {
                Cell::Entry { parameter, index } => (parameter, index),
                Cell::Variable(index) => {
                    let variable = &surface.variables()[index];
                    let lit = lit.contains(&variable.key);
                    let block =
                        variable_cell(app, device, track.id, variable, index, lit, location, size);
                    let what = Touched::Variable(variable.key.clone());
                    face.push(bounds, module(block, what));
                    continue;
                }
            };
            let (key, name, fields, path) = if parameter {
                let p = &surface.parameters()[index];
                let name = p.display_name().to_owned();
                (&p.key, name, &p.fields, p.path.text())
            } else {
                let e = &surface.events()[index];
                let event = EventRef {
                    device: device.id,
                    key: e.key.clone(),
                };
                let name = track.event_label(&app.project().definitions, &event);
                (&e.key, name.into_owned(), &e.fields, e.path.text())
            };
            let segments = section.groups.get(module_at.group);
            let name = groups::short_title(&name, segments.map_or(&[], Vec::as_slice), path);
            let entry = EntryRef::surface(parameter, track.id, device.id, key);
            let over = Over {
                app,
                device,
                location,
                track: track.id,
                surface,
                lit: &lit,
                key,
                parameter,
                index,
                fields,
                name: &name,
                help: if parameter {
                    Id::SurfaceParameter
                } else {
                    Id::SurfaceEvent
                },
                subject: Subject::SurfaceEntry(entry.clone()),
                entry,
                size,
                chosen: device.expanded && super::selected(app, device.id).as_ref() == Some(key),
            };
            let block = if !parameter {
                over.event()
            } else if let Some(position) = key_argument(fields, parameter) {
                over.key(position)
            } else {
                over.parameter()
            };
            let block = super::entry_menu::cell(app, block, device.id, key);
            if !device.expanded {
                face.push(bounds, module(block, Touched::Entry(key.clone())));
                continue;
            }
            let slot = moving.map(|drag| {
                if &drag.key == key {
                    dragged_title = Some(name.clone());
                }
                let line = drag.over.as_ref().filter(|landing| &landing.beside == key);
                crate::device_chain::reorder::SlotDrag {
                    accepts: (landings.as_ref()).is_some_and(|landings| landings.accepts(key)),
                    dragged: &drag.key == key,
                    line: line.map(|landing| landing.after),
                    moves: (landings.as_ref().zip(line))
                        .is_some_and(|(landings, line)| landings.destination(line).is_some()),
                    landing: drag.over.is_some(),
                }
            });
            let edges = crate::device_chain::reorder::Edges {
                above: section.under_the_last(at),
                below: at + 1 < section.modules.len() && section.under_the_last(at + 1),
            };
            let messages = messages.clone();
            let slot = crate::device_chain::reorder::slot(
                block,
                key.clone(),
                slot,
                edges,
                app.theme,
                messages,
            );
            face.push(bounds, slot);
        }
    }
    let face = container(face).height(Length::Fill);
    if !device.expanded {
        return over_the_foot(app, device, face.into(), location);
    }
    let region = drag.map(|drag| (dragged_title.filter(|_| drag.moved), drag.over.is_some()));
    let face = crate::device_chain::reorder::region(face, region, app.theme, messages);
    over_the_foot(app, device, face, location)
}

/// `face` over the line at the foot. While the editor is open the add buttons take its room, as high:
/// the cells keep their places as the editor opens and closes.
fn over_the_foot<'a>(
    app: &'a App,
    device: &'a Device,
    face: Element<'a, Message>,
    location: View,
) -> Element<'a, Message> {
    let foot = if device.expanded {
        super::view::adds(app, device.id, location)
    } else {
        super::message::view(app, device, location)
    };
    container(column![face, foot].spacing(FOOT_GAP))
        .padding(detail::DEVICE_BODY_INSET)
        .height(Length::Fill)
        .into()
}

/// The room at the top of a cell `width` wide for the name and its mark, inside the edge and the padding
/// before the name.
fn strip(width: f32) -> f32 {
    width - 2.0 * detail::DEVICE_CELL_EDGE - detail::DEVICE_CELL_PADDING
}

/// `content` as wide as `area`, half way down it.
fn half_way<'a>(content: Element<'a, Message>, area: Size) -> Element<'a, Message> {
    container(content)
        .width(area.width)
        .center_y(area.height)
        .into()
}

/// The module of the variable in the Send As of the Remap `device`, as a Surface shows its own.
pub(in crate::device_chain) fn remap_variable<'a>(
    app: &'a App,
    device: &'a Device,
    track: TrackId,
    location: View,
    size: Size,
) -> Option<Element<'a, Message>> {
    let variable = device.path_variables().first()?;
    let cell = variable_cell(app, device, track, variable, 0, false, location, size);
    Some(cell)
}

/// A variable's module: its name, and under it its value. A lone range has a number and the keys that
/// step it, `−` left of `+`: in one row, or under the number where the module takes both rows. Named
/// values have a dropdown, or a list that stands open.
#[allow(clippy::too_many_arguments)]
fn variable_cell<'a>(
    app: &'a App,
    device: &'a Device,
    track: TrackId,
    variable: &PathVariable,
    index: usize,
    lit: bool,
    location: View,
    size: Size,
) -> Element<'a, Message> {
    let entry = EntryRef::surface(true, track, device.id, &EntryKey(TARGET_PATH.into()));
    let subject = Subject::SurfaceField(entry, variable.field_key());
    let on = crate::device_chain::shown_on(app, device);
    let title = marks::title(app.theme, on, &variable.name, lit, strip(size.width));
    // Expanded, the title selects the variable, as an entry's title selects the entry.
    let of_surface = device.surface_view(&app.project().definitions).is_some();
    let title: Element<'a, Message> = if device.expanded && of_surface {
        mouse_area(title)
            .on_press(super::view::msg(Action::SelectVariable(
                device.id,
                variable.key.clone(),
            )))
            .into()
    } else {
        title
    };
    let help = if of_surface {
        Id::SurfaceVariable
    } else {
        Id::RemapVariable
    };
    let title = title.info_about(help, subject.clone(), Message::Info);
    let field = variable.field_def();
    let key = FaceField {
        device: device.id,
        entry: EntryKey(TARGET_PATH.into()),
        field: variable.field_key(),
        parameter: true,
    };
    let draft = SurfaceField::Variable(index);
    let area = body(size);
    let tall = size.height > KEY_HEIGHT;
    let value = |area: Size| {
        let subject = subject.clone();
        control(
            app,
            device,
            key.clone(),
            &field,
            area,
            location,
            draft,
            subject,
        )
    };
    let step = |up: bool, area: Size| {
        let spec = field.spec();
        let now = shown(app, &key, &field);
        let further = if up { now < spec.max } else { now > spec.min };
        let number = DraftKey::Surface(device.id, draft);
        let name = if up { "step-up" } else { "step-down" };
        let id = ControlId::field_action(location, number, name);
        let number = ControlId::field(location, number);
        let step = Control::new(id, Id::SurfaceStep, StepKey { up })
            .enabled(further)
            .inactive(!on)
            .role(SizeRole::Fixed {
                width: area.width,
                height: area.height,
            });
        let steps = super::view::msg(Action::Step(key.clone(), number, up));
        let steps = (!app.map_mode.on).then_some(steps);
        app.controls().about(&subject).step_key(step, steps)
    };
    let gap = detail::CONTROL_GAP;
    let content = match (field.control == Kind::NumberBox, tall) {
        (true, true) => {
            let keys = Size::new((area.width - gap) / 2.0, STEP_KEYS);
            let number = Size::new(area.width, area.height - gap - keys.height);
            let keys = row![step(false, keys), step(true, keys)].spacing(gap);
            column![value(number), keys].spacing(gap).into()
        }
        (true, false) => {
            let number = Size::new(
                area.width - 2.0 * (STEP_KEY.width + STEP_GAP),
                STEP_KEY.height,
            );
            let line = row![step(false, STEP_KEY), value(number), step(true, STEP_KEY)];
            half_way(line.spacing(STEP_GAP).into(), area)
        }
        (false, true) => value(area),
        (false, false) => {
            let one = Size::new(area.width, detail::CONTROL_HEIGHT);
            half_way(value(one), area)
        }
    };
    let chosen =
        device.expanded && super::selected_variable(app, device.id).as_ref() == Some(&variable.key);
    device_layout::named_cell(app.theme, title, size, Some(content), chosen)
}

/// The keys at the sides of a variable's number, and what parts them from it.
const STEP_KEY: Size = Size::new(25.0, 24.0);
const STEP_GAP: f32 = 3.0;
/// The height of the keys under a variable's number.
const STEP_KEYS: f32 = 44.0;

/// One of a variable's values up or down from the one shown, as one edit. Its number takes the keyboard.
pub(super) fn step(app: &mut App, key: FaceField, number: ControlId, up: bool) {
    // A number still being typed lands first, as on any click away. One that is refused goes, with its
    // error: the step starts from the value there is.
    super::commit_exact(app);
    if (app.device_chain.face.exact.as_ref()).is_some_and(|(typed, _)| *typed == key) {
        app.device_chain.face = State::default();
        app.status.clear_transient();
    }
    let Some(field) = fields(app, &key).map(Cow::into_owned) else {
        return;
    };
    let now = shown(app, &key, &field);
    let next = control::Nudge::from_spec(&field.spec()).next(now, up, false);
    if next != now {
        value(app, key, next, true);
    } else {
        choose_argument(app, &key);
    }
    app.control_focus.claim(number);
}

/// The number the face control `key` shows: a hold or an envelope's value on a parameter, else the
/// stored one.
pub(super) fn shown(app: &App, key: &FaceField, field: &FieldDef) -> f64 {
    let stored = match variable(app, key) {
        Some(variable) => variable.control_number(),
        None => surface(app, key.device).map_or_else(
            || field.default_value(),
            |(_, t)| t.number(&key.entry, field),
        ),
    };
    if !key.parameter {
        return stored;
    }
    reference(app, key)
        .and_then(|reference| parameter_gesture::shown_value(app, &reference))
        .unwrap_or(stored)
}

/// What a controller can drive: a numeric argument, on a parameter and on an event alike (an event's
/// sets the value its Bang sends and sends nothing itself); a text argument is not.
pub(super) fn driven(app: &App, key: &FaceField, field: &FieldDef) -> Option<ControlRef> {
    // A whole colour is no number to turn: a parameter's is driven by its handles.
    if matches!(field.control, Kind::Text | Kind::Colour) {
        return None;
    }
    if key.parameter {
        return reference(app, key).map(ControlRef::Argument);
    }
    Some(ControlRef::EventArgument {
        track: app.project().device(key.device)?.0.id,
        event: EventRef {
            device: key.device,
            key: key.entry.clone(),
        },
        field: key.field.clone(),
    })
}

/// A label as a control's name, cut short at its room's end.
fn label<'a>(controls: crate::drafts::Controls<'_>, name: String) -> Element<'a, Message> {
    // It keeps its ink in an inactive device, as in Live: only a control that is itself disabled would
    // dim it, and no face control is.
    let name = controls.readout(name, control::State::default());
    let name = name.wrapping(text::Wrapping::None);
    container(name).width(Length::Fill).clip(true).into()
}

/// A Toggle argument in `area`. A parameter's is a key, which sends as it flips; with `name_room` at its
/// top it is the whole module, and the name stands on it. An event's is a switch, which only sets the
/// value the event sends.
#[allow(clippy::too_many_arguments)]
fn toggle<'a>(
    app: &'a App,
    device: &Device,
    controls: crate::drafts::Controls<'_>,
    id: ControlId,
    key: &FaceField,
    field: &FieldDef,
    area: Size,
    name_room: f32,
) -> Element<'a, Message> {
    let value = shown(app, key, field);
    let on = value != 0.0;
    let inactive = !crate::device_chain::shown_on(app, device);
    let drives = driven(app, key, field);
    let set = |value: f64| super::view::msg(Action::Value(key.clone(), value, true));
    let sends = |value: f64| qtable_engine::model::canonical_argument(&field.argument_at(value));
    if !key.parameter {
        let switch = ToggleSwitch {
            values: [sends(0.0), sends(1.0)],
            high: on,
        };
        let switch = Control::new(id, Id::SurfaceSwitch, switch)
            .drives_when(drives)
            .inactive(inactive);
        return controls.toggle_switch(switch, [set(0.0), set(1.0)]);
    }
    let mut latch = ToggleKey {
        word: if on { "On" } else { "Off" }.into(),
        value: sends(value),
        parts: toggle_key::parts(),
        name_room,
    };
    if area.width < detail::DEVICE_CONTROL_WIDTH && field.value_type == FieldType::Bool {
        // `false` leaves a small key no room for a word that says the same.
        latch.word = std::mem::take(&mut latch.value);
        latch.parts.value = false;
    }
    let latch = Control::new(id, Id::SurfaceToggle, latch)
        .drives_when(drives)
        .inactive(inactive)
        .lit(on)
        .role(SizeRole::Fixed {
            width: area.width,
            height: area.height,
        });
    controls.toggle_key(latch, set(if on { 0.0 } else { 1.0 }))
}

/// The entry whose name stands on a pad, on a key or over its controls. Open, a press on the name's line
/// selects the entry, or drags it, a double click renames it in place, and neither plays anything;
/// closed, all of a pad or key plays. While Map Mode picks, the line plays nothing either: the mapping
/// colour covers only what is below it.
struct Over<'a, 'k> {
    app: &'a App,
    device: &'k Device,
    location: View,
    track: TrackId,
    surface: SurfaceView<'k>,
    /// The variables whose marks are lit.
    lit: &'k [VariableKey],
    key: &'k EntryKey,
    parameter: bool,
    /// Its place in the definition's list.
    index: usize,
    fields: &'k [FieldDef],
    /// The name as the face shows it.
    name: &'k str,
    help: Id,
    subject: Subject,
    entry: EntryRef,
    /// The module's size.
    size: Size,
    chosen: bool,
}

impl<'a> Over<'a, '_> {
    /// The field in place of the name while it is being edited.
    fn field(&self) -> Option<Element<'a, Message>> {
        use crate::device_chain::{Action, Renaming, rename_id};
        let renaming = Renaming::Entry(self.device.id, self.key.clone());
        if self.app.device_chain.renaming.as_ref() != Some(&renaming) {
            return None;
        }
        let field = crate::style::input(&self.app.theme, self.name, &self.app.device_chain.draft)
            .id(rename_id(&renaming))
            .size(detail::TEXT_SIZE)
            .padding([0, 2])
            .on_input(|name| Message::Device(Action::Draft(name)))
            .on_submit(Message::Device(Action::CommitRename));
        Some(field.into())
    }

    /// The name's line over an entry's controls, `line` tall.
    fn name(&self, line: Element<'a, Message>) -> Element<'a, Message> {
        let line = match self.field() {
            Some(field) => container(field)
                .padding(iced::Padding::ZERO.right(detail::DEVICE_CELL_PADDING))
                .into(),
            None if self.device.expanded => self.pressed(mouse_area(line)),
            None => line,
        };
        line.info_about(self.help, self.subject.clone(), Message::Info)
    }

    /// `line` with what a press on the name does while the editor is open.
    fn pressed(&self, line: iced::widget::MouseArea<'a, Message>) -> Element<'a, Message> {
        let (device, key) = (self.device.id, self.key);
        let line = line.on_press(super::view::msg(Action::Grab(device, key.clone())));
        let again = super::view::msg(Action::GrabAgain(device, key.clone()));
        control::on_double_click(line, again)
    }

    /// The top of a pad or key `width` wide, down to the end of its name, whose line is `line` tall with
    /// `above` over it.
    fn grip(&self, width: f32, above: f32, line: f32) -> Element<'a, Message> {
        let space = |width, height| iced::widget::Space::new().width(width).height(height);
        let area = space(width, above + line);
        let grip: Element<'a, Message> = if self.device.expanded {
            // An interaction of its own keeps the pointer from what is under it.
            self.pressed(mouse_area(area).interaction(iced::mouse::Interaction::Idle))
        } else if self.app.map_mode.on {
            iced::widget::opaque(area)
        } else {
            space(0.0, 0.0).into()
        };
        let grip = if let Some(field) = self.field() {
            let sides = iced::Padding::ZERO.horizontal(detail::DEVICE_CELL_EDGE);
            let field = container(field).width(width).padding(sides).center_y(line);
            let field = container(field).padding(iced::Padding::ZERO.top(above));
            iced::widget::stack![field].push_under(grip).into()
        } else if self.device.expanded {
            grip
        } else {
            return grip;
        };
        grip.info_about(self.help, self.subject.clone(), Message::Info)
    }

    /// A cell that is all `control`, a pad or a key, with its name, `title`, on it.
    fn whole(
        &self,
        control: Element<'a, Message>,
        title: Element<'a, Message>,
    ) -> Element<'a, Message> {
        let theme = self.app.theme;
        let chosen = self.chosen;
        let Size { width, height } = self.size;
        // On one line with the names of the cells beside it, inside their edge.
        let title = container(title).padding(iced::Padding {
            top: detail::DEVICE_CELL_EDGE,
            right: detail::DEVICE_CELL_EDGE,
            bottom: 0.0,
            left: PAD_LEFT,
        });
        let edge = container(iced::widget::Space::new())
            .width(width)
            .height(height)
            .style(move |_| container::Style {
                border: if chosen {
                    theme.selected_edge(detail::CORNER_CELL)
                } else {
                    iced::Border::default()
                },
                ..Default::default()
            });
        let grip = self.grip(width, 0.0, detail::DEVICE_CELL_STRIP);
        iced::widget::stack![control, title, edge, grip].into()
    }

    fn named<'n>(&'n self, ground: marks::Ground, room: f32) -> marks::Named<'n> {
        marks::Named {
            theme: self.app.theme,
            ground,
            surface: self.surface,
            fields: self.fields,
            lit: self.lit,
            name: self.name,
            room,
        }
    }

    fn face_key(&self, position: usize) -> FaceField {
        FaceField {
            device: self.device.id,
            entry: self.key.clone(),
            field: self.fields[position].key.clone(),
            parameter: self.parameter,
        }
    }

    /// The argument's control in `area`.
    fn control(&self, position: usize, area: Size) -> Element<'a, Message> {
        let field = &self.fields[position];
        control(
            self.app,
            self.device,
            self.face_key(position),
            field,
            area,
            self.location,
            SurfaceField::Face(self.parameter, self.index, position),
            Subject::SurfaceField(self.entry.clone(), field.key.clone()),
        )
    }

    fn label(&self, position: usize) -> String {
        let name = self.fields[position].display_name(position);
        name.into_owned()
    }

    /// A parameter that is one key: its Toggle, with the name on it.
    fn key(&self, position: usize) -> Element<'a, Message> {
        let (app, device) = (self.app, self.device);
        let field = &self.fields[position];
        let key = self.face_key(position);
        let subject = Subject::SurfaceField(self.entry.clone(), field.key.clone());
        let ground = if shown(app, &key, field) != 0.0 {
            marks::Ground::Lit(app.theme.control_on_foreground)
        } else {
            let enabled = crate::device_chain::shown_on(app, device);
            marks::Ground::Dark { enabled }
        };
        let draft = SurfaceField::Face(true, self.index, position);
        let id = ControlId::field(self.location, DraftKey::Surface(device.id, draft));
        let controls = app.controls().about(&subject);
        let room = detail::DEVICE_CELL_STRIP;
        let latch = toggle(app, device, controls, id, &key, field, self.size, room);
        let title = self.named(ground, strip(self.size.width));
        let cell = self.whole(latch, title.on_key(detail::DEVICE_CELL_STRIP));
        let place = corner::Place {
            led: iced::alignment::Horizontal::Right,
            ..Default::default()
        };
        parameter_gesture::menu_at(app, place, cell, &subject)
    }

    /// A parameter: its name on a line, and under it its control, or its controls in rows with a label
    /// over each.
    fn parameter(&self) -> Element<'a, Message> {
        let enabled = crate::device_chain::shown_on(self.app, self.device);
        let title = self.named(marks::Ground::Dark { enabled }, strip(self.size.width));
        let title = self.name(title.on_line());
        let area = body(self.size);
        let content = if JointControl::all(self.fields).next().is_some() {
            Some(self.joined(area))
        } else if let Some(only) = FieldDef::only_control(self.fields) {
            Some(self.lone(only, area))
        } else {
            let positions = grid::alone(self.fields);
            (!positions.is_empty()).then(|| self.fitted(&positions, area))
        };
        device_layout::named_cell(self.app.theme, title, self.size, content, self.chosen)
    }

    /// The control of the argument at `only`, which has `area` to itself.
    fn lone(&self, only: usize, area: Size) -> Element<'a, Message> {
        let row = Size::new(area.width, detail::CONTROL_HEIGHT);
        match self.fields[only].control {
            Kind::Slider | Kind::Dial => self.control(only, area),
            Kind::Enum if self.size.height > KEY_HEIGHT => self.control(only, area),
            Kind::NumberBox => {
                let number = Size::new(detail::DEVICE_NUMBER_WIDTH, row.height);
                half_way(self.control(only, number), area)
            }
            Kind::Enum | Kind::Text | Kind::Toggle | Kind::Colour => {
                half_way(self.control(only, row), area)
            }
        }
    }

    /// The controls of the arguments at `positions` in rows, as wide as they go in the rows `area` has.
    fn fitted(&self, positions: &[usize], area: Size) -> Element<'a, Message> {
        let columns = grid_columns(area.width);
        let most = 2 * columns;
        let fits = |per: &usize| {
            rows_height(grid::rows(self.fields, positions, *per).len()) <= area.height
        };
        let per = [columns, most].into_iter().find(fits).unwrap_or(most);
        self.rows(positions, per, area)
    }

    /// A parameter with a control over several of its arguments: that one a column of its own, as high as
    /// the module, and the other arguments beside it. A label stands over each where there is more than one
    /// thing to name.
    fn joined(&self, area: Size) -> Element<'a, Message> {
        let joints: Vec<_> = JointControl::all(self.fields).collect();
        let others = grid::alone(self.fields);
        if let ([(first, joint)], []) = (&joints[..], &others[..]) {
            return self.joint(*first, joint, area);
        }
        // A column's content stands where it does in a module of one column.
        let parting =
            grid::span(2) - 2.0 * detail::DEVICE_CONTROL_WIDTH - 2.0 * detail::CONTROL_GAP;
        let wide = |columns: usize| grid::span(columns) - 2.0 * detail::CONTROL_GAP;
        let under = area.height - detail::DEVICE_LABEL_ROW - detail::LABEL_GAP;
        let controls = self.app.controls();
        let labelled = |name: String, width: f32, control: Element<'a, Message>| {
            let name = container(label(controls, name)).height(detail::DEVICE_LABEL_ROW);
            column![name, control]
                .spacing(detail::LABEL_GAP)
                .width(width)
        };
        let mut parts = row![].spacing(parting);
        for (first, joint) in joints {
            let width = wide(grid::joint_columns(joint.kind));
            if self.size.height <= KEY_HEIGHT {
                // One row has no room for a name over a swatch or a span, which says enough of itself.
                parts = parts.push(self.joint(first, joint, Size::new(width, area.height)));
                continue;
            }
            let name = joint_label(self.fields, first, joint);
            let control = self.joint(first, joint, Size::new(width, under));
            parts = parts.push(labelled(name, width, control));
        }
        if !others.is_empty() {
            let width = wide(grid::beside(self.fields));
            parts = parts.push(match others[..] {
                [only] => {
                    let control = self.lone(only, Size::new(width, under));
                    labelled(self.label(only), width, control)
                }
                _ => column![self.fitted(&others, Size::new(width, area.height))],
            });
        }
        parts.into()
    }

    /// The control `joint` over the arguments from `first` on, in `area`.
    fn joint(&self, first: usize, joint: &JointControl, area: Size) -> Element<'a, Message> {
        if let JointKind::Colour(_) = joint.kind {
            return super::colour::view(self.app, &self.face_key(first), self.location, area);
        }
        let axes = [first, first + 1];
        let subject =
            |at: usize| Subject::SurfaceField(self.entry.clone(), self.fields[at].key.clone());
        let spot = super::xy::Spot {
            location: self.location,
            index: self.index,
            first,
            subjects: axes.map(subject),
        };
        let keys = axes.map(|at| self.face_key(at));
        let fields = axes.map(|at| &self.fields[at]);
        if joint.kind == JointKind::Span {
            return super::span::view(self.app, self.device, spot, keys, fields, area);
        }
        super::xy::view(self.app, self.device, spot, joint, keys, fields, area)
    }

    /// The controls of the arguments at `positions` in rows of `per` places, a label over each, `area`
    /// large. They scroll where they are more than it holds.
    fn rows(&self, positions: &[usize], per: usize, area: Size) -> Element<'a, Message> {
        let rows = grid::rows(self.fields, positions, per);
        let scrolls = rows_height(rows.len()) > area.height;
        let gutter = if scrolls {
            detail::DEVICE_SCROLL_GUTTER
        } else {
            0.0
        };
        let gap = detail::CONTROL_GAP;
        let place = (area.width - gutter - (per - 1) as f32 * gap) / per as f32;
        let controls = self.app.controls();
        let mut body = column![].spacing(ROW_GAP);
        for positions in rows {
            let mut line = row![].spacing(gap);
            for position in positions {
                let places = grid::places(&self.fields[position]).min(per);
                let width = places as f32 * place + (places - 1) as f32 * gap;
                let control = self.control(position, Size::new(width, detail::CONTROL_HEIGHT));
                let state = control::State::default();
                let named = device_layout::labelled(controls, self.label(position), state, control);
                line = line.push(container(named).width(width));
            }
            body = body.push(line);
        }
        if !scrolls {
            return container(body).width(area.width).height(area.height).into();
        }
        crate::control::viewport::scrolled(
            self.app.theme.pixels,
            container(body).width(area.width),
            |shown| {
                scrollable(shown)
                    .direction(scrollable::Direction::Vertical(detail::compact_scrollbar()))
                    .width(area.width)
                    .height(area.height)
            },
        )
    }

    /// The controls of an event with few arguments, on one line `width` wide, each after its label.
    fn line(&self, width: f32) -> Element<'a, Message> {
        let positions = (0..self.fields.len()).filter(|&at| self.fields[at].has_control());
        let positions: Vec<usize> = positions.collect();
        let gap = 2.0 * detail::CONTROL_GAP;
        let parts = positions.len().max(1) as f32;
        let part = (width - (parts - 1.0) * gap) / parts;
        let controls = self.app.controls();
        let mut line = row![].spacing(gap);
        for position in positions {
            let mut room = detail::DEVICE_NUMBER_WIDTH;
            if self.fields[position].control == Kind::Text {
                // A Text takes the line but for its label.
                room = part - detail::CONTROL_GAP - detail::DEVICE_NUMBER_WIDTH;
            }
            let control = self.control(position, Size::new(room, detail::CONTROL_HEIGHT));
            let pair = row![label(controls, self.label(position)), control]
                .spacing(detail::CONTROL_GAP)
                .align_y(iced::Alignment::Center)
                .width(part);
            line = line.push(pair);
        }
        line.into()
    }

    /// An event: one pad with its name on it, or its controls over a wide pad (decided 2026-12-23). The
    /// controls set what the pad sends.
    fn event(&self) -> Element<'a, Message> {
        if !self.fields.iter().any(FieldDef::has_control) {
            let (pad, ground) = self.pad(
                self.size,
                Shape::Cell {
                    name_room: detail::DEVICE_CELL_STRIP,
                },
            );
            return self.whole(pad, self.high_title(ground, self.size.width));
        }
        let padding = detail::DEVICE_CELL_PADDING;
        let edges = 2.0 * detail::DEVICE_CELL_EDGE;
        let width = self.size.width - edges - 2.0 * padding;
        // The controls and the pad share this, a padding apart.
        let height = self.size.height - edges - 3.0 * padding;
        let columns = grid_columns(self.size.width);
        let positions = grid::alone(self.fields);
        let (controls, taken) = if columns == 1 || self.size.height == KEY_HEIGHT {
            (self.line(width), detail::CONTROL_HEIGHT)
        } else {
            let most = 2 * columns;
            let one_row = |per: &usize| grid::rows(self.fields, &positions, *per).len() == 1;
            let per = Some(columns).filter(one_row).unwrap_or(most);
            let rows = rows_height(grid::rows(self.fields, &positions, per).len());
            let taken = rows.min(height - PAD_HEIGHT);
            (self.rows(&positions, per, Size::new(width, taken)), taken)
        };
        let pad = self.wide_pad(Size::new(width, height - taken));
        let body = column![controls, pad].spacing(padding);
        device_layout::framed(
            self.app.theme,
            container(body).padding(padding).into(),
            self.size.width,
            self.size.height,
            self.chosen,
        )
    }

    /// The name on a pad `width` wide with room for a title row, which the burst ends (decided 2026-12-27).
    fn high_title(&self, ground: marks::Ground, width: f32) -> Element<'a, Message> {
        let title = self.named(ground, width - PAD_LEFT - pad::BURST_ROOM);
        title.on_pad(detail::DEVICE_CELL_STRIP, width - 2.0 * PAD_LEFT)
    }

    /// The pad under an event's controls, with the name on it: half way down a low one, and on a high one
    /// in a title row, as on a pad that is a cell.
    fn wide_pad(&self, size: Size) -> Element<'a, Message> {
        if size.height >= 1.5 * PAD_HEIGHT {
            let strip = detail::DEVICE_CELL_STRIP;
            let above = detail::DEVICE_CELL_EDGE;
            let shape = Shape::Wide {
                name_room: strip,
                name_middle: above + strip / 2.0,
            };
            let (pad, ground) = self.pad(size, shape);
            let title = container(self.high_title(ground, size.width));
            let title = title.padding(iced::Padding::ZERO.top(above).left(PAD_LEFT));
            return iced::widget::stack![pad, title, self.grip(size.width, 0.0, strip)].into();
        }
        let room = size.width - PAD_LEFT - pad::BURST_ROOM;
        let taken = PAD_NAME + self.named(marks::Ground::Pad, room).below_the_name();
        let above = (size.height - taken) / 2.0;
        // Whatever selects, and whatever Map Mode leaves clear, goes down to the end of the name.
        let shape = Shape::Wide {
            name_room: above + PAD_NAME,
            name_middle: above + PAD_NAME / 2.0,
        };
        let (pad, ground) = self.pad(size, shape);
        let title = container(self.named(ground, room).on_pad(PAD_NAME, room));
        let title = title.padding(iced::Padding::ZERO.top(above).left(PAD_LEFT));
        // The burst's end of the pad plays while the editor is open; Map Mode covers it from the same
        // line down, and nothing above that line plays.
        let grip = if self.app.map_mode.on {
            size.width
        } else {
            PAD_LEFT + room
        };
        iced::widget::stack![pad, title, self.grip(grip, above, PAD_NAME)].into()
    }

    /// The pad itself, and the ground it gives a name.
    fn pad(&self, size: Size, shape: Shape) -> (Element<'a, Message>, marks::Ground) {
        let (app, device, track) = (self.app, self.device, self.track);
        let event = EventRef {
            device: device.id,
            key: self.key.clone(),
        };
        let now = std::time::Instant::now();
        let hit = app.event_feedback.lit(track, &event, now);
        let on = crate::device_chain::shown_on(app, device);
        let ground = if hit {
            marks::Ground::Lit(app.theme.pad_hit_ink)
        } else if on {
            marks::Ground::Pad
        } else {
            marks::Ground::Dark { enabled: false }
        };
        let id = ControlId::field_action(
            self.location,
            DraftKey::Surface(device.id, SurfaceField::Face(false, self.index, 0)),
            "fire",
        );
        let kind = Pad { size, shape };
        let fire = super::view::msg(Action::Fire(device.id, event.key.clone()));
        let pad = Control::new(id, Id::SurfaceFire, kind)
            .drives(ControlRef::Event { track, event })
            .inactive(!on)
            .lit(hit);
        let fire = (!app.map_mode.on).then_some(fire);
        let pad = app.controls().about(&self.subject).pad(pad, fire);
        (pad, ground)
    }
}

/// The gap between two rows of controls in a module.
const ROW_GAP: f32 = detail::DEVICE_CELL_PADDING;

/// The height of `rows` rows of controls with a label over each.
fn rows_height(rows: usize) -> f32 {
    rows as f32 * detail::DEVICE_LABELLED_ROW + rows.saturating_sub(1) as f32 * ROW_GAP
}

/// How many columns of controls go in `width`, a module's or the room in one.
fn grid_columns(width: f32) -> usize {
    1 + usize::from(width > detail::DEVICE_CELL_WIDTH)
}

/// The name of a control over several arguments: theirs, in order.
pub(super) fn joint_label(fields: &[FieldDef], first: usize, joint: &JointControl) -> String {
    let taken = joint
        .positions(first)
        .filter_map(|at| Some((at, fields.get(at)?)));
    let names: Vec<_> = taken.map(|(at, field)| field.display_name(at)).collect();
    names.join(" ")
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

/// The control of one argument, or a variable's, `area` large.
#[allow(clippy::too_many_arguments)]
fn control<'a>(
    app: &'a App,
    device: &Device,
    key: FaceField,
    field: &FieldDef,
    area: Size,
    location: View,
    draft: SurfaceField,
    subject: Subject,
) -> Element<'a, Message> {
    let role = SizeRole::Fixed {
        width: area.width,
        height: area.height,
    };
    let id = ControlId::field(location, DraftKey::Surface(key.device, draft));
    let value = shown(app, &key, field);
    // A deactivated device stays editable; its controls draw in their inactive colours.
    let inactive = !crate::device_chain::shown_on(app, device);
    let controls = app.controls().about(&subject);
    let drives = driven(app, &key, field);
    let moved = reference(app, &key)
        .filter(|_| key.parameter)
        .and_then(|target| modulation_marks::moves(app, Some(&target), &field.spec(), value));
    let exact = app
        .device_chain
        .face
        .exact
        .as_ref()
        .filter(|(k, _)| k == &key);
    let help = if field.control == Kind::Text {
        Id::SurfaceText
    } else if field.is_colour() {
        Id::SurfaceColourText
    } else if exact.is_some() {
        Id::SurfaceNumber
    } else {
        match field.control {
            Kind::Toggle => Id::SurfaceToggle,
            Kind::Enum => Id::SurfaceEnum,
            Kind::NumberBox => Id::SurfaceNumber,
            Kind::Text => Id::SurfaceText,
            Kind::Colour => Id::SurfaceColourText,
            Kind::Slider | Kind::Dial => Id::SurfaceValue,
        }
    };
    let widget = if exact.is_some()
        || matches!(field.control, Kind::NumberBox | Kind::Text | Kind::Colour)
    {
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
        let exact_id = exact.is_some().then(exact_input);
        let input = if matches!(field.control, Kind::Text | Kind::Colour) {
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
            let text = controls.text(text, draft_text, on_input, on_submit);
            let what = if field.is_colour() {
                WHOLE_COLOUR
            } else {
                TEXT
            };
            let text = crate::control::help::standing_for(text, what, Message::Info);
            if field.is_colour() {
                over_colour(app, value, inactive, text)
            } else {
                text
            }
        } else {
            let mut face = Number::new("");
            // Typed over a slider or a dial, that shows the marks.
            face.moved = moved.filter(|_| field.control == Kind::NumberBox);
            let number = Control::new(id, help, face)
                .drives_when(drives.clone())
                .nudge(
                    if field.range.is_some() || field.value_type == FieldType::Int {
                        crate::control::Nudge::from_spec(&field.spec())
                    } else {
                        crate::control::Nudge::FLOAT
                    },
                )
                .role(match field.control {
                    Kind::Dial => typed_value::dial_role(area, Default::default()),
                    Kind::Slider => typed_value::slider_role(area),
                    // Larger than a field: a variable's number, beside its keys.
                    _ if area.height > detail::CONTROL_HEIGHT => SizeRole::Block {
                        height: area.height,
                    },
                    _ => SizeRole::Fill,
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
                    value,
                    moved,
                    ..Default::default()
                };
                let behind = Control::new(id, help, behind).inactive(inactive);
                typed_value::over_dial(controls, behind, area, input)
            }
            Kind::Slider => {
                let behind = crate::control::Slider {
                    fraction,
                    moved,
                    ..Default::default()
                };
                let behind = Control::new(id, help, behind).inactive(inactive);
                typed_value::over_slider(controls, behind, area, String::new(), input)
            }
            _ => input,
        }
    } else {
        match field.control {
            Kind::Toggle => toggle(app, device, controls, id, &key, field, area, 0.0),
            Kind::Enum if area.height > detail::CONTROL_HEIGHT => {
                let options = field.options.iter().map(|option| {
                    let value = match &option.value {
                        OscArgument::String(text) => text.clone(),
                        value => qtable_engine::model::canonical_argument(value),
                    };
                    let value = Some(value).filter(|value| *value != option.label);
                    (option.label.clone(), value)
                });
                let list = OptionList {
                    options: options.collect(),
                    chosen: value.round() as usize,
                    across: false,
                };
                let list = Control::new(id, help, list)
                    .drives_when(drives.clone())
                    .inactive(inactive)
                    .role(role);
                let key = key.clone();
                controls.option_list(list, move |option| {
                    super::view::msg(Action::Value(key.clone(), option as f64, true))
                })
            }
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
                            value: display(field, value),
                            moved,
                            ..Default::default()
                        },
                    )
                    .role(role)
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
                            label: display(field, value),
                            moved,
                            ..Default::default()
                        },
                    )
                    .role(role)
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
            Kind::NumberBox | Kind::Text | Kind::Colour => unreachable!(),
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
    let control: Element<'a, Message> = iced::widget::stack![
        container(widget).width(area.width).height(area.height),
        container(iced::widget::Space::new())
            // A switch keeps its own width.
            .width(if !key.parameter && field.control == Kind::Toggle {
                toggle_key::SWITCH_WIDTH
            } else {
                area.width
            })
            .height(area.height)
            .style(move |_| container::Style {
                border: if selection_edge {
                    app.theme.selected_edge(0.0)
                } else {
                    iced::Border::default()
                },
                ..Default::default()
            }),
    ]
    .into();
    if key.parameter {
        let mut place = corner::Place {
            typing: exact.is_some() && field.control == Kind::NumberBox,
            ..Default::default()
        };
        if field.control == Kind::Dial {
            place.sine = control::dial::sine_x(area, Default::default());
        }
        parameter_gesture::menu_at(app, place, control, &subject)
    } else {
        control
    }
}

/// `text`, the hex of the colour `value` holds, with that colour along its foot: beside it, it would take
/// the width of three digits.
fn over_colour<'a>(
    app: &App,
    value: f64,
    inactive: bool,
    text: Element<'a, Message>,
) -> Element<'a, Message> {
    const STRIP: f32 = 3.0;
    let colour = PickedColour::of_rgba(Rgba::of_number(value), None);
    let colour = crate::control::colour::solid(&app.theme, inactive, colour);
    let strip = container(iced::widget::Space::new())
        .width(Length::Fill)
        .height(STRIP)
        .style(move |_| container::Style::default().background(colour));
    let line = app.theme.pixels.line(1.0);
    let foot = container(strip)
        .height(detail::CONTROL_HEIGHT)
        .padding(line)
        .align_y(iced::alignment::Vertical::Bottom);
    iced::widget::stack![text, foot].into()
}

pub(super) fn display(field: &FieldDef, value: f64) -> String {
    ValueFormat::field(field).display(value)
}

/// Opens the field over the slider or dial `draft` names, holding only `text`.
pub(in crate::device_chain) fn open(app: &mut App, draft: DraftKey, text: String) -> Task<Message> {
    let Some((key, _)) = face_argument(app, draft) else {
        return Task::none();
    };
    let track = app.project().device(key.device).map(|(track, _)| track.id);
    if app.device_chain.face.exact.is_some() || super::super::shown_track(app) != track {
        return Task::none();
    }
    super::update(app, Action::Exact(key, text))
}

/// The argument whose control on the face `draft` names.
pub(super) fn face_argument(app: &App, draft: DraftKey) -> Option<(FaceField, &FieldDef)> {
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
    face_argument(app, draft)
        .is_some_and(|(key, field)| typed_over(field.control) && !super::xy::takes(app, &key))
}
