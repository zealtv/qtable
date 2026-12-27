//! The open editor's display: the three messages the device sends, a line each, as they are written
//! (decided 2026-12-23). A line has its On or Off key, its name, its address, a box per argument and when it
//! goes. A click on the name, the address or a box chooses that part, and what can be changed about it shows
//! below. What is being typed there reads on the line before Return.
//!
//! A template may hold 16 arguments. A line too long gives up when it goes, then the front of its address behind
//! `…`; then the boxes close up; and only then do the widest boxes shorten. The chosen box is whole below.
use super::change::Change;
use super::editor::at;
use super::view::Shown;
use super::{Action, msg, particles_of};
use crate::app::App;
use crate::control::help::Help;
use crate::control::measure::{self, Face};
use crate::control::path_field::{Ownership, Segment};
use crate::control::path_readout::box_style;
use crate::control::{SizeRole, Theme, Toggle};
use crate::control_focus::ControlOwner;
use crate::device_chain::placed::Placed;
use crate::drafts::{Control, ControlId, DraftKey, ParticlesField};
use crate::info::Id;
use crate::inspector::message_line;
use crate::messages::Message;
use crate::style::{VALUE_FONT, detail};
use iced::alignment::{Horizontal, Vertical};
use iced::widget::{Space, container, mouse_area, row, text};
use iced::{Border, Color, Element, Length, Padding, Pixels, Rectangle};
use qtable_engine::model::{
    DeviceId, OscAddress, OscArgument, ParticleForm, ParticleOutput, TemplateArgument,
};

/// A part of a message, as the display chooses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Name,
    Address,
    /// By its place in the message.
    Argument(usize),
}

/// The part whose settings the editor shows, or None before one is clicked. A message that is off has only its
/// name; an argument that has gone hands over to the last one left, or to the address.
pub(super) fn chosen(app: &App, device: DeviceId) -> Option<(ParticleOutput, Part)> {
    let (output, part) = *app.device_chain.particles.part.get(&device)?;
    let (_, particles) = particles_of(app, device)?;
    let Some(template) = particles.settings.template(output) else {
        return Some((output, Part::Name));
    };
    let part = match part {
        Part::Argument(at) => match template.arguments.len().checked_sub(1) {
            Some(last) => Part::Argument(at.min(last)),
            None => Part::Address,
        },
        part => part,
    };
    Some((output, part))
}

/// The one selected device, open, with its chosen part.
fn open(app: &App) -> Option<(DeviceId, ParticleOutput, Part)> {
    let [device] = app.selection.devices[..] else {
        return None;
    };
    if !app.project().device(device)?.1.expanded {
        return None;
    }
    let (output, part) = chosen(app, device)?;
    Some((device, output, part))
}

/// Left and Right: the part before or after the chosen one on its line, stopping at the ends. False while none
/// is chosen.
pub(in crate::device_chain) fn step(app: &mut App, delta: isize) -> bool {
    let Some((device, output, part)) = open(app) else {
        return false;
    };
    let arguments = particles_of(app, device)
        .and_then(|(_, particles)| particles.settings.template(output))
        .map(|template| template.arguments.len());
    let last = arguments.map_or(0, |arguments| arguments + 1);
    let at = match part {
        Part::Name => 0,
        Part::Address => 1,
        Part::Argument(at) => at + 2,
    };
    let part = match at.saturating_add_signed(delta).min(last) {
        0 => Part::Name,
        1 => Part::Address,
        at => Part::Argument(at - 2),
    };
    super::choose_part(app, device, output, part);
    true
}

/// Up and Down: the same part of the line above or below, stopping at the ends.
pub(in crate::device_chain) fn move_line(app: &mut App, delta: isize) -> bool {
    let Some((device, output, part)) = open(app) else {
        return false;
    };
    let lines = ParticleOutput::ALL;
    let at = lines.iter().position(|o| *o == output).unwrap_or(0);
    let next = at.saturating_add_signed(delta).min(lines.len() - 1);
    super::choose_part(app, device, lines[next], part);
    true
}

/// Delete on a chosen argument removes it. An address or a name stays, and so does the device, which a hand on
/// a highlighted address didn't mean. False while no part is chosen, so Delete falls through to the device.
pub(in crate::device_chain) fn remove_selected(app: &mut App) -> bool {
    let Some((device, output, part)) = open(app) else {
        return false;
    };
    if let Part::Argument(at) = part {
        let _ = super::update(app, Action::Change(device, Change::Remove(output, at)));
    }
    true
}

