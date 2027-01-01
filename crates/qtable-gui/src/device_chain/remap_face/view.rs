//! The Remap as drawn: the face, and left of it, while the device is open, the rail and the panel. Everything
//! stands at its place in the tables below. A row on the panel is level with its line on the face.
use super::readout::{self, Foot};
use super::{Action, box_name, msg, reference, remap_of, shown as in_force, unset};
use crate::app::App;
use crate::control::corner::Place;
use crate::control::help::Help as _;
use crate::control::measure::{self, fit_ellipsis_kept};
use crate::control::pick_field::{self, On, PickField};
use crate::control::rule::{Axis, Level, rule};
use crate::control::{self, Button, Dropdown, Number, SizeRole, Text, device_layout};
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::entry_menu;
use crate::device_chain::placed::Placed;
use crate::device_chain::surface_face;
use crate::drafts::{Control, ControlId, DraftKey, RemapBox, RemapField};
use crate::info::{EntryRef, Id, Subject};
use crate::inspector::message_line;
use crate::messages::{EditMessage, Message};
use crate::modulation_marks;
use crate::parameter_gesture;
use crate::style::detail;
use iced::alignment::{Horizontal, Vertical};
use iced::widget::{Space, column, container, row, scrollable, text};
use iced::{Color, Element, Rectangle, Size};
use qtable_engine::model::{
    ControlRef, Device, EntryKey, RemapDevice, RemapNumber, RemapOutside, RemapRow, RemapType,
    TrackId,
};

const fn at(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
    Rectangle {
        x,
        y,
        width,
        height,
    }
}

const INSET: f32 = detail::DEVICE_BODY_INSET;
const LABEL: f32 = detail::DEVICE_LABEL_ROW;
const FIELD: f32 = detail::CONTROL_HEIGHT;
const NUMBER: f32 = detail::DEVICE_NUMBER_WIDTH;
const HEIGHT: f32 = detail::DEVICE_BODY_HEIGHT;

// ---- the face
/// The device's width, closed.
pub(super) const FACE: f32 = 248.0;
const ACROSS: f32 = FACE - 2.0 * INSET;
const HEADING: Rectangle = at(INSET, INSET, ACROSS, device_layout::HEADING_HEIGHT);
/// Where the rows stand, on the face and the panel: six of them, and more scroll.
const TOP: f32 = 19.0;
const ROOM: f32 = 126.0;
const ROWS: Rectangle = at(INSET, TOP, ACROSS, ROOM);
const FOOT: Rectangle = at(
    INSET,
    HEIGHT - INSET - device_layout::FOOT_HEIGHT,
    ACROSS,
    device_layout::FOOT_HEIGHT,
);
/// The module of Send As's variable, left of the rest of the face, which it moves along.
const VARIABLE: Rectangle = at(INSET, TOP, 114.0, ROOM);
const VARIABLE_HEADING: Rectangle = at(INSET, INSET, 114.0, device_layout::HEADING_HEIGHT);
const ALONG: f32 = 122.0;
/// What a row of the face holds, from its left end.
const NAME: Rectangle = at(4.0, 0.0, 30.0, FIELD);
const CAME: Rectangle = at(34.0, 0.0, 38.0, FIELD);
const BAR: Rectangle = at(78.0, 0.0, 100.0, FIELD);
const LEFT: Rectangle = at(182.0, 0.0, 54.0, FIELD);
/// The rows that show at once. With more, the number a row leaves as keeps clear of the scroll bar.
const SHOWN: usize = 6;
const CLEAR: f32 = 6.0;

