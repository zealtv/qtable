//! A span: a window on one range, drawn as a slider's well with a bar between a low and a high end and
//! a cap on each. It publishes fractions of the range; the caller maps them.
//!
//! A press near an end takes that end, and one on the bar between them takes both, which slide with
//! their width held. Low never passes high: an end stops at the other, and a slide stops where either
//! end meets the range's. Up and Down move what the last press took (decided 2026-12-28).
//!
//! The two figures are drawn here and take no press from the bar: a drag that starts on one plays what
//! is under it, and only a click that moves nothing asks for the figure (`on_figure`). Each stands outside
//! its end, and where the well or the other figure leaves no room there, it stops and the bar passes under
//! it. So both always show, and neither jumps as the bar moves (decided 2026-12-29).
use super::adjustment::{FINE_FACTOR, arrow};
use super::measure::{ELLIPSIS, Face, width_kept};
use super::steady::{Room, across};
use super::theme::blend;
use super::widgets::FIGURE_PADDING;
use super::{Control, ControlKind, Interaction, Look, Nudge, SizeRole, State, Theme};
use crate::control::pixels::Frame;
use crate::control_focus::{ControlId, ControlKey};
use crate::style::detail;
use iced::alignment::Horizontal;
use iced::keyboard::{self, Key as KeyName, key::Named};
use iced::widget::canvas::{self, Program, Text};
use iced::{Color, Point, Rectangle, Renderer, Size, mouse};
use qtable_engine::model::FieldDef;

/// The well's frame, a cap's width, and how near an end a press takes it alone.
const EDGE: f32 = 1.0;
const CAP: f32 = 2.0;
const REACH: f32 = 6.0;
/// How far the caps of a control that is off go from its bar toward the foreground.
const OFF_CAP: f32 = 0.4;
/// Between an end and its figure.
const BESIDE: f32 = 1.0;
/// The clip's window, at the well's foot.
const FOOT: f32 = 3.0;
/// The height of a figure.
pub(crate) const FIGURES: f32 = 16.0;
/// Fractions are reported in steps of this part of the range, as a slider's are.
const STEPS: f64 = 1000.0;

/// What a press takes hold of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Grip {
    #[default]
    Low,
    High,
    Slide,
}

/// What a hand sets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Set {
    Low(f64),
    High(f64),
    /// Both ends: where low goes, and the width there was when the hand took them.
    Slide {
        low: f64,
        width: f64,
    },
    /// Both ends to their defaults.
    Home,
}

#[derive(Clone, Debug)]
pub(crate) struct Span {
    /// Low and high, each a fraction of the range.
    pub ends: [f64; 2],
    pub nudge: Nudge,
    /// Where the clip has gone on to while a hand holds an end.
    pub clip: Option<[f64; 2]>,
    /// What stands beside each end, and whether it is drawn: not under a number box, nor in Map Mode.
    pub figures: [String; 2],
    pub drawn: [bool; 2],
    /// The room a figure keeps clear of the other one, whatever it reads: `figure_room`.
    pub room: f32,
}

impl ControlKind for Span {
    fn look(&self, theme: &Theme, state: State, _: Interaction) -> Look {
        let off = state.inactive || !state.enabled;
        Look {
            fill: theme.fader_well,
            ink: if state.enabled {
                theme.control_foreground
            } else {
                theme.text_disabled
            },
            frame: theme.fader_edge,
            accent: if off {
                theme.value_arc_inactive
            } else {
                theme.value_bar
            },
        }
    }

    fn role(&self) -> SizeRole {
        SizeRole::Fixed {
            width: detail::DEVICE_CONTROL_WIDTH,
            height: detail::CONTROL_HEIGHT,
        }
    }
}

/// Where the ends stand across `bounds`.
fn across_well(bounds: Rectangle, ends: [f64; 2]) -> [f32; 2] {
    let room = room(bounds);
    ends.map(|end| bounds.x + EDGE + room * end.clamp(0.0, 1.0) as f32)
}

fn room(bounds: Rectangle) -> f32 {
    (bounds.width - 2.0 * EDGE).max(0.0)
}

/// What a press at `x` takes: the bar where it is out of reach of both ends, else the nearer end. With
/// the ends together low is taken from their left and high from their right.
fn grip(bounds: Rectangle, ends: [f64; 2], x: f32) -> Grip {
    let [low, high] = across_well(bounds, ends);
    if x > low + REACH && x < high - REACH {
        Grip::Slide
    } else if x < (low + high) / 2.0 {
        Grip::Low
    } else {
        Grip::High
    }
}

/// A figure's place, and the side of it that its text keeps to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Figure {
    pub area: Rectangle,
    pub side: Horizontal,
}

