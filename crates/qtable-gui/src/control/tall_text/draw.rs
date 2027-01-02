//! How a page of text is drawn, and where on the window its letters stand.
//!
//! Within a layer every quad lies under every letter, whatever the order they are given in (iced_wgpu and
//! iced_tiny_skia 0.14), so the marks, the washes, the selection and the caret are all quads under the text.
use super::held::{self, FONT, Held};
use super::{Lit, Mark};
use crate::control::Theme;
use crate::control::theme::faded;
use crate::style::detail::{
    TALL_TEXT_BAR, TALL_TEXT_GUTTER, TALL_TEXT_INSET, TALL_TEXT_NUMBER_INSET,
    TALL_TEXT_NUMBER_SIZE, TALL_TEXT_ROW, TALL_TEXT_SIZE, TEXT_SELECTION_ALPHA,
};
use iced::advanced::text::{self, Renderer as _};
use iced::advanced::{Renderer as _, renderer};
use iced::{Color, Font, Pixels, Point, Rectangle, Renderer, Size, Vector, alignment, font};

/// How far a selection runs on past the end of a line whose end is in it.
const LINE_END: f32 = 4.0;
/// The caret's thickness, a frame's, and an underline's.
const CARET: f32 = 1.0;
const OUTLINE: f32 = 1.0;
const UNDERLINE: f32 = 2.0;
const SEMIBOLD: Font = Font {
    weight: font::Weight::Semibold,
    ..FONT
};

/// Where the parts of a page stand on the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Page {
    pub(super) bounds: Rectangle,
    /// Where the text shows. It is a whole number of rows high, so no row is cut through.
    pub(super) view: Rectangle,
    /// Where the first letter of the first line in sight stands, or would if it weren't scrolled away. On a whole
    /// pixel: between two, every letter would change shape as it scrolls.
    pub(super) corner: Point,
}

impl Page {
    /// `along` is how far the text is scrolled to the right.
    pub(super) fn new(bounds: Rectangle, theme: &Theme, along: f32) -> Self {
        let top = theme.pixels.place(bounds.y + TALL_TEXT_INSET);
        let rows = ((bounds.height - 2.0 * TALL_TEXT_INSET) / TALL_TEXT_ROW).floor();
        let view = Rectangle::new(
            Point::new(theme.pixels.place(bounds.x + TALL_TEXT_GUTTER), top),
            Size::new(
                (bounds.width - TALL_TEXT_GUTTER).max(0.0),
                rows.max(1.0) * TALL_TEXT_ROW,
            ),
        );
        let left = theme.pixels.place(view.x + TALL_TEXT_INSET - along);
        Self {
            bounds,
            view,
            corner: Point::new(left, top),
        }
    }

    /// `at`, on the window, counted from the text's corner.
    pub(super) fn in_text(&self, at: Point) -> Point {
        Point::ORIGIN + (at - self.corner)
    }

    /// The column of line numbers.
    fn gutter(&self) -> Rectangle {
        let width = self.view.x - self.bounds.x;
        Rectangle::new(
            Point::new(self.bounds.x, self.view.y),
            Size::new(width, self.view.height),
        )
    }

    /// Where the letter at `byte` of `line` starts, as tall as its row and no wider than nothing; the page's edge, where
    /// it is scrolled past that. None with the line out of sight.
    pub(super) fn word(&self, held: &Held, line: usize, byte: usize) -> Option<Rectangle> {
        let right = self.view.x + self.view.width;
        let x = (self.corner.x + held.x_of(line, byte)).clamp(self.view.x, right);
        let at = Point::new(x, self.corner.y + held.y_of(line));
        let size = Size::new(0.0, TALL_TEXT_ROW);
        (held.in_sight().contains(&line)).then_some(Rectangle::new(at, size))
    }

    /// The caret's place, for what an input method shows beside it; the page's corner with its line out of sight.
    pub(super) fn beside(&self, held: &Held) -> Rectangle {
        let at = held.caret().position;
        let place = self.word(held, at.line, at.column);
        let corner = Rectangle::new(self.view.position(), Size::new(0.0, TALL_TEXT_ROW));
        Rectangle {
            width: CARET,
            ..place.unwrap_or(corner)
        }
    }