// ---- the rail and the panel
/// Their width, with the rule against the face.
pub(super) const EDITOR: f32 = 648.0;
const RULES: [f32; 2] = [126.0, 647.0];
const RAIL: f32 = 8.0;
const MESSAGES: Rectangle = at(RAIL, 6.0, 110.0, pick_field::HEIGHT);
const SEND_AS: [Rectangle; 2] = [at(RAIL, 66.0, 110.0, LABEL), at(RAIL, 82.0, 110.0, FIELD)];
const OUTSIDE: [Rectangle; 2] = [
    at(RAIL, 109.0, detail::DEVICE_CHOICE_WIDTH, LABEL),
    at(RAIL, 125.0, detail::DEVICE_CHOICE_WIDTH, FIELD),
];
const PANEL: Rectangle = at(131.0, TOP, 512.0, ROOM);
const ADD: Rectangle = at(131.0, 145.0, 64.0, FIELD);
/// What the variable may be, in line with the boxes above it.
const VALUES: [Rectangle; 2] = [
    at(301.0, 145.0, NUMBER, FIELD),
    at(358.0, 145.0, 182.0, FIELD),
];
/// Over the boxes of the panel's rows.
const LABELS: f32 = 3.0;
/// The boxes of a row of the panel, from the panel's left end.
const TITLE: Rectangle = at(4.0, 0.0, 40.0, FIELD);
/// Which argument a row takes, where nothing names it.
const ARGUMENT: Rectangle = at(4.0, 0.0, 30.0, FIELD);
const BOXES: [(RemapBox, Rectangle); 5] = [
    (RemapBox::InStart, at(48.0, 0.0, NUMBER, FIELD)),
    (RemapBox::InEnd, at(105.0, 0.0, NUMBER, FIELD)),
    (
        RemapBox::Moved(RemapNumber::OutStart),
        at(170.0, 0.0, NUMBER, FIELD),
    ),
    (
        RemapBox::Moved(RemapNumber::OutEnd),
        at(227.0, 0.0, NUMBER, FIELD),
    ),
    (
        RemapBox::Moved(RemapNumber::Curve),
        at(292.0, 0.0, NUMBER, FIELD),
    ),
];
const AS: Rectangle = at(353.0, 0.0, 56.0, FIELD);
const ADDRESS: Rectangle = at(417.0, 0.0, 92.0, FIELD);

pub(in crate::device_chain) fn width(device: &Device) -> f32 {
    let editor = if device.expanded { EDITOR } else { 0.0 };
    editor + FACE + along(device)
}

/// How far a variable's module moves the rest of the face along.
fn along(device: &Device) -> f32 {
    if device.path_variables().is_empty() {
        0.0
    } else {
        ALONG
    }
}

/// From the top of one row to the next: closer where there are more than five, so that six show.
pub(super) fn pitch(rows: usize) -> f32 {
    if rows >= SHOWN { 21.0 } else { 23.0 }
}

pub(in crate::device_chain) fn view<'a>(
    app: &'a App,
    device: &'a Device,
    location: View,
) -> Element<'a, Message> {
    let Some((track, remap)) = remap_of(app.project(), device.id) else {
        return Space::new().into();
    };
    let shown = Shown {
        app,
        device,
        remap,
        track,
        location,
        on: crate::device_chain::shown_on(app, device),
    };
    if device.expanded {
        row![shown.editor(), shown.face()].into()
    } else {
        shown.face()
    }
}

/// The device a face shows, and where.
#[derive(Clone, Copy)]
struct Shown<'a> {
    app: &'a App,
    device: &'a Device,
    remap: &'a RemapDevice,
    track: TrackId,
    location: View,
    on: bool,
}

#[derive(Clone, PartialEq)]
struct Choice<T>(T, &'static str);
impl<T> std::fmt::Display for Choice<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}

/// Words on one line in `place`.
fn words<'a>(
    words: impl text::IntoFragment<'a>,
    (place, side): (Rectangle, Horizontal),
    ink: Color,
    figures: bool,
) -> Element<'a, Message> {
    let words = text(words).size(detail::TEXT_SIZE).color(ink);
    let words = if figures {
        words.font(crate::style::VALUE_FONT)
    } else {
        words
    };
    container(words.wrapping(text::Wrapping::None))
        .width(place.width)
        .height(place.height)
        .align_x(side)
        .align_y(Vertical::Center)
        .clip(true)
        .into()
}

impl<'a> Shown<'a> {
    fn ink(&self) -> Color {
        device_layout::title_ink(self.app.theme, self.on)
    }

    /// The rows one under another in `place`, scrolling where they are more than fit. `row` draws one,
    /// `width` wide.
    fn rows(
        &self,
        name: &'static str,
        place: Rectangle,
        row: impl Fn(&'a RemapRow) -> Element<'a, Message>,
    ) -> Element<'a, Message> {
        let gap = pitch(self.remap.rows.len()) - FIELD;
        let lines = column(self.remap.rows.iter().map(row)).spacing(gap);
        let id = iced::widget::Id::from(format!("remap-{name}-{}", self.device.id.0));
        crate::control::viewport::scrolled(self.app.theme.pixels, lines, |shown| {
            scrollable(shown)
                .id(id)
                .direction(scrollable::Direction::Vertical(detail::scrollbar()))
                .width(place.width)
                .height(place.height)
        })
    }

