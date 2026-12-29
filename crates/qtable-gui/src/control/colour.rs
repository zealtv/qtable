//! The parts a colour is picked with: a field of hues across and saturation up, a strip for brightness
//! and one for alpha, a palette of chips, and a bar that shows the colour. The face, the popup a bar opens
//! and any later place put the same parts together.
//!
//! A press on the field or a strip puts the handle under the pointer, with Shift too, and a drag goes on from
//! there; Shift makes it fine. A press on the handle itself leaves it where it is and takes it from there, so
//! it doesn't twitch (decided 2026-12-29). A second press of a double click asks for the default. Each part
//! publishes the whole colour with its own part changed; the caller turns it into the arguments' numbers.
//!
//! Picked colours are data: every theme draws them alike, and what stands on them too. Only a frame round
//! them (`Theme::mark`) belongs to a theme. A device that is off veils them toward the body, still told
//! apart.
use super::adjustment::{FINE_FACTOR, arrow, axis_arrow};
use super::colour_path::{Course, Kept};
use super::theme::{BOARD, OVER_COLOUR, blend, faded, picked};
use super::{Control, ControlKind, Interaction, Look, Nudge, SizeRole, State, Theme};
use crate::control::pixels::Frame;
use crate::control_focus::{ControlId, ControlKey};
use iced::keyboard::{self, Key as KeyName, key::Named};
use iced::widget::canvas::{self, Path, Program, Stroke};
use iced::{Color, Point, Rectangle, Renderer, Size, mouse};
use qtable_engine::model::{PALETTE_COLOURS, PickedColour};
use ramp::{Ramp, Toward};
use std::rc::Rc;

mod ramp;

/// Between the parts of a picker.
pub(crate) const GAP: f32 = 4.0;
/// The heights of a strip, and of the chips under a picker.
pub(crate) const STRIP: f32 = 10.0;
pub(crate) const CHIPS: f32 = 11.0;
/// Between two chips.
const CHIP_GAP: f32 = 2.0;
/// Fractions are reported in steps of this part of the range, as a slider's are.
const STEPS: f64 = 1000.0;
/// How far a device that is off takes a colour toward its ground.
const VEIL: f32 = 0.7;
/// The width of a strip's mark, its dark edges included.
const MARK: f32 = 5.0;
/// The radius of the handle's ring, and how dark the inside of it may get.
const HANDLE: f32 = 3.5;
const DARKEST: f64 = 0.25;
/// How much of its ink what the clip does keeps, over the colours.
const CLIP: f32 = super::colour_path::INK;
/// The clip's colour at the foot of a bar, under a line that parts it from the hand's.
const FOOT: f32 = 4.0;
/// A field of the board a clear colour shows.
const CHECK: f32 = 5.0;

/// What a hand on the field or a strip asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Picked {
    Change(PickedColour),
    /// The end of it.
    Release(PickedColour),
    /// The default, of the whole colour.
    Home,
}

/// What a hand on the chips asks for, each named by its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Chipped {
    /// Its colour; the end of it when `true`.
    Take(usize, bool),
    /// An empty one, to be given the colour of now.
    Fill(usize),
    Menu(usize),
}

/// Which part of a colour a control sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// Hue across and saturation up.
    Field,
    Brightness,
    Alpha,
}

impl Part {
    /// Its value or two, each from 0 to 1: across, then up.
    fn of(self, colour: PickedColour) -> [f64; 2] {
        match self {
            Self::Field => [colour.hue / 360.0, colour.saturation],
            Self::Brightness => [colour.brightness, 0.0],
            Self::Alpha => [colour.alpha, 0.0],
        }
    }

    /// `colour` with it changed.
    fn into(self, colour: PickedColour, [across, up]: [f64; 2]) -> PickedColour {
        match self {
            Self::Field => PickedColour {
                hue: across * 360.0,
                saturation: up,
                ..colour
            },
            Self::Brightness => PickedColour {
                brightness: across,
                ..colour
            },
            Self::Alpha => PickedColour {
                alpha: across,
                ..colour
            },
        }
    }

    /// The arrow key `key`: which of its values it steps, whether up, and the key. A strip goes by Up and
    /// Down, as a slider does.
    fn arrow(self, key: &KeyName, modifiers: keyboard::Modifiers) -> Option<(usize, bool, Named)> {
        match self {
            Self::Field => axis_arrow(key, modifiers),
            Self::Brightness | Self::Alpha => {
                arrow(key, modifiers)?;
                axis_arrow(key, modifiers).map(|(_, up, name)| (0, up, name))
            }
        }
    }

