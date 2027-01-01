//! How qtable's points fall on the screen's pixels, so that a thin line is whole at every zoom.
//!
//! What matters is the product of the screen's own scale and the zoom: 0.75, 1, 1.25 and 1.5 pixels to the
//! point on a plain screen, 1.5, 2, 2.5 and 3 on a Retina one (decided 2026-12-27). Between whole numbers a
//! line of one point is no whole number of pixels, and it comes out soft, or thicker here than there, or not
//! at all. So a line takes the nearest whole number of pixels, and at least one, and every straight edge is
//! put on a pixel's edge. Two neighbours may then stand a pixel further apart than two others.
//!
//! `Theme::pixels` carries the scale to every view:
//!
//! - a border or a rule takes its width from `Pixels::line`. iced puts the edges of the box itself on whole
//!   pixels;
//! - a canvas is a `Canvas` here, and draws into a `Frame` here, whose rectangles, rules and outlines are
//!   fitted. Curves, slopes and text pass through as they are;
//! - what scrolls goes through `viewport::scrolled`, which moves it by whole pixels.
//!
//! A `Frame` here also keeps the order of its calls on the screen, with clips among them. In iced 0.14's own
//! one, drawn by a graphics card, what is clipped lies under everything else the frame drew.
//!
//! At 100 % on a screen of one or two pixels to the point no line is fitted: points are whole pixels there.
//! Only where a canvas stands is, since the panes share the window's height in parts, and a part is seldom a
//! whole number of points.
use iced::advanced::graphics::cache::{self, Cached};
use iced::advanced::graphics::geometry::{self, frame::Backend as _};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, Widget, renderer};
use iced::widget::canvas::{self, Fill, Geometry, Path, Stroke, Text};
use iced::{
    Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Transformation, Vector, mouse,
};

/// Added to a place before it is rounded, as iced's own shader does for a box: an edge that falls halfway
/// between two pixels then goes the same way in both.
const BIAS: f32 = 0.001;

/// A rectangle no thicker than this many points is a line or a mark, and keeps one thickness wherever it
/// falls. A thicker one has each edge put on a pixel by itself, so it meets what it meets at 100 %.
const THIN: f32 = 4.0;

/// How many pixels go to the point, for what needs it.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Pixels {
    /// Where lines need fitting to them, and nothing where they don't.
    lines: Option<f32>,
    /// Wherever it is known: a canvas stands on whole pixels at every scale.
    places: Option<f32>,
}

impl Pixels {
    /// Draws as iced does.
    pub(crate) const UNFITTED: Self = Self {
        lines: None,
        places: None,
    };

    /// For a screen of `screen` pixels to its own point, with everything drawn at `zoom`.
    pub(crate) fn of(screen: f32, zoom: f32) -> Self {
        let whole = zoom == 1.0 && screen.fract() == 0.0;
        let places = (screen > 0.0).then_some(screen * zoom);
        Self {
            lines: places.filter(|_| !whole),
            places,
        }
    }

    /// Everything fitted, at `scale` pixels to the point.
    #[cfg(test)]
    fn fitted(scale: f32) -> Self {
        Self {
            lines: Some(scale),
            places: Some(scale),
        }
    }

    /// The nearest pixel's edge to `at`, also where no line is fitted.
    pub(crate) fn place(self, at: f32) -> f32 {
        self.places.map_or(at, |s| (at * s + BIAS).round() / s)
    }

    /// How many pixels go to the point; 1 where that isn't known.
    pub(crate) fn scale(self) -> f32 {
        self.places.unwrap_or(1.0)
    }

    /// The thickness of a line `points` thick.
    pub(crate) fn line(self, points: f32) -> f32 {
        self.lines
            .map_or(points, |s| (points * s).round().max(1.0) / s)
    }

    /// The nearest place an edge at `at` can stand.
    pub(crate) fn edge(self, at: f32) -> f32 {
        self.lines.map_or(at, |s| (at * s + BIAS).round() / s)
    }

