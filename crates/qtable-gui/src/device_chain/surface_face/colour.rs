//! The colour of a parameter: one control over three or four neighbouring arguments, or over one that holds a
//! whole colour, as a swatch (the
//! colour now over its palette, with the picker in a popup) or as the picker itself. Whatever a hand does
//! sets all the arguments in one message, as numbers of their own.
use super::collapsed::{self, FaceField};
use super::xy::playing_lane;
use super::{Action, define, run, surface};
use crate::app::App;
use crate::context_menu::{self, MenuTarget, OpenMenu};
use crate::control::automation_mark::ringed;
use crate::control::colour::{
    Bar, CHIPS, Chipped, Chips, GAP, Part, Picked, Picker, STRIP, chips, halves, parted,
};
use crate::control::colour_path::Course;
use crate::control::device_layout::labelled;
use crate::control::menu::{self, Anchor};
use crate::control::{Number, SizeRole, State, Text, adjustment};
use crate::control_focus::View;
use crate::drafts::{ColourFigure, Control, ControlId, DraftKey, SurfaceField};
use crate::info::{EntryRef, Id, Subject};
use crate::messages::Message;
use crate::overlay::Overlay;
use crate::parameter_gesture;
use crate::style::detail;
use iced::widget::{Space, column, container};
use iced::{Element, Rectangle, Size, Task};
use qtable_engine::edit::{DefinitionEdit, ProjectEdit};
use qtable_engine::model::{
    ColourControl, ColourSize, ControlRef, FieldDef, FieldRef, Handle, JointControl, JointKind,
    PALETTE_COLOURS, ParameterRef, PickedColour, PickedColours,
};
use std::collections::HashMap;
use std::rc::Rc;

/// The parts of one colour, each a control of its own: how their ids name them on the face.
const BAR: &str = "swatch";
const ON_FACE: Names = Names {
    parts: ["colour", "brightness", "alpha"],
    chips: "chips",
    in_popup: false,
};
/// The same parts in the popup.
const IN_POPUP: Names = Names {
    parts: ["popup colour", "popup brightness", "popup alpha"],
    chips: "popup chips",
    in_popup: true,
};

struct Names {
    parts: [&'static str; 3],
    chips: &'static str,
    in_popup: bool,
}

/// Between a swatch's bar and its chips.
const BAR_GAP: f32 = 3.0;

/// What a session remembers of each colour, by its first argument: what the numbers can't say (the hue of
/// a black), and the chip a hand took last. View state, never saved.
#[derive(Default)]
pub(crate) struct Memory {
    picked: PickedColours,
    chosen: HashMap<FieldRef, usize>,
}

impl Memory {
    /// The colours last picked, for a controller to go on from.
    pub(crate) fn picked(&self) -> &PickedColours {
        &self.picked
    }

    /// `colour` was picked at the control whose first argument is `first`.
    pub(crate) fn remember(&mut self, first: FieldRef, colour: PickedColour) {
        self.picked.insert(first, colour);
    }
}

/// A colour control as the set has it, and the numbers its arguments show now.
struct Found<'a> {
    /// Its first argument.
    key: FaceField,
    /// The parameter's place among the Surface's, and the first argument's among the parameter's.
    index: usize,
    first: usize,
    joint: &'a JointControl,
    control: ColourControl,
    fields: &'a [FieldDef],
    references: Vec<FieldRef>,
    now: Vec<f64>,
}

/// The colour that takes the argument `key`.
fn find<'a>(app: &'a App, key: &FaceField) -> Option<Found<'a>> {
    if !key.parameter {
        return None;
    }
    let (track, surface) = surface(app, key.device)?;
    let index = (surface.parameters().iter()).position(|p| p.key == key.entry)?;
    let fields = &surface.parameters()[index].fields;
    let position = fields.iter().position(|field| field.key == key.field)?;
    let (first, joint) = JointControl::taking(fields, position)?;
    let JointKind::Colour(control) = joint.kind else {
        return None;
    };
    let fields = fields.get(joint.positions(first))?;
    let argument = |field: &FieldDef| FaceField {
        field: field.key.clone(),
        ..key.clone()
    };
    let reference =
        |field: &FieldDef| collapsed::field_ref(track.id, key.device, &key.entry, &field.key);
    Some(Found {
        key: argument(fields.first()?),
        index,
        first,
        joint,
        control,
        fields,
        references: fields.iter().map(reference).collect(),
        now: (fields.iter())
            .map(|field| collapsed::shown(app, &argument(field), field))
            .collect(),
    })
}