/// The field Return puts the caret in: the address, or a constant's value.
pub(in crate::device_chain) fn first_field(app: &App) -> Option<DraftKey> {
    let (device, output, part) = open(app)?;
    let field = match part {
        Part::Name => return None,
        Part::Address => ParticlesField::Address(output),
        Part::Argument(at) => {
            let template = particles_of(app, device)?.1.settings.template(output)?;
            match template.arguments.get(at)? {
                TemplateArgument::Constant(OscArgument::Bool(_))
                | TemplateArgument::Point { .. } => return None,
                TemplateArgument::Constant(_) => ParticlesField::Constant(output, at),
            }
        }
    };
    Some(DraftKey::Particles(device, field))
}

/// One argument as its box reads it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Value {
    pub(super) text: String,
    /// A moving point fills it: a dot stands before the field's name.
    pub(super) point: bool,
}

/// A message as written, with what is being typed in place of what it replaces: its address and a value per
/// argument. A draft that was refused doesn't go out, so what is stored stands. None while it is off.
pub(super) fn written(shown: Shown<'_>, output: ParticleOutput) -> Option<Written> {
    let Shown {
        app,
        device,
        particles,
        track,
        ..
    } = shown;
    let typed = |field| {
        let key = DraftKey::Particles(device.id, field);
        let refused = app.drafts.errors.contains_key(&key);
        app.drafts.values.get(&key).filter(|_| !refused).cloned()
    };
    let template = particles.settings.template(output)?;
    let address = match typed(ParticlesField::Address(output)) {
        Some(typed) => match &template.address {
            OscAddress::Absolute(_) => OscAddress::Absolute(typed),
            OscAddress::Relative(_) => OscAddress::Relative(typed),
        },
        None => template.address.clone(),
    };
    let line = message_line::of_template(app.project(), track, &address, Vec::new());
    let arguments = template.arguments.iter().enumerate();
    let values = arguments.map(|(at, argument)| match argument {
        TemplateArgument::Point { field, .. } => Value {
            text: field.name().to_owned(),
            point: true,
        },
        TemplateArgument::Constant(constant) => Value {
            text: typed(ParticlesField::Constant(output, at))
                .unwrap_or_else(|| crate::control::argument_text(constant)),
            point: false,
        },
    });
    Some(Written {
        address: line.segments(),
        values: values.collect(),
    })
}

pub(super) struct Written {
    pub(super) address: Vec<Segment>,
    pub(super) values: Vec<Value>,
}

/// A line as it fits its room, each part with its place from the room's left.
#[derive(Debug, PartialEq)]
pub(super) struct Fitted {
    pub(super) address: Vec<(String, Ownership)>,
    pub(super) address_width: f32,
    /// Each box's words, place and width.
    pub(super) boxes: Vec<(Value, f32, f32)>,
    /// The boxes have closed up.
    pub(super) close: bool,
    /// There is room for when it goes.
    pub(super) when: bool,
}

impl Fitted {
    /// Where the last part ends.
    pub(super) fn end(&self) -> f32 {
        let last = self.boxes.last();
        last.map_or(self.address_width, |(_, x, width)| x + width)
    }
}

const DOTS: &str = "…";
const DOT: f32 = 4.0;
/// Between the address and the first box, and between two boxes.
const GAP: f32 = 5.0;
/// Inside a box at each end, and after its dot.
const PADDING: f32 = 5.0;
const DOT_GAP: f32 = 4.0;
/// The same once the boxes close up. The padding is the frame and 1 px.
const CLOSE_GAP: f32 = 2.0;
const CLOSE_PADDING: f32 = 2.0;
const CLOSE_DOT_GAP: f32 = 1.0;
/// Before the words that say when it goes.
const WHEN_GAP: f32 = 8.0;
/// What every box keeps beside an address too long by itself: a dot and a letter, or two.
const LEAST_BOX: f32 = 20.0;

fn value_face() -> Face {
    Face::value(Pixels(detail::TEXT_SIZE as f32))
}

fn plain_face() -> Face {
    Face::canvas(detail::TEXT_SIZE as f32)
}

fn wide(words: &str) -> f32 {
    measure::width_kept(words, value_face())
}

/// What a box takes besides its words.
fn around(value: &Value, close: bool) -> f32 {
    let (padding, gap) = if close {
        (CLOSE_PADDING, CLOSE_DOT_GAP)
    } else {
        (PADDING, DOT_GAP)
    };
    2.0 * padding + if value.point { DOT + gap } else { 0.0 }
}

