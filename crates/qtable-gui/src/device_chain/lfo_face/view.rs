//! The LFO as drawn, everything at its place in `layout`; and the settings of one row, for the Mod tab to lay out.
use super::layout::{self, FACE, HEIGHT, PITCH};
use super::{Action, display, lfo_of, msg, own, parameter, rate, readout, shown as in_force};
use crate::app::App;
use crate::control::help::Help as _;
use crate::control::measure::{Face, fit_ellipsis_kept};
use crate::control::picker::Extra;
use crate::control::toggle_key::ToggleSwitch;
use crate::control::{Dropdown, Nudge, Number, SizeRole, Toggle, device_layout};
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::entry_menu;
use crate::device_chain::placed::Placed;
use crate::drafts::{Control, ControlId, DraftKey, LfoField};
use crate::info::{EntryRef, Id, Subject};
use crate::messages::Message;
use crate::modulation_marks;
use crate::modulation_names;
use crate::parameter_gesture;
use crate::style::detail;
use iced::alignment::{Horizontal, Vertical};
use iced::widget::{Space, column, container, mouse_area, scrollable, text};
use iced::{Color, Element, Rectangle, Size, mouse};
use qtable_engine::model::{
    ControlRef, DEVICE_ON_FIELD, Device, DeviceId, EntryKey, FieldKey, FieldRef, LfoDevice,
    LfoParameter, LfoRate, LfoSync, LfoWave, ModulationRow, Polarity, TrackId,
};

pub(in crate::device_chain) fn view<'a>(
    app: &'a App,
    device: &'a Device,
    location: View,
) -> Element<'a, Message> {
    let Some((track, lfo)) = lfo_of(app.project(), device.id) else {
        return Space::new().into();
    };
    let shown = Shown {
        app,
        device,
        lfo,
        track,
        location,
        on: crate::device_chain::shown_on(app, device),
        msg,
    };
    shown.face()
}

/// The device a face shows, and where.
#[derive(Clone, Copy)]
struct Shown<'a> {
    app: &'a App,
    device: &'a Device,
    lfo: &'a LfoDevice,
    track: TrackId,
    location: View,
    on: bool,
    /// How what a control does to the set is sent: from a place that isn't the device, without selecting it.
    msg: fn(Action) -> Message,
}

/// The settings of one row, for a place that isn't the device's own face to lay out.
pub(crate) struct Settings<'a> {
    shown: Shown<'a>,
    row: &'a ModulationRow,
}

impl<'a> Settings<'a> {
    /// Of the row `id` of `device`, in `location`; `msg` sends what its controls do. None once it has gone.
    pub(crate) fn of(
        app: &'a App,
        (device, id): (DeviceId, u32),
        location: View,
        msg: fn(Action) -> Message,
    ) -> Option<Self> {
        let (track, device) = app.project().device(device)?;
        let (_, lfo) = lfo_of(app.project(), device.id)?;
        let shown = Shown {
            app,
            device,
            lfo,
            track: track.id,
            location,
            on: crate::device_chain::shown_on(app, device),
            msg,
        };
        let row = lfo.row(id)?;
        Some(Self { shown, row })
    }

    pub(crate) fn depth(&self) -> Element<'a, Message> {
        self.shown.depth(self.row)
    }

    pub(crate) fn curve(&self) -> Element<'a, Message> {
        self.shown.curve(self.row)
    }

    pub(crate) fn polarity(&self) -> Element<'a, Message> {
        self.shown.polarity(self.row)
    }

    pub(crate) fn on(&self) -> Element<'a, Message> {
        self.shown.row_on(self.row)
    }
}

#[derive(Clone, PartialEq)]
struct Choice<T>(T, &'static str);
impl<T> std::fmt::Display for Choice<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}

