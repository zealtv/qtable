//! A display of points in a room: a fixed box in the field fill, the room (a rectangle in the
//! caller's own units) letterboxed inside it at one scale for both axes, 2 px in from the box's
//! edge, and outlined, a disc
//! for each point as wide as its size with a solid 2 px dot at its centre, and optional guides
//! (a cross, a ring) beneath them. x grows to the right and y downwards, the room's minimum at
//! the top left. It is a display, not a control: no pointer interaction, no focus.
//!
//! The points go in the active ink (`value_arc`) while they move and in the inactive one
//! (`value_arc_inactive`) while they stand still or the thing they belong to is off; the caller
//! says which. The drawing is cached in the canvas's own state and rebuilt only when what it
//! shows changes: the scene (room, points, guides, ink) or the theme, never a tick number.
//! Nothing here names a device; the Particles face builds the scene from its points and values.
use super::Theme;
use super::cached::Cached;
use iced::widget::canvas::{self, Frame, Geometry, Path, Program, Stroke};
use iced::{Color, Element, Point, Rectangle, Renderer, Size, mouse};
use std::sync::Arc;

/// The solid dot at a point's centre, in px: a point of size 0 still shows and a cluster counts.
const DOT: f32 = 2.0;
/// How much of the ink a disc keeps, so overlapping discs show where they stack.
const DISC_ALPHA: f32 = 0.4;
/// The margin between the box's edge and the room's outline, so the outline is a line of its own
/// whatever the room's shape, never one with the box's edge.
const INSET: f32 = 2.0;
/// Half the length of a cross's arms, in px.
const CROSS_ARM: f32 = 3.0;

/// The rectangle the points move in, in the caller's units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Room {
    pub x_min: f32,
    pub y_min: f32,
    pub x_max: f32,
    pub y_max: f32,
}

impl Room {
    fn width(&self) -> f32 {
        self.x_max - self.x_min
    }

    fn height(&self) -> f32 {
        self.y_max - self.y_min
    }

    /// Whether the room has a size to scale by.
    fn usable(&self) -> bool {
        let (width, height) = (self.width(), self.height());
        width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0
    }
}

/// One point, in the room's units: where it is and how wide it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Dot {
    pub x: f32,
    pub y: f32,
    pub size: f32,
}

/// A mark beneath the points, in the room's units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Guide {
    /// A small cross at a position.
    Cross { x: f32, y: f32 },
    /// A ring of a radius round a position.
    Ring { x: f32, y: f32, radius: f32 },
}

/// Everything the display draws, apart from the theme. Two scenes that compare equal draw the
/// same pixels.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Scene {
    pub room: Room,
    pub dots: Arc<[Dot]>,
    pub guides: Vec<Guide>,
    /// Whether the points draw in the active ink; the inactive one otherwise.
    pub active: bool,
}

/// One thing to draw, in px from the box's top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Mark {
    /// The room's outline.
    Room(Rectangle),
    Cross(Point),
    Ring {
        centre: Point,
        radius: f32,
    },
    /// A point's disc, as wide as its size.
    Disc {
        centre: Point,
        radius: f32,
    },
    /// A point's centre.
    Dot(Rectangle),
}

/// The room's box on the display: as large as `size` less `INSET` on every side allows, at one
/// scale for both axes, in whole pixels, centred. A room with no size to scale by fills it.
pub(crate) fn room_rect(room: &Room, size: Size) -> Rectangle {
    let area = area(size);
    if !room.usable() {
        return Rectangle::new(Point::new(INSET, INSET), area);
    }
    let scale = scale(room, size);
    let width = (room.width() * scale).round().min(area.width);
    let height = (room.height() * scale).round().min(area.height);
    Rectangle::new(
        Point::new(
            INSET + ((area.width - width) / 2.0).floor(),
            INSET + ((area.height - height) / 2.0).floor(),
        ),
        Size::new(width, height),
    )
}

/// What the room may use of a display of `size`.
fn area(size: Size) -> Size {
    Size::new(
        (size.width - 2.0 * INSET).max(0.0),
        (size.height - 2.0 * INSET).max(0.0),
    )
}

/// Pixels to a unit: one number for both axes, so a circle stays a circle.
fn scale(room: &Room, size: Size) -> f32 {
    let area = area(size);
    if room.usable() {
        (area.width / room.width()).min(area.height / room.height())
    } else {
        1.0
    }
}