/// The address whole, then with ever more of its leading parts behind `…`, down to its last part.
fn fronts(segments: &[Segment]) -> Vec<Vec<(String, Ownership)>> {
    let full: String = segments.iter().map(|s| s.path.as_str()).collect();
    let cuts = full
        .match_indices('/')
        .map(|(at, _)| at)
        .filter(|at| *at > 0);
    let from = |cut: usize| {
        let mut spans = Vec::new();
        if cut > 0 {
            spans.push((DOTS.to_owned(), Ownership::Inherited));
        }
        let mut start = 0;
        for segment in segments {
            let skip = cut.saturating_sub(start).min(segment.path.len());
            if skip < segment.path.len() {
                spans.push((segment.path[skip..].to_owned(), segment.ownership));
            }
            start += segment.path.len();
        }
        spans
    };
    std::iter::once(0).chain(cuts).map(from).collect()
}

/// The parts as they fit `room` (see the module's note).
pub(super) fn fit(written: &Written, when: &str, room: f32) -> Fitted {
    let Written { address, values } = written;
    let gap = |close: bool| if close { CLOSE_GAP } else { GAP };
    let widths = |close: bool| -> Vec<f32> {
        let width = |value: &Value| (wide(&value.text) + around(value, close)).ceil();
        values.iter().map(width).collect()
    };
    let boxes = |widths: &[f32], close: bool| widths.iter().map(|w| w + gap(close)).sum::<f32>();
    let head = |spans: &[(String, Ownership)]| spans.iter().map(|(s, _)| wide(s)).sum::<f32>();
    let place = |spans: Vec<(String, Ownership)>, widths: Vec<f32>, close: bool, when: bool| {
        let address_width = head(&spans).ceil();
        let mut x = address_width;
        let boxes = values.iter().zip(widths).map(|(value, width)| {
            let text =
                measure::fit_ellipsis_kept(&value.text, width - around(value, close), value_face());
            let at = x + gap(close);
            x = at + width;
            (Value { text, ..*value }, at, width)
        });
        Fitted {
            boxes: boxes.collect(),
            address: spans,
            address_width,
            close,
            when,
        }
    };
    let fronts = fronts(address);
    let open = widths(false);
    let taken = head(&fronts[0]).ceil() + boxes(&open, false);
    let when = WHEN_GAP + measure::width_kept(when, plain_face()).ceil();
    if taken + when <= room {
        return place(fronts[0].clone(), open, false, true);
    }
    for close in [false, true] {
        let widths = widths(close);
        let left = room - boxes(&widths, close);
        if let Some(front) = fronts.iter().find(|front| head(front).ceil() <= left) {
            return place(front.clone(), widths, close, false);
        }
    }
    // The last part of the address, cut at its front only where the boxes would have nothing left.
    let mut widths = widths(true);
    let least: f32 = widths.iter().map(|w| w.min(LEAST_BOX) + CLOSE_GAP).sum();
    let mut front = fronts.last().cloned().unwrap_or_default();
    if head(&front) > room - least {
        let (words, ownership) = front.pop().unwrap_or((String::new(), Ownership::Own));
        let words = measure::fit_ellipsis_start(&words, room - least, value_face());
        front = vec![(words, ownership)];
    }
    let left = room - head(&front).ceil() - CLOSE_GAP * widths.len() as f32;
    let most = measure::level(&widths, left);
    for width in &mut widths {
        *width = width.min(most);
    }
    place(front, widths, true, false)
}

/// The ground of the line that is chosen.
const CHOSEN_ALPHA: f32 = 0.05;
/// The display in the panel, and a line of it.
pub(super) const DISPLAY: Rectangle = at(134.0, 48.0, 504.0, 74.0);
const PAD: f32 = 4.0;
const LINE: f32 = 22.0;
/// From the display's left: the key, the name, the address, and where when it goes ends.
const KEY: Rectangle = at(6.0, 3.0, 26.0, 16.0);
const NAME: f32 = 37.0;
const ADDRESS: f32 = 89.0;
const END: f32 = 496.0;
const BOX_HEIGHT: f32 = 16.0;
/// Round the address's words, inside the frame it has while chosen.
const ADDRESS_PADDING: f32 = 3.0;

