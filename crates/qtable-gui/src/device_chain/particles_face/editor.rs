//! The open device's editor, left of the face (decided 2026-12-23): what the generator reads once, when it is built.
//!
//! The rail holds the room (its bounds and the units they count), the seed and the id offset. The panel
//! says how the messages go (Form, Rate, Keep-alive, and how many that makes), then shows all three as they are written
//! (`messages`), and under them what can be changed about the part clicked there: an address, one argument, or
//! a sentence for a message's name. Everything stands at its place in the table below: four rows, 41 px apart,
//! shared by rail and panel.
//!
//! The Type picks the Surface's four argument types, and a constant's text is read the way a Surface's argument
//! default is (`surface_face::argument`), so both refuse the same things.
use super::change::{Change, Source};
use super::layout;
use super::messages::{self, Part};
use super::view::Shown;
use super::{Action, foot, msg};
use crate::app::App;
use crate::control::path_field::Prefix;
use crate::control::rule::{Axis, Level, rule};
use crate::control::{self, Button, Dropdown, Face, Number, PathField, SizeRole, Text, Toggle};
use crate::control_focus::ControlOwner;
use crate::device_chain::placed::Placed;
use crate::drafts::{Control, ControlId, DraftKey, ParticlesField};
use crate::info::{Id, Subject};
use crate::messages::{EditMessage, Message};
use crate::style::detail;
use iced::alignment::{Horizontal, Vertical};
use iced::widget::{container, text};
use iced::{Element, Length, Rectangle, Size};
use qtable_engine::model::{
    DeviceId, FieldType, MessageTemplate, OscAddress, OscArgument, ParticleForm, ParticleOutput,
    PathLevel, TemplateArgument,
};

pub(super) const fn at(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
    Rectangle {
        x,
        y,
        width,
        height,
    }
}

/// The editor's width, the rule against the face included.
pub(super) const WIDTH: f32 = 647.0;
/// The rule between the rail and the panel, and the one between the panel and the face.
const RULES: [f32; 2] = [125.0, 646.0];

const LABEL: f32 = detail::DEVICE_LABEL_ROW;
const FIELD: f32 = detail::CONTROL_HEIGHT;
/// The tops of the four rows. A row is a label and, 2 px under it, a field; the last field lies on the
/// face's foot line.
const ROWS: [f32; 4] = [6.0, 47.0, 88.0, 129.0];

/// A label over its field, `row` down.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    pub(super) x: f32,
    pub(super) row: usize,
    pub(super) width: f32,
}

impl Place {
    pub(super) const fn label(self) -> Rectangle {
        at(self.x, ROWS[self.row], self.width, LABEL)
    }

    pub(super) const fn field(self) -> Rectangle {
        let y = ROWS[self.row] + LABEL + detail::LABEL_GAP;
        at(self.x, y, self.width, FIELD)
    }
}

const fn place(x: f32, row: usize, width: f32) -> Place {
    Place { x, row, width }
}

/// The two columns of the rail, and its width inside.
const RAIL: [f32; 2] = [8.0, 65.0];
const HALF: f32 = detail::DEVICE_NUMBER_WIDTH;

/// The rail's fields, in the order Tab takes them.
pub(super) const SETTINGS: [(ParticlesField, &str, Place); 7] = [
    (ParticlesField::XMin, "X Min", place(RAIL[0], 0, HALF)),
    (ParticlesField::XMax, "X Max", place(RAIL[1], 0, HALF)),
    (ParticlesField::YMin, "Y Min", place(RAIL[0], 1, HALF)),
    (ParticlesField::YMax, "Y Max", place(RAIL[1], 1, HALF)),
    (ParticlesField::Units, "Units", place(RAIL[0], 2, 110.0)),
    (ParticlesField::Seed, "Seed", place(RAIL[0], 3, HALF)),
    (
        ParticlesField::IdOffset,
        "Id Offset",
        place(RAIL[1], 3, HALF),
    ),
];

const FORM: Place = place(134.0, 0, 86.0);
/// The panel's right edge.
const RIGHT: f32 = 638.0;
/// How many messages it makes, right-aligned.
pub(super) const CAPTION: Rectangle = at(RIGHT - 278.0, 22.0, 278.0, FIELD);