    /// `length` from `start`, on whole pixels: as (start, length).
    fn span(self, start: f32, length: f32) -> (f32, f32) {
        let Some(s) = self.lines.filter(|_| length > 0.0) else {
            return (start, length);
        };
        if length <= THIN {
            let thickness = self.line(length);
            // About its middle, so that a line along a box's far edge stays inside it.
            let from = (start + (length - thickness) / 2.0) * s;
            return ((from + BIAS).round() / s, thickness);
        }
        let from = self.edge(start);
        (from, (self.edge(start + length) - from).max(1.0 / s))
    }

    /// `area` on whole pixels.
    pub(crate) fn area(self, area: Rectangle) -> Rectangle {
        let (x, width) = self.span(area.x, area.width);
        let (y, height) = self.span(area.y, area.height);
        Rectangle::new(Point::new(x, y), Size::new(width, height))
    }

    /// What a frame `width` thick leaves of `area`.
    pub(crate) fn inside(self, area: Rectangle, width: f32) -> Rectangle {
        self.area(area).shrink(self.line(width))
    }

    /// A cell of a grid whose cells stand `gap` apart, across and down; 0 where they join. The gap after it
    /// keeps its thickness, and the cell takes what is left.
    pub(crate) fn cell(self, area: Rectangle, gap: Size) -> Rectangle {
        if self.lines.is_none() {
            return area;
        }
        let fit = |start: f32, length: f32, gap: f32| {
            let from = self.edge(start);
            let gap_drawn = if gap > 0.0 { self.line(gap) } else { 0.0 };
            let to = self.edge(start + length + gap) - gap_drawn;
            (from, (to - from).max(0.0))
        };
        let (x, width) = fit(area.x, area.width, gap.width);
        let (y, height) = fit(area.y, area.height, gap.height);
        Rectangle::new(Point::new(x, y), Size::new(width, height))
    }

    /// `area` on whole pixels and one size wherever it falls, about its own middle: a small shape that
    /// meets nothing.
    pub(crate) fn mark(self, area: Rectangle) -> Rectangle {
        if self.lines.is_none() {
            return area;
        }
        let size = Size::new(self.line(area.width), self.line(area.height));
        let middle = self.through(area.center(), size);
        Rectangle::new(middle - Vector::new(size.width, size.height) * 0.5, size)
    }

    /// Where the middle of a line has to run to come out whole, for one meant to run through `at`. `drawn`
    /// is the line's thickness across and down, as `line` gives it.
    fn through(self, at: Point, drawn: Size) -> Point {
        let fit = |at: f32, drawn: f32| self.edge(at - drawn / 2.0) + drawn / 2.0;
        self.lines.map_or(at, |_| {
            Point::new(fit(at.x, drawn.width), fit(at.y, drawn.height))
        })
    }

    /// A corner of a drawing stroked `width` thick, moved so that its level and upright lines are whole.
    pub(crate) fn corner(self, at: Point, width: f32) -> Point {
        let drawn = self.line(width);
        self.through(at, Size::new(drawn, drawn))
    }

    /// The left edge of a one-point mark on a time line, at `x`: over the grid line there, which runs with
    /// its middle on `x`.
    pub(crate) fn tick(self, x: f32) -> f32 {
        self.lines.map_or(x.round(), |_| self.span(x - 0.5, 1.0).0)
    }

    /// `area` as a picture of cells: how many cells it holds, and the size of one. A cell takes a whole
    /// number of pixels, so what is drawn in cells has neither soft edges nor uneven steps, and `area`
    /// keeps the remainder at its right and foot.
    pub(crate) fn cells(self, area: Size) -> (Size, f32) {
        let cell = self.line(1.0);
        match self.lines {
            None => (area, 1.0),
            Some(_) => {
                let count = |length: f32| (length / cell + BIAS).floor();
                (Size::new(count(area.width), count(area.height)), cell)
            }
        }
    }

    /// The size of a drawing that covers `size`, in the units iced is given it in.
    fn drawing(self, size: Size) -> Size {
        self.lines.map_or(size, |s| {
            let whole = |length: f32| (length * s + BIAS).round();
            Size::new(whole(size.width), whole(size.height))
        })
    }
}

fn stroke(ink: Color, width: f32, dashes: &[f32]) -> Stroke<'_> {
    Stroke {
        line_dash: canvas::LineDash {
            segments: dashes,
            offset: 0,
        },
        ..Stroke::default().with_color(ink).with_width(width)
    }
}