/// When a message goes.
fn when(output: ParticleOutput, form: ParticleForm) -> &'static str {
    match (output, form) {
        (ParticleOutput::Update, ParticleForm::Frame) => "every tick, all points",
        (ParticleOutput::Update, ParticleForm::PerPoint) => "every point, every tick",
        (ParticleOutput::Start, _) => "a point appears",
        (ParticleOutput::End, _) => "a point leaves",
    }
}

/// Its key's name among the device's controls.
fn key_name(output: ParticleOutput) -> &'static str {
    match output {
        ParticleOutput::Update => "particles-update-on",
        ParticleOutput::Start => "particles-start-on",
        ParticleOutput::End => "particles-end-on",
    }
}

pub(super) fn key_id(shown: Shown<'_>, output: ParticleOutput) -> ControlId {
    let owner = ControlOwner::Device(shown.device.id);
    ControlId::action(shown.location, key_name(output), owner)
}

/// The room a line has for its message.
pub(super) const ROOM: f32 = END - ADDRESS;

/// The line of `output` as it stands on the display; None while it is off.
pub(super) fn line(shown: Shown<'_>, output: ParticleOutput) -> Option<Fitted> {
    let when = when(output, shown.particles.settings.form);
    Some(fit(&written(shown, output)?, when, ROOM))
}

pub(super) fn view<'a>(shown: Shown<'a>) -> Element<'a, Message> {
    let mut display = Placed::new(DISPLAY.size());
    let theme = shown.app.theme;
    let ground = container(Space::new())
        .width(Length::Fill)
        .height(Length::Fill);
    display.push(
        at(0.0, 0.0, DISPLAY.width, DISPLAY.height),
        ground.style(move |_| container::Style {
            background: Some(theme.field_background.into()),
            border: Border {
                radius: crate::style::detail::CORNER_CELL.into(),
                ..Default::default()
            },
            ..Default::default()
        }),
    );
    let chosen = chosen(shown.app, shown.device.id);
    for (row, output) in ParticleOutput::ALL.into_iter().enumerate() {
        let y = PAD + LINE * row as f32;
        let part = chosen.filter(|(on, _)| *on == output).map(|(_, part)| part);
        push_line(&mut display, shown, output, y, part);
    }
    display.into()
}

/// One message's line, its top at `y`.
fn push_line<'a>(
    display: &mut Placed<'a>,
    shown: Shown<'a>,
    output: ParticleOutput,
    y: f32,
    chosen: Option<Part>,
) {
    let app = shown.app;
    let theme = app.theme;
    let id = shown.device.id;
    let active = shown.device.active;
    let on = shown.particles.settings.template(output).is_some();
    let press = |part: Part| msg(Action::Choose(id, output, part));
    let bright = if active {
        theme.control_foreground
    } else {
        theme.text_disabled
    };
    if chosen.is_some() {
        let ground = container(Space::new())
            .width(Length::Fill)
            .height(Length::Fill);
        display.push(
            at(0.0, y, DISPLAY.width, LINE),
            ground.style(move |_| {
                container::Style::default().background(crate::control::theme::faded(
                    theme.control_foreground,
                    CHOSEN_ALPHA,
                ))
            }),
        );
    }
    // Update is always on, so its key is lit and dim.
    let key = Toggle {
        label: if on { "On" } else { "Off" }.into(),
    };
    let key = Control::new(key_id(shown, output), Id::ParticlesTemplateOn, key)
        .role(SizeRole::Fixed {
            width: KEY.width,
            height: KEY.height,
        })
        .enabled(output != ParticleOutput::Update)
        .inactive(!active)
        .lit(on);
    let key = app
        .controls()
        .toggle(key, msg(Action::Change(id, Change::On(output, !on))));
    display.push(at(KEY.x, y + KEY.y, KEY.width, KEY.height), key);

    let area =
        |display: &mut Placed<'a>, place: Rectangle, words: Element<'a, Message>, part, help| {
            let area = mouse_area(words).on_press(press(part));
            display.push(place, area.info(help, Message::Info));
        };
    let ink = if chosen == Some(Part::Name) {
        theme.selection_ink
    } else {
        bright
    };
    let name = plain(output.name(), ink, Horizontal::Left);
    let name_place = at(NAME, y, ADDRESS - ADDRESS_PADDING - NAME, LINE);
    area(display, name_place, name, Part::Name, Id::ParticlesTemplate);

    let goes = when(output, shown.particles.settings.form);
    let parent = Ownership::Parent.ink(&theme, active);
    let Some(line) = line(shown, output) else {
        // The rest of the line is one place to click: the reason, and when it would go.
        let off = format!("off: nothing is sent when {goes}");
        let words = row![
            plain(off, theme.text_disabled, Horizontal::Left),
            plain(goes, parent, Horizontal::Right),
        ];
        let x = ADDRESS - ADDRESS_PADDING;
        let words = container(words).padding(Padding::ZERO.left(ADDRESS_PADDING));
        let place = at(x, y, END - x, LINE);
        area(
            display,
            place,
            words.into(),
            Part::Name,
            Id::ParticlesTemplate,
        );
        return;
    };
    let end = ADDRESS + line.end();
    let lit = chosen == Some(Part::Address);
    let spans = line.address.into_iter().map(|(words, ownership)| {
        let words = text(words).size(detail::TEXT_SIZE).font(VALUE_FONT);
        words
            .color(ownership.ink(&theme, active))
            .wrapping(text::Wrapping::None)
            .into()
    });
    let address = container(row(spans))
        .padding(Padding::ZERO.horizontal(ADDRESS_PADDING))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(Vertical::Center)
        .style(move |_| container::Style {
            border: frame(&theme, lit).unwrap_or_default(),
            ..Default::default()
        });
    // Closed up, the frame of the address and the first box's touch.
    let wide = line.address_width + 2.0 * ADDRESS_PADDING;
    let place = at(ADDRESS - ADDRESS_PADDING, y + 2.0, wide, LINE - 4.0);
    area(
        display,
        place,
        address.into(),
        Part::Address,
        Id::ParticlesAddress,
    );
    for (index, (value, x, width)) in line.boxes.into_iter().enumerate() {
        let part = Part::Argument(index);
        let drawn = boxed(theme, active, value, line.close, chosen == Some(part));
        let place = at(
            ADDRESS + x,
            y + (LINE - BOX_HEIGHT) / 2.0,
            width,
            BOX_HEIGHT,
        );
        area(display, place, drawn, part, Id::ParticlesArgument);
    }
    if end < END {
        let goes = if line.when { goes } else { "" };
        let rest = plain(goes, parent, Horizontal::Right);
        let place = at(end, y, END - end, LINE);
        area(display, place, rest, Part::Name, Id::ParticlesTemplate);
    }
}

