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
use super::hand::{Hand, Joint, Press, Standing};
pub(crate) use super::hand::{Place, Set};
use super::moved::{Moves, paint_about};
use super::points_display::{HANDLE_REACH, crisp, cross, place_handle};
use super::theme::{blend, faded};
use super::xy_path::{Course, Kept};
use super::{Control, ControlKind, Interaction, Look, Nudge, SizeRole, State, Theme};
use crate::control::pixels::Frame;
use crate::control_focus::ControlKey;
use iced::widget::canvas::{self, LineDash, Path, Program, Stroke};
use iced::{Point, Rectangle, Renderer, Size, mouse};
use qtable_engine::model::{JointPress, JointRelease};

/// The pad's frame.
const EDGE: f32 = 1.0;
/// What a pad keeps free between its edge and the ends of its ranges, so that the handle shows whole
/// there. A press in it reaches the end.
pub(crate) const MARGIN: f32 = EDGE + HANDLE_REACH;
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
    /// How modulators move its numbers, X first.
    pub moved: [Option<Moves>; 2],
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
            // Under the handle, which stays where the hand left it.
            paint_about(frame, &self.moved, self.at, look.fill, |at| room.point(at));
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
        moved: [None; 2],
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

/// What its two number boxes are called.
pub(super) const NAMES: [&str; 2] = ["X", "Y"];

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

impl<M, F, G, N, Key: ControlKey> Joint<M> for Hosted<'_, F, G, N, Key>
where
    F: Fn(Set) -> M,
    G: Fn(Set) -> M,
    N: Fn(usize) -> M,
{
    type Key = Key;
    type Grip = ();

    fn standing(&self) -> Standing<Key> {
        Standing {
            id: self.control.id,
            live: self.live && self.control.state.enabled,
            focused: self.focused,
            shift: self.shift,
        }
    }

    fn room(&self, bounds: Rectangle) -> Size {
        Room::of(bounds).size()
    }

    fn press(&self, bounds: Rectangle, position: Point) -> Press<()> {
        // A handle that jumped is under the pointer.
        let jumps = self.control.kind.press == JointPress::Jump;
        Press {
            grip: (),
            jump: jumps.then(|| Room::of(bounds).place(position)),
            waits: jumps,
        }
    }

    fn at(&self, (): ()) -> Place {
        self.control.kind.at
    }

    fn step(&self, (): (), axis: usize, now: f64, up: bool, fine: bool) -> f64 {
        self.control.kind.nudge[axis].next(now, up, fine)
    }

    /// Nothing: the two are arguments of their own.
    fn beside(&self, _: Option<f64>, _: f64) -> Option<f64> {
        None
    }

    fn set(&self, (): (), set: Set, done: bool) -> M {
        let pad = &self.control.kind;
        if !done {
            return (self.on_change)(set);
        }
        (self.on_release)(match pad.release {
            JointRelease::Stay => set,
            // The axes that the hand had go home.
            JointRelease::Spring => {
                std::array::from_fn(|axis| set[axis].map(|_| pad.default[axis]))
            }
        })
    }

    fn home(&self) -> Option<M> {
        let pad = &self.control.kind;
        (pad.press == JointPress::Drag).then(|| (self.on_release)(pad.default.map(Some)))
    }

    fn figure_at(&self, bounds: Rectangle, position: Point) -> Option<usize> {
        let within = Point::new(position.x - bounds.x, position.y - bounds.y);
        let on = |figure: &Option<Rectangle>| figure.is_some_and(|at| at.contains(within));
        self.figures.iter().position(on)
    }

    fn on_figure(&self, figure: usize) -> Option<M> {
        Some((self.on_figure)(figure))
    }
}

impl<M, F, G, N, Key: ControlKey> Program<M> for Hosted<'_, F, G, N, Key>
where
    F: Fn(Set) -> M,
    G: Fn(Set) -> M,
    N: Fn(usize) -> M,
{
    type State = (Hand<Key, ()>, Kept);

    fn update(
        &self,
        (hand, _): &mut Self::State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<M>> {
        hand.update(self, event, bounds, cursor)
    }

    fn draw(
        &self,
        (hand, kept): &Self::State,
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, self.theme.pixels, bounds.size());
        let interaction = if hand.held().is_some() {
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
            let path = kept.draw(renderer, &self.theme, on, (course, *overridden));
            drawn.extend([ground.into_geometry(), path]);
        }
        pad.draw(&mut frame, area, &look);
        drawn.push(frame.into_geometry());
        drawn
    }
}

#[cfg(test)]
mod tests;