/// iced's frame under the one it lends a canvas. Only this one can put a drawing into another.
type Raw = <Renderer as geometry::Renderer>::Frame;

/// What moves the drawing that follows it.
#[derive(Clone, Copy)]
enum Move {
    /// Where the moves so far are kept, to come back to.
    Kept,
    By(Vector),
    Turned(f32),
    Scaled(f32),
}

impl Move {
    fn on(self, raw: &mut Raw) {
        match self {
            Self::Kept => raw.push_transform(),
            Self::By(by) => raw.translate(by),
            Self::Turned(angle) => raw.rotate(angle),
            Self::Scaled(scale) => raw.scale(scale),
        }
    }

    fn of(self, at: Point) -> Point {
        match self {
            Self::Kept => at,
            Self::By(by) => at + by,
            Self::Turned(angle) => {
                let (sin, cos) = angle.sin_cos();
                Point::new(at.x * cos - at.y * sin, at.x * sin + at.y * cos)
            }
            Self::Scaled(scale) => Point::new(at.x * scale, at.y * scale),
        }
    }
}

/// A canvas's frame, in points, whose straight edges fall on whole pixels.
pub(crate) struct Frame {
    raw: Raw,
    /// The part of the canvas it shows, before any move: all of it, or a clip's.
    room: Rectangle,
    moves: Vec<Move>,
    /// Whether it has drawn a shape since the last clip.
    drawn: bool,
    pixels: Pixels,
    size: Size,
    /// iced scales a path with its frame, and not the width of its stroke.
    stroked: f32,
}

impl Frame {
    pub(crate) fn new(renderer: &Renderer, pixels: Pixels, size: Size) -> Self {
        Self::reaching(renderer, pixels, size, 0.0)
    }

    /// The frame of a canvas `size` large that may draw `past` its bounds on every side, where whatever is
    /// under it shows.
    pub(crate) fn reaching(renderer: &Renderer, pixels: Pixels, size: Size, past: f32) -> Self {
        let past = pixels.drawing(Size::new(past, past)).width;
        let room = Rectangle::with_size(pixels.drawing(size)).expand(past);
        let mut frame = Self {
            raw: geometry::Renderer::new_frame(renderer, room),
            room,
            moves: Vec::new(),
            drawn: false,
            pixels,
            size,
            stroked: pixels.lines.unwrap_or(1.0),
        };
        if let Some(s) = pixels.lines {
            frame.moved(Move::Scaled(s));
        }
        frame
    }

    fn moved(&mut self, by: Move) {
        by.on(&mut self.raw);
        self.moves.push(by);
    }

    /// iced's frame, to draw a shape in.
    fn shapes(&mut self) -> &mut Raw {
        self.drawn = true;
        &mut self.raw
    }

    /// A frame for `room`, moved as this one is.
    fn draft(&mut self, room: Rectangle) -> Raw {
        let mut raw = self.raw.draft(room);
        for by in &self.moves {
            by.on(&mut raw);
        }
        raw
    }

    pub(crate) fn pixels(&self) -> Pixels {
        self.pixels
    }

    pub(crate) fn size(&self) -> Size {
        self.size
    }

    pub(crate) fn width(&self) -> f32 {
        self.size.width
    }

    pub(crate) fn height(&self) -> f32 {
        self.size.height
    }

    /// A shape as it is: what is straight in it isn't fitted.
    pub(crate) fn fill(&mut self, path: &Path, fill: impl Into<Fill>) {
        self.shapes().fill(path, fill);
    }

