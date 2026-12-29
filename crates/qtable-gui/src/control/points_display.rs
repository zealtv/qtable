//! A display of points in a room: a fixed box in the field fill, the room (a rectangle in the
//! caller's own units) letterboxed inside it at one scale for both axes, 2 px in from the box's
//! edge, and outlined, and a disc for each point as wide as its size with a solid 2 px dot at its
//! centre. x grows to the right and y downwards, the room's minimum at the top left. The caller
//! gives the box its size.
//!
//! Over the points stands an optional guide: a cross at a position and a ring round it, with a dark
//! halo so they read on a crowd. A **solid** ring holds what is there; a **dashed** one, with a word
//! inside it, says where something starts (decided 2026-12-23). Over a point the caller names stand
//! a frame and a label, and small grey figures and a word on a plate stand in the room's corners.
//!
//! With `Handles` the guide's two marks can be dragged: the square on the cross moves both, and the
//! node on the ring changes its radius. A drag moves relative to the press, by a thousandth of the
//! room at a time and a quarter as fast with Shift, as a slider's does, and a double click asks for
//! the default. An axis that the drag hasn't moved is not reported, so whatever else drives it goes
//! on. Anywhere else in the room a press does nothing. The display also reports which point the
//! pointer is on, only when that changes; a point can move onto a pointer that rests.
//!
//! The points go in the active ink (`value_arc`) while they move and in the inactive one
//! (`value_arc_inactive`) while they stand still or the thing they belong to is off; the caller
//! says which. The drawing stands in three layers (the room, the points, what lies over them), each
//! cached in the canvas's own state and rebuilt only when what it shows changes, never for a tick
//! number: points that move redraw no text.
//! Nothing here names a device; the Particles face builds the scene from its points and values.
use super::Theme;
use super::cached::Cached;
use super::measure::{self, Face, width_kept};
use super::theme::faded;
use crate::control::pixels::Frame;
use iced::widget::canvas::{self, Geometry, LineDash, Path, Program, Stroke, Text};
use iced::{Color, Element, Point, Rectangle, Renderer, Size, Vector, mouse};
use std::sync::Arc;

mod handles;
pub(crate) use handles::{Drag, Handle, Handles, Moved};

/// The solid dot at a point's centre, in px: a point of size 0 still shows and a cluster counts.
const DOT: f32 = 2.0;
/// How much of the ink a disc keeps, so overlapping discs show where they stack.
const DISC_ALPHA: f32 = 0.4;
/// The dark rim under a guide's lines, which keeps them clear of the points.
const HALO_ALPHA: f32 = 0.55;
/// The plate under the word in the corner.
const PLATE_ALPHA: f32 = 0.85;
/// The lines through the room while its centre is dragged, and the ground inside the centre's square.
const THROUGH_ALPHA: f32 = 0.22;
const CENTRE_ALPHA: f32 = 0.6;
/// How far a dashed guide goes toward its ground.
const DASHED_DIM: f32 = 0.2;
/// The margin between the box's edge and the room's outline, so the outline is a line of its own
/// whatever the room's shape, never one with the box's edge.
const INSET: f32 = 2.0;
/// The square on a cross, and the node on a ring, in px.
const SQUARE: f32 = 8.0;
/// How far a place's handle reaches from its middle, its line included.
pub(super) const HANDLE_REACH: f32 = SQUARE / 2.0 + 0.5;
const NODE: f32 = 7.0;
/// The least distance of a ring's node from the cross, so a ring of no radius can still be grown.
const NODE_CLEAR: f32 = 11.0;
/// The frame round the point under the pointer.
const FRAME: f32 = 11.0;
/// How near a point's centre the pointer counts as on it, however small the point.
const NEAR: f32 = 5.0;
/// The size of the figures and of the word in a ring, and the height of a line of them.
const FIGURE_SIZE: f32 = 9.0;
const FIGURE_LINE: f32 = 11.0;
/// The size of the word on the plate and of a point's label, and the plate's height.
const WORD_SIZE: f32 = 10.0;
const PLATE: f32 = 14.0;
/// Between a text and the line or edge beside it.
const LEAD: f32 = 4.0;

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