    /// The step from `now`: a hundredth, and the hues go round.
    fn step(self, axis: usize, now: f64, up: bool, fine: bool) -> f64 {
        const ROUND: Nudge = Nudge::continuous(-1.0, 2.0, 0.01);
        if self == Self::Field && axis == 0 {
            ROUND.next(now, up, fine).rem_euclid(1.0)
        } else {
            Nudge::NORMALIZED.next(now, up, fine)
        }
    }
}

/// One part of a colour, over the colour it belongs to.
#[derive(Clone, Debug)]
pub(crate) struct Picker {
    pub part: Part,
    pub colour: PickedColour,
    /// Where the clip has gone on to while a hand holds the colour.
    pub clip: Option<PickedColour>,
    /// The way a clip's colours go, drawn over the field.
    pub course: Option<Rc<Course>>,
    /// Whether it stands on a popup's ground, not on a body's (`frame_on`).
    pub in_popup: bool,
}

/// The paint of `colour`, veiled where its device is off.
fn paint(theme: &Theme, state: State, colour: PickedColour) -> Color {
    solid(theme, state.inactive || !state.enabled, colour)
}

/// The same, for a widget that is no canvas.
pub(crate) fn solid(theme: &Theme, veiled: bool, colour: PickedColour) -> Color {
    let ink = picked(colour.rgb());
    if veiled {
        blend(ink, theme.detail_view_background, VEIL)
    } else {
        ink
    }
}

/// The frame round a picked colour: the theme's own, if it has one. Dark has none, as every colour is told
/// from a body by itself. Its popups are nearly black, so there it takes the quiet ink.
fn frame_on(theme: &Theme, in_popup: bool) -> Option<Color> {
    theme.mark().or(in_popup.then_some(theme.label_ink))
}

fn outline(frame: &mut Frame, bounds: Rectangle, ink: Color) {
    let line = frame.pixels().line(1.0);
    frame.outline(bounds.shrink(line / 2.0), ink, 1.0);
}

/// A theme's frame round a picked colour on a body, inside `bounds`.
pub(crate) fn framed(frame: &mut Frame, theme: &Theme, bounds: Rectangle) {
    if let Some(ink) = frame_on(theme, false) {
        outline(frame, bounds, ink);
    }
}

/// The board under a clear colour.
pub(crate) fn board(frame: &mut Frame, area: Rectangle) {
    let [light, dark] = BOARD;
    frame.with_clip(area, |frame| {
        frame.fill_area(area, light);
        let (across, down) = (area.width / CHECK, area.height / CHECK);
        for row in 0..down.ceil() as usize {
            for column in (row % 2..across.ceil() as usize).step_by(2) {
                let at = Point::new(area.x + column as f32 * CHECK, area.y + row as f32 * CHECK);
                // Cut here too: the software renderer cuts no shape to a clip.
                let check = Rectangle::new(at, Size::new(CHECK, CHECK));
                if let Some(check) = check.intersection(&area) {
                    frame.fill_area(check, dark);
                }
            }
        }
    });
}

/// The hues of the wheel, 0 at the foot of `area` and 360 at its top.
pub(crate) fn wheel(frame: &mut Frame, area: Rectangle) {
    let toward = Toward::Top;
    Ramp { area, toward }.even(frame, hues());
}

/// The full colours round the wheel, by their part of the way.
fn hues() -> impl Iterator<Item = (f32, Color)> {
    (0..=6).map(|sixth| {
        let hue = PickedColour::new(f64::from(sixth) * 60.0, 1.0, 1.0);
        (sixth as f32 / 6.0, picked(hue.rgb()))
    })
}

impl Picker {
    /// Where the part's value stands in `area`.
    fn place(&self, area: Rectangle, colour: PickedColour) -> Point {
        let [across, up] = self.part.of(colour).map(|part| part.clamp(0.0, 1.0) as f32);
        Point::new(
            area.x + across * area.width,
            area.y + (1.0 - up) * area.height,
        )
    }