    /// A stroke as it is: `rule` and `outline` draw straight ones.
    pub(crate) fn stroke<'s>(&mut self, path: &Path, stroke: impl Into<Stroke<'s>>) {
        let mut stroke = stroke.into();
        stroke.width *= self.stroked;
        self.shapes().stroke(path, stroke);
    }

    pub(crate) fn fill_text(&mut self, text: impl Into<Text>) {
        self.raw.fill_text(text);
    }

    /// A filled rectangle that at 100 % may end between two pixels, and is soft there.
    pub(crate) fn fill_area(&mut self, area: Rectangle, fill: impl Into<Fill>) {
        let area = self.pixels.area(area);
        self.fill(&Path::rectangle(area.position(), area.size()), fill);
    }

    pub(crate) fn fill_rectangle(&mut self, at: Point, size: Size, fill: impl Into<Fill>) {
        let area = self.pixels.area(Rectangle::new(at, size));
        self.shapes()
            .fill_rectangle(area.position(), area.size(), fill);
    }

    /// `fill_rectangle` with `corner` rounded off.
    pub(crate) fn fill_rounded(
        &mut self,
        area: Rectangle,
        corner: impl Into<iced::border::Radius>,
        fill: impl Into<Fill>,
    ) {
        let area = self.pixels.area(area);
        let path = Path::rounded_rectangle(area.position(), area.size(), corner.into());
        self.shapes().fill(&path, fill);
    }

    /// A straight line across or down, `width` thick with `from` and `to` in its middle.
    pub(crate) fn rule(&mut self, from: Point, to: Point, ink: Color, width: f32) {
        self.rule_dashed(from, to, ink, width, &[]);
    }

    /// `rule` in dashes: the lengths drawn and left out, in turn.
    pub(crate) fn rule_dashed(
        &mut self,
        from: Point,
        to: Point,
        ink: Color,
        width: f32,
        dashes: &[f32],
    ) {
        let drawn = self.pixels.line(width);
        // Its ends stand on pixels' edges, and its middle where its sides do.
        let drawn = if from.x == to.x {
            Size::new(drawn, 0.0)
        } else {
            Size::new(0.0, drawn)
        };
        let (from, to) = (
            self.pixels.through(from, drawn),
            self.pixels.through(to, drawn),
        );
        let width = self.pixels.line(width);
        self.stroke(&Path::line(from, to), stroke(ink, width, dashes));
    }

    /// The outline of `area`, `width` thick with `area`'s own edge in its middle.
    pub(crate) fn outline(&mut self, area: Rectangle, ink: Color, width: f32) {
        self.outline_with(area, 0.0.into(), ink, width, &[]);
    }

    /// `outline` in dashes: the lengths drawn and left out, in turn.
    pub(crate) fn outline_dashed(
        &mut self,
        area: Rectangle,
        ink: Color,
        width: f32,
        dashes: &[f32],
    ) {
        self.outline_with(area, 0.0.into(), ink, width, dashes);
    }

    /// `outline` with `corner` rounded off.
    pub(crate) fn outline_rounded(
        &mut self,
        area: Rectangle,
        corner: impl Into<iced::border::Radius>,
        ink: Color,
        width: f32,
    ) {
        self.outline_with(area, corner.into(), ink, width, &[]);
    }

    fn outline_with(
        &mut self,
        area: Rectangle,
        corner: iced::border::Radius,
        ink: Color,
        width: f32,
        dashes: &[f32],
    ) {
        let (area, width) = if self.pixels.lines.is_some() {
            let line = self.pixels.line(width);
            let outer = self.pixels.area(area.expand(width / 2.0));
            (outer.shrink(line / 2.0), line)
        } else {
            (area, width)
        };
        let path = if corner == iced::border::Radius::default() {
            Path::rectangle(area.position(), area.size())
        } else {
            Path::rounded_rectangle(area.position(), area.size(), corner)
        };
        self.stroke(&path, stroke(ink, width, dashes));
    }

    /// `outline_rounded` on the canvas's own edge, where only its inner half shows.
    pub(crate) fn outline_inner_half(
        &mut self,
        area: Rectangle,
        corner: f32,
        ink: Color,
        width: f32,
    ) {
        let (area, width) = match self.pixels.lines {
            None => (area, width),
            Some(_) => (area.shrink(width / 4.0), width / 2.0),
        };
        self.outline_rounded(area, corner, ink, width);
    }

    /// Draws `area` as a picture of cells (`Pixels::cells`): `draw` is given its room in cells, and a cell
    /// is its unit.
    pub(crate) fn in_cells(&mut self, area: Rectangle, draw: impl FnOnce(&mut Frame, Rectangle)) {
        if self.pixels.lines.is_none() {
            return draw(self, area);
        }
        let (size, cell) = self.pixels.cells(area.size());
        self.in_units(self.pixels.area(area).position(), size, cell, draw);
    }

    /// Draws `area` pixel by pixel: `draw` is given its room in pixels, which are its unit, and how many go to
    /// the point. For what has too little room for cells.
    pub(crate) fn in_pixels(
        &mut self,
        area: Rectangle,
        draw: impl FnOnce(&mut Frame, Rectangle, f32),
    ) {
        let Some(s) = self.pixels.lines else {
            return draw(self, area, 1.0);
        };
        let area = self.pixels.area(area);
        let size = self.pixels.drawing(area.size());
        self.in_units(area.position(), size, 1.0 / s, |frame, area| {
            draw(frame, area, s)
        });
    }

    /// Draws from `corner` in units `cell` points large, `size` of them.
    fn in_units(
        &mut self,
        corner: Point,
        size: Size,
        cell: f32,
        draw: impl FnOnce(&mut Frame, Rectangle),
    ) {
        let points = (self.pixels, self.size, self.stroked);
        self.moved(Move::Kept);
        self.moved(Move::By(Vector::new(corner.x, corner.y)));
        self.moved(Move::Scaled(cell));
        (self.pixels, self.size) = (Pixels::UNFITTED, size);
        self.stroked *= cell;
        draw(self, Rectangle::with_size(size));
        self.raw.pop_transform();
        while !matches!(self.moves.pop(), Some(Move::Kept) | None) {}
        (self.pixels, self.size, self.stroked) = points;
    }

    /// Draws with nothing shown outside `region`, over what was drawn before it and under what comes after.
    /// The software renderer cuts only the text.
    pub(crate) fn with_clip<R>(
        &mut self,
        region: Rectangle,
        draw: impl FnOnce(&mut Frame) -> R,
    ) -> R {
        // iced's frame for a graphics card keeps the shapes of its own apart from those put into it, and
        // hands its own on last. So once it has some, it goes whole into a new one, which draws on.
        if std::mem::take(&mut self.drawn) {
            let next = self.draft(self.room);
            let before = std::mem::replace(&mut self.raw, next);
            self.raw.paste(before);
        }
        let region = self.on_canvas(self.pixels.area(region));
        // iced shows a clip within another one whole.
        let nothing = Rectangle::new(region.position(), Size::ZERO);
        let room = region.intersection(&self.room).unwrap_or(nothing);
        let mut inner = Frame {
            raw: self.draft(room),
            room,
            moves: self.moves.clone(),
            drawn: false,
            ..*self
        };
        let result = draw(&mut inner);
        self.raw.paste(inner.raw);
        result
    }

    /// The box around `area` before any move.
    fn on_canvas(&self, area: Rectangle) -> Rectangle {
        if self.moves.is_empty() {
            return area;
        }
        let far = area.position() + Vector::new(area.width, area.height);
        let corners = [
            (area.x, area.y),
            (far.x, area.y),
            (area.x, far.y),
            (far.x, far.y),
        ];
        let corners = corners.map(|(x, y)| {
            let moves = self.moves.iter().rev();
            moves.fold(Point::new(x, y), |at, by| by.of(at))
        });
        let least = |of: fn(&Point) -> f32| corners.iter().map(of).fold(f32::INFINITY, f32::min);
        let most = |of: fn(&Point) -> f32| corners.iter().map(of).fold(-f32::INFINITY, f32::max);
        let at = Point::new(least(|at| at.x), least(|at| at.y));
        let size = Size::new(most(|at| at.x) - at.x, most(|at| at.y) - at.y);
        Rectangle::new(at, size)
    }

    pub(crate) fn translate(&mut self, by: Vector) {
        self.moved(Move::By(by));
    }

    pub(crate) fn rotate(&mut self, angle: f32) {
        self.moved(Move::Turned(angle));
    }

    pub(crate) fn into_geometry(self) -> Geometry {
        self.raw.into_geometry()
    }
}