/// The line of a ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Line {
    /// It holds what is there now.
    Solid,
    /// It says only where something starts, with this word inside.
    Dashed(&'static str),
}

/// A cross and a ring round it, in the room's units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Guide {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub line: Line,
}

/// Everything the display draws, apart from the theme. Two scenes that compare equal draw the
/// same pixels.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Scene {
    pub room: Room,
    pub dots: Arc<[Dot]>,
    pub guide: Option<Guide>,
    /// Whether the points draw in the active ink; the inactive one otherwise.
    pub active: bool,
    /// What stands in the room's top left and bottom right corners.
    pub figures: [String; 2],
    /// The word on the plate at the display's top right; no plate while it is empty.
    pub word: &'static str,
    /// The point under the pointer, by its place in `dots`, and its label.
    pub pointed: Option<(usize, String)>,
}

/// One thing to draw for the room and its points, in px from the box's top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Mark {
    /// The room's outline.
    Room(Rectangle),
    /// A point's disc, as wide as its size.
    Disc { centre: Point, radius: f32 },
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

/// Where a place in the room's units stands on a display of `size`.
fn place(room: &Room, size: Size, x: f32, y: f32) -> Point {
    let (rect, scale) = (room_rect(room, size), scale(room, size));
    Point::new(
        rect.x + (x - room.x_min) * scale,
        rect.y + (y - room.y_min) * scale,
    )
}

/// The room's outline and its points on a display of `size`, in drawing order: the outline, every
/// disc, then every centre (so a dot stays solid under overlapping discs). Anything not finite is
/// left out.
pub(crate) fn marks(room: &Room, dots: &[Dot], size: Size) -> Vec<Mark> {
    let scale = scale(room, size);
    let rect = room_rect(room, size);
    let at = |x: f32, y: f32| {
        Point::new(
            rect.x + (x - room.x_min) * scale,
            rect.y + (y - room.y_min) * scale,
        )
    };
    let mut marks = Vec::with_capacity(1 + 2 * dots.len());
    marks.push(Mark::Room(rect));
    let shown = || {
        dots.iter()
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

/// The point the place `at` is on: within its disc, or near its centre; of several, the one whose
/// centre is nearest.
pub(crate) fn point_at(scene: &Scene, size: Size, at: Point) -> Option<usize> {
    let scale = scale(&scene.room, size);
    let far = |dot: &Dot| place(&scene.room, size, dot.x, dot.y).distance(at);
    (scene.dots.iter().enumerate())
        .map(|(index, dot)| (index, far(dot), (dot.size * scale / 2.0).max(NEAR)))
        .filter(|(_, far, reach)| far <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(index, ..)| index)
}

/// A guide on the display: the cross's centre, the ring's radius and its node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placed {
    pub centre: Point,
    pub radius: f32,
    pub node: Point,
}

/// Where `guide` stands on a display of `size`, or None where a value isn't finite. The node stands
/// at the ring's right, or at the first of its other sides and corners that is in the display.
pub(crate) fn placed(room: &Room, guide: &Guide, size: Size) -> Option<Placed> {
    let finite = guide.x.is_finite() && guide.y.is_finite() && guide.radius.is_finite();
    if !finite || !room.usable() {
        return None;
    }
    let centre = place(room, size, guide.x as f32, guide.y as f32);
    let radius = guide.radius as f32 * scale(room, size);
    let out = radius.max(NODE_CLEAR);
    const DIAGONAL: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let ways = [
        (1.0, 0.0),
        (-1.0, 0.0),
        (0.0, 1.0),
        (0.0, -1.0),
        (DIAGONAL, DIAGONAL),
        (-DIAGONAL, DIAGONAL),
        (DIAGONAL, -DIAGONAL),
        (-DIAGONAL, -DIAGONAL),
    ];
    let inside = Rectangle::with_size(size).shrink(INSET + NODE / 2.0);
    let on_ring = |(x, y): (f32, f32)| centre + Vector::new(x, y) * out;
    let node = ways
        .into_iter()
        .map(on_ring)
        .find(|&at| inside.contains(at));
    // A ring wider than the display on every side: its node waits at the edge, towards its right.
    let node = node.unwrap_or_else(|| {
        let at = on_ring(ways[0]);
        Point::new(
            at.x.clamp(inside.x, inside.x + inside.width),
            at.y.clamp(inside.y, inside.y + inside.height),
        )
    });
    Some(Placed {
        centre,
        radius,
        node,
    })
}

/// A text and where it stands: its left end and its middle line.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Words {
    pub text: String,
    pub at: Point,
    width: f32,
}

