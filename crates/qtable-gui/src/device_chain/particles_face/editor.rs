//! The expanded Particles device: its settings (bounds and units, seed, id offset, the message
//! form) and the template editor for the three messages it sends.
//!
//! The settings sit in cells on the same grid as the face: Bounds, and Output, which holds how the
//! stream goes out (the form, how often it sends and repeats, and under which ids). The template
//! editor is one wide cell, two columns and their gap: its title strip carries a tab for each
//! message (Update, Start, End) and the On switch of the chosen one; below it, the address as a
//! path field (relative to the track's path, or absolute, as a Surface's paths are) beside + Arg,
//! and one row for each argument: where its value comes from (one of the point's fields, or a
//! constant), its type on the wire, and for a constant its value. The Type picks the Surface's four argument types, and a constant's text is
//! read the way a Surface's argument default is (`surface_face::argument`), so both refuse the same
//! things.
use super::change::{Change, Source};
use super::{Action, msg};
use crate::app::App;
use crate::control::path_field::Prefix;
use crate::control::{
    self, Button, Dropdown, Face, Number, PathField, SizeRole, State, Text, Toggle, ViewTab,
    device_layout,
};
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{Control, ControlId, DraftKey, ParticlesField};
use crate::info::{Id, Subject};
use crate::messages::{EditMessage, Message};
use crate::style::detail;
use iced::widget::{Space, column, container, row, scrollable, text};
use iced::{Element, Length};
use qtable_engine::model::{
    Device, DeviceId, FieldType, MessageTemplate, OscAddress, OscArgument, ParticleForm,
    ParticleOutput, ParticlesDevice, PathLevel, TemplateArgument, TrackId,
};

/// The template cell's outer width.
const TEMPLATES_WIDTH: f32 = detail::PARTICLES_MESSAGES_WIDTH;
/// What the template cell leaves for its argument list: the cell's rows (the address and the
/// list, 2 px apart) in the body, less the cell's own edge, strip, gap and padding.
#[cfg(test)]
pub(super) fn list_room() -> f32 {
    let rows = detail::DEVICE_BODY_HEIGHT
        - 2.0 * detail::DEVICE_BODY_INSET
        - (2.0 * detail::DEVICE_CELL_EDGE
            + detail::DEVICE_CELL_STRIP
            + detail::DEVICE_ROW_GAP
            + detail::DEVICE_CELL_PADDING);
    rows - detail::CONTROL_HEIGHT - detail::DEVICE_ROW_GAP
}

/// + Arg's width, beside the address.
const ADD_WIDTH: f32 = 40.0;
/// A remove button's width: a glyph in a square.
const REMOVE_WIDTH: f32 = detail::CONTROL_HEIGHT;

/// The editor's width: its inset, the Bounds and Output columns, the template cell and its inset.
pub(super) const WIDTH: f32 = detail::DEVICE_BODY_INSET
    + 2.0 * detail::DEVICE_CELL_WIDTH
    + 2.0 * detail::CONTROL_GAP
    + TEMPLATES_WIDTH
    + detail::DEVICE_BODY_INSET;

#[derive(Clone, PartialEq)]
struct Pick<T>(T, String);
impl<T> std::fmt::Display for Pick<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

pub(super) fn view<'a>(
    app: &'a App,
    device: &'a Device,
    particles: &'a ParticlesDevice,
    track: TrackId,
    location: View,
) -> Element<'a, Message> {
    container(
        row![
            bounds_cell(app, device, particles, location),
            output_cell(app, device, particles, track, location),
            templates_cell(app, device, particles, track, location),
        ]
        .spacing(detail::CONTROL_GAP)
        .height(Length::Fill),
    )
    .padding(detail::DEVICE_BODY_INSET)
    .width(WIDTH)
    .height(Length::Fill)
    .into()
}