const SOURCE: Place = place(134.0, 3, 110.0);
const TYPE: Place = place(248.0, 3, detail::DEVICE_CHOICE_WIDTH);
const VALUE: Place = place(324.0, 3, 110.0);
/// A Bool constant's key.
const BOOL: Place = place(324.0, 3, HALF);
/// `Argument 2 of 5`, over the keys that act on it.
pub(super) const WHICH: Rectangle = at(RIGHT - 160.0, 129.0, 160.0, LABEL);
const PATH: Place = place(134.0, 3, 300.0);
const ABSOLUTE: Rectangle = at(438.0, 145.0, 64.0, FIELD);
const ADD_WIDTH: f32 = 48.0;
/// + Arg alone at the right end, and before Remove.
const ADD: Rectangle = at(RIGHT - ADD_WIDTH, 145.0, ADD_WIDTH, FIELD);
const ADD_FIRST: Rectangle = at(526.0, 145.0, ADD_WIDTH, FIELD);
const REMOVE: Rectangle = at(578.0, 145.0, 60.0, FIELD);

#[derive(Clone, PartialEq)]
struct Pick<T>(T, String);
impl<T> std::fmt::Display for Pick<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

pub(super) fn view<'a>(shown: Shown<'a>) -> Element<'a, Message> {
    let app = shown.app;
    let mut editor = Placed::new(Size::new(WIDTH, detail::DEVICE_BODY_HEIGHT));
    for (field, label, place) in SETTINGS {
        editor.push(
            place.label(),
            shown.words(label, place.label(), Horizontal::Left),
        );
        editor.push(place.field(), setting(shown, field));
    }
    editor.push(
        FORM.label(),
        shown.words("Form", FORM.label(), Horizontal::Left),
    );
    editor.push(FORM.field(), form(shown));
    for part in layout::OUTPUT {
        if let Some((place, side)) = part.label {
            editor.push(place, shown.words(part.name, place, side));
        }
        let control = shown.control(part.parameter, part.name, part.place.size());
        editor.push(part.place, control);
    }
    let caption = text(foot::messages_a_second(shown))
        .size(detail::TEXT_SIZE)
        .color(app.theme.path_parent)
        .wrapping(text::Wrapping::None);
    let caption = container(caption)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(iced::Padding::ZERO.bottom(messages::RAISE))
        .align_x(Horizontal::Right)
        .align_y(Vertical::Center);
    editor.push(CAPTION, caption);
    editor.push(messages::DISPLAY, messages::view(shown));
    push_chosen(&mut editor, shown);
    for x in RULES {
        let rule = rule(&app.theme, Axis::Vertical, Level::Deep);
        editor.push(at(x, 0.0, 1.0, detail::DEVICE_BODY_HEIGHT), rule);
    }
    editor.into()
}

/// What can be changed about the part clicked on the display, in the panel's last row.
fn push_chosen<'a>(editor: &mut Placed<'a>, shown: Shown<'a>) {
    let settings = &shown.particles.settings;
    let chosen = messages::chosen(shown.app, shown.device.id);
    let template = chosen.map(|(output, part)| (output, part, settings.template(output)));
    let Some((output, part, Some(template))) = template else {
        let output = chosen.map(|(output, _)| output);
        push_sentence(editor, shown, sentence(output, false), false);
        return;
    };
    match part {
        Part::Name => {
            push_sentence(editor, shown, sentence(Some(output), true), true);
            editor.push(ADD, add(shown, output));
        }
        Part::Address => {
            let label = format!("{} Path", output.name());
            editor.push(
                PATH.label(),
                shown.words(label, PATH.label(), Horizontal::Left),
            );
            editor.push(PATH.field(), path(shown, output, template));
            editor.push(ABSOLUTE, absolute(shown, output, template));
            editor.push(ADD, add(shown, output));
        }
        Part::Argument(index) => {
            if let Some(argument) = template.arguments.get(index) {
                push_argument(editor, shown, output, index, argument);
                let which = format!("Argument {} of {}", index + 1, template.arguments.len());
                editor.push(WHICH, shown.words(which, WHICH, Horizontal::Right));
            }
            editor.push(ADD_FIRST, add(shown, output));
            editor.push(REMOVE, remove(shown, output, index));
        }
    }
}