impl Words {
    fn new(text: String, x: f32, y: f32, size: f32) -> Self {
        let width = width_kept(&text, Face::canvas(size));
        Self {
            text,
            at: Point::new(x, y),
            width,
        }
    }

    fn rect(&self) -> Rectangle {
        Rectangle::new(
            Point::new(self.at.x, self.at.y - FIGURE_LINE / 2.0),
            Size::new(self.width, FIGURE_LINE),
        )
    }

    fn draw(&self, frame: &mut Frame, size: f32, color: Color) {
        frame.fill_text(Text {
            content: self.text.clone(),
            position: self.at,
            color,
            size: size.into(),
            align_y: iced::alignment::Vertical::Center,
            ..Text::default()
        });
    }
}

/// The plate that carries `word` on a display of `size`, at its top right.
pub(crate) fn plate(word: &str, size: Size) -> Option<Rectangle> {
    let width = width_kept(word, Face::canvas(WORD_SIZE)) + 2.0 * LEAD;
    (!word.is_empty()).then(|| {
        Rectangle::new(
            Point::new(size.width - LEAD - width, LEAD - 1.0),
            Size::new(width, PLATE),
        )
    })
}

/// The figures in the room's corners: inside it, or in the bands above and below a room too low for
/// two lines. The upper one gives way to the plate.
pub(crate) fn figures(scene: &Scene, size: Size) -> Vec<Words> {
    let room = room_rect(&scene.room, size);
    let widest = (size.width - 2.0 * (INSET + LEAD)).max(0.0);
    let fitted = |text: &str| {
        let face = Face::canvas(FIGURE_SIZE);
        measure::fit_ellipsis_kept(text, widest, face)
    };
    let low = room.height < 3.0 * FIGURE_LINE;
    let half = FIGURE_LINE / 2.0;
    let (top, bottom) = if low {
        (room.y - half, room.y + room.height + half)
    } else {
        (room.y + half + 1.0, room.y + room.height - half - 1.0)
    };
    let [first, last] = &scene.figures;
    let mut shown = Vec::with_capacity(2);
    let upper = Words::new(fitted(first), room.x + LEAD, top.max(half), FIGURE_SIZE);
    let covered = plate(scene.word, size).is_some_and(|plate| plate.intersects(&upper.rect()));
    if !covered {
        shown.push(upper);
    }
    let mut lower = Words::new(
        fitted(last),
        0.0,
        bottom.min(size.height - half),
        FIGURE_SIZE,
    );
    lower.at.x = (room.x + room.width - LEAD - lower.width).max(INSET + LEAD);
    shown.push(lower);
    shown.retain(|words| !words.text.is_empty());
    shown
}