impl Found<'_> {
    fn has_alpha(&self) -> bool {
        self.joint.sends_alpha()
    }

    /// The colour its arguments show.
    fn colour(&self, app: &App) -> PickedColour {
        let last = app.device_chain.colours.picked.get(&self.references[0]);
        let model = self.control.model;
        model.colour(self.fields, &self.now, last.copied())
    }

    /// The colour its clip has gone on to while a hand holds the control.
    fn clip(&self, app: &App, colour: PickedColour) -> Option<PickedColour> {
        let values = self.references.iter();
        let values: Vec<_> = values
            .map(|argument| parameter_gesture::clip_value(app, argument))
            .collect();
        values.iter().any(Option::is_some).then(|| {
            let numbers = values.iter().zip(&self.now);
            let numbers: Vec<f64> = numbers.map(|(clip, now)| clip.unwrap_or(*now)).collect();
            (self.control.model).colour(self.fields, &numbers, Some(colour))
        })
    }

    /// The way its colours go in the clip that drives it by one lane.
    fn course(&self, app: &App) -> Option<Rc<Course>> {
        let (lane, points, over) = playing_lane(app, self.key.device, &self.references)?;
        let points = points.to_vec();
        Some(Rc::new(Course { lane, points, over }))
    }

    fn numbers(&self, colour: PickedColour) -> Vec<f64> {
        (self.control.model).numbers(self.fields, colour, &self.now)
    }

    /// The first chip whose colour this is.
    fn lit(&self) -> Option<usize> {
        let mut chips = self.joint.palette.iter();
        chips.position(|chip| chip.is_some_and(|chip| self.numbers(chip) == self.now))
    }

    fn chosen(&self, app: &App) -> usize {
        let chosen = app.device_chain.colours.chosen.get(&self.references[0]);
        chosen.copied().unwrap_or(0)
    }

    fn draft(&self) -> DraftKey {
        let field = SurfaceField::Face(true, self.index, self.first);
        DraftKey::Surface(self.key.device, field)
    }

    fn subject(&self) -> Subject {
        let entry = EntryRef::Parameter(ParameterRef::clone(&self.references[0].parameter));
        Subject::SurfaceField(entry, self.key.field.clone())
    }
}

/// The colour a control belongs to, whichever of its parts it is.
fn of(app: &App, control: ControlId) -> Option<FaceField> {
    let names = [ON_FACE, IN_POPUP];
    let mut names = (names.iter())
        .flat_map(|names| names.parts.iter().copied().chain([names.chips]))
        .chain([BAR]);
    let draft = names.find_map(|name| control.action_on(name))?;
    let (key, _) = collapsed::face_argument(app, draft)?;
    find(app, &key).map(|found| found.key)
}

/// A press on any part selects the control, and its first argument in the editor unless another of them
/// is there.
pub(crate) fn pressed(app: &mut App, control: ControlId) {
    if let Some(key) = of(app, control) {
        collapsed::choose_joint(app, &key);
    }
}

/// Makes `colour` the control's: one message, and one edit. `release` ends the gesture.
fn set(app: &mut App, key: &FaceField, mut colour: PickedColour, release: bool) {
    let Some(found) = find(app, key) else {
        return;
    };
    if !found.has_alpha() {
        colour.alpha = 1.0;
    }
    let numbers = found.numbers(colour);
    let (key, references) = (found.key.clone(), found.references.clone());
    let memory = &mut app.device_chain.colours;
    memory.remember(references[0].clone(), colour);
    send(app, &key, references, numbers, release);
}

fn send(
    app: &mut App,
    key: &FaceField,
    references: Vec<FieldRef>,
    numbers: Vec<f64>,
    release: bool,
) {
    let target = references[0].parameter.clone();
    let values: Vec<_> = references.into_iter().zip(numbers).collect();
    if parameter_gesture::together(app, &values, release) {
        let values = values.into_iter().map(|(at, value)| (at.field, value));
        let values = values.collect();
        run(app, ProjectEdit::SetParameter { target, values });
    }
    collapsed::choose_joint(app, key);
}