    /// Where the handle is drawn on the field: whole at every edge, as a strip's mark is.
    fn handle_place(&self, area: Rectangle) -> Point {
        let whole = area.shrink(HANDLE + 1.5);
        let at = self.place(area, self.colour);
        Point::new(
            at.x.clamp(whole.x, whole.x + whole.width.max(0.0)),
            at.y.clamp(whole.y, whole.y + whole.height.max(0.0)),
        )
    }

    /// The left of a strip's mark for `colour`, whole at both ends.
    fn mark_left(&self, area: Rectangle, colour: PickedColour, width: f32) -> f32 {
        let left = self.place(area, colour).x - width / 2.0;
        let left = left.clamp(area.x, (area.x + area.width - width).max(area.x));
        left.round()
    }

    /// The part's value, or two, that a press at `point` asks for. None where it is on the handle, which then
    /// stays under the pointer where it was taken.
    fn pressed(&self, area: Rectangle, point: Point) -> Option<[f64; 2]> {
        let on_handle = match self.part {
            Part::Field => self.handle_place(area).distance(point) <= HANDLE + 1.0,
            Part::Brightness | Part::Alpha => {
                let left = self.mark_left(area, self.colour, MARK);
                (left..=left + MARK).contains(&point.x)
            }
        };
        if on_handle || area.width <= 0.0 || area.height <= 0.0 {
            return None;
        }
        let across = f64::from((point.x - area.x) / area.width);
        let up = f64::from(1.0 - (point.y - area.y) / area.height);
        Some(match self.part {
            Part::Field => [across, up],
            Part::Brightness | Part::Alpha => [across, 0.0],
        })
    }

    /// The field's colours.
    fn field(&self, frame: &mut Frame, area: Rectangle, theme: &Theme, state: State) {
        let [white, black] = OVER_COLOUR;
        let toward = |toward| Ramp { area, toward };
        toward(Toward::Right).even(frame, hues());
        toward(Toward::Foot).fade_in(frame, white);
        frame.fill_area(area, faded(black, 1.0 - self.colour.brightness as f32));
        veil(frame, area, theme, state);
    }

    /// The handle on the field, and the clip's mark.
    fn handle(&self, frame: &mut Frame, area: Rectangle, theme: &Theme, state: State) {
        let [white, black] = OVER_COLOUR;
        let hair = frame.pixels().line(1.0);
        let mut ring = |at: Point, radius: f32, ink: Color| {
            let line = Stroke::default().with_color(ink).with_width(hair);
            frame.stroke(&Path::circle(at, radius), line);
        };
        if let Some(clip) = self.clip {
            ring(self.place(area, clip), HANDLE, faded(black, CLIP));
        }
        let at = self.handle_place(area);
        ring(at, HANDLE + 1.0, black);
        ring(at, HANDLE, white);
        let inside = PickedColour {
            brightness: self.colour.brightness.max(DARKEST),
            ..self.colour
        };
        let inside = paint(theme, state, inside);
        frame.fill(&Path::circle(at, HANDLE - 0.5), inside);
    }

    fn strip(&self, frame: &mut Frame, area: Rectangle, theme: &Theme, state: State) {
        let [white, black] = OVER_COLOUR;
        let full = |colour: PickedColour| picked(colour.rgb());
        let toward = Toward::Right;
        let ramp = Ramp { area, toward };
        if self.part == Part::Alpha {
            board(frame, area);
            ramp.fade_in(frame, full(self.colour));
        } else {
            let brightest = PickedColour {
                brightness: 1.0,
                ..self.colour
            };
            ramp.even(frame, [(0.0, black), (1.0, full(brightest))]);
        }
        veil(frame, area, theme, state);
        let mut mark = |colour, width: f32, ink| {
            let left = self.mark_left(area, colour, width);
            let mark = Rectangle::new(Point::new(left, area.y), Size::new(width, area.height));
            frame.fill_area(mark, ink);
        };
        if let Some(clip) = self.clip {
            mark(clip, 1.0, faded(black, CLIP));
        }
        mark(self.colour, MARK, black);
        mark(self.colour, 3.0, white);
    }
}

fn veil(frame: &mut Frame, area: Rectangle, theme: &Theme, state: State) {
    if state.inactive || !state.enabled {
        frame.fill_area(area, faded(theme.detail_view_background, VEIL));
    }
}

/// The colour as a bar. Its right half shows how clear it is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bar {
    pub colour: PickedColour,
    /// The clip's colour, which goes on at the bar's foot while a hand holds this one.
    pub clip: Option<PickedColour>,
}

