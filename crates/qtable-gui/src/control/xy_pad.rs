//! A pad over two numbers: X across and Y up, with a handle at the place they make, a line each way
//! through it so that either axis can be read off an edge, and quarter lines. It publishes each axis
//! as a fraction of its range; the caller maps it, and draws the two figures over it (`FIGURES`).
//!
//! A press either puts the handle under the pointer at once (Jump) or leaves it where it is and moves
//! it by as much as the pointer does (Drag). With Jump a second press of a double click is one more
//! tap on a place; with Drag it asks for the default. Letting go leaves the value or, with Spring,
//! sends it home. A drag sets both axes, also the one that didn't change, since a hand on the pad takes
//! both; an arrow key steps one axis and sets that one alone (decided 2026-12-28).
//!
//! The figures take no press from the pad: a drag that starts on one plays the pad, and only a click that
//! stays where it is asks for the figure (`on_figure`), as on a span. With both values at their least the
//! handle stands beside X's figure, and a drag begun a little beside it moved X alone (2026-12-30).
use super::adjustment::{FINE_FACTOR, axis_arrow};
use super::points_display::{HANDLE_REACH, crisp, cross, place_handle};
use super::theme::{blend, faded};
use super::xy_path::{Course, Kept};
use super::{Control, ControlKind, Interaction, Look, Nudge, SizeRole, State, Theme};
use crate::control::pixels::Frame;
use crate::control_focus::{ControlId, ControlKey};
use crate::style::detail::NUMBER_DRAG_DEAD_ZONE;
use iced::keyboard::{self, Key as KeyName, key::Named};
use iced::widget::canvas::{self, LineDash, Path, Program, Stroke};
use iced::{Point, Rectangle, Renderer, Size, mouse};
use qtable_engine::model::{JointPress, JointRelease};

/// A place on the pad, or a part of one: X then Y, each a fraction of its range.
pub(crate) type Place = [f64; 2];
/// What a hand sets. An axis it leaves alone is None.
pub(crate) type Set = [Option<f64>; 2];

/// The pad's frame.
const EDGE: f32 = 1.0;
/// What a pad keeps free between its edge and the ends of its ranges, so that the handle shows whole
/// there. A press in it reaches the end.
pub(crate) const MARGIN: f32 = EDGE + HANDLE_REACH;
/// Fractions are reported in steps of this part of the range, as a slider's are.
const STEPS: f64 = 1000.0;
/// How much of the handle's ink the lines through it keep, and how far a quarter line goes from the
/// ground toward the foreground.
const HAIR: f32 = 0.45;
const QUARTER: f32 = 0.1;
/// The radius of the ring that goes on along the clip, and of the one that stands at home.
const RING: f32 = 3.5;
const HOME: f32 = 9.0;
/// The height of the two figures at the pad's foot.
pub(crate) const FIGURES: f32 = 16.0;

#[derive(Clone, Copy, Debug)]
pub(crate) struct XyPad {
    pub at: Place,
    pub default: Place,
    pub nudge: [Nudge; 2],
    pub press: JointPress,
    pub release: JointRelease,
    /// Where the clip has gone on to while a hand holds the pad.
    pub clip: Option<Place>,
}

impl ControlKind for XyPad {
    fn look(&self, theme: &Theme, state: State, interaction: Interaction) -> Look {
        Look {
            fill: theme.field_background,
            ink: if state.inactive || !state.enabled {
                theme.text_disabled
            } else if interaction == Interaction::Pressed {
                theme.well_held
            } else {
                theme.well_guide
            },
            frame: theme.fader_edge,
            accent: theme.path_parent,
        }
    }

    fn role(&self) -> SizeRole {
        let side = crate::style::detail::DEVICE_CONTROL_WIDTH;
        SizeRole::Fixed {
            width: side,
            height: side,
        }
    }
}

impl XyPad {
    /// What stands over the ground: the rings, the handle with its lines, and the frame.
    fn draw(&self, frame: &mut Frame, bounds: Rectangle, look: &Look) {
        let inner = inside(bounds);
        let room = Room::of(bounds);
        let corner = crate::style::detail::CORNER_CONTROL;
        let hair = frame.pixels().line(1.0);
        frame.with_clip(inner, |frame| {
            let ring = |frame: &mut Frame, at: Place, radius, ink, dashed: bool| {
                let mut line = Stroke::default().with_color(ink).with_width(hair);
                if dashed {
                    line.line_dash = LineDash {
                        segments: &[2.0, 2.0],
                        offset: 0,
                    };
                }
                frame.stroke(&Path::circle(room.point(at), radius), line);
            };
            if self.release == JointRelease::Spring {
                ring(frame, self.default, HOME, look.ink, true);
            }
            let at = crisp(room.point(self.at));
            through(frame, inner, at, faded(look.ink, HAIR));
            if let Some(clip) = self.clip {
                ring(frame, clip, RING, look.accent, false);
            }
            place_handle(frame, at, look.fill, look.ink);
        });
        frame.outline_inner_half(bounds, corner, look.frame, 1.0);
    }
}