/// What stands in the last row while a message's name is chosen, or nothing.
pub(super) fn sentence(output: Option<ParticleOutput>, on: bool) -> &'static str {
    match (output, on) {
        (None, _) => "Click a message, its address or one of its arguments to change it.",
        (Some(ParticleOutput::Update), _) => "Update is always on: every point, at the Rate.",
        (Some(_), true) => "Its On key, at the head of its line, switches it off.",
        (Some(ParticleOutput::Start), false) => {
            "Start is off. Its Off key switches it on: a message each time a point appears."
        }
        (Some(ParticleOutput::End), false) => {
            "End is off. Its Off key switches it on: a message each time a point leaves."
        }
    }
}

/// Where a sentence stands: to the panel's edge, or beside + Arg.
pub(super) fn sentence_place(beside: bool) -> Rectangle {
    let width = if beside { 440.0 } else { RIGHT - 134.0 };
    at(134.0, 145.0, width, FIELD)
}

fn push_sentence<'a>(
    editor: &mut Placed<'a>,
    shown: Shown<'a>,
    sentence: &'static str,
    beside: bool,
) {
    let place = sentence_place(beside);
    editor.push(place, shown.words(sentence, place, Horizontal::Left));
}

/// Arrows on a bound stop one step short of the other end of its axis (a hundredth of the
/// span), so they never make a pair the model refuses.
fn bound_nudge(shown: Shown<'_>, field: ParticlesField) -> control::Nudge {
    let b = &shown.particles.settings.bounds;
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

/// What a field shows: its draft while it is typed in, else what is stored.
fn draft(app: &App, key: DraftKey, stored: String) -> String {
    app.drafts.values.get(&key).cloned().unwrap_or(stored)
}

/// A field of the rail: a number, or the units' text.
fn setting<'a>(shown: Shown<'a>, field: ParticlesField) -> Element<'a, Message> {
    let app = shown.app;
    let settings = &shown.particles.settings;
    let bounds = &settings.bounds;
    let key = DraftKey::Particles(shown.device.id, field);
    let id = ControlId::field(shown.location, key);
    let invalid = app.drafts.errors.contains_key(&key);
    let inactive = !shown.device.active;
    let type_in = move |s| msg(Action::Draft(key, s));
    let land = msg(Action::Submit(key));
    let bound = |value: f64| {
        let text = qtable_engine::model::format_float(value, None);
        (text, Id::ParticlesBounds, bound_nudge(shown, field))
    };
    let whole = || control::Nudge::integer(0.0, i32::MAX as f64);
    let (stored, help, nudge) = match field {
        ParticlesField::XMin => bound(bounds.x_min),
        ParticlesField::XMax => bound(bounds.x_max),
        ParticlesField::YMin => bound(bounds.y_min),
        ParticlesField::YMax => bound(bounds.y_max),
        ParticlesField::Seed => (settings.seed.to_string(), Id::ParticlesSeed, whole()),
        ParticlesField::IdOffset => {
            let offset = settings.id_offset.to_string();
            (offset, Id::ParticlesIdOffset, whole())
        }
        _ => {
            let placeholder = Text {
                placeholder: "".into(),
            };
            let text = Control::new(id, Id::ParticlesUnits, placeholder)
                .role(SizeRole::Fill)
                .inactive(inactive)
                .invalid(invalid);
            let units = draft(app, key, settings.units.clone());
            return app.controls().text(text, &units, type_in, land);
        }
    };
    let number = Control::new(id, help, Number::new(""))
        .nudge(nudge)
        .role(SizeRole::Fill)
        .inactive(inactive)
        .invalid(invalid);
    let value = draft(app, key, stored);
    app.controls().number(number, &value, type_in, land, None)
}