/// What a hand on the field or on a strip asks for.
pub(super) fn pick(app: &mut App, key: &FaceField, picked: Picked) {
    match picked {
        Picked::Change(colour) => set(app, key, colour, false),
        Picked::Release(colour) => set(app, key, colour, true),
        Picked::Home => {
            let Some(found) = find(app, key) else {
                return;
            };
            let defaults = found.fields.iter().map(FieldDef::default_value).collect();
            let (key, references) = (found.key.clone(), found.references.clone());
            send(app, &key, references, defaults, true);
        }
    }
}

/// What a hand on the chips asks for.
pub(super) fn chip(app: &mut App, key: &FaceField, chipped: Chipped) {
    let Some(found) = find(app, key) else {
        return;
    };
    let (key, first) = (found.key.clone(), found.references[0].clone());
    let (Chipped::Take(place, _) | Chipped::Fill(place) | Chipped::Menu(place)) = chipped;
    let taken = found.joint.palette.get(place).copied().flatten();
    app.device_chain.colours.chosen.insert(first, place);
    match chipped {
        Chipped::Take(_, release) => {
            if let Some(colour) = taken {
                set(app, &key, colour, release);
            }
        }
        Chipped::Fill(_) => {
            keep(app, &key, place, true);
            collapsed::choose_joint(app, &key);
        }
        Chipped::Menu(_) => {
            let revision = app.engine.project_revision();
            app.open_overlay(Overlay::Context(OpenMenu {
                at: app.cursor,
                target: MenuTarget::Chip {
                    key,
                    place,
                    revision,
                },
            }));
        }
    }
}

/// Gives the chip at `place` the colour of now, or none. What was set from it stays as it is.
pub(super) fn keep(app: &mut App, key: &FaceField, place: usize, full: bool) {
    let Some(found) = find(app, key).filter(|_| place < PALETTE_COLOURS) else {
        return;
    };
    let mut joint = found.joint.clone();
    let places = joint.palette.len().max(place + 1);
    joint.palette.resize(places, None);
    joint.palette[place] = full.then(|| found.colour(app));
    while joint.palette.last() == Some(&None) {
        joint.palette.pop();
    }
    let edit = DefinitionEdit::SetFieldJoint {
        entry: found.key.entry.clone(),
        field: found.key.field.clone(),
        joint: Some(joint),
    };
    if let Some(edit) = define(app, key.device, edit) {
        run(app, edit);
    }
}

/// Whether the colour still has the chip a menu was opened on.
pub(crate) fn has_chips(app: &App, key: &FaceField) -> bool {
    find(app, key).is_some()
}

/// The menu of a chip: its own two rows, over the ones the control has anywhere.
pub(crate) fn chip_rows(
    app: &App,
    key: &FaceField,
    place: usize,
    revision: u64,
) -> Vec<context_menu::Entry> {
    let Some(found) = find(app, key) else {
        return Vec::new();
    };
    let filled = found.joint.palette.get(place).is_some_and(Option::is_some);
    let keep = |full| super::view::msg(Action::KeepChip(found.key.clone(), place, full));
    let mut rows = vec![
        context_menu::command(
            "Replace with this colour",
            "",
            keep(true),
            Id::ReplaceChip,
            true,
        ),
        context_menu::command("Remove", "", keep(false), Id::RemoveChip, filled),
        context_menu::Entry::Separator,
    ];
    let subject = found.subject();
    let control = MenuTarget::Argument { subject, revision };
    rows.extend(context_menu::current_entries(app, control));
    rows
}

/// Puts the parts of a colour together, for the face or for its popup.
struct Parts<'a, 'f> {
    app: &'a App,
    found: &'f Found<'a>,
    names: Names,
    location: View,
    colour: PickedColour,
    clip: Option<PickedColour>,
    subject: Subject,
}