/// Where a dashed ring's word stands: inside it at the top, else at the bottom, else beside a ring
/// too small to hold it; the first of these that lies in the display.
fn ring_word(word: &str, placed: &Placed, size: Size) -> Option<Words> {
    let half = FIGURE_LINE / 2.0;
    let Placed { centre, radius, .. } = *placed;
    let mut words = Words::new(word.to_owned(), 0.0, 0.0, FIGURE_SIZE);
    words.at.x = centre.x - words.width / 2.0;
    let holds = radius > SQUARE + FIGURE_LINE + 2.0 && radius > words.width * 0.8;
    let clear = radius.max(NODE_CLEAR) + half + 1.0;
    let ways = if holds {
        [-(radius - half - 2.0), radius - half - 2.0]
    } else {
        [-clear, clear]
    };
    let beside = SQUARE / 2.0 + half + 1.0;
    let inside = Rectangle::with_size(size);
    ways.into_iter().chain([beside, -beside]).find_map(|down| {
        words.at.y = centre.y + down;
        words.rect().is_within(&inside).then(|| words.clone())
    })
}

/// A line of `width` px in `colour`.
fn line<'a>(colour: Color, width: f32) -> Stroke<'a> {
    Stroke::default().with_color(colour).with_width(width)
}

/// `at` on the middle of a pixel, so a 1 px line through it is crisp.
pub(super) fn crisp(at: Point) -> Point {
    Point::new(at.x.floor() + 0.5, at.y.floor() + 0.5)
}

fn square(at: Point, side: f32) -> Rectangle {
    let half = Vector::new(side / 2.0, side / 2.0);
    Rectangle::new(at - half, Size::new(side, side))
}

/// A square's outline in `ink`, on a halo that parts it from the points.
fn halo_and_edge(frame: &mut Frame, square: Rectangle, halo: Color, ink: Color) {
    frame.outline(square, halo, 3.0);
    frame.outline(square, ink, 1.0);
}

/// Two lines as one shape, each from an end to the next, so that where they cross isn't drawn twice.
pub(super) fn cross(frame: &mut Frame, ends: [Point; 4], ink: Color) {
    let pixels = frame.pixels();
    let path = Path::new(|path| {
        for pair in ends.chunks(2) {
            path.move_to(pixels.corner(pair[0], 1.0));
            path.line_to(pixels.corner(pair[1], 1.0));
        }
    });
    frame.stroke(&path, line(ink, pixels.line(1.0)));
}

/// The handle of a place: an open square with a cross in it, its middle at `centre` (`crisp`), in `ink`
/// on a drawing whose ground is `ground`.
pub(super) fn place_handle(frame: &mut Frame, centre: Point, ground: Color, ink: Color) {
    let boxed = square(centre, SQUARE);
    let arm = SQUARE / 2.0;
    let arms = [
        Point::new(centre.x - arm, centre.y),
        Point::new(centre.x + arm, centre.y),
        Point::new(centre.x, centre.y - arm),
        Point::new(centre.x, centre.y + arm),
    ];
    frame.outline(boxed, faded(ground, HALO_ALPHA), 3.0);
    frame.fill_area(boxed, faded(ground, CENTRE_ALPHA));
    frame.outline(boxed, ink, 1.0);
    cross(frame, arms, ink);
}

/// The layer under the points: the box, the room and its figures.
fn paint_room(frame: &mut Frame, size: Size, scene: &Scene, theme: &Theme) {
    frame.fill_rectangle(Point::ORIGIN, size, theme.display_background);
    let room = room_rect(&scene.room, size);
    let outline = Rectangle::new(
        Point::new(room.x + 0.5, room.y + 0.5),
        Size::new((room.width - 1.0).max(0.0), (room.height - 1.0).max(0.0)),
    );
    frame.outline(outline, theme.display_outline, 1.0);
    for words in figures(scene, size) {
        words.draw(frame, FIGURE_SIZE, theme.surface_hint);
    }
}