fn form<'a>(shown: Shown<'a>) -> Element<'a, Message> {
    let id = shown.device.id;
    let forms = ParticleForm::ALL.map(|form| Pick(form, form.label().to_owned()));
    let selected = (forms.iter()).find(|form| form.0 == shown.particles.settings.form);
    let selected = selected.cloned();
    shown.app.controls().dropdown(
        Control::new(
            ControlId::action(shown.location, "particles-form", ControlOwner::Device(id)),
            Id::ParticlesForm,
            Dropdown,
        )
        .role(SizeRole::Fill)
        .inactive(!shown.device.active),
        forms.to_vec(),
        selected,
        move |form| msg(Action::Change(id, Change::Form(form.0))),
    )
}

/// A key of the last row, filling its place.
fn button<'a>(
    shown: Shown<'a>,
    id: ControlId,
    help: Id,
    label: &'static str,
    change: Change,
) -> Element<'a, Message> {
    let face = Button {
        face: Face::Text(label.into()),
        latched: false,
    };
    let button = Control::new(id, help, face).role(SizeRole::Fill);
    let press = msg(Action::Change(shown.device.id, change));
    shown.app.controls().button(button, press)
}

fn add<'a>(shown: Shown<'a>, output: ParticleOutput) -> Element<'a, Message> {
    let owner = ControlOwner::Device(shown.device.id);
    let id = ControlId::action(shown.location, "particles-add-argument", owner);
    let change = Change::Add(output);
    button(shown, id, Id::ParticlesArgumentAdd, "+ Arg", change)
}

/// The key an argument's controls go by.
fn argument_key(device: DeviceId, output: ParticleOutput, index: usize) -> DraftKey {
    DraftKey::Particles(device, ParticlesField::Constant(output, index))
}

fn remove<'a>(shown: Shown<'a>, output: ParticleOutput, index: usize) -> Element<'a, Message> {
    let key = argument_key(shown.device.id, output, index);
    let id = ControlId::field_action(shown.location, key, "remove");
    let change = Change::Remove(output, index);
    button(shown, id, Id::ParticlesArgumentRemove, "Remove", change)
}

fn address_key(device: DeviceId, output: ParticleOutput) -> DraftKey {
    DraftKey::Particles(device, ParticlesField::Address(output))
}

/// The address, after the dim part the track gives it.
fn path<'a>(
    shown: Shown<'a>,
    output: ParticleOutput,
    template: &MessageTemplate,
) -> Element<'a, Message> {
    let app = shown.app;
    let key = address_key(shown.device.id, output);
    let (absolute, stored) = match &template.address {
        OscAddress::Absolute(text) => (true, text),
        OscAddress::Relative(text) => (false, text),
    };
    let kind = PathField {
        placeholder: "/path",
        prefix: Prefix::of(app.project(), shown.track, PathLevel::Under, absolute),
        absolute: None,
        subject: Subject::Path(shown.track),
        end_when_idle: false,
        flash: None,
    };
    let field = Control::new(
        ControlId::field(shown.location, key),
        Id::ParticlesAddress,
        kind,
    )
    .role(SizeRole::Fill)
    .inactive(!shown.device.active)
    .invalid(app.drafts.errors.contains_key(&key));
    app.controls().path(
        field,
        &draft(app, key, stored.clone()),
        move |s| msg(Action::Draft(key, s)),
        msg(Action::Submit(key)),
        Message::Edit(EditMessage::FocusField(key)),
        None,
    )
}

fn absolute<'a>(
    shown: Shown<'a>,
    output: ParticleOutput,
    template: &MessageTemplate,
) -> Element<'a, Message> {
    let key = address_key(shown.device.id, output);
    let toggle = Toggle {
        label: "Absolute".into(),
    };
    let id = ControlId::field_action(shown.location, key, "absolute");
    let toggle = Control::new(id, Id::ParticlesAbsolute, toggle)
        .role(SizeRole::Fill)
        .inactive(!shown.device.active)
        .lit(matches!(template.address, OscAddress::Absolute(_)));
    let change = Change::ToggleAbsolute(output);
    let press = msg(Action::Change(shown.device.id, change));
    shown.app.controls().toggle(toggle, press)
}