impl<'a, 'f> Parts<'a, 'f> {
    fn new(app: &'a App, found: &'f Found<'a>, names: Names, location: View) -> Self {
        let colour = found.colour(app);
        Self {
            app,
            found,
            names,
            location,
            colour,
            clip: found.clip(app, colour),
            subject: found.subject(),
        }
    }

    fn control<K: crate::control::ControlKind>(
        &self,
        name: &'static str,
        help: Id,
        kind: K,
    ) -> Control<K> {
        let id = ControlId::field_action(self.location, self.found.draft(), name);
        let device = self.app.project().device(self.found.key.device);
        let on = device.is_some_and(|(_, d)| crate::device_chain::shown_on(self.app, d));
        Control::new(id, help, kind).inactive(!on)
    }

    fn handle(&self, handle: Handle) -> ControlRef {
        ControlRef::Handle {
            control: self.found.references[0].clone(),
            handle,
        }
    }

    /// Alpha, where it is an argument, so a controller maps that. A colour sent as one value has none.
    fn alpha(&self) -> Option<ControlRef> {
        let alpha = self.found.references.get(3).cloned();
        alpha.map(ControlRef::Argument)
    }

    /// What Map Mode maps on the bar: hue, saturation and brightness, then alpha, side by side.
    fn bar_drives(&self, size: Size) -> Vec<(Rectangle, ControlRef)> {
        let handles = Handle::COLOUR.map(|handle| self.handle(handle));
        let drives = handles.into_iter().chain(self.alpha());
        let drives: Vec<_> = drives.collect();
        let shares = parted(size, drives.len());
        shares.into_iter().zip(drives).collect()
    }

    /// What it maps on a part of the picker: the field has hue over saturation.
    fn picker_drives(&self, part: Part, size: Size) -> Vec<(Rectangle, ControlRef)> {
        let whole = Rectangle::with_size(size);
        match part {
            Part::Field => {
                let handles = [Handle::Hue, Handle::Saturation].map(|handle| self.handle(handle));
                halves(size).into_iter().zip(handles).collect()
            }
            Part::Brightness => vec![(whole, self.handle(Handle::Brightness))],
            Part::Alpha => (self.alpha().map(|alpha| (whole, alpha)))
                .into_iter()
                .collect(),
        }
    }

    /// What it maps on the chips: every place, also one that is empty now.
    fn chip_drives(&self, size: Size) -> Vec<(Rectangle, ControlRef)> {
        let places = (0..).map(|place| self.handle(Handle::Chip(place)));
        let chips = chips(Rectangle::with_size(size));
        chips.into_iter().zip(places).collect()
    }

    fn picker(&self, part: Part, size: Size) -> Element<'a, Message> {
        let (at, help) = match part {
            Part::Field => (0, Id::SurfaceColour),
            Part::Brightness => (1, Id::SurfaceBrightness),
            Part::Alpha => (2, Id::SurfaceAlpha),
        };
        let kind = Picker {
            part,
            colour: self.colour,
            clip: self.clip,
            course: (part == Part::Field)
                .then(|| self.found.course(self.app))
                .flatten(),
            in_popup: self.names.in_popup,
        };
        let drives = self.picker_drives(part, size);
        let key = self.found.key.clone();
        let controls = self.app.controls().about(&self.subject);
        controls.colour_picker(
            self.control(self.names.parts[at], help, kind),
            size,
            !self.app.map_mode.on,
            drives,
            move |picked| super::view::msg(Action::Pick(key.clone(), picked)),
        )
    }

    /// The strips: brightness, and alpha where it is sent.
    fn strips(&self) -> Vec<Part> {
        let alpha = self.found.has_alpha().then_some(Part::Alpha);
        [Part::Brightness].into_iter().chain(alpha).collect()
    }

    fn chips(&self, size: Size) -> Element<'a, Message> {
        let kind = Chips {
            palette: self.found.joint.palette.clone(),
            lit: self.found.lit(),
            chosen: self.found.chosen(self.app),
            in_popup: self.names.in_popup,
        };
        let key = self.found.key.clone();
        let controls = self.app.controls().about(&self.subject);
        controls.colour_chips(
            self.control(self.names.chips, Id::SurfaceChips, kind),
            size,
            !self.app.map_mode.on,
            self.chip_drives(size),
            move |chipped| super::view::msg(Action::Chip(key.clone(), chipped)),
        )
    }

    fn bar(&self, size: Size) -> Element<'a, Message> {
        let kind = Bar {
            colour: self.colour,
            clip: self.clip,
        };
        let bar = self.control(BAR, Id::SurfaceSwatch, kind);
        let open = Action::OpenPicker(self.found.key.clone(), bar.id);
        let open = (!self.app.map_mode.on).then(|| super::view::msg(open));
        let controls = self.app.controls().about(&self.subject);
        controls.colour_bar(bar, size, self.bar_drives(size), open)
    }
}