/// Every mark of `scene` on a display of `size`, in drawing order: the outline, the guides,
/// every disc, then every centre (so a dot stays solid under overlapping discs). Anything not
/// finite is left out.
pub(crate) fn marks(scene: &Scene, size: Size) -> Vec<Mark> {
    let room = room_rect(&scene.room, size);
    let scale = scale(&scene.room, size);
    let at = |x: f32, y: f32| {
        Point::new(
            room.x + (x - scene.room.x_min) * scale,
            room.y + (y - scene.room.y_min) * scale,
        )
    };
    let mut marks = Vec::with_capacity(1 + scene.guides.len() + 2 * scene.dots.len());
    marks.push(Mark::Room(room));
    for guide in &scene.guides {
        match *guide {
            Guide::Cross { x, y } if x.is_finite() && y.is_finite() => {
                marks.push(Mark::Cross(at(x, y)));
            }
            Guide::Ring { x, y, radius }
                if x.is_finite() && y.is_finite() && radius.is_finite() && radius > 0.0 =>
            {
                marks.push(Mark::Ring {
                    centre: at(x, y),
                    radius: radius * scale,
                });
            }
            _ => {}
        }
    }
    let shown = || {
        scene
            .dots
            .iter()
            .filter(|dot| dot.x.is_finite() && dot.y.is_finite())
    };
    for dot in shown() {
        // A point of size 0 has no disc, only its centre.
        if dot.size.is_finite() && dot.size > 0.0 {
            marks.push(Mark::Disc {
                centre: at(dot.x, dot.y),
                radius: dot.size * scale / 2.0,
            });
        }
    }
    for dot in shown() {
        // On whole pixels, so the dot is solid, not smeared over four.
        let centre = at(dot.x, dot.y);
        marks.push(Mark::Dot(Rectangle::new(
            Point::new(centre.x.round() - DOT / 2.0, centre.y.round() - DOT / 2.0),
            Size::new(DOT, DOT),
        )));
    }
    marks
}

/// Paint `scene` on a frame of `size`.
pub(crate) fn paint(frame: &mut Frame, size: Size, scene: &Scene, theme: &Theme) {
    frame.fill_rectangle(Point::ORIGIN, size, theme.display_background);
    let ink = if scene.active {
        theme.value_arc
    } else {
        theme.value_arc_inactive
    };
    let disc = Color {
        a: DISC_ALPHA,
        ..ink
    };
    let line = |colour: Color| Stroke::default().with_color(colour).with_width(1.0);
    for mark in marks(scene, size) {
        match mark {
            Mark::Room(rect) => frame.stroke(
                &Path::rectangle(
                    Point::new(rect.x + 0.5, rect.y + 0.5),
                    Size::new((rect.width - 1.0).max(0.0), (rect.height - 1.0).max(0.0)),
                ),
                line(theme.display_outline),
            ),
            Mark::Cross(at) => {
                // On a pixel's middle, so its 1 px arms are crisp.
                let at = Point::new(at.x.floor() + 0.5, at.y.floor() + 0.5);
                let path = Path::new(|path| {
                    path.move_to(Point::new(at.x - CROSS_ARM, at.y));
                    path.line_to(Point::new(at.x + CROSS_ARM, at.y));
                    path.move_to(Point::new(at.x, at.y - CROSS_ARM));
                    path.line_to(Point::new(at.x, at.y + CROSS_ARM));
                });
                frame.stroke(&path, line(theme.display_guide));
            }
            Mark::Ring { centre, radius } => {
                frame.stroke(&Path::circle(centre, radius), line(theme.display_guide));
            }
            Mark::Disc { centre, radius } => {
                frame.fill(&Path::circle(centre, radius), disc);
            }
            Mark::Dot(rect) => frame.fill_rectangle(rect.position(), rect.size(), ink),
        }
    }
}

/// What the drawing was made from.
type Key = (Scene, Theme);

/// The display as a canvas of `size`: a readout, so it takes no focus and no press.
pub(crate) fn view<'a, M: 'a>(theme: &Theme, scene: Scene, size: Size) -> Element<'a, M> {
    canvas::Canvas::new(Display {
        key: (scene, *theme),
    })
    .width(size.width)
    .height(size.height)
    .into()
}

struct Display {
    key: Key,
}

impl<M> Program<M> for Display {
    type State = Cached<Key>;

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        state.refresh(&self.key);
        vec![state.cache.draw(renderer, bounds.size(), |frame| {
            paint(frame, bounds.size(), &self.key.0, &self.key.1);
        })]
    }
}

#[cfg(test)]
mod tests;