/// Arrows on a bound stop one step short of the other end of its axis (a hundredth of the
/// span), so they never make a pair the model refuses.
fn bound_nudge(app: &App, device: DeviceId, field: ParticlesField) -> control::Nudge {
    let Some((_, particles)) = super::particles_of(app, device) else {
        return control::Nudge::FLOAT;
    };
    let b = &particles.settings.bounds;
    let (pair, min) = match field {
        ParticlesField::XMin => ([b.x_min, b.x_max], true),
        ParticlesField::XMax => ([b.x_min, b.x_max], false),
        ParticlesField::YMin => ([b.y_min, b.y_max], true),
        _ => ([b.y_min, b.y_max], false),
    };
    let end = if min {
        qtable_engine::model::RangeEnd::Min
    } else {
        qtable_engine::model::RangeEnd::Max
    };
    let (low, high, step) = qtable_engine::model::bound_arrow_limits(pair, end, false);
    control::Nudge::continuous(low, high, step)
}

/// A numeric or text setting's field: its label above, 53 px wide for a number and the cell's
/// width for text, with its draft in the app's drafts.
#[allow(clippy::too_many_arguments)]
fn setting<'a>(
    app: &'a App,
    device: DeviceId,
    location: View,
    field: ParticlesField,
    label: &'static str,
    stored: String,
    help: Id,
    numeric: bool,
) -> Element<'a, Message> {
    let key = DraftKey::Particles(device, field);
    let draft = app.drafts.values.get(&key).cloned().unwrap_or(stored);
    let invalid = app.drafts.errors.contains_key(&key);
    let controls = app.controls();
    let inactive = app.project().device(device).is_some_and(|(_, d)| !d.active);
    let (input, width): (Element<'a, Message>, f32) = if numeric {
        let number = Control::new(ControlId::field(location, key), help, Number::new(""))
            .nudge(match field {
                ParticlesField::Seed | ParticlesField::IdOffset => {
                    control::Nudge::integer(0.0, i32::MAX as f64)
                }
                ParticlesField::XMin
                | ParticlesField::XMax
                | ParticlesField::YMin
                | ParticlesField::YMax => bound_nudge(app, device, field),
                _ => control::Nudge::FLOAT,
            })
            .role(SizeRole::Fill)
            .inactive(inactive)
            .invalid(invalid);
        (
            controls.number(
                number,
                &draft,
                move |s| msg(Action::Draft(key, s)),
                msg(Action::Submit(key)),
                None,
            ),
            detail::DEVICE_NUMBER_WIDTH,
        )
    } else {
        let text = Control::new(
            ControlId::field(location, key),
            help,
            Text {
                placeholder: "".into(),
            },
        )
        .role(SizeRole::Fill)
        .inactive(inactive)
        .invalid(invalid);
        (
            controls.text(
                text,
                &draft,
                move |s| msg(Action::Draft(key, s)),
                msg(Action::Submit(key)),
            ),
            detail::DEVICE_CONTROL_WIDTH,
        )
    };
    container(device_layout::labelled(
        controls,
        label,
        State::default(),
        container(input).width(width),
    ))
    .width(width)
    .into()
}

fn number_text(value: f64) -> String {
    qtable_engine::model::format_float(value, None)
}

fn bounds_cell<'a>(
    app: &'a App,
    device: &'a Device,
    particles: &'a ParticlesDevice,
    location: View,
) -> Element<'a, Message> {
    let id = device.id;
    let bounds = &particles.settings.bounds;
    let field = |field, label, value: f64| {
        setting(
            app,
            id,
            location,
            field,
            label,
            number_text(value),
            Id::ParticlesBounds,
            true,
        )
    };
    let body = column![
        row![
            field(ParticlesField::XMin, "X Min", bounds.x_min),
            field(ParticlesField::XMax, "X Max", bounds.x_max),
        ]
        .spacing(detail::CONTROL_GAP),
        row![
            field(ParticlesField::YMin, "Y Min", bounds.y_min),
            field(ParticlesField::YMax, "Y Max", bounds.y_max),
        ]
        .spacing(detail::CONTROL_GAP),
        setting(
            app,
            id,
            location,
            ParticlesField::Units,
            "Units",
            particles.settings.units.clone(),
            Id::ParticlesUnits,
            false,
        ),
    ]
    .spacing(detail::DEVICE_ROW_GAP);
    cell(
        app,
        device,
        "Bounds",
        detail::DEVICE_CELL_WIDTH,
        body.into(),
    )
}