/// A canvas's drawing, kept until it is cleared or its size on the screen changes. iced's own lends a frame
/// that nothing can be put into.
#[derive(Debug, Default)]
pub(crate) struct Cache(cache::Cache<(Size, <Geometry as Cached>::Cache)>);

impl Cache {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn clear(&self) {
        self.0.clear();
    }

    pub(crate) fn draw(
        &self,
        renderer: &Renderer,
        pixels: Pixels,
        size: Size,
        draw: impl FnOnce(&mut Frame),
    ) -> Geometry {
        let on_screen = pixels.drawing(size);
        let previous = match &*self.0.state().borrow() {
            cache::State::Filled {
                current: (of, kept),
            } if *of == on_screen => {
                return Cached::load(kept);
            }
            cache::State::Filled { current } => Some(current.1.clone()),
            cache::State::Empty { previous } => previous.as_ref().map(|(_, kept)| kept.clone()),
        };
        let mut frame = Frame::new(renderer, pixels, size);
        draw(&mut frame);
        let kept = frame.into_geometry().cache(self.0.group(), previous);
        let drawing = Cached::load(&kept);
        self.0.put((on_screen, kept));
        drawing
    }
}

/// A drawing in `area`, from the nearest pixel, for a widget that draws itself and isn't a canvas.
pub(crate) fn draw_in(
    renderer: &mut Renderer,
    pixels: Pixels,
    area: Rectangle,
    draw: impl FnOnce(&mut Frame),
) {
    let mut frame = Frame::new(renderer, pixels, area.size());
    draw(&mut frame);
    let drawing = frame.into_geometry();
    let place = Transformation::translate(pixels.place(area.x), pixels.place(area.y))
        * Transformation::scale(1.0 / pixels.lines.unwrap_or(1.0));
    renderer.with_transformation(place, |renderer| {
        geometry::Renderer::draw_geometry(renderer, drawing);
    });
}