/// The points.
fn paint_points(frame: &mut Frame, size: Size, scene: &Scene, theme: &Theme) {
    let ink = if scene.active {
        theme.value_arc
    } else {
        theme.value_arc_inactive
    };
    for mark in marks(&scene.room, &scene.dots, size) {
        match mark {
            Mark::Room(_) => {}
            Mark::Disc { centre, radius } => {
                frame.fill(&Path::circle(centre, radius), faded(ink, DISC_ALPHA));
            }
            Mark::Dot(rect) => frame.fill_rectangle(rect.position(), rect.size(), ink),
        }
    }
}

/// What lies over the points: the guide with its handles (`dragged` in white), the frame round the
/// point under the pointer, and the word on its plate.
fn paint_over(
    frame: &mut Frame,
    size: Size,
    scene: &Scene,
    theme: &Theme,
    dragged: Option<Handle>,
) {
    let guide = scene.guide.as_ref();
    if let Some((guide, on)) = guide.and_then(|g| Some((g, placed(&scene.room, g, size)?))) {
        paint_guide(frame, size, &scene.room, guide.line, &on, theme, dragged);
    }
    let pointed = scene.pointed.as_ref();
    if let Some((dot, label)) = pointed.and_then(|(at, label)| Some((scene.dots.get(*at)?, label)))
    {
        let at = crisp(place(&scene.room, size, dot.x, dot.y));
        let halo = faded(theme.display_background, HALO_ALPHA);
        halo_and_edge(frame, square(at, FRAME), halo, theme.display_held);
        let width = width_kept(label, Face::canvas(WORD_SIZE));
        let right = at.x + FRAME / 2.0 + 3.0;
        let left = at.x - FRAME / 2.0 - 3.0 - width;
        let x = if right + width <= size.width {
            right
        } else {
            left
        };
        Words::new(label.clone(), x, at.y, WORD_SIZE).draw(frame, WORD_SIZE, theme.display_held);
    }
    if let Some(plate) = plate(scene.word, size) {
        let fill = faded(theme.surface_background, PLATE_ALPHA);
        frame.fill_rectangle(plate.position(), plate.size(), fill);
        Words::new(
            scene.word.to_owned(),
            plate.x + LEAD,
            plate.center_y(),
            WORD_SIZE,
        )
        .draw(frame, WORD_SIZE, theme.control_foreground);
    }
}

fn paint_guide(
    frame: &mut Frame,
    size: Size,
    room: &Room,
    ring: Line,
    on: &Placed,
    theme: &Theme,
    dragged: Option<Handle>,
) {
    let (rest, start) = match ring {
        Line::Solid => (theme.display_guide, None),
        // One step dimmer: it holds nothing that is there.
        Line::Dashed(word) => (
            super::theme::blend(theme.display_guide, theme.display_background, DASHED_DIM),
            Some(word),
        ),
    };
    let ink = |handle: Handle| {
        if dragged == Some(handle) {
            theme.display_held
        } else {
            rest
        }
    };
    let halo = faded(theme.display_background, HALO_ALPHA);
    let centre = crisp(on.centre);
    if on.radius > 0.0 {
        let circle = Path::circle(on.centre, on.radius);
        let mut drawn = line(ink(Handle::Ring), 1.0);
        if start.is_some() {
            drawn.line_dash = LineDash {
                segments: &[3.0, 3.0],
                offset: 0,
            };
        }
        frame.stroke(&circle, line(halo, 3.0));
        frame.stroke(&circle, drawn);
    }
    if dragged == Some(Handle::Centre) {
        // Lines through the room, to place the cross by.
        let room = room_rect(room, size);
        let ends = [
            Point::new(centre.x, room.y),
            Point::new(centre.x, room.y + room.height),
            Point::new(room.x, centre.y),
            Point::new(room.x + room.width, centre.y),
        ];
        cross(frame, ends, faded(theme.display_held, THROUGH_ALPHA));
    }
    place_handle(frame, centre, theme.display_background, ink(Handle::Centre));
    let node = square(crisp(on.node), NODE - 1.0);
    let filled = if dragged == Some(Handle::Ring) {
        theme.display_held
    } else {
        theme.display_background
    };
    frame.outline(node, halo, 3.0);
    frame.fill_area(node, filled);
    frame.outline(node, ink(Handle::Ring), 1.0);
    if let Some(words) = start.and_then(|word| ring_word(word, on, size)) {
        words.draw(frame, FIGURE_SIZE, rest);
    }
}