fn output_cell<'a>(
    app: &'a App,
    device: &'a Device,
    particles: &'a ParticlesDevice,
    track: TrackId,
    location: View,
) -> Element<'a, Message> {
    let id = device.id;
    let controls = app.controls();
    let forms: Vec<Pick<ParticleForm>> = ParticleForm::ALL
        .into_iter()
        .map(|form| Pick(form, form.label().to_owned()))
        .collect();
    let selected = forms
        .iter()
        .find(|form| form.0 == particles.settings.form)
        .cloned();
    let form = controls.dropdown(
        Control::new(
            ControlId::action(location, "particles-form", ControlOwner::Device(id)),
            Id::ParticlesForm,
            Dropdown,
        )
        .role(SizeRole::Fill)
        .inactive(!device.active),
        forms,
        selected,
        move |form| msg(Action::Change(id, Change::Form(form.0))),
    );
    let form = device_layout::labelled(controls, "Form", State::default(), form);
    let seed = setting(
        app,
        id,
        location,
        ParticlesField::Seed,
        "Seed",
        particles.settings.seed.to_string(),
        Id::ParticlesSeed,
        true,
    );
    let offset = setting(
        app,
        id,
        location,
        ParticlesField::IdOffset,
        "Id Offset",
        particles.settings.id_offset.to_string(),
        Id::ParticlesIdOffset,
        true,
    );
    // How often it sends and repeats are parameters, drawn by the face's own control.
    let rate = super::view::rows_view(
        app,
        device,
        particles,
        track,
        location,
        &[super::layout::OUTPUT_ROW],
        "Output",
    );
    let body = column![form, rate, row![seed, offset].spacing(detail::CONTROL_GAP)]
        .spacing(detail::DEVICE_ROW_GAP);
    cell(
        app,
        device,
        "Output",
        detail::DEVICE_CELL_WIDTH,
        body.into(),
    )
}

/// A cell with a plain title, on the device's ink.
fn cell<'a>(
    app: &App,
    device: &Device,
    title: &'static str,
    width: f32,
    body: Element<'a, Message>,
) -> Element<'a, Message> {
    device_layout::cell_with(
        app.theme,
        device_layout::title_text(app.theme, title.to_owned(), device.active)
            .wrapping(text::Wrapping::None)
            .into(),
        width,
        // As tall as the band, like the Messages cell beside it.
        Length::Fill,
        Some(body),
        false,
    )
}

fn type_choices() -> Vec<Pick<FieldType>> {
    [
        FieldType::Float,
        FieldType::Int,
        FieldType::Bool,
        FieldType::String,
    ]
    .into_iter()
    .map(|kind| Pick(kind, format!("{kind:?}")))
    .collect()
}