    /// `line`, whose right click offers to delete the row.
    fn with_menu(&self, row: &RemapRow, line: Placed<'a>) -> Element<'a, Message> {
        let menu = msg(Action::Menu(self.device.id, row.argument));
        entry_menu::on(self.app, line.into(), menu)
    }

    // ---- the face

    fn face(self) -> Element<'a, Message> {
        let theme = self.app.theme;
        let along = along(self.device);
        let moved = |place: Rectangle| Rectangle {
            x: place.x + along,
            ..place
        };
        let mut face = Placed::new(Size::new(FACE + along, HEIGHT));
        let (track, size) = (self.track, VARIABLE.size());
        let variable =
            surface_face::remap_variable(self.app, self.device, track, self.location, size);
        if let Some(variable) = variable {
            let heading = device_layout::heading(theme, "VARIABLE", VARIABLE.width);
            face.push(VARIABLE_HEADING, heading);
            face.push(VARIABLE, variable);
        }
        let pick = match self.remap.messages.as_str() {
            "" => "Everything",
            path => path,
        };
        let heading = device_layout::heading(theme, pick, ACROSS);
        face.push(moved(HEADING), heading);
        let none = self.remap.rows.is_empty();
        if none {
            let hint = if !unset(self.remap) {
                "Its numbers pass as they came"
            } else if self.device.expanded {
                "Choose its Messages, or add a Number"
            } else {
                "Open it to choose its Messages"
            };
            let place = (ROWS, Horizontal::Center);
            face.push(moved(ROWS), words(hint, place, theme.label_ink, false));
        } else {
            face.push(moved(ROWS), self.rows("face", ROWS, |row| self.line(row)));
        }
        face.push(moved(FOOT), self.foot());
        face.into()
    }