/// A pad within its frame.
pub(crate) fn inside(bounds: Rectangle) -> Rectangle {
    bounds.shrink(EDGE)
}

/// The ground a clip's path and the handle stand on, with its quarter lines.
pub(crate) fn quartered(frame: &mut Frame, bounds: Rectangle, theme: &Theme) {
    let (inner, room) = (inside(bounds), Room::of(bounds));
    let fill = theme.field_background;
    frame.fill_rounded(bounds, crate::style::detail::CORNER_CONTROL, fill);
    frame.with_clip(inner, |frame| {
        let quarter = blend(fill, theme.control_foreground, QUARTER);
        for part in [0.25, 0.5, 0.75] {
            let at = crisp(room.point([part, part]));
            through(frame, inner, at, quarter);
        }
    });
}

/// The empty pad: its ground and its frame.
pub(crate) fn ground(frame: &mut Frame, bounds: Rectangle, theme: &Theme) {
    let corner = crate::style::detail::CORNER_CONTROL;
    frame.fill_rounded(bounds, corner, theme.field_background);
    frame.outline_inner_half(bounds, corner, theme.fader_edge, 1.0);
}

/// The handle at `at` on the ground of a pad (`quartered`), for a view that isn't the control.
pub(crate) fn picture(frame: &mut Frame, bounds: Rectangle, theme: &Theme, at: Place) {
    let pad = XyPad {
        at,
        default: at,
        nudge: [Nudge::NORMALIZED; 2],
        press: JointPress::Drag,
        release: JointRelease::Stay,
        clip: None,
    };
    let look = pad.look(theme, State::default(), Interaction::Idle);
    pad.draw(frame, bounds, &look);
}

/// The part of a pad which the two ranges fill, `MARGIN` inside it: the one way between a place and a
/// point, for all that is drawn on a pad and for a hand on it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Room(Rectangle);

impl Room {
    /// The room of the pad that fills `bounds`.
    pub(crate) fn of(bounds: Rectangle) -> Self {
        Self(bounds.shrink(MARGIN))
    }

    /// The room of a picture of a pad, too small for a handle and so for its margin.
    pub(crate) fn of_picture(bounds: Rectangle) -> Self {
        Self(bounds.shrink(EDGE + 1.0))
    }

    pub(crate) fn size(self) -> Size {
        self.0.size()
    }

    /// Where `at` stands, held to its ranges: a larger Y is higher.
    pub(crate) fn point(self, at: Place) -> Point {
        let Self(room) = self;
        Point::new(
            room.x + room.width * at[0].clamp(0.0, 1.0) as f32,
            room.y + room.height * (1.0 - at[1].clamp(0.0, 1.0) as f32),
        )
    }

    /// The place under `point`, below 0 or past 1 outside the room.
    pub(crate) fn place(self, point: Point) -> Place {
        let Self(room) = self;
        [
            f64::from((point.x - room.x) / room.width.max(1.0)),
            f64::from(1.0 - (point.y - room.y) / room.height.max(1.0)),
        ]
    }
}

/// A line each way through `at`, from edge to edge.
fn through(frame: &mut Frame, inner: Rectangle, at: Point, ink: iced::Color) {
    let ends = [
        Point::new(at.x, inner.y),
        Point::new(at.x, inner.y + inner.height),
        Point::new(inner.x, at.y),
        Point::new(inner.x + inner.width, at.y),
    ];
    cross(frame, ends, ink);
}

/// The halves Map Mode maps, X over Y, relative to a pad of `size`. A line parts them.
pub(crate) fn halves(size: Size) -> [Rectangle; 2] {
    let height = ((size.height - 1.0) / 2.0).floor();
    let half = Size::new(size.width, height);
    [
        Rectangle::new(Point::ORIGIN, half),
        Rectangle::new(
            Point::new(0.0, height + 1.0),
            Size::new(size.width, size.height - height - 1.0),
        ),
    ]
}

pub(super) struct Hosted<'a, F, G, N, Key: ControlKey> {
    pub control: Control<XyPad, Key>,
    pub theme: Theme,
    pub focused: bool,
    pub shift: bool,
    /// Whether a hand may take it: not in Map Mode.
    pub live: bool,
    /// The path of the clip that drives it, and whether a hand has taken it since.
    pub path: Option<(Course<'a>, bool)>,
    pub on_change: F,
    pub on_release: G,
    /// Where the figures that no number box has yet stand on the pad, X's first.
    pub figures: [Option<Rectangle>; 2],
    /// A click on one of them.
    pub on_figure: N,
}