fn templates_cell<'a>(
    app: &'a App,
    device: &'a Device,
    particles: &'a ParticlesDevice,
    track: TrackId,
    location: View,
) -> Element<'a, Message> {
    let id = device.id;
    let controls = app.controls();
    let chosen = app
        .device_chain
        .particles
        .template
        .get(&id)
        .copied()
        .unwrap_or(ParticleOutput::Update);
    let template = particles.settings.template(chosen);
    let on = template.is_some();
    let inactive = !device.active;
    let tab = |output: ParticleOutput, name: &'static str, width: f32| {
        (
            Control::new(
                ControlId::action(location, name, ControlOwner::Device(id)),
                Id::ParticlesTemplate,
                ViewTab {
                    label: output.name().to_owned(),
                },
            )
            .role(SizeRole::Fixed {
                width,
                height: detail::DEVICE_STRIP_CONTROL_HEIGHT,
            })
            .lit(output == chosen),
            msg(Action::Template(id, output)),
        )
    };
    let tabs = controls.view_tabs([
        tab(
            ParticleOutput::Update,
            "particles-tab-update",
            detail::PARTICLES_TAB_UPDATE_WIDTH,
        ),
        tab(
            ParticleOutput::Start,
            "particles-tab-start",
            detail::PARTICLES_TAB_START_WIDTH,
        ),
        tab(
            ParticleOutput::End,
            "particles-tab-end",
            detail::PARTICLES_TAB_END_WIDTH,
        ),
    ]);
    // Update is always on, so its switch is lit and dim; Start and End switch.
    let switch = controls.toggle(
        Control::new(
            ControlId::action(location, "particles-template-on", ControlOwner::Device(id)),
            Id::ParticlesTemplateOn,
            Toggle { label: "On".into() },
        )
        .role(SizeRole::Fixed {
            width: detail::PARTICLES_ON_WIDTH,
            height: detail::DEVICE_STRIP_CONTROL_HEIGHT,
        })
        .enabled(chosen != ParticleOutput::Update)
        .inactive(inactive)
        .lit(on),
        msg(Action::Change(id, Change::On(chosen, !on))),
    );
    let add = controls.button(
        Control::new(
            ControlId::action(location, "particles-add-argument", ControlOwner::Device(id)),
            Id::ParticlesArgumentAdd,
            Button {
                face: Face::Text("+ Arg".into()),
                latched: false,
            },
        )
        .role(SizeRole::Fixed {
            width: ADD_WIDTH,
            height: detail::CONTROL_HEIGHT,
        })
        .enabled(on),
        msg(Action::Change(id, Change::Add(chosen))),
    );
    // The strip: the title, then the tabs and the switch of the chosen message.
    let title = device_layout::title_text(app.theme, "Messages".to_owned(), device.active)
        .wrapping(text::Wrapping::None);
    let strip = row![
        title,
        Space::new().width(Length::Fill),
        tabs,
        switch,
        Space::new().width(detail::DEVICE_CELL_PADDING),
    ]
    .spacing(detail::CONTROL_GAP)
    .align_y(iced::Alignment::Center);
    let state = State {
        enabled: on,
        ..State::default()
    };
    let address = address_field(app, device, track, chosen, template, location, state, add);
    let list: Element<'a, Message> = match template {
        Some(template) => arguments(app, device, chosen, template, location),
        None => text(match chosen {
            ParticleOutput::Start => "Switch Start on to send a message when a point appears",
            _ => "Switch End on to send a message when a point leaves",
        })
        .size(detail::TEXT_SIZE)
        .color(app.theme.text_disabled)
        .into(),
    };
    let body = column![address, list]
        .spacing(detail::DEVICE_ROW_GAP)
        .height(Length::Fill);
    device_layout::cell_with(
        app.theme,
        strip.into(),
        TEMPLATES_WIDTH,
        Length::Fill,
        Some(body.into()),
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn address_field<'a>(
    app: &'a App,
    device: &'a Device,
    track: TrackId,
    output: ParticleOutput,
    template: Option<&'a MessageTemplate>,
    location: View,
    state: State,
    add: Element<'a, Message>,
) -> Element<'a, Message> {
    let id = device.id;
    let key = DraftKey::Particles(id, ParticlesField::Address(output));
    let (absolute, stored) = match template.map(|t| &t.address) {
        Some(OscAddress::Absolute(text)) => (true, text.clone()),
        Some(OscAddress::Relative(text)) => (false, text.clone()),
        None => (false, String::new()),
    };
    let draft = app.drafts.values.get(&key).cloned().unwrap_or(stored);
    let controls = app.controls();
    let field = controls.path(
        Control::new(
            ControlId::field(location, key),
            Id::ParticlesAddress,
            PathField {
                placeholder: "/path",
                prefix: Prefix::of(app.project(), track, PathLevel::Under, absolute),
                absolute: Some(absolute),
                subject: Subject::Path(track),
            },
        )
        .role(SizeRole::Fill)
        .enabled(state.enabled)
        .inactive(!device.active)
        .invalid(app.drafts.errors.contains_key(&key)),
        &draft,
        move |s| msg(Action::Draft(key, s)),
        msg(Action::Submit(key)),
        Message::Edit(EditMessage::FocusField(key)),
        Some(msg(Action::Change(id, Change::ToggleAbsolute(output)))),
    );
    // No label: the field shows the track's path as its prefix and `/path` as its placeholder,
    // and the Info View names it. + Arg takes the row's end, so the argument list below has room
    // for five rows (the default Update message's five arguments).
    row![
        container(field)
            .width(Length::Fill)
            .height(detail::CONTROL_HEIGHT),
        add,
    ]
    .spacing(detail::CONTROL_GAP)
    .height(detail::CONTROL_HEIGHT)
    .into()
}