/// The colour that takes the argument `key`, `area` large on the face.
pub(super) fn view<'a>(
    app: &'a App,
    key: &FaceField,
    location: View,
    area: Size,
) -> Element<'a, Message> {
    let Some(found) = find(app, key) else {
        return Space::new().into();
    };
    let parts = Parts::new(app, &found, ON_FACE, location);
    let row = |height: f32| Size::new(area.width, height);
    let widget = match found.control.size {
        ColourSize::Swatch => {
            let bar = parts.bar(row(area.height - CHIPS - BAR_GAP));
            column![bar, parts.chips(row(CHIPS))].spacing(BAR_GAP)
        }
        ColourSize::Picker => {
            let strips = parts.strips();
            let taken = strips.len() as f32 * (STRIP + GAP) + CHIPS + GAP;
            let mut picker = column![parts.picker(Part::Field, row(area.height - taken))];
            for strip in strips {
                picker = picker.push(parts.picker(strip, row(STRIP)));
            }
            picker.push(parts.chips(row(CHIPS))).spacing(GAP)
        }
    };
    let states = found.references.iter();
    let mut states = states.map(|argument| parameter_gesture::automation_state(app, argument));
    let led = states.any(|state| parameter_gesture::mark(state).is_some());
    let sine = crate::modulation_marks::sine(app, &found.references).is_some();
    let widget = ringed(widget.into(), area.height, led, sine);
    parameter_gesture::menu_over(
        app,
        Default::default(),
        widget,
        &found.references,
        &parts.subject,
    )
}

/// The picker over a swatch: whose it is, and the bar it opened from, with its place once that is known.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Open {
    key: FaceField,
    bar: ControlId,
    under: Option<Rectangle>,
}

/// A press on the bar `bar`.
pub(super) fn open(app: &mut App, key: FaceField, bar: ControlId) -> Task<Message> {
    collapsed::choose_joint(app, &key);
    app.open_overlay(Overlay::Picker(Open {
        key: key.clone(),
        bar,
        under: None,
    }));
    crate::control_focus::bounds(bar)
        .map(move |bounds| super::view::msg(Action::PickerAt(key.clone(), bounds)))
}

/// Places the popup at its bar. One that is not on screen closes it.
pub(super) fn anchor(app: &mut App, key: &FaceField, bounds: Option<Rectangle>) {
    let Some(Overlay::Picker(open)) = &mut app.overlay else {
        return;
    };
    if open.key == *key && open.under.is_none() {
        open.under = bounds;
        if bounds.is_none() {
            app.close_overlay();
        }
    }
}

/// Whether the popup's swatch is still one, and on screen. Map Mode, which maps the face, closes it.
pub(crate) fn still_valid(app: &App, open: &Open) -> bool {
    let track = app.project().device(open.key.device).map(|(t, _)| t.id);
    !app.map_mode.on
        && track.is_some()
        && super::super::shown_track(app) == track
        && crate::detail_switch::shows(app, crate::detail_switch::View::Devices)
        && find(app, &open.key).is_some_and(|found| found.control.size == ColourSize::Swatch)
}

/// The popup has closed: what was being typed in it goes, and its bar is the selected control again.
pub(crate) fn closed(app: &mut App, open: &Open) {
    for figure in ColourFigure::ALL {
        let draft = figure.draft(open.key.device);
        app.drafts.forget(draft);
        if app.pending_field == Some(draft) {
            app.pending_field = None;
        }
    }
    app.control_focus.claim(open.bar);
}