    /// The letters of `line` from `left` to `right` of the text's corner, as far as they show.
    pub(super) fn part(
        &self,
        held: &Held,
        line: usize,
        left: f32,
        right: f32,
    ) -> Option<Rectangle> {
        let at = self.corner + Vector::new(left, held.y_of(line));
        Rectangle::new(at, Size::new(right - left, TALL_TEXT_ROW)).intersection(&self.view)
    }
}

/// All that a picture of the page is made of.
pub(super) struct Look<'a> {
    pub(super) held: &'a Held,
    pub(super) page: Page,
    pub(super) theme: &'a Theme,
    pub(super) marks: &'a [Mark],
    pub(super) lit: &'a [Lit],
    pub(super) placeholder: &'a str,
    /// Whether the caret shows now.
    pub(super) caret: bool,
}

impl Look<'_> {
    pub(super) fn draw(&self, renderer: &mut Renderer) {
        let quads = self.quads();
        for (area, colour) in &quads {
            quad(renderer, *area, *colour);
        }
        self.numbers(renderer);
        self.hint(renderer);
        renderer.fill_editor(
            &self.held.editor,
            self.page.corner,
            self.theme.control_foreground,
            self.page.view,
        );
        self.light(renderer, &quads);
    }

    /// Everything that lies under the letters, from the ground up, on whole pixels.
    fn quads(&self) -> Vec<(Rectangle, Color)> {
        let mut quads = vec![(self.page.bounds, self.theme.field_background)];
        self.mark(&mut quads);
        self.wash(&mut quads);
        self.select(&mut quads);
        if self.caret
            && let Some(caret) = caret_at(self.held, &self.page, self.theme)
        {
            quads.push((caret, self.theme.control_foreground));
        }
        for (area, _) in &mut quads {
            *area = self.whole(*area);
        }
        quads
    }

    /// `area` on whole pixels, also where no line is fitted to them: a soft edge would show where a piece of the
    /// ground is drawn a second time, under lit letters.
    pub(super) fn whole(&self, area: Rectangle) -> Rectangle {
        let pixels = self.theme.pixels;
        let [left, right] = [area.x, area.x + area.width].map(|x| pixels.place(x));
        let [top, foot] = [area.y, area.y + area.height].map(|y| pixels.place(y));
        let pixel = 1.0 / pixels.scale();
        Rectangle::new(
            Point::new(left, top),
            Size::new((right - left).max(pixel), (foot - top).max(pixel)),
        )
    }

    /// The marks whose lines are in sight.
    fn marks(&self) -> impl Iterator<Item = &Mark> {
        let sight = self.held.in_sight();
        (self.marks.iter()).filter(move |mark| sight.contains(&mark.line))
    }

    fn mark(&self, quads: &mut Vec<(Rectangle, Color)>) {
        let (held, page) = (self.held, &self.page);
        let (bar, outline, under) = (
            self.theme.pixels.line(TALL_TEXT_BAR),
            self.theme.pixels.line(OUTLINE),
            self.theme.pixels.line(UNDERLINE),
        );
        let gutter = page.gutter();
        for mark in self.marks() {
            let top = page.corner.y + held.y_of(mark.line);
            if let Some(colour) = mark.bar {
                let at = Point::new(gutter.x, top);
                let bar = Rectangle::new(at, Size::new(bar, TALL_TEXT_ROW));
                quads.extend(bar.intersection(&gutter).map(|bar| (bar, colour)));
            }
            if let Some(colour) = mark.outline {
                let (x, width) = (page.view.x, page.view.width);
                let side = |x, y, width, height| {
                    let side = Rectangle::new(Point::new(x, y), Size::new(width, height));
                    (side, colour)
                };
                quads.extend([
                    side(x, top, width, outline),
                    side(x, top + TALL_TEXT_ROW - outline, width, outline),
                    side(x, top, outline, TALL_TEXT_ROW),
                    side(x + width - outline, top, outline, TALL_TEXT_ROW),
                ]);
            }
            if let Some((bytes, colour)) = &mark.under {
                let left = held.x_of(mark.line, bytes.start);
                // One past the line's end still shows.
                let right = held.x_of(mark.line, bytes.end).max(left + LINE_END);
                // Clear of the outline under it.
                let foot = TALL_TEXT_ROW - outline - under;
                quads.extend(page.part(held, mark.line, left, right).map(|part| {
                    let at = Point::new(part.x, top + foot);
                    (Rectangle::new(at, Size::new(part.width, under)), *colour)
                }));
            }
        }
    }

    fn select(&self, quads: &mut Vec<(Rectangle, Color)>) {
        let held = self.held;
        let Some(selected) = held::in_order(held.caret()) else {
            return;
        };
        let wash = faded(self.theme.chosen_default, TEXT_SELECTION_ALPHA);
        for line in held.in_sight() {
            if line < selected.start.line || line > selected.end.line {
                continue;
            }
            let from = (line == selected.start.line).then_some(selected.start.column);
            let left = held.x_of(line, from.unwrap_or(0));
            let right = if line == selected.end.line {
                held.x_of(line, selected.end.column)
            } else {
                held.x_of(line, usize::MAX) + LINE_END
            };
            quads.extend((self.page.part(held, line, left, right)).map(|part| (part, wash)));
        }
    }

    /// Whether there is no text, not even a second line.
    fn is_empty(&self) -> bool {
        self.held.line_count() == 1 && self.held.line(0).is_empty()
    }

    /// The placeholder, where there is no text.
    fn hint(&self, renderer: &mut Renderer) {
        if !self.is_empty() {
            return;
        }
        let hint = text::Text {
            content: self.placeholder.to_owned(),
            bounds: Size::new(self.page.view.width - TALL_TEXT_INSET, TALL_TEXT_ROW),
            size: Pixels(TALL_TEXT_SIZE),
            line_height: text::LineHeight::Absolute(Pixels(TALL_TEXT_ROW)),
            font: FONT,
            align_x: text::Alignment::Left,
            align_y: alignment::Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
        };
        let ink = self.theme.text_disabled;
        renderer.fill_text(hint, self.page.corner, ink, self.page.view);
    }

    /// The lines' numbers, once there is text: beside the placeholder one would make it look typed.
    fn numbers(&self, renderer: &mut Renderer) {
        if self.is_empty() {
            return;
        }
        let gutter = self.page.gutter();
        let right = gutter.x + gutter.width - TALL_TEXT_NUMBER_INSET;
        for line in self.held.in_sight() {
            let outlined = (self.marks())
                .filter(|mark| mark.line == line)
                .find_map(|mark| mark.outline);
            let number = text::Text {
                content: (line + 1).to_string(),
                bounds: Size::new(f32::INFINITY, TALL_TEXT_ROW),
                size: Pixels(TALL_TEXT_NUMBER_SIZE),
                line_height: text::LineHeight::Absolute(Pixels(TALL_TEXT_ROW)),
                font: if outlined.is_some() { SEMIBOLD } else { FONT },
                align_x: text::Alignment::Right,
                align_y: alignment::Vertical::Top,
                shaping: text::Shaping::Basic,
                wrapping: text::Wrapping::None,
            };
            let at = Point::new(right, self.page.corner.y + self.held.y_of(line));
            let ink = outlined.unwrap_or(self.theme.label_ink);
            renderer.fill_text(number, at, ink, gutter);
        }
    }
}

pub(super) fn quad(renderer: &mut Renderer, bounds: Rectangle, colour: Color) {
    let quad = renderer::Quad {
        bounds,
        ..Default::default()
    };
    renderer.fill_quad(quad, colour);
}

/// The caret, where it shows.
pub(super) fn caret_at(held: &Held, page: &Page, theme: &Theme) -> Option<Rectangle> {
    let at = held.caret().position;
    let x = held.x_of(at.line, at.column);
    page.part(held, at.line, x, x + theme.pixels.line(CARET))
}