/// The argument rows, in message order, scrolling when they outgrow the cell.
fn arguments<'a>(
    app: &'a App,
    device: &'a Device,
    output: ParticleOutput,
    template: &'a MessageTemplate,
    location: View,
) -> Element<'a, Message> {
    let mut rows = column![]
        .spacing(detail::DEVICE_ROW_GAP)
        .width(Length::Fill);
    for (index, argument) in template.arguments.iter().enumerate() {
        rows = rows.push(argument_row(app, device, output, index, argument, location));
    }
    scrollable(rows)
        .direction(scrollable::Direction::Vertical(detail::compact_scrollbar()))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn argument_row<'a>(
    app: &'a App,
    device: &'a Device,
    output: ParticleOutput,
    index: usize,
    argument: &'a TemplateArgument,
    location: View,
) -> Element<'a, Message> {
    let id = device.id;
    let controls = app.controls();
    let inactive = !device.active;
    let key = DraftKey::Particles(id, ParticlesField::Constant(output, index));
    let owned = |name: &'static str| ControlId::field_action(location, key, name);

    let sources: Vec<Pick<Source>> = Source::all()
        .into_iter()
        .map(|source| Pick(source, source.label().to_owned()))
        .collect();
    let current = Source::of(argument);
    let source = controls.dropdown(
        Control::new(owned("source"), Id::ParticlesArgumentSource, Dropdown)
            .role(SizeRole::DeviceChoice)
            .inactive(inactive),
        sources.clone(),
        sources.into_iter().find(|source| source.0 == current),
        move |source| msg(Action::Change(id, Change::Source(output, index, source.0))),
    );
    let types = type_choices();
    let value_type = argument.value_type();
    let kind = controls.dropdown(
        Control::new(owned("type"), Id::ParticlesArgumentType, Dropdown)
            .role(SizeRole::DeviceChoice)
            .inactive(inactive),
        types.clone(),
        types.into_iter().find(|kind| kind.0 == value_type),
        move |kind| msg(Action::Change(id, Change::Type(output, index, kind.0))),
    );
    let value: Element<'a, Message> = match argument {
        TemplateArgument::Point { .. } => Space::new().width(Length::Fill).into(),
        TemplateArgument::Constant(OscArgument::Bool(on)) => {
            let on = *on;
            controls.toggle(
                Control::new(
                    owned("value"),
                    Id::ParticlesArgumentValue,
                    Toggle {
                        label: on.to_string(),
                    },
                )
                .role(SizeRole::Fill)
                .inactive(inactive)
                .lit(on),
                msg(Action::Change(id, Change::Bool(output, index, !on))),
            )
        }
        TemplateArgument::Constant(constant) => {
            let draft = app
                .drafts
                .values
                .get(&key)
                .cloned()
                .unwrap_or_else(|| control::argument_text(constant));
            controls.text(
                Control::new(
                    ControlId::field(location, key),
                    Id::ParticlesArgumentValue,
                    Text {
                        placeholder: "".into(),
                    },
                )
                .role(SizeRole::Fill)
                .inactive(inactive)
                .invalid(app.drafts.errors.contains_key(&key)),
                &draft,
                move |s| msg(Action::Draft(key, s)),
                msg(Action::Submit(key)),
            )
        }
    };
    let remove = controls.button(
        Control::new(
            owned("remove"),
            Id::ParticlesArgumentRemove,
            Button {
                face: Face::Text("×".into()),
                latched: false,
            },
        )
        .role(SizeRole::Fixed {
            width: REMOVE_WIDTH,
            height: detail::CONTROL_HEIGHT,
        }),
        msg(Action::Change(id, Change::Remove(output, index))),
    );
    row![source, kind, value, remove]
        .spacing(detail::CONTROL_GAP)
        .height(detail::CONTROL_HEIGHT)
        .into()
}