/// The popup's measures, from its edge in.
const WIDTH: f32 = 232.0;
const INSET: f32 = 8.0;
const FIELD: f32 = 108.0;
const POPUP_STRIP: f32 = 12.0;
const POPUP_CHIPS: f32 = 18.0;
const POPUP_GAP: f32 = 7.0;
/// Under its bar.
const CLEAR: f32 = 4.0;

/// The popup: the picker larger, with its figures.
pub(crate) fn popup<'a>(app: &'a App, open: &Open) -> Option<Element<'a, Message>> {
    let under = open.under?;
    let (key, location) = (open.key.clone(), open.bar.view());
    find(app, &key)?;
    let anchor = Anchor::below(under, CLEAR);
    Some(menu::layer(anchor, Message::CloseOverlay, move || {
        let Some(found) = find(app, &key) else {
            return (Space::new().into(), Size::ZERO);
        };
        let parts = Parts::new(app, &found, IN_POPUP, location);
        let frame = menu::panel_height(app.theme.pixels, 0.0);
        let across = WIDTH - frame - 2.0 * INSET;
        let row = |height: f32| Size::new(across, height);
        let strips = parts.strips();
        let names = detail::DEVICE_LABEL_ROW + detail::LABEL_GAP;
        let height = INSET
            + FIELD
            + strips.len() as f32 * (POPUP_GAP + POPUP_STRIP)
            + POPUP_GAP
            + names
            + POPUP_CHIPS
            + POPUP_GAP
            + names
            + detail::CONTROL_HEIGHT
            + INSET;
        let mut picker = column![parts.picker(Part::Field, row(FIELD))].spacing(POPUP_GAP);
        for strip in strips {
            picker = picker.push(parts.picker(strip, row(POPUP_STRIP)));
        }
        let title = container(app.controls().readout("Palette", State::default()))
            .height(detail::DEVICE_LABEL_ROW);
        let palette = column![title, parts.chips(row(POPUP_CHIPS))].spacing(detail::LABEL_GAP);
        let figures = ColourFigure::ALL.map(|figure| figure_box(&parts, figure, across));
        let picker = picker
            .push(palette)
            .push(iced::widget::Row::from_iter(figures).spacing(detail::CONTROL_GAP));
        let size = Size::new(WIDTH, height + frame);
        let content = container(picker).padding(INSET).height(height);
        (menu::panel(content, WIDTH, &app.theme).into(), size)
    }))
}

/// How a figure of `colour` reads.
fn reads(figure: ColourFigure, colour: PickedColour) -> String {
    match figure {
        ColourFigure::Hue => format!("{:.0}°", colour.hue),
        ColourFigure::Saturation => format!("{:.2}", colour.saturation),
        ColourFigure::Brightness => format!("{:.2}", colour.brightness),
        ColourFigure::Hex => {
            let channels = colour.rgb().map(|part| (part * 255.0).round() as u8);
            channels.map(|part| format!("{part:02X}")).concat()
        }
    }
}

/// `colour` with `figure` as typed. What a grey or a black typed in hex doesn't say stays.
fn typed(figure: ColourFigure, text: &str, colour: PickedColour) -> Result<PickedColour, String> {
    let text = text.trim();
    let part = || super::number(text).map(|value| value.clamp(0.0, 1.0));
    Ok(match figure {
        ColourFigure::Hue => PickedColour {
            hue: super::number(text.trim_end_matches('°'))?.clamp(0.0, 360.0),
            ..colour
        },
        ColourFigure::Saturation => PickedColour {
            saturation: part()?,
            ..colour
        },
        ColourFigure::Brightness => PickedColour {
            brightness: part()?,
            ..colour
        },
        ColourFigure::Hex => {
            let digits = text.trim_start_matches('#');
            let whole = digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit());
            let number = u32::from_str_radix(digits, 16).ok().filter(|_| whole);
            let number =
                number.ok_or_else(|| format!("\"{text}\" is not six hex digits, as FF8800 is"))?;
            let channel = |shift: u32| f64::from((number >> shift) & 0xff) / 255.0;
            let mut read = PickedColour::from_rgb([channel(16), channel(8), channel(0)]);
            if read.brightness == 0.0 {
                read.saturation = colour.saturation;
            }
            if read.brightness == 0.0 || read.saturation == 0.0 {
                read.hue = colour.hue;
            }
            PickedColour {
                alpha: colour.alpha,
                ..read
            }
        }
    })
}