pub(super) struct Hand<Key> {
    id: Option<ControlId<Key>>,
    dragging: Option<Movement>,
    click: super::double_click::Presses,
    modifiers: keyboard::Modifiers,
    /// The arrow key held on each axis, and where it has taken that axis.
    keys: [Option<(Named, f64)>; 2],
    path: Kept,
}

impl<Key> Default for Hand<Key> {
    fn default() -> Self {
        Self {
            id: None,
            dragging: None,
            click: Default::default(),
            modifiers: keyboard::Modifiers::NONE,
            keys: [None; 2],
            path: Kept::default(),
        }
    }
}

struct Movement {
    pointer: Point,
    /// The room at the press: a face laid out anew under the drag doesn't move the value.
    room: Size,
    press: JointPress,
    initial: Place,
    exact: Place,
    at: Place,
    changed: bool,
    /// The figure under the press, until the pointer has gone far enough to be dragging the pad.
    figure: Option<usize>,
}

impl Movement {
    fn new(pointer: Point, room: Room, press: JointPress, from: Place) -> Self {
        let (initial, exact) = match press {
            JointPress::Drag => (from, from),
            // Steps counted from the range's own ends, so the same place gives the same number.
            JointPress::Jump => ([0.0; 2], room.place(pointer)),
        };
        let mut movement = Self {
            pointer,
            room: room.size(),
            press,
            initial,
            exact,
            at: from,
            changed: false,
            figure: None,
        };
        if press == JointPress::Jump {
            movement.at = movement.stepped();
            // The tap is the change, wherever the handle stood.
            movement.changed = true;
        }
        movement
    }

    /// A press on a figure, which moves nothing yet.
    fn on_figure(figure: usize, pointer: Point, room: Room, from: Place) -> Self {
        Self {
            figure: Some(figure),
            ..Self::new(pointer, room, JointPress::Drag, from)
        }
    }

    fn stepped(&self) -> Place {
        std::array::from_fn(|axis| {
            let (from, exact) = (self.initial[axis], self.exact[axis]);
            if exact <= 0.0 || exact >= 1.0 {
                return exact.clamp(0.0, 1.0);
            }
            (from + ((exact - from) * STEPS).round() / STEPS).clamp(0.0, 1.0)
        })
    }

    /// Follows the pointer to `to`, and says whether the value moved.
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
            // A handle that is dragged turns round with the pointer at an edge, as a slider's bar does.
            // One that jumped waits for the pointer to come back to it.
            if self.press == JointPress::Drag {
                *exact = exact.clamp(0.0, 1.0);
            }
        }
        let at = self.stepped();
        let moved = at != self.at;
        self.at = at;
        self.changed |= moved;
        moved
    }
}

fn both(at: Place) -> Set {
    at.map(Some)
}

impl<F, G, N, Key: ControlKey> Hosted<'_, F, G, N, Key> {
    /// The figure at `position`, for a pad that fills `bounds`.
    fn figure_at(&self, bounds: Rectangle, position: Point) -> Option<usize> {
        let within = Point::new(position.x - bounds.x, position.y - bounds.y);
        let on = |figure: &Option<Rectangle>| figure.is_some_and(|at| at.contains(within));
        self.figures.iter().position(on)
    }

    /// What letting go at `at` leaves, on the axes the hand had.
    fn left(&self, at: Set) -> Set {
        let pad = &self.control.kind;
        match pad.release {
            JointRelease::Stay => at,
            JointRelease::Spring => std::array::from_fn(|axis| at[axis].map(|_| pad.default[axis])),
        }
    }

    /// Ends what the hand was doing where it stands, as letting go does: the window lost the keyboard, or
    /// Map Mode came on.
    fn cut_short<M>(&self, state: &mut Hand<Key>) -> Option<canvas::Action<M>>
    where
        G: Fn(Set) -> M,
    {
        let held = std::mem::take(&mut state.keys).map(|key| Some(key?.1));
        let drag = state.dragging.take().filter(|drag| drag.changed);
        let at = drag.map_or(held, |drag| both(drag.at));
        (at != [None; 2]).then(|| canvas::Action::publish((self.on_release)(self.left(at))))
    }

    /// The arrow keys on a selected pad: each held key is one gesture on its own axis.
    fn keys<M>(&self, state: &mut Hand<Key>, event: &canvas::Event) -> Option<canvas::Action<M>>
    where
        F: Fn(Set) -> M,
        G: Fn(Set) -> M,
    {
        let blurred = matches!(event, canvas::Event::Window(iced::window::Event::Unfocused));
        if !self.focused || blurred {
            let held = std::mem::take(&mut state.keys).map(|key| Some(key?.1));
            return (held != [None; 2])
                .then(|| canvas::Action::publish((self.on_release)(self.left(held))));
        }
        match event {
            canvas::Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                repeat,
                ..
            }) => {
                let (axis, up, name) = axis_arrow(key, *modifiers)?;
                // A repeat of a key that went down elsewhere starts nothing.
                if state.dragging.is_some() || (*repeat && state.keys[axis].is_none()) {
                    return Some(canvas::Action::capture());
                }
                let pad = &self.control.kind;
                let now = state.keys[axis].map_or(pad.at[axis], |(_, value)| value);
                let next = pad.nudge[axis].next(now, up, modifiers.shift());
                state.keys[axis] = Some((name, next));
                if next == now {
                    return Some(canvas::Action::capture());
                }
                let mut set = [None; 2];
                set[axis] = Some(next);
                Some(canvas::Action::publish((self.on_change)(set)).and_capture())
            }
            canvas::Event::Keyboard(keyboard::Event::KeyReleased {
                key: KeyName::Named(key),
                ..
            }) => {
                let axis = (0..2).find(|&axis| state.keys[axis].is_some_and(|(k, _)| k == *key))?;
                let mut set = [None; 2];
                set[axis] = state.keys[axis].take().map(|(_, value)| value);
                Some(canvas::Action::publish((self.on_release)(self.left(set))).and_capture())
            }
            _ => None,
        }
    }
}