/// iced's canvas, whose program draws with a `Frame` or `Cache` here, given the same `pixels`.
///
/// iced 0.14 draws a canvas exactly where the layout has it, which between whole scales is seldom on a
/// pixel's edge, and then every line in it is soft. This one starts on the nearest pixel, as iced's boxes
/// do, and ends on one. What scrolls it has to move by whole pixels too: `viewport::scrolled`.
pub(crate) struct Canvas<P, M>
where
    P: canvas::Program<M>,
{
    drawn: canvas::Canvas<P, M>,
    pixels: Pixels,
}

impl<P: canvas::Program<M>, M> Canvas<P, M> {
    pub(crate) fn new(pixels: Pixels, program: P) -> Self {
        Self {
            drawn: canvas::Canvas::new(program),
            pixels,
        }
    }

    pub(crate) fn width(mut self, width: impl Into<Length>) -> Self {
        self.drawn = self.drawn.width(width);
        self
    }

    pub(crate) fn height(mut self, height: impl Into<Length>) -> Self {
        self.drawn = self.drawn.height(height);
        self
    }
}

impl<P: canvas::Program<M>, M> Widget<M, iced::Theme, Renderer> for Canvas<P, M> {
    fn tag(&self) -> tree::Tag {
        self.drawn.tag()
    }

    fn state(&self) -> tree::State {
        self.drawn.state()
    }

    fn size(&self) -> Size<Length> {
        self.drawn.size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.drawn.layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.drawn.operate(tree, layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        self.drawn.update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.drawn
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        // Its corners stand on pixels where iced's boxes have theirs, so it lines up with one beside it.
        let bounds = layout.bounds();
        let (left, top) = (self.pixels.place(bounds.x), self.pixels.place(bounds.y));
        let size = Size::new(
            self.pixels.place(bounds.x + bounds.width) - left,
            self.pixels.place(bounds.y + bounds.height) - top,
        );
        if self.pixels.lines.is_none() && Rectangle::new(Point::new(left, top), size) == bounds {
            return (self.drawn).draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
        let fitted = layout::Node::new(size).move_to(bounds.position());
        let layout = Layout::new(&fitted);
        // The drawing shrinks about its own corner, where iced puts it next.
        let shrink = Transformation::translate(left, top)
            * Transformation::scale(1.0 / self.pixels.lines.unwrap_or(1.0))
            * Transformation::translate(-bounds.x, -bounds.y);
        renderer.with_transformation(shrink, |renderer| {
            (self.drawn).draw(tree, renderer, theme, style, layout, cursor, viewport);
        });
    }
}

impl<'a, P, M> From<Canvas<P, M>> for Element<'a, M>
where
    P: canvas::Program<M> + 'a,
    M: 'a,
{
    fn from(canvas: Canvas<P, M>) -> Self {
        Element::new(canvas)
    }
}

#[cfg(test)]
pub(crate) mod screen_tests;
#[cfg(test)]
mod tests;