fn figure_box<'a>(
    parts: &Parts<'a, '_>,
    figure: ColourFigure,
    across: f32,
) -> Element<'a, Message> {
    const NARROW: f32 = 44.0;
    let app = parts.app;
    let draft = figure.draft(parts.found.key.device);
    let id = ControlId::field(parts.location, draft);
    let stored = reads(figure, parts.colour);
    let text = app.drafts.values.get(&draft).unwrap_or(&stored);
    let bad = app.drafts.errors.contains_key(&draft);
    let input = move |text| super::view::msg(Action::Draft(draft, text));
    let submit = super::view::msg(Action::Submit(draft));
    let controls = app.controls().about(&parts.subject);
    let help = match figure {
        ColourFigure::Hue => Id::SurfaceHue,
        ColourFigure::Saturation => Id::SurfaceSaturation,
        ColourFigure::Brightness => Id::SurfaceBrightnessFigure,
        ColourFigure::Hex => Id::SurfaceHex,
    };
    let (width, field) = if figure == ColourFigure::Hex {
        let kind = Text {
            placeholder: "".into(),
        };
        let control = Control::new(id, help, kind)
            .role(SizeRole::Fill)
            .invalid(bad);
        let gaps = 3.0 * (NARROW + detail::CONTROL_GAP);
        (across - gaps, controls.text(control, text, input, submit))
    } else {
        let mut number = Number::new("");
        if figure == ColourFigure::Hue {
            number = number.adjust_text(adjustment::degrees);
        }
        let control = Control::new(id, help, number)
            .nudge(crate::control::Nudge::NORMALIZED)
            .role(SizeRole::Fill)
            .invalid(bad);
        (NARROW, controls.number(control, text, input, submit, None))
    };
    let named = labelled(app.controls(), figure.name(), State::default(), field);
    container(named).width(width).into()
}

/// Sets the colour of the open popup from what was typed in `figure`.
pub(super) fn submit(app: &mut App, figure: ColourFigure, draft: DraftKey, text: &str) {
    let Some(Overlay::Picker(open)) = &app.overlay else {
        app.drafts.forget(draft);
        return;
    };
    let key = open.key.clone();
    let Some(colour) = find(app, &key).map(|found| found.colour(app)) else {
        return;
    };
    if text.trim().is_empty() || text == reads(figure, colour) {
        // Nothing typed, or what stood there: a figure shows less than the colour holds.
        app.drafts.forget(draft);
        return;
    }
    match typed(figure, text, colour) {
        Ok(colour) => {
            set(app, &key, colour, true);
            app.drafts.forget(draft);
        }
        Err(error) => {
            app.drafts.errors.insert(draft, error.clone());
            app.status.show_error(error);
        }
    }
}

/// Tab in the popup: what is typed lands, and the next of its figures has the keyboard. None where no
/// popup is open.
pub(crate) fn next_figure(app: &mut App, backwards: bool) -> Option<Task<Message>> {
    let Some(Overlay::Picker(open)) = &app.overlay else {
        return None;
    };
    let (device, location) = (open.key.device, open.bar.view());
    crate::typing::commit(app, &[crate::typing::Draft::Field]);
    let figures = ColourFigure::ALL;
    let selected = app.control_focus.current().and_then(|id| id.field_key());
    let at = (figures.iter()).position(|figure| Some(figure.draft(device)) == selected);
    let count = figures.len();
    let next = match (at, backwards) {
        (None, false) => 0,
        (None, true) => count - 1,
        (Some(at), false) => (at + 1) % count,
        (Some(at), true) => (at + count - 1) % count,
    };
    let draft = figures[next].draft(device);
    app.control_focus.claim(ControlId::field(location, draft));
    let input = draft.input_id();
    let focus = iced::widget::operation::focus(input.clone());
    Some(focus.chain(iced::widget::operation::select_all(input)))
}

#[cfg(test)]
#[path = "colour_tests.rs"]
mod tests;