/// Words on one line in `place`, cut short with a mark where they are longer.
fn words<'a>(words: &str, place: Rectangle, ink: Color) -> Element<'a, Message> {
    let face = Face::canvas(detail::TEXT_SIZE as f32);
    let words = text(fit_ellipsis_kept(words, place.width, face));
    let words = words.size(detail::TEXT_SIZE).color(ink);
    container(words.wrapping(text::Wrapping::None))
        .width(place.width)
        .height(place.height)
        .align_x(Horizontal::Left)
        .align_y(Vertical::Center)
        .clip(true)
        .into()
}

impl<'a> Shown<'a> {
    fn value(&self, field: LfoField) -> f64 {
        in_force(self.app, self.track, self.device.id, self.lfo, field)
    }

    fn key(&self, field: LfoField) -> DraftKey {
        DraftKey::Lfo(self.device.id, field)
    }

    fn label(&self, label: &str, place: Rectangle) -> Element<'a, Message> {
        words(label, place, self.app.theme.control_foreground)
    }

    /// Whether a row moves its control while the LFO runs.
    fn moves(&self, row: &ModulationRow) -> bool {
        row.on && modulation_names::stuck(self.app.project(), row).is_none()
    }

    /// The rows one under another, scrolling where they are more than fit.
    fn rows(&self) -> Element<'a, Message> {
        let app = self.app;
        let line = |row| self.line(row, modulation_marks::now(app, &row.target));
        let lines = column(self.lfo.rows.iter().map(line)).spacing(PITCH - detail::CONTROL_HEIGHT);
        let id = iced::widget::Id::from(format!("lfo-face-{}", self.device.id.0));
        crate::control::viewport::scrolled(app.theme.pixels, lines, |shown| {
            scrollable(shown)
                .id(id)
                .direction(scrollable::Direction::Vertical(detail::scrollbar()))
                .width(layout::ROWS.width)
                .height(layout::ROWS.height)
        })
    }

    /// `line`, whose right click offers what can be done with the row, and which the foot line follows the pointer to.
    fn of_row(&self, row: &ModulationRow, line: Placed<'a>) -> Element<'a, Message> {
        let (device, id) = (self.device.id, row.id);
        let line = entry_menu::on(self.app, line.into(), msg(Action::Menu(device, id)));
        mouse_area(line)
            .on_enter(msg(Action::Point(device, id, true)))
            .on_exit(msg(Action::Point(device, id, false)))
            .into()
    }

    fn face(self) -> Element<'a, Message> {
        let (app, theme) = (self.app, self.app.theme);
        let mut face = Placed::new(Size::new(FACE, HEIGHT));
        let wave = LfoWave::at_index(self.value(LfoField::Parameter(LfoParameter::Wave)));
        let mut places = app.snapshot.waves.iter();
        let place = places.find(|place| place.device == self.device.id);
        let drawn = display::wave(theme, wave, place.map(|place| place.place), self.on);
        face.push(layout::WAVE, drawn.info(Id::LfoDisplay, Message::Info));
        let waves = LfoWave::ALL.map(|wave| wave.label());
        let chooser = self.chooser(LfoParameter::Wave, Id::LfoWave, &waves);
        face.push(layout::CHOOSER, chooser);
        face.push(layout::SYNC[0], self.label("Sync", layout::SYNC[0]));
        face.push(layout::SYNC[1], self.sync());
        face.push(layout::PHASE[0], self.label("Phase", layout::PHASE[0]));
        let phase = LfoField::Parameter(LfoParameter::Phase);
        let phase = self.number(phase, Id::LfoPhase, ["", "\u{b0}"], None);
        face.push(layout::PHASE[1], phase);
        face.push(layout::RATE[0], self.label("Rate", layout::RATE[0]));
        let rate = match rate(self.lfo.sync) {
            LfoParameter::FreeRate => {
                let hertz = LfoField::Parameter(LfoParameter::FreeRate);
                self.number(hertz, Id::LfoFreeRate, ["", " Hz"], None)
            }
            _ => {
                let rates = LfoRate::ALL.map(|rate| rate.label());
                self.chooser(LfoParameter::Rate, Id::LfoRate, &rates)
            }
        };
        face.push(layout::RATE[1], rate);
        let heading = device_layout::heading(theme, "CONTROLS", layout::HEADING.width);
        face.push(layout::HEADING, heading);
        face.push(layout::ROWS, self.rows());
        face.push(layout::FOOT, self.foot());
        face.into()
    }

    /// One row: what it moves, how far and where that stands now, and its Depth.
    fn line(&self, row: &'a ModulationRow, now: Option<f64>) -> Element<'a, Message> {
        let app = self.app;
        let places = layout::row(self.lfo.rows.len());
        let mut line = Placed::new(places.size);
        let named = modulation_names::control(app.project(), self.track, &row.target);
        let ink = device_layout::title_ink(app.theme, self.on && self.moves(row));
        line.push(places.name, self.name(row, &named.short, places.name, ink));
        let on = self.on && self.moves(row);
        let travel = readout::travel(app, (self.track, self.device.id), self.lfo, row, now);
        let bar = display::bar(app.theme, travel, on);
        let bar = mouse_area(bar)
            .on_press(msg(Action::Show(self.device.id, row.id)))
            .interaction(mouse::Interaction::Pointer);
        line.push(places.bar, bar.info(Id::LfoRow, Message::Info));
        line.push(places.depth, self.depth(row));
        self.of_row(row, line)
    }

    fn depth(&self, row: &ModulationRow) -> Element<'a, Message> {
        let nudge = Some(readout::depth_nudge(row));
        self.number(LfoField::Depth(row.id), Id::LfoDepth, [""; 2], nudge)
    }

    /// What a row moves; a click goes there.
    fn name(
        &self,
        row: &ModulationRow,
        name: &str,
        place: Rectangle,
        ink: Color,
    ) -> Element<'a, Message> {
        let go = msg(Action::Go(self.device.id, row.id));
        mouse_area(words(name, place, ink))
            .on_press(go)
            .interaction(mouse::Interaction::Pointer)
            .info(Id::LfoControl, Message::Info)
    }

    fn foot(&self) -> Element<'a, Message> {
        let place = Rectangle {
            width: layout::FOOT.width - 12.0,
            ..layout::FOOT
        };
        let says = readout::foot(self.app, self.device.id, self.lfo, self.on);
        let says = words(&says, place, self.app.theme.label_ink);
        let says = container(says).padding(iced::Padding::ZERO.left(6.0));
        device_layout::foot(self.app.theme, says.info(Id::LfoFoot, Message::Info))
    }

    /// What the wave keeps time with. Clip counts from a launch, which a strip that holds no clips never has.
    fn sync(&self) -> Element<'a, Message> {
        let device = self.device.id;
        let id = ControlId::action(self.location, "lfo-sync", ControlOwner::Device(device));
        let holds_clips = (self.app.project().track_capabilities(self.track))
            .is_some_and(|capabilities| capabilities.holds_clips);
        let extras = LfoSync::ALL.map(|sync| Extra {
            disabled: sync == LfoSync::Clip && !holds_clips,
            ..Extra::default()
        });
        let choices = LfoSync::ALL.map(|sync| Choice(sync, sync.label()));
        let chosen = Choice(self.lfo.sync, self.lfo.sync.label());
        self.app.controls().dropdown_with_extras(
            Control::new(id, Id::LfoSync, Dropdown)
                .role(SizeRole::Fill)
                .inactive(!self.on),
            choices.to_vec(),
            extras.to_vec(),
            Some(chosen),
            move |sync| msg(Action::Sync(device, sync.0)),
        )
    }

    // ---- a row's settings, in the Mod tab

    /// A key of `row` that is no field of its own.
    fn row_key(&self, row: &ModulationRow, part: &'static str) -> ControlId {
        ControlId::field_action(self.location, self.key(LfoField::Curve(row.id)), part)
    }

    fn polarity(&self, row: &ModulationRow) -> Element<'a, Message> {
        let (device, id, msg) = (self.device.id, row.id, self.msg);
        let polarity = ToggleSwitch {
            values: Polarity::ALL.map(|polarity| polarity.label().to_owned()),
            high: row.polarity == Polarity::OneWay,
        };
        let polarity = Control::new(self.row_key(row, "polarity"), Id::LfoPolarity, polarity)
            .inactive(!(self.on && row.on));
        let choose = Polarity::ALL.map(|polarity| msg(Action::Polarity(device, id, polarity)));
        self.app.controls().toggle_switch(polarity, choose)
    }

    fn curve(&self, row: &ModulationRow) -> Element<'a, Message> {
        self.number(LfoField::Curve(row.id), Id::LfoCurve, [""; 2], None)
    }

    fn row_on(&self, row: &ModulationRow) -> Element<'a, Message> {
        let on = Toggle { label: "On".into() };
        let on = Control::new(self.row_key(row, "on"), Id::LfoRowOn, on)
            .role(SizeRole::Fill)
            .inactive(!self.on)
            .lit(row.on);
        let press = (self.msg)(Action::On(self.device.id, row.id, !row.on));
        self.app.controls().toggle(on, press)
    }

    // ---- parameters

    fn subject(&self, field: LfoField) -> Option<(FieldRef, Subject)> {
        let (key, _) = parameter(self.lfo, field)?;
        let entry = EntryRef::surface(true, self.track, self.device.id, &EntryKey(key.0.clone()));
        let subject = Subject::SurfaceField(entry, FieldKey(DEVICE_ON_FIELD.into()));
        Some((own(self.track, self.device.id, key), subject))
    }

    /// The list of a parameter that chooses among `names`, with its marks, its mapping and its menu.
    fn chooser(
        &self,
        chosen: LfoParameter,
        help: Id,
        names: &[&'static str],
    ) -> Element<'a, Message> {
        let app = self.app;
        let device = self.device.id;
        let field = LfoField::Parameter(chosen);
        let Some((reference, subject)) = self.subject(field) else {
            return Space::new().into();
        };
        let choices: Vec<_> = (names.iter().enumerate())
            .map(|(place, name)| Choice(place, name))
            .collect();
        let now = choices.get(self.value(field).max(0.0) as usize).cloned();
        let id = ControlId::field(self.location, self.key(field));
        let dropdown = Control::new(id, help, Dropdown)
            .drives_when(Some(ControlRef::Argument(reference)))
            .role(SizeRole::Fill)
            .inactive(!self.on);
        let dropdown =
            (app.controls().about(&subject)).dropdown(dropdown, choices, now, move |choice| {
                msg(Action::Set(device, field, choice.0 as f64))
            });
        parameter_gesture::menu(app, dropdown, &subject)
    }

    /// A number box. One of a parameter has its marks, its mapping and its menu.
    fn number(
        &self,
        field: LfoField,
        help: Id,
        around: [&'static str; 2],
        nudge: Option<Nudge>,
    ) -> Element<'a, Message> {
        let app = self.app;
        let key = self.key(field);
        let spec = parameter(self.lfo, field).map_or_else(readout::curve_spec, |(_, spec)| spec);
        let typed = app.drafts.values.get(&key).cloned();
        let value = typed.unwrap_or_else(|| spec.format(self.value(field)));
        let mut face = Number::new("");
        face.around = around;
        let number = Control::new(ControlId::field(self.location, key), help, face)
            .nudge(nudge.unwrap_or_else(|| Nudge::from_spec(&spec)))
            .role(SizeRole::Fill)
            .inactive(!self.on)
            .invalid(app.drafts.errors.contains_key(&key));
        let type_in = move |text| msg(Action::Draft(key, text));
        let land = msg(Action::Submit(key));
        let reset = Some((self.msg)(Action::Set(self.device.id, field, spec.default)));
        let Some((reference, subject)) = self.subject(field) else {
            return app.controls().number(number, &value, type_in, land, reset);
        };
        let number = number.drives_when(Some(ControlRef::Argument(reference)));
        let number = (app.controls().about(&subject)).number(number, &value, type_in, land, reset);
        parameter_gesture::menu(app, number, &subject)
    }
}