/// What each layer was drawn from: a scene with what the layer doesn't show left empty.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    scene: Scene,
    theme: Theme,
    dragged: Option<Handle>,
}

/// The display as a canvas of `size`. Without `handles` it is a readout; it never takes the focus.
pub(crate) fn view<'a, M: 'a>(
    theme: &Theme,
    scene: Scene,
    size: Size,
    handles: Option<Handles<'a, M>>,
) -> Element<'a, M> {
    crate::control::pixels::Canvas::new(
        theme.pixels,
        Display {
            scene,
            theme: *theme,
            handles,
        },
    )
    .width(size.width)
    .height(size.height)
    .into()
}

struct Display<'a, M> {
    scene: Scene,
    theme: Theme,
    handles: Option<Handles<'a, M>>,
}

/// The drawing's three layers, and what the pointer is doing.
#[derive(Default)]
struct Shown {
    room: Cached<Key>,
    points: Cached<Key>,
    over: Cached<Key>,
    hand: handles::Hand,
}

impl<M> Program<M> for Display<'_, M> {
    type State = Shown;

    fn update(
        &self,
        state: &mut Shown,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<M>> {
        let handles = self.handles.as_ref()?;
        state
            .hand
            .update(handles, &self.scene, event, bounds, cursor)
    }

    fn draw(
        &self,
        state: &Shown,
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let size = bounds.size();
        let scene = &self.scene;
        let none: Arc<[Dot]> = Arc::new([]);
        let layer = |scene: Scene, dragged| Key {
            scene,
            theme: self.theme,
            dragged,
        };
        let bare = Scene {
            dots: none.clone(),
            guide: None,
            active: false,
            pointed: None,
            ..scene.clone()
        };
        let points = Scene {
            dots: scene.dots.clone(),
            active: scene.active,
            figures: Default::default(),
            word: "",
            ..bare.clone()
        };
        // Only the point under the pointer: the others move without this layer.
        let pointed = scene.pointed.as_ref();
        let pointed = pointed.and_then(|(at, label)| Some((*scene.dots.get(*at)?, label.clone())));
        let over = Scene {
            dots: pointed.iter().map(|(dot, _)| *dot).collect(),
            guide: scene.guide,
            figures: Default::default(),
            pointed: pointed.map(|(_, label)| (0, label)),
            ..bare.clone()
        };
        let draw = |cached: &Cached<Key>, key: Key, paint: &dyn Fn(&mut Frame, &Key)| {
            cached.refresh(&key);
            (cached.cache).draw(renderer, self.theme.pixels, size, |frame| {
                paint(frame, &key)
            })
        };
        vec![
            draw(&state.room, layer(bare, None), &|frame, key| {
                paint_room(frame, size, &key.scene, &key.theme);
            }),
            draw(&state.points, layer(points, None), &|frame, key| {
                paint_points(frame, size, &key.scene, &key.theme);
            }),
            draw(
                &state.over,
                layer(over, state.hand.dragged()),
                &|frame, key| {
                    paint_over(frame, size, &key.scene, &key.theme, key.dragged);
                },
            ),
        ]
    }

    fn mouse_interaction(
        &self,
        state: &Shown,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        let live = self.handles.as_ref().is_some_and(|handles| handles.live);
        let on = cursor.position_in(bounds);
        let over = on.and_then(|at| handles::handle_at(&self.scene, bounds.size(), at));
        if state.hand.dragged().is_some() {
            mouse::Interaction::Grabbing
        } else if live && over.is_some() {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
    }
}

#[cfg(test)]
mod tests;
