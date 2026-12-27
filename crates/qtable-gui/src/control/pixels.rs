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
//! At 100 % on a screen of one or two pixels to the point nothing is fitted: points are whole pixels there,
//! and everything is drawn as iced draws it.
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

/// Pixels to the point where lines need fitting to them, and nothing where they don't.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Pixels(Option<f32>);

impl Pixels {
    /// Draws as iced does.
    pub(crate) const UNFITTED: Self = Self(None);

    /// For a screen of `screen` pixels to its own point, with everything drawn at `zoom`.
    pub(crate) fn of(screen: f32, zoom: f32) -> Self {
        let whole = zoom == 1.0 && screen.fract() == 0.0;
        Self((!whole && screen > 0.0).then_some(screen * zoom))
    }

    /// The thickness of a line `points` thick.
    pub(crate) fn line(self, points: f32) -> f32 {
        self.0.map_or(points, |s| (points * s).round().max(1.0) / s)
    }

    /// The nearest place an edge at `at` can stand.
    pub(crate) fn edge(self, at: f32) -> f32 {
        self.0.map_or(at, |s| (at * s + BIAS).round() / s)
    }

    /// `length` from `start`, on whole pixels: as (start, length).
    fn span(self, start: f32, length: f32) -> (f32, f32) {
        let Some(s) = self.0.filter(|_| length > 0.0) else {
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
        if self.0.is_none() {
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
        if self.0.is_none() {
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
        self.0.map_or(at, |_| {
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
        self.0.map_or(x.round(), |_| self.span(x - 0.5, 1.0).0)
    }

    /// `area` as a picture of cells: how many cells it holds, and the size of one. A cell takes a whole
    /// number of pixels, so what is drawn in cells has neither soft edges nor uneven steps, and `area`
    /// keeps the remainder at its right and foot.
    pub(crate) fn cells(self, area: Size) -> (Size, f32) {
        let cell = self.line(1.0);
        match self.0 {
            None => (area, 1.0),
            Some(_) => {
                let count = |length: f32| (length / cell + BIAS).floor();
                (Size::new(count(area.width), count(area.height)), cell)
            }
        }
    }

    /// The size of a drawing that covers `size`, in the units iced is given it in.
    fn drawing(self, size: Size) -> Size {
        self.0.map_or(size, |s| {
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

/// One lives on the stack while a canvas draws, so its size costs nothing.
#[allow(clippy::large_enum_variant)]
enum Held<'a> {
    Own(canvas::Frame),
    Lent(&'a mut canvas::Frame),
}

/// A canvas's frame, in points, whose straight edges fall on whole pixels.
pub(crate) struct Frame<'a> {
    held: Held<'a>,
    pixels: Pixels,
    size: Size,
    /// iced scales a path with its frame, and not the width of its stroke.
    stroked: f32,
}

impl<'a> Frame<'a> {
    pub(crate) fn new(renderer: &Renderer, pixels: Pixels, size: Size) -> Self {
        let frame = canvas::Frame::new(renderer, pixels.drawing(size));
        Self::over(Held::Own(frame), pixels, size)
    }

    fn over(mut held: Held<'a>, pixels: Pixels, size: Size) -> Self {
        if let Some(s) = pixels.0 {
            match &mut held {
                Held::Own(frame) => frame.scale(s),
                Held::Lent(frame) => frame.scale(s),
            }
        }
        Self {
            held,
            pixels,
            size,
            stroked: pixels.0.unwrap_or(1.0),
        }
    }

    fn raw(&mut self) -> &mut canvas::Frame {
        match &mut self.held {
            Held::Own(frame) => frame,
            Held::Lent(frame) => frame,
        }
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
        self.raw().fill(path, fill);
    }

    /// A stroke as it is: `rule` and `outline` draw straight ones.
    pub(crate) fn stroke<'s>(&mut self, path: &Path, stroke: impl Into<Stroke<'s>>) {
        let mut stroke = stroke.into();
        stroke.width *= self.stroked;
        self.raw().stroke(path, stroke);
    }

    pub(crate) fn fill_text(&mut self, text: impl Into<Text>) {
        self.raw().fill_text(text);
    }

    /// A filled rectangle that at 100 % may end between two pixels, and is soft there.
    pub(crate) fn fill_area(&mut self, area: Rectangle, fill: impl Into<Fill>) {
        let area = self.pixels.area(area);
        self.fill(&Path::rectangle(area.position(), area.size()), fill);
    }

    pub(crate) fn fill_rectangle(&mut self, at: Point, size: Size, fill: impl Into<Fill>) {
        let area = self.pixels.area(Rectangle::new(at, size));
        self.raw()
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
        self.raw().fill(&path, fill);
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
        let (area, width) = if self.pixels.0.is_some() {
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
        let (area, width) = match self.pixels.0 {
            None => (area, width),
            Some(_) => (area.shrink(width / 4.0), width / 2.0),
        };
        self.outline_rounded(area, corner, ink, width);
    }

    /// Draws `area` as a picture of cells (`Pixels::cells`): `draw` is given its room in cells, and a cell
    /// is its unit.
    pub(crate) fn in_cells(
        &mut self,
        area: Rectangle,
        draw: impl FnOnce(&mut Frame<'_>, Rectangle),
    ) {
        if self.pixels.0.is_none() {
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
        draw: impl FnOnce(&mut Frame<'_>, Rectangle, f32),
    ) {
        let Some(s) = self.pixels.0 else {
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
        draw: impl FnOnce(&mut Frame<'_>, Rectangle),
    ) {
        let stroked = self.stroked * cell;
        self.raw().with_save(|frame| {
            frame.translate(Vector::new(corner.x, corner.y));
            frame.scale(cell);
            let held = Held::Lent(frame);
            let mut frame = Frame {
                held,
                pixels: Pixels::UNFITTED,
                size,
                stroked,
            };
            draw(&mut frame, Rectangle::with_size(size));
        });
    }

    /// Draws with nothing shown outside `region`.
    pub(crate) fn with_clip<R>(
        &mut self,
        region: Rectangle,
        draw: impl FnOnce(&mut Frame<'_>) -> R,
    ) -> R {
        let (pixels, size) = (self.pixels, self.size);
        let region = pixels.0.map_or(region, |s| pixels.area(region) * s);
        self.raw().with_clip(region, |frame| {
            draw(&mut Frame::over(Held::Lent(frame), pixels, size))
        })
    }

    pub(crate) fn translate(&mut self, by: Vector) {
        self.raw().translate(by);
    }

    pub(crate) fn rotate(&mut self, angle: f32) {
        self.raw().rotate(angle);
    }

    /// The drawing of a frame of its own; one lent by a cache is the cache's.
    pub(crate) fn into_geometry(self) -> Geometry {
        match self.held {
            Held::Own(frame) => frame.into_geometry(),
            Held::Lent(_) => unreachable!("a lent frame is never handed on"),
        }
    }
}

/// A canvas's drawing, kept until it is cleared or its size on the screen changes.
#[derive(Debug, Default)]
pub(crate) struct Cache(canvas::Cache);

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
        draw: impl FnOnce(&mut Frame<'_>),
    ) -> Geometry {
        self.0.draw(renderer, pixels.drawing(size), |frame| {
            draw(&mut Frame::over(Held::Lent(frame), pixels, size));
        })
    }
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
        let Some(s) = self.pixels.0 else {
            return (self.drawn).draw(tree, renderer, theme, style, layout, cursor, viewport);
        };
        // Its corners stand on pixels where iced's boxes have theirs, so it lines up with one beside it.
        let Rectangle {
            x,
            y,
            width,
            height,
        } = layout.bounds();
        let (left, top) = (self.pixels.edge(x), self.pixels.edge(y));
        let size = Size::new(
            self.pixels.edge(x + width) - left,
            self.pixels.edge(y + height) - top,
        );
        let fitted = layout::Node::new(size).move_to(Point::new(x, y));
        let layout = Layout::new(&fitted);
        // The drawing shrinks about its own corner, where iced puts it next.
        let shrink = Transformation::translate(left, top)
            * Transformation::scale(1.0 / s)
            * Transformation::translate(-x, -y);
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
mod screen_tests;
#[cfg(test)]
mod tests;