/// Below plain words, which then share the baseline of the semibold ones beside them.
pub(super) const RAISE: f32 = 2.0;

/// Words on a line, in the ink given, across the place they get.
fn plain<'a>(
    words: impl text::IntoFragment<'a>,
    ink: Color,
    side: Horizontal,
) -> Element<'a, Message> {
    let words = text(words).size(detail::TEXT_SIZE).color(ink);
    container(words.wrapping(text::Wrapping::None))
        .padding(Padding::ZERO.bottom(RAISE))
        .width(if side == Horizontal::Right {
            Length::Fill
        } else {
            Length::Shrink
        })
        .height(Length::Fill)
        .align_x(side)
        .align_y(Vertical::Center)
        .into()
}

/// The frame of a chosen part.
fn frame(theme: &Theme, lit: bool) -> Option<Border> {
    lit.then(|| Border {
        color: theme.selection_ink,
        width: theme.pixels.line(1.0),
        radius: crate::style::detail::CORNER_CONTROL.into(),
    })
}

/// An argument's box.
fn boxed<'a>(
    theme: Theme,
    active: bool,
    value: Value,
    close: bool,
    lit: bool,
) -> Element<'a, Message> {
    let (padding, gap) = if close {
        (CLOSE_PADDING, CLOSE_DOT_GAP)
    } else {
        (PADDING, DOT_GAP)
    };
    let (ink, dot) = if active {
        (theme.control_foreground, theme.value_ink)
    } else {
        (theme.text_disabled, theme.text_disabled)
    };
    let mark = value.point.then(|| {
        container(Space::new().width(DOT).height(DOT))
            .style(move |_| container::Style::default().background(dot))
    });
    let words = text(value.text)
        .size(detail::TEXT_SIZE)
        .font(VALUE_FONT)
        .color(ink)
        .wrapping(text::Wrapping::None);
    let words = row![]
        .push(mark)
        .push(words)
        .spacing(gap)
        .align_y(iced::Alignment::Center);
    container(words)
        .padding(Padding::ZERO.horizontal(padding))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(Vertical::Center)
        .clip(true)
        .style(move |_| {
            let mut style = box_style(&theme);
            if let Some(frame) = frame(&theme, lit) {
                style.border = frame;
            }
            style
        })
        .into()
}