    /// One number: what it is called, as it came, where that stands, and as it left.
    fn line(&self, row: &'a RemapRow) -> Element<'a, Message> {
        let theme = self.app.theme;
        let last = self.app.device_chain.remap.last(self.device.id);
        let argument = usize::from(row.argument) - 1;
        let came = last.and_then(|last| last.came.args.get(argument));
        let left = last.and_then(|last| last.left.args.get(argument));
        let mut line = Placed::new(Size::new(ACROSS, FIELD));
        line.push(NAME, self.name(row, NAME));
        let figures = |place: Rectangle, text: String| {
            words(text, (place, Horizontal::Right), self.ink(), true)
        };
        line.push(CAME, figures(CAME, readout::number(came, row.input)));
        line.push(BAR, readout::bar(theme, readout::place(row, came), self.on));
        let clear = if self.remap.rows.len() > SHOWN {
            CLEAR
        } else {
            0.0
        };
        let place = Rectangle {
            width: LEFT.width - clear,
            ..LEFT
        };
        line.push(place, figures(place, readout::number(left, row.out_span())));
        self.with_menu(row, line).info(Id::RemapRow, Message::Info)
    }

    /// What the row is called, cut to its place; its argument where nothing names it.
    fn name(&self, row: &'a RemapRow, place: Rectangle) -> Element<'a, Message> {
        let name = match row.name.as_str() {
            "" => row.argument.to_string(),
            name => {
                let face = measure::Face::canvas(detail::TEXT_SIZE as f32);
                fit_ellipsis_kept(name, place.width, face)
            }
        };
        words(name, (place, Horizontal::Left), self.ink(), false)
    }

    fn foot(&self) -> Element<'a, Message> {
        let app = self.app;
        let last = app.device_chain.remap.last(self.device.id);
        let line: Element<'a, Message> =
            match readout::foot(app, self.device, self.remap, self.track, last) {
                Foot::Sends(line, boxed) => {
                    let owner = ControlOwner::Device(self.device.id);
                    let id = ControlId::action(self.location, "remap-message", owner);
                    let controls = app.controls();
                    message_line::boxed_readout(&controls, (id, Id::RemapMessage), &line, boxed)
                }
                Foot::Says(says) => {
                    let place = at(0.0, 0.0, ACROSS - 6.0, FOOT.height);
                    let says = words(says, (place, Horizontal::Left), app.theme.label_ink, false);
                    container(says)
                        .padding(iced::Padding::ZERO.left(6.0))
                        .info(Id::RemapMessage, Message::Info)
                }
            };
        device_layout::foot(app.theme, line)
    }

    // ---- the rail and the panel

    fn editor(self) -> Element<'a, Message> {
        let app = self.app;
        let mut editor = Placed::new(Size::new(EDITOR, HEIGHT));
        editor.push(MESSAGES, self.messages());
        let label = |label: &'static str, place: Rectangle| {
            words(
                label,
                (place, Horizontal::Left),
                app.theme.control_foreground,
                false,
            )
        };
        editor.push(SEND_AS[0], label("Send As", SEND_AS[0]));
        let send_as = (RemapField::SendAs, Id::RemapSendAs);
        editor.push(
            SEND_AS[1],
            self.text(send_as, &self.remap.send_as, "As it came"),
        );
        editor.push(OUTSIDE[0], label("Outside", OUTSIDE[0]));
        editor.push(OUTSIDE[1], self.outside());
        let over = |place: Rectangle| at(PANEL.x + place.x, LABELS, place.width, LABEL);
        for (field, place) in BOXES {
            editor.push(over(place), label(box_name(field), over(place)));
        }
        editor.push(over(AS), label("As", over(AS)));
        editor.push(over(ADDRESS), label("Address", over(ADDRESS)));
        editor.push(PANEL, self.rows("panel", PANEL, |row| self.row(row)));
        editor.push(ADD, self.add());
        if let Some(variable) = &self.remap.variable {
            editor.push(VALUES[0], label("Values", VALUES[0]));
            let values = (RemapField::Values, Id::RemapVariableValues);
            editor.push(
                VALUES[1],
                self.text(values, &variable.values.text(), "0..3"),
            );
        }
        for x in RULES {
            let rule = rule(&app.theme, Axis::Vertical, Level::Deep);
            editor.push(at(x, 0.0, 1.0, HEIGHT), rule);
        }
        editor.into()
    }

    fn messages(&self) -> Element<'a, Message> {
        let app = self.app;
        let device = self.device.id;
        let key = DraftKey::Remap(device, RemapField::Messages);
        let path = app.drafts.values.get(&key);
        let path = path.unwrap_or(&self.remap.messages);
        let state = &app.device_chain.remap;
        app.controls().pick_field(
            ControlId::field(self.location, key),
            Id::RemapMessages,
            PickField {
                path,
                invalid: app.drafts.errors.contains_key(&key),
                enabled: true,
                passing: state.offered(device),
                picked: state.picked(device, path),
                width: MESSAGES.width,
            },
            On {
                typed: move |text| msg(Action::Draft(key, text)),
                chosen: move |address| msg(Action::Choose(device, address)),
                submit: msg(Action::Submit(key)),
                focus: Message::Edit(EditMessage::FocusField(key)),
            },
        )
    }

    /// A text field that holds `stored` until something is typed.
    fn text(
        &self,
        (field, help): (RemapField, Id),
        stored: &str,
        placeholder: &str,
    ) -> Element<'a, Message> {
        let app = self.app;
        let key = DraftKey::Remap(self.device.id, field);
        let face = Text {
            placeholder: placeholder.to_owned().into(),
        };
        let text = Control::new(ControlId::field(self.location, key), help, face)
            .role(SizeRole::Fill)
            .inactive(!self.on)
            .invalid(app.drafts.errors.contains_key(&key));
        let shown = app.drafts.values.get(&key).map_or(stored, String::as_str);
        let typed = move |text| msg(Action::Draft(key, text));
        app.controls()
            .text(text, shown, typed, msg(Action::Submit(key)))
    }

    fn outside(&self) -> Element<'a, Message> {
        let device = self.device.id;
        let owner = ControlOwner::Device(device);
        let id = ControlId::action(self.location, "remap-outside", owner);
        let choices = RemapOutside::ALL.map(|outside| Choice(outside, outside.label()));
        let chosen = Choice(self.remap.outside, self.remap.outside.label());
        self.app.controls().dropdown(
            Control::new(id, Id::RemapOutside, Dropdown)
                .role(SizeRole::Fill)
                .inactive(!self.on),
            choices.to_vec(),
            Some(chosen),
            move |outside| msg(Action::Outside(device, outside.0)),
        )
    }

    fn add(&self) -> Element<'a, Message> {
        let device = self.device.id;
        let owner = ControlOwner::Device(device);
        let id = ControlId::action(self.location, "remap-add", owner);
        let face = Button {
            face: control::Face::Text("+ Number".into()),
            latched: false,
        };
        let add = Control::new(id, Id::RemapAdd, face)
            .role(SizeRole::Fill)
            .enabled(self.remap.next_argument().is_some());
        self.app.controls().button(add, msg(Action::Add(device)))
    }

    /// One row of the panel.
    fn row(&self, row: &'a RemapRow) -> Element<'a, Message> {
        let mut line = Placed::new(Size::new(PANEL.width, FIELD));
        if row.name.is_empty() {
            line.push(ARGUMENT, self.number(row, RemapBox::Argument));
        } else {
            let name = self.name(row, TITLE).info(Id::RemapName, Message::Info);
            line.push(TITLE, name);
        }
        for (field, place) in BOXES {
            line.push(place, self.number(row, field));
        }
        line.push(AS, self.as_type(row));
        let address = (RemapField::Address(row.argument), Id::RemapAddress);
        line.push(ADDRESS, self.text(address, &row.address, ""));
        self.with_menu(row, line)
    }

    fn as_type(&self, row: &'a RemapRow) -> Element<'a, Message> {
        let (device, argument) = (self.device.id, row.argument);
        let key = DraftKey::Remap(device, RemapField::Number(argument, RemapBox::Argument));
        let id = ControlId::field_action(self.location, key, "as");
        let choices = RemapType::ALL.map(|as_type| Choice(as_type, as_type.label()));
        let chosen = Choice(row.as_type, row.as_type.label());
        self.app.controls().dropdown(
            Control::new(id, Id::RemapAs, Dropdown)
                .role(SizeRole::Fill)
                .inactive(!self.on),
            choices.to_vec(),
            Some(chosen),
            move |as_type| msg(Action::As(device, argument, as_type.0)),
        )
    }

    /// A number box of a row. One that a lane may move has its marks, its mapping and its menu.
    fn number(&self, row: &'a RemapRow, field: RemapBox) -> Element<'a, Message> {
        let app = self.app;
        let (device, argument) = (self.device.id, row.argument);
        let key = DraftKey::Remap(device, RemapField::Number(argument, field));
        // In Start and In End take any number, by a hundredth of the way between them, or of 1.
        let of_the_source = |value: f64| {
            let span = (row.input[1] - row.input[0]).abs();
            let step = if span > 0.0 { span / 100.0 } else { 0.01 };
            let most = RemapRow::MAX_BOUND;
            let nudge = control::Nudge::continuous(-most, most, step);
            (readout::stored(value, RemapType::Same), nudge)
        };
        let (help, (value, nudge)) = match field {
            RemapBox::Argument => {
                let nudge = control::Nudge::integer(1.0, f64::from(u8::MAX));
                (Id::RemapArgument, (argument.to_string(), nudge))
            }
            RemapBox::InStart => (Id::RemapInStart, of_the_source(row.input[0])),
            RemapBox::InEnd => (Id::RemapInEnd, of_the_source(row.input[1])),
            RemapBox::Moved(number) => {
                let value = in_force(app, self.track, device, row, number);
                let (help, as_type) = match number {
                    RemapNumber::OutStart => (Id::RemapOutStart, row.as_type),
                    RemapNumber::OutEnd => (Id::RemapOutEnd, row.as_type),
                    RemapNumber::Curve => (Id::RemapCurve, RemapType::Same),
                };
                let nudge = control::Nudge::from_spec(&row.spec(number));
                (help, (readout::moving(value, as_type), nudge))
            }
        };
        let id = ControlId::field(self.location, key);
        let typed = app.drafts.values.get(&key).cloned();
        // An open row's range is grey, as what changes nothing is, until one of its numbers is typed.
        let open = field != RemapBox::Argument && super::is_open(app.project(), device, row);
        let mut face = Number::new("");
        face.dim = open && typed.is_none();
        if let RemapBox::Moved(moving) = field {
            let hand = in_force(app, self.track, device, row, moving);
            let target = reference(self.track, device, row, moving);
            face.moved = modulation_marks::moves(app, Some(&target), &row.spec(moving), hand);
        }
        let number = Control::new(id, help, face)
            .nudge(nudge)
            .role(SizeRole::Fill)
            .inactive(!self.on)
            .invalid(app.drafts.errors.contains_key(&key));
        let place = Place {
            typing: typed.is_some(),
            ..Default::default()
        };
        let value = typed.unwrap_or(value);
        let type_in = move |text| msg(Action::Draft(key, text));
        let land = msg(Action::Submit(key));
        let RemapBox::Moved(moving) = field else {
            return app.controls().number(number, &value, type_in, land, None);
        };
        let field = reference(self.track, device, row, moving);
        let entry = EntryKey(field.parameter.key.0.clone());
        let entry = EntryRef::surface(true, self.track, device, &entry);
        let subject = Subject::SurfaceField(entry, field.field.clone());
        let number = number.drives_when(Some(ControlRef::Argument(field)));
        let reset = msg(Action::Reset(device, argument, moving));
        let number =
            app.controls()
                .about(&subject)
                .number(number, &value, type_in, land, Some(reset));
        parameter_gesture::menu_at(app, place, number, &subject)
    }
}