impl Bar {
    pub(crate) fn draw(self, frame: &mut Frame, area: Rectangle, theme: &Theme, state: State) {
        let ink = paint(theme, state, self.colour);
        frame.fill_area(area, ink);
        if self.colour.alpha < 1.0 {
            let left = (area.width / 2.0).round();
            let clear = Rectangle {
                x: area.x + left,
                width: area.width - left,
                ..area
            };
            board(frame, clear);
            veil(frame, clear, theme, state);
            frame.fill_area(clear, faded(ink, self.colour.alpha.max(0.0) as f32));
        }
        if let Some(clip) = self.clip {
            let line = frame.pixels().line(1.0);
            let foot = Rectangle {
                y: area.y + area.height - FOOT,
                height: FOOT,
                ..area
            };
            let part = Rectangle {
                y: foot.y - line,
                height: line,
                ..area
            };
            frame.fill_area(part, theme.fader_edge);
            frame.fill_area(foot, paint(theme, state, clip));
        }
        framed(frame, theme, area);
    }
}

/// `size` parted across into `count`, for what Map Mode maps on it.
pub(crate) fn parted(size: Size, count: usize) -> Vec<Rectangle> {
    let edge = |at: usize| (size.width * at as f32 / count.max(1) as f32).round();
    let part = |at: usize| {
        let gap = if at + 1 < count { 1.0 } else { 0.0 };
        let (left, right) = (edge(at), edge(at + 1) - gap);
        Rectangle::new(Point::new(left, 0.0), Size::new(right - left, size.height))
    };
    (0..count).map(part).collect()
}

/// `size` parted into an upper and a lower half, for what Map Mode maps on it.
pub(crate) fn halves(size: Size) -> [Rectangle; 2] {
    let middle = (size.height / 2.0).round();
    let part = |top: f32, foot: f32| {
        Rectangle::new(Point::new(0.0, top), Size::new(size.width, foot - top))
    };
    [part(0.0, middle - 1.0), part(middle, size.height)]
}

/// The palette: a chip for each place, in a row.
#[derive(Clone, Debug)]
pub(crate) struct Chips {
    pub palette: Vec<Option<PickedColour>>,
    /// The chip whose colour this is.
    pub lit: Option<usize>,
    /// The chip a hand took last, which the arrow keys go on from.
    pub chosen: usize,
    /// Whether they stand on a popup's ground, not on a body's (`frame_on`).
    pub in_popup: bool,
}

impl Chips {
    fn at(&self, place: usize) -> Option<PickedColour> {
        self.palette.get(place).copied().flatten()
    }

    /// The next chip from `place` with a colour.
    fn next(&self, place: usize, right: bool) -> Option<usize> {
        let mut ahead = place + 1..PALETTE_COLOURS;
        let mut behind = (0..place).rev();
        let filled = |place: &usize| self.at(*place).is_some();
        if right {
            ahead.find(filled)
        } else {
            behind.find(filled)
        }
    }

    fn draw(&self, frame: &mut Frame, area: Rectangle, theme: &Theme, state: State, focus: bool) {
        let ink = frame_on(theme, self.in_popup);
        for (place, chip) in chips(area).into_iter().enumerate() {
            // An empty one is nothing but its edge.
            let mut edge = Some(ink.unwrap_or(theme.fader_edge));
            if let Some(colour) = self.at(place) {
                frame.fill_area(chip, paint(theme, state, colour));
                edge = ink;
            }
            if focus && place == self.chosen {
                edge = Some(theme.focus_stroke);
            } else if self.lit == Some(place) {
                edge = Some(theme.control_foreground);
            }
            if let Some(edge) = edge {
                outline(frame, chip, edge);
            }
        }
    }
}

/// Where each chip stands in `area`.
pub(crate) fn chips(area: Rectangle) -> [Rectangle; PALETTE_COLOURS] {
    let room = area.width + CHIP_GAP;
    let edge = |at: usize| (room * at as f32 / PALETTE_COLOURS as f32).round();
    std::array::from_fn(|at| Rectangle {
        x: area.x + edge(at),
        width: edge(at + 1) - edge(at) - CHIP_GAP,
        ..area
    })
}