impl<M, F, G, N, Key: ControlKey> Program<M> for Hosted<'_, F, G, N, Key>
where
    F: Fn(Set) -> M,
    G: Fn(Set) -> M,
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
        let pad = &self.control.kind;
        match event {
            canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
                None
            }
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if cursor.is_over(bounds) =>
            {
                let position = cursor.position()?;
                if pad.press == JointPress::Drag && state.click.register(position) {
                    state.dragging = None;
                    let home = (self.on_release)(both(pad.default));
                    return Some(canvas::Action::publish(home).and_capture());
                }
                state.modifiers = if self.shift {
                    keyboard::Modifiers::SHIFT
                } else {
                    keyboard::Modifiers::NONE
                };
                let room = Room::of(bounds);
                let movement = match self.figure_at(bounds, position) {
                    Some(figure) => Movement::on_figure(figure, position, room, pad.at),
                    None => Movement::new(position, room, pad.press, pad.at),
                };
                let jumped = movement.changed.then_some(movement.at);
                state.dragging = Some(movement);
                Some(match jumped {
                    Some(at) => canvas::Action::publish((self.on_change)(both(at))).and_capture(),
                    None => canvas::Action::capture(),
                })
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) if state.dragging.is_some() => {
                // The coordinates of the press, also outside the pad and inside a scrolled chain.
                let position = cursor.land().position()?;
                let drag = state.dragging.as_mut()?;
                if drag.figure.is_some() {
                    if drag.pointer.distance(position) < NUMBER_DRAG_DEAD_ZONE {
                        return Some(canvas::Action::capture());
                    }
                    drag.figure = None;
                    if pad.press == JointPress::Jump {
                        *drag = Movement::new(position, Room::of(bounds), pad.press, pad.at);
                        let set = both(drag.at);
                        return Some(canvas::Action::publish((self.on_change)(set)).and_capture());
                    }
                }
                if !drag.move_to(position, state.modifiers.shift()) {
                    return Some(canvas::Action::capture());
                }
                Some(canvas::Action::publish((self.on_change)(both(drag.at))).and_capture())
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.dragging.is_some() =>
            {
                let drag = state.dragging.take()?;
                Some(match drag.figure {
                    Some(figure) => canvas::Action::publish((self.on_figure)(figure)).and_capture(),
                    None if drag.changed => {
                        let left = self.left(both(drag.at));
                        canvas::Action::publish((self.on_release)(left)).and_capture()
                    }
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
        let held = state.dragging.is_some() || state.keys.iter().any(Option::is_some);
        let interaction = if held {
            Interaction::Pressed
        } else {
            Interaction::Idle
        };
        let pad = &self.control.kind;
        let look = pad.look(&self.theme, self.control.state, interaction);
        let area = Rectangle::with_size(bounds.size());
        quartered(&mut frame, area, &self.theme);
        let mut drawn = Vec::new();
        if let Some((course, overridden)) = &self.path {
            let ground = std::mem::replace(
                &mut frame,
                Frame::new(renderer, self.theme.pixels, bounds.size()),
            );
            let on = (bounds.size(), area);
            let path = (state.path).draw(renderer, &self.theme, on, (course, *overridden));
            drawn.extend([ground.into_geometry(), path]);
        }
        pad.draw(&mut frame, area, &look);
        drawn.push(frame.into_geometry());
        drawn
    }
}

#[cfg(test)]
mod tests;