/// The face the figures are set in.
fn face() -> Face {
    Face::canvas(detail::COMPACT_TEXT_SIZE as f32)
}

/// The width a figure of `text` takes.
fn figure_width(text: &str) -> f32 {
    (width_kept(text, face()) + 2.0 * FIGURE_PADDING).ceil()
}

/// The widest a figure of `field` can be, whatever its value.
pub(crate) fn figure_room(field: &FieldDef) -> f32 {
    (Room::of_field(field).lay("0", face()).width + 2.0 * FIGURE_PADDING).ceil()
}

/// `text` as it fits a figure `most` wide: with fewer decimals, and past those cut with an ellipsis. A
/// number of as many digits always loses as many.
fn fitted(text: &str, most: f32) -> String {
    let fits = |text: &str| across(text, face()) + 2.0 * FIGURE_PADDING <= most;
    if fits(text) {
        return text.to_owned();
    }
    if let (Some((_, after)), Ok(value)) = (text.split_once('.'), text.parse::<f64>()) {
        let shorter = (0..after.len()).rev().map(|n| format!("{value:.n$}"));
        if let Some(shorter) = shorter.into_iter().find(|text| fits(text)) {
            return shorter;
        }
    }
    let ends = text.char_indices().map(|(at, _)| at).rev();
    let mut cut = ends.map(|end| format!("{}{ELLIPSIS}", &text[..end]));
    cut.find(|text| fits(text)).unwrap_or_default()
}

/// `text` from `x`, parted where what stands on the bar between `low` and `high` begins or ends: each part with
/// its place, and whether it stands on the bar. A character over an end doesn't.
fn inked(text: String, x: f32, [low, high]: [f32; 2]) -> Vec<(String, f32, bool)> {
    let place = |at: usize| x + width_kept(&text[..at], face());
    let mut parts: Vec<(String, f32, bool)> = Vec::new();
    for (at, character) in text.char_indices() {
        let (from, to) = (place(at), place(at + character.len_utf8()));
        let on_bar = from >= low && to <= high;
        match parts.last_mut().filter(|part| part.2 == on_bar) {
            Some((part, ..)) => part.push(character),
            None => parts.push((character.into(), from, on_bar)),
        }
    }
    parts
}

/// The most room a figure has in `bounds` where no more than `room` is wanted: half the well at most.
fn most(bounds: Rectangle, room: f32) -> f32 {
    room.min(self::room(bounds) / 2.0)
}

/// Where the two figures stand, each `widths` wide and none wider than `most`: outside its end, as far as
/// the well's edge and the room of the other figure let it.
fn figures(bounds: Rectangle, ends: [f64; 2], widths: [f32; 2], most: f32) -> [Figure; 2] {
    let [low, high] = across_well(bounds, ends);
    let (left, right) = (bounds.x + EDGE, bounds.x + bounds.width - EDGE);
    let height = FIGURES.min(bounds.height);
    let at = |x: f32, width: f32, side: Horizontal| {
        let corner = Point::new(x, bounds.center_y() - height / 2.0);
        Figure {
            area: Rectangle::new(corner, Size::new(width, height)),
            side,
        }
    };
    let [first, second] = widths;
    let before = (low - BESIDE).min(right - most) - first;
    let after = (high + BESIDE).max(left + most);
    [
        if before >= left {
            at(before, first, Horizontal::Right)
        } else {
            at(left, first, Horizontal::Left)
        },
        if after + second <= right {
            at(after, second, Horizontal::Left)
        } else {
            at(right - second, second, Horizontal::Right)
        },
    ]
}

/// The bar from the one of `ends` to the other in the well that fills `bounds`, with their caps.
fn window(
    frame: &mut Frame,
    bounds: Rectangle,
    ends: [f64; 2],
    bar: Color,
    cap: impl Fn(Grip) -> Color,
    figures: &[Rectangle],
) {
    let (top, height) = (bounds.y + EDGE, (bounds.height - 2.0 * EDGE).max(0.0));
    let [low, high] = across_well(bounds, ends);
    frame.fill_rectangle(Point::new(low, top), Size::new(high - low, height), bar);
    // The two caps stand within the well, also with the ends together at a limit.
    let (left, right) = (bounds.x + EDGE, bounds.x + EDGE + room(bounds) - CAP);
    let places = [low.min(right), (high - CAP).max(left)];
    for (at, grip) in places.into_iter().zip([Grip::Low, Grip::High]) {
        // A cap stops above and below a figure over it, which it would run through.
        let over = |text: &&Rectangle| text.x < at + CAP && at < text.x + text.width;
        let Some(text) = figures.iter().find(over) else {
            frame.fill_rectangle(Point::new(at, top), Size::new(CAP, height), cap(grip));
            continue;
        };
        for (from, to) in [(top, text.y), (text.y + text.height, top + height)] {
            let size = Size::new(CAP, (to - from).max(0.0));
            frame.fill_rectangle(Point::new(at, from), size, cap(grip));
        }
    }
}