/// Each draws its own colours, and fills the room it is given.
macro_rules! plain_kind {
    ($kind:ty) => {
        impl ControlKind for $kind {
            fn look(&self, theme: &Theme, _: State, _: Interaction) -> Look {
                Look {
                    fill: theme.field_background,
                    ink: theme.control_foreground,
                    frame: theme.fader_edge,
                    accent: theme.control_foreground,
                }
            }

            fn role(&self) -> SizeRole {
                SizeRole::Fill
            }
        }
    };
}
plain_kind!(Picker);
plain_kind!(Bar);
plain_kind!(Chips);

pub(super) struct PickerHost<F, Key: ControlKey> {
    pub control: Control<Picker, Key>,
    pub theme: Theme,
    pub focused: bool,
    pub shift: bool,
    /// Whether a hand may take it: not in Map Mode.
    pub live: bool,
    pub on_pick: F,
}

pub(super) struct Hand<Key> {
    id: Option<ControlId<Key>>,
    dragging: Option<Movement>,
    click: super::double_click::Presses,
    modifiers: keyboard::Modifiers,
    /// The arrow key held on each of the part's values, and where it has taken that value.
    keys: [Option<(Named, f64)>; 2],
    course: Kept,
}

impl<Key> Default for Hand<Key> {
    fn default() -> Self {
        Self {
            id: None,
            dragging: None,
            click: Default::default(),
            modifiers: keyboard::Modifiers::NONE,
            keys: [None; 2],
            course: Kept::default(),
        }
    }
}

struct Movement {
    pointer: Point,
    /// The room at the press: a face laid out anew under the drag doesn't move the value.
    room: Size,
    initial: [f64; 2],
    exact: [f64; 2],
    at: [f64; 2],
    changed: bool,
}

impl Movement {
    /// From where the handle is, `from`, or from where a press beside it puts it, which is a change.
    fn new(pointer: Point, room: Size, from: [f64; 2], pressed: Option<[f64; 2]>) -> Self {
        let mut movement = Self {
            pointer,
            room,
            initial: from,
            exact: from,
            at: from,
            changed: pressed.is_some(),
        };
        if let Some(pressed) = pressed {
            // Steps counted from the range's own ends, so the same place gives the same number.
            movement.initial = [0.0; 2];
            movement.exact = pressed;
            movement.at = movement.stepped();
        }
        movement
    }

    fn stepped(&self) -> [f64; 2] {
        std::array::from_fn(|axis| {
            let (from, exact) = (self.initial[axis], self.exact[axis]);
            if exact <= 0.0 || exact >= 1.0 {
                exact.clamp(0.0, 1.0)
            } else {
                (from + ((exact - from) * STEPS).round() / STEPS).clamp(0.0, 1.0)
            }
        })
    }

    /// Follows the pointer to `to`, and says whether the value moved. The handle is under the pointer, so past
    /// an edge it waits there for the pointer to come back to it.
    fn move_to(&mut self, to: Point, fine: bool) -> bool {
        if self.room.width <= 0.0 || self.room.height <= 0.0 {
            return false;
        }
        let pace = if fine { FINE_FACTOR } else { 1.0 };
        let by = [
            f64::from((to.x - self.pointer.x) / self.room.width) * pace,
            f64::from((self.pointer.y - to.y) / self.room.height) * pace,
        ];
        self.pointer = to;
        for (exact, by) in self.exact.iter_mut().zip(by) {
            *exact += by;
        }
        let at = self.stepped();
        let moved = at != self.at;
        self.at = at;
        self.changed |= moved;
        moved
    }
}

impl<F, Key: ControlKey> PickerHost<F, Key> {
    fn colour(&self, at: [f64; 2]) -> PickedColour {
        self.control.kind.part.into(self.control.kind.colour, at)
    }

    /// The colour the held keys have made.
    fn held(&self, keys: [Option<(Named, f64)>; 2]) -> PickedColour {
        let now = self.control.kind.part.of(self.control.kind.colour);
        self.colour(std::array::from_fn(|axis| {
            keys[axis].map_or(now[axis], |(_, value)| value)
        }))
    }

    /// Ends what the hand was doing where it stands, as letting go does: the window lost the keyboard, or
    /// Map Mode came on.
    fn cut_short<M>(&self, state: &mut Hand<Key>) -> Option<canvas::Action<M>>
    where
        F: Fn(Picked) -> M,
    {
        let held = std::mem::take(&mut state.keys);
        let drag = state.dragging.take().filter(|drag| drag.changed);
        let colour = match drag {
            Some(drag) => self.colour(drag.at),
            None if held != [None; 2] => self.held(held),
            None => return None,
        };
        Some(canvas::Action::publish((self.on_pick)(Picked::Release(
            colour,
        ))))
    }