/// An argument's Source and Type, and a constant's Value.
fn push_argument<'a>(
    editor: &mut Placed<'a>,
    shown: Shown<'a>,
    output: ParticleOutput,
    index: usize,
    argument: &TemplateArgument,
) {
    let app = shown.app;
    let id = shown.device.id;
    let inactive = !shown.device.active;
    let key = argument_key(id, output, index);
    let owned = |name: &'static str| ControlId::field_action(shown.location, key, name);
    let dropdown = |name, help, role| {
        Control::new(owned(name), help, Dropdown)
            .role(role)
            .inactive(inactive)
    };
    let label = |place: Place, name| shown.words(name, place.label(), Horizontal::Left);

    let sources: Vec<Pick<Source>> = (Source::all().into_iter())
        .map(|source| Pick(source, source.label().to_owned()))
        .collect();
    let current = Source::of(argument);
    let current = sources.iter().find(|source| source.0 == current).cloned();
    let source = app.controls().dropdown(
        dropdown("source", Id::ParticlesArgumentSource, SizeRole::Fill),
        sources,
        current,
        move |source| msg(Action::Change(id, Change::Source(output, index, source.0))),
    );
    editor.push(SOURCE.label(), label(SOURCE, "Source"));
    editor.push(SOURCE.field(), source);

    let mut types = vec![
        FieldType::Float,
        FieldType::Int,
        FieldType::Bool,
        FieldType::String,
    ];
    // A point's number is no colour.
    if matches!(argument, TemplateArgument::Constant(_)) {
        types.push(FieldType::Colour);
    }
    let types: Vec<_> = (types.into_iter())
        .map(|kind| Pick(kind, format!("{kind:?}")))
        .collect();
    let current = argument.value_type();
    let current = types.iter().find(|kind| kind.0 == current).cloned();
    let kind = app.controls().dropdown(
        dropdown("type", Id::ParticlesArgumentType, SizeRole::DeviceChoice),
        types,
        current,
        move |kind| msg(Action::Change(id, Change::Type(output, index, kind.0))),
    );
    editor.push(TYPE.label(), label(TYPE, "Type"));
    editor.push(TYPE.field(), kind);

    let TemplateArgument::Constant(constant) = argument else {
        return;
    };
    editor.push(VALUE.label(), label(VALUE, "Value"));
    if let OscArgument::Bool(on) = *constant {
        let toggle = Toggle {
            label: on.to_string(),
        };
        let toggle = Control::new(owned("value"), Id::ParticlesArgumentValue, toggle)
            .role(SizeRole::Fill)
            .inactive(inactive)
            .lit(on);
        let press = msg(Action::Change(id, Change::Bool(output, index, !on)));
        editor.push(BOOL.field(), app.controls().toggle(toggle, press));
        return;
    }
    let placeholder = Text {
        placeholder: "".into(),
    };
    let field = ControlId::field(shown.location, key);
    let value = Control::new(field, Id::ParticlesArgumentValue, placeholder)
        .role(SizeRole::Fill)
        .inactive(inactive)
        .invalid(app.drafts.errors.contains_key(&key));
    let value = app.controls().text(
        value,
        &draft(app, key, control::argument_text(constant)),
        move |s| msg(Action::Draft(key, s)),
        msg(Action::Submit(key)),
    );
    editor.push(VALUE.field(), value);
}

/// Every place the last row uses, for a test that nothing on it overlaps: a constant argument's, an
/// address's and a name's.
#[cfg(test)]
pub(super) const LAST_ROWS: [&[Rectangle]; 3] = [
    &[
        SOURCE.field(),
        TYPE.field(),
        VALUE.field(),
        ADD_FIRST,
        REMOVE,
    ],
    &[PATH.field(), ABSOLUTE, ADD],
    &[at(134.0, 145.0, 440.0, FIELD), ADD],
];

/// The places of the panel's first row.
#[cfg(test)]
pub(super) const FIRST_ROW: [Rectangle; 4] = [
    FORM.field(),
    layout::OUTPUT[0].place,
    layout::OUTPUT[1].place,
    CAPTION,
];