/// The empty well, for a view that isn't the control.
pub(crate) fn ground(frame: &mut Frame, bounds: Rectangle, theme: &Theme) {
    let corner = detail::CORNER_CONTROL;
    frame.fill_rounded(bounds, corner, theme.fader_well);
    frame.outline_inner_half(bounds, corner, theme.fader_edge, 1.0);
}

/// The window from the one of `ends` to the other on that ground.
pub(crate) fn picture(frame: &mut Frame, bounds: Rectangle, theme: &Theme, ends: [f64; 2]) {
    window(
        frame,
        bounds,
        ends,
        theme.value_bar,
        |_| theme.value_ink,
        &[],
    );
}

/// The thirds Map Mode maps, relative to a control of `size`: low, the slide and high. A line parts them.
pub(crate) fn thirds(size: Size) -> [Rectangle; 3] {
    let width = ((size.width - 2.0) / 3.0).floor();
    let third =
        |at: f32, width: f32| Rectangle::new(Point::new(at, 0.0), Size::new(width, size.height));
    let middle = size.width - 2.0 * (width + 1.0);
    [
        third(0.0, width),
        third(width + 1.0, middle),
        third(size.width - width, width),
    ]
}

impl Span {
    fn draw(&self, frame: &mut Frame, bounds: Rectangle, look: &Look, theme: &Theme, held: Held) {
        let corner = detail::CORNER_CONTROL;
        frame.fill_rounded(bounds, corner, look.fill);
        let (top, height) = (bounds.y + EDGE, (bounds.height - 2.0 * EDGE).max(0.0));
        let places = self.figure_places(bounds);
        let shown = (places.into_iter().zip(self.texts(bounds)).zip(self.drawn))
            .filter_map(|(at, drawn)| drawn.then_some(at));
        let shown: Vec<(Figure, String)> = shown.collect();
        let written = |(figure, _): &(Figure, String)| Rectangle {
            x: figure.area.x + FIGURE_PADDING,
            width: figure.area.width - 2.0 * FIGURE_PADDING,
            ..figure.area
        };
        let written: Vec<Rectangle> = shown.iter().map(written).collect();
        let cap = |grip| match held {
            Held::Off => blend(look.accent, theme.control_foreground, OFF_CAP),
            Held::By(taken) if taken == grip => theme.well_held,
            _ => theme.value_ink,
        };
        window(frame, bounds, self.ends, look.accent, cap, &written);
        if let Some(clip) = self.clip {
            let [from, to] = across_well(bounds, clip);
            frame.fill_rectangle(
                Point::new(from, top + height - FOOT),
                Size::new((to - from).max(EDGE), FOOT),
                theme.path_parent,
            );
        }
        frame.outline_inner_half(bounds, corner, look.frame, 1.0);
        let [low, high] = across_well(bounds, self.ends);
        for (figure, content) in shown {
            let area = figure.area;
            let from = match figure.side {
                Horizontal::Right => {
                    area.x + area.width - FIGURE_PADDING - width_kept(&content, face())
                }
                _ => area.x + FIGURE_PADDING,
            };
            let mut write = |content: String, x: f32, color: Color| {
                frame.fill_text(Text {
                    content,
                    position: Point::new(x, area.center_y()),
                    color,
                    size: (detail::COMPACT_TEXT_SIZE as f32).into(),
                    align_y: iced::alignment::Vertical::Center,
                    ..Text::default()
                });
            };
            for (content, x, on_bar) in inked(content, from, [low, high]) {
                let ink = if on_bar && !matches!(held, Held::Off) {
                    theme.control_on_foreground
                } else {
                    look.ink
                };
                write(content, x, ink);
            }
        }
    }

    /// The figures as they fit.
    fn texts(&self, bounds: Rectangle) -> [String; 2] {
        let most = most(bounds, self.room);
        self.figures.each_ref().map(|text| fitted(text, most))
    }

    /// Where the figures stand, drawn here or not.
    pub(crate) fn figure_places(&self, bounds: Rectangle) -> [Figure; 2] {
        let most = most(bounds, self.room);
        let widths = self.texts(bounds).map(|text| figure_width(&text).min(most));
        figures(bounds, self.ends, widths, most)
    }