    /// The arrow keys on a selected part: each held key is one gesture, ended as it comes up.
    fn keys<M>(&self, state: &mut Hand<Key>, event: &canvas::Event) -> Option<canvas::Action<M>>
    where
        F: Fn(Picked) -> M,
    {
        let release = |colour| canvas::Action::publish((self.on_pick)(Picked::Release(colour)));
        let blurred = matches!(event, canvas::Event::Window(iced::window::Event::Unfocused));
        if !self.focused || blurred {
            let held = std::mem::take(&mut state.keys);
            return (held != [None; 2]).then(|| release(self.held(held)));
        }
        match event {
            canvas::Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                repeat,
                ..
            }) => {
                let part = self.control.kind.part;
                let (axis, up, name) = part.arrow(key, *modifiers)?;
                // A repeat of a key that went down elsewhere starts nothing.
                if state.dragging.is_some() || (*repeat && state.keys[axis].is_none()) {
                    return Some(canvas::Action::capture());
                }
                let now = part.of(self.control.kind.colour)[axis];
                let now = state.keys[axis].map_or(now, |(_, value)| value);
                let next = part.step(axis, now, up, modifiers.shift());
                state.keys[axis] = Some((name, next));
                if next == now {
                    return Some(canvas::Action::capture());
                }
                let colour = Picked::Change(self.held(state.keys));
                Some(canvas::Action::publish((self.on_pick)(colour)).and_capture())
            }
            canvas::Event::Keyboard(keyboard::Event::KeyReleased {
                key: KeyName::Named(key),
                ..
            }) => {
                let axis = (0..2).find(|&axis| state.keys[axis].is_some_and(|(k, _)| k == *key))?;
                let colour = self.held(state.keys);
                state.keys[axis] = None;
                Some(release(colour).and_capture())
            }
            _ => None,
        }
    }
}

impl<M, F: Fn(Picked) -> M, Key: ControlKey> Program<M> for PickerHost<F, Key> {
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
                    let home = (self.on_pick)(Picked::Home);
                    return Some(canvas::Action::publish(home).and_capture());
                }
                state.modifiers = if self.shift {
                    keyboard::Modifiers::SHIFT
                } else {
                    keyboard::Modifiers::NONE
                };
                let picker = &self.control.kind;
                let from = picker.part.of(picker.colour);
                let pressed = picker.pressed(bounds, position);
                let drag = Movement::new(position, bounds.size(), from, pressed);
                let colour = drag.changed.then(|| Picked::Change(self.colour(drag.at)));
                state.dragging = Some(drag);
                Some(match colour {
                    Some(colour) => canvas::Action::publish((self.on_pick)(colour)).and_capture(),
                    None => canvas::Action::capture(),
                })
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) if state.dragging.is_some() => {
                // The coordinates of the press, also outside the part and inside a scrolled chain.
                let position = cursor.land().position()?;
                let drag = state.dragging.as_mut()?;
                if !drag.move_to(position, state.modifiers.shift()) {
                    return Some(canvas::Action::capture());
                }
                let colour = Picked::Change(self.colour(drag.at));
                Some(canvas::Action::publish((self.on_pick)(colour)).and_capture())
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.dragging.is_some() =>
            {
                let drag = state.dragging.take()?;
                Some(if drag.changed {
                    let colour = Picked::Release(self.colour(drag.at));
                    canvas::Action::publish((self.on_pick)(colour)).and_capture()
                } else {
                    canvas::Action::capture()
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
        hand: &Hand<Key>,
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let (size, theme) = (bounds.size(), &self.theme);
        let area = Rectangle::with_size(size);
        let (picker, state) = (&self.control.kind, self.control.state);
        let mut drawn = Vec::new();
        let mut frame = Frame::new(renderer, theme.pixels, size);
        frame.with_clip(area, |frame| match picker.part {
            Part::Field => picker.field(frame, area, theme, state),
            Part::Brightness | Part::Alpha => picker.strip(frame, area, theme, state),
        });
        if picker.part == Part::Field {
            if let Some(course) = &picker.course {
                let over = Frame::new(renderer, theme.pixels, size);
                drawn.push(std::mem::replace(&mut frame, over).into_geometry());
                let on = (size, area);
                drawn.push((hand.course).draw(renderer, theme.pixels, on, course));
            }
            frame.with_clip(area, |frame| picker.handle(frame, area, theme, state));
        }
        if let Some(ink) = frame_on(theme, picker.in_popup) {
            outline(&mut frame, area, ink);
        }
        drawn.push(frame.into_geometry());
        drawn
    }
}

pub(super) struct ChipsHost<F, Key: ControlKey> {
    pub control: Control<Chips, Key>,
    pub theme: Theme,
    pub focused: bool,
    pub live: bool,
    pub on_chip: F,
}

/// The arrow key held on the chips, the chip it has come to, and whether it has moved.
#[derive(Default)]
pub(super) struct Along(Option<(Named, usize, bool)>);

impl<M, F: Fn(Chipped) -> M, Key: ControlKey> Program<M> for ChipsHost<F, Key> {
    type State = Along;

    fn update(
        &self,
        state: &mut Along,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<M>> {
        let kind = &self.control.kind;
        let publish = |chipped| canvas::Action::publish((self.on_chip)(chipped));
        let under = || {
            let at = cursor.position_in(bounds)?;
            let places = chips(Rectangle::with_size(bounds.size()));
            places.iter().position(|chip| chip.contains(at))
        };
        if let canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) = event {
            return under().map(|place| publish(Chipped::Menu(place)).and_capture());
        }
        if !self.control.state.enabled || !self.live {
            state.0 = None;
            return None;
        }
        let blurred = matches!(event, canvas::Event::Window(iced::window::Event::Unfocused));
        if !self.focused || blurred {
            let held = state.0.take().filter(|(_, _, moved)| *moved);
            if let Some((_, place, _)) = held {
                return Some(publish(Chipped::Take(place, true)));
            }
        }
        match event {
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let place = under()?;
                let chipped = match kind.at(place) {
                    Some(_) => Chipped::Take(place, true),
                    None => Chipped::Fill(place),
                };
                Some(publish(chipped).and_capture())
            }
            canvas::Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                repeat,
                ..
            }) if self.focused => {
                let (axis, right, name) = axis_arrow(key, *modifiers)?;
                if axis != 0 {
                    return None;
                }
                if *repeat && state.0.is_none() {
                    return Some(canvas::Action::capture());
                }
                let (from, moved) = state.0.map_or((kind.chosen, false), |(_, at, m)| (at, m));
                let next = kind.next(from, right);
                state.0 = Some((name, next.unwrap_or(from), moved || next.is_some()));
                Some(match next {
                    Some(place) => publish(Chipped::Take(place, false)).and_capture(),
                    None => canvas::Action::capture(),
                })
            }
            canvas::Event::Keyboard(keyboard::Event::KeyReleased {
                key: KeyName::Named(key),
                ..
            }) if state.0.is_some_and(|(held, _, _)| held == *key) => {
                let (_, place, moved) = state.0.take()?;
                Some(if moved {
                    publish(Chipped::Take(place, true)).and_capture()
                } else {
                    canvas::Action::capture()
                })
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        _: &Along,
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, self.theme.pixels, bounds.size());
        let area = Rectangle::with_size(bounds.size());
        let (kind, state) = (&self.control.kind, self.control.state);
        kind.draw(&mut frame, area, &self.theme, state, self.focused);
        vec![frame.into_geometry()]
    }
}

pub(super) struct BarHost<M, Key: ControlKey> {
    pub control: Control<Bar, Key>,
    pub theme: Theme,
    /// None while a hand may not take it.
    pub on_press: Option<M>,
}

impl<M: Clone, Key: ControlKey> Program<M> for BarHost<M, Key> {
    type State = ();

    fn update(
        &self,
        (): &mut (),
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<M>> {
        let press = canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        if *event != press || !self.control.state.enabled || !cursor.is_over(bounds) {
            return None;
        }
        Some(canvas::Action::publish(self.on_press.clone()?).and_capture())
    }

    fn draw(
        &self,
        (): &(),
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, self.theme.pixels, bounds.size());
        let area = Rectangle::with_size(bounds.size());
        let (kind, state) = (self.control.kind, self.control.state);
        frame.with_clip(area, |frame| kind.draw(frame, area, &self.theme, state));
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        (): &(),
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if self.on_press.is_some() && self.control.state.enabled && cursor.is_over(bounds) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

#[cfg(test)]
mod tests;