    /// The figure under `point`.
    fn figure_at(&self, bounds: Rectangle, point: Point) -> Option<usize> {
        let places = self.figure_places(bounds);
        (0..2).find(|&at| self.drawn[at] && places[at].area.contains(point))
    }

    /// What `grip` moves now, and how far down and up it can go.
    fn track(&self, grip: Grip) -> (f64, [f64; 2]) {
        let [low, high] = self.ends;
        match grip {
            Grip::Low => (low, [0.0, high]),
            Grip::High => (high, [low, 1.0]),
            Grip::Slide => (low, [0.0, (1.0 - (high - low)).max(0.0)]),
        }
    }
}

/// How a hand has the control, for its caps.
#[derive(Clone, Copy)]
enum Held {
    Off,
    No,
    By(Grip),
}

fn set(grip: Grip, at: f64, width: f64) -> Set {
    match grip {
        Grip::Low => Set::Low(at),
        Grip::High => Set::High(at),
        Grip::Slide => Set::Slide { low: at, width },
    }
}

pub(super) struct Hosted<F, G, H, N, Key: ControlKey> {
    pub control: Control<Span, Key>,
    pub theme: Theme,
    pub focused: bool,
    pub shift: bool,
    /// Whether a hand may take it: not in Map Mode.
    pub live: bool,
    pub on_change: F,
    pub on_release: G,
    /// A press, and what it took.
    pub on_grip: H,
    /// A click on the figure of an end, low 0 and high 1.
    pub on_figure: N,
}

pub(super) struct Hand<Key> {
    id: Option<ControlId<Key>>,
    /// What the last press took, which the arrow keys move.
    grip: Grip,
    dragging: Option<Movement>,
    click: super::double_click::Presses,
    modifiers: keyboard::Modifiers,
    key: Option<HeldKey>,
}

impl<Key> Default for Hand<Key> {
    fn default() -> Self {
        Self {
            id: None,
            grip: Grip::default(),
            dragging: None,
            click: Default::default(),
            modifiers: keyboard::Modifiers::NONE,
            key: None,
        }
    }
}

/// An arrow key held down, and where it has taken what it moves.
#[derive(Clone, Copy)]
struct HeldKey {
    key: Named,
    at: f64,
    width: f64,
}

struct Movement {
    x: f32,
    room: f32,
    initial: f64,
    exact: f64,
    at: f64,
    width: f64,
    changed: bool,
    /// The figure under the press.
    figure: Option<usize>,
}

impl Movement {
    /// Follows the pointer to `x` between `limits`, and says whether the value moved. Past a limit the
    /// pointer turns it round at once, as a slider's does.
    fn move_to(&mut self, x: f32, limits: [f64; 2], fine: bool) -> bool {
        if self.room <= 0.0 {
            return false;
        }
        let pace = if fine { FINE_FACTOR } else { 1.0 };
        let [least, most] = limits;
        self.exact += f64::from((x - self.x) / self.room) * pace;
        self.exact = self.exact.max(least).min(most);
        self.x = x;
        let at = if self.exact <= least || self.exact >= most {
            self.exact
        } else {
            let steps = ((self.exact - self.initial) * STEPS).round() / STEPS;
            (self.initial + steps).max(least).min(most)
        };
        let moved = at != self.at;
        self.at = at;
        self.changed |= moved;
        moved
    }
}

impl<F, G, H, N, Key: ControlKey> Hosted<F, G, H, N, Key> {
    /// Ends what the hand was doing where it stands, as letting go does: the window lost the keyboard, or
    /// Map Mode came on.
    fn cut_short<M>(&self, state: &mut Hand<Key>) -> Option<canvas::Action<M>>
    where
        G: Fn(Set) -> M,
    {
        let held = state.key.take().map(|key| (key.at, key.width));
        let drag = state.dragging.take().filter(|drag| drag.changed);
        let (at, width) = drag.map(|drag| (drag.at, drag.width)).or(held)?;
        let set = set(state.grip, at, width);
        Some(canvas::Action::publish((self.on_release)(set)))
    }

    /// Up and Down on a selected span: a held key is one gesture.
    fn keys<M>(&self, state: &mut Hand<Key>, event: &canvas::Event) -> Option<canvas::Action<M>>
    where
        F: Fn(Set) -> M,
        G: Fn(Set) -> M,
    {
        let left = |grip: Grip, key: HeldKey| (self.on_release)(set(grip, key.at, key.width));
        let blurred = matches!(event, canvas::Event::Window(iced::window::Event::Unfocused));
        if !self.focused || blurred {
            let key = state.key.take()?;
            return Some(canvas::Action::publish(left(state.grip, key)));
        }
        match event {
            canvas::Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                repeat,
                ..
            }) => {
                let up = arrow(key, *modifiers)?;
                // A repeat of a key that went down elsewhere starts nothing.
                if state.dragging.is_some() || (*repeat && state.key.is_none()) {
                    return Some(canvas::Action::capture());
                }
                let span = &self.control.kind;
                let (now, [least, most]) = span.track(state.grip);
                let now = state.key.map_or(now, |key| key.at);
                let width = span.ends[1] - span.ends[0];
                let width = state.key.map_or(width, |key| key.width);
                let next = span.nudge.next(now, up, modifiers.shift());
                let next = next.max(least).min(most);
                state.key = Some(HeldKey {
                    key: if up { Named::ArrowUp } else { Named::ArrowDown },
                    at: next,
                    width,
                });
                if next == now {
                    return Some(canvas::Action::capture());
                }
                let set = set(state.grip, next, width);
                Some(canvas::Action::publish((self.on_change)(set)).and_capture())
            }
            canvas::Event::Keyboard(keyboard::Event::KeyReleased {
                key: KeyName::Named(key),
                ..
            }) if state.key.is_some_and(|held| held.key == *key) => {
                let key = state.key.take()?;
                Some(canvas::Action::publish(left(state.grip, key)).and_capture())
            }
            _ => None,
        }
    }
}

impl<M, F, G, H, N, Key: ControlKey> Program<M> for Hosted<F, G, H, N, Key>
where
    F: Fn(Set) -> M,
    G: Fn(Set) -> M,
    H: Fn(Grip) -> M,
    N: Fn(usize) -> M,
{
    type State = Hand<Key>;

    fn update(
        &self,
        state: &mut Hand<Key>,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<M>> {
        if state.id != Some(self.control.id) {
            *state = Hand::default();
            state.id = Some(self.control.id);
        }
        if !self.control.state.enabled || !self.live {
            return self.cut_short(state);
        }
        if let Some(action) = self.keys(state, event) {
            return Some(action);
        }
        let span = &self.control.kind;
        let taken = |grip: Grip, drag: &Movement| set(grip, drag.at, drag.width);
        match event {
            canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
                None
            }
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if cursor.is_over(bounds) =>
            {
                let position = cursor.position()?;
                if state.click.register(position) {
                    state.dragging = None;
                    return Some(
                        canvas::Action::publish((self.on_release)(Set::Home)).and_capture(),
                    );
                }
                state.modifiers = if self.shift {
                    keyboard::Modifiers::SHIFT
                } else {
                    keyboard::Modifiers::NONE
                };
                state.grip = grip(bounds, span.ends, position.x);
                let (from, _) = span.track(state.grip);
                state.dragging = Some(Movement {
                    x: position.x,
                    room: room(bounds),
                    initial: from,
                    exact: from,
                    at: from,
                    width: span.ends[1] - span.ends[0],
                    changed: false,
                    figure: span.figure_at(bounds, position),
                });
                Some(canvas::Action::publish((self.on_grip)(state.grip)).and_capture())
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) if state.dragging.is_some() => {
                // The coordinates of the press, also outside the well and inside a scrolled chain.
                let position = cursor.land().position()?;
                let (_, limits) = span.track(state.grip);
                let drag = state.dragging.as_mut()?;
                if !drag.move_to(position.x, limits, state.modifiers.shift()) {
                    return Some(canvas::Action::capture());
                }
                let set = taken(state.grip, drag);
                Some(canvas::Action::publish((self.on_change)(set)).and_capture())
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.dragging.is_some() =>
            {
                let drag = state.dragging.take()?;
                Some(match drag.figure {
                    _ if drag.changed => {
                        let set = taken(state.grip, &drag);
                        canvas::Action::publish((self.on_release)(set)).and_capture()
                    }
                    Some(at) => canvas::Action::publish((self.on_figure)(at)).and_capture(),
                    None => canvas::Action::request_redraw().and_capture(),
                })
            }
            canvas::Event::Window(iced::window::Event::Unfocused) => {
                state.modifiers = keyboard::Modifiers::NONE;
                self.cut_short(state)
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &Hand<Key>,
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, self.theme.pixels, bounds.size());
        let own = self.control.state;
        let held = if own.inactive || !own.enabled {
            Held::Off
        } else if state.dragging.is_some() || state.key.is_some() {
            Held::By(state.grip)
        } else {
            Held::No
        };
        let span = &self.control.kind;
        let look = span.look(&self.theme, own, Interaction::Idle);
        let area = Rectangle::with_size(bounds.size());
        span.draw(&mut frame, area, &look, &self.theme, held);
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests;
