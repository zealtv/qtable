//! The small pictures of a Surface's controls, 10 by 7 points in the ink around them: before a caption on the
//! editor's display, and before a name in the Control menu (accepted 2026-12-29).
use crate::control::pixels::{self, Pixels};
use iced::advanced::{Layout, Renderer as _, Widget, layout, renderer, widget::Tree};
use iced::{Border, Color, Element, Length, Point, Rectangle, Renderer, Size, mouse};
use qtable_engine::model::{ColourSize, Control, JointKind};

/// The room every picture has, whatever it takes of it.
pub(crate) const SIZE: Size = Size::new(10.0, 7.0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Picture {
    /// A slider part filled, a dial with its hand, a number at the right of its box, a toggle's lamp, an
    /// Enum's arrow and a text's first letters.
    One(Control),
    /// A pad with its handle, a swatch's bar over its chips, a picker's field over its strip, or a span's bar
    /// on the line of its range.
    Joint(JointKind),
    /// The braces a path variable is written in.
    Variable,
}

impl Picture {
    /// What it takes of `SIZE`, in a row with a caption after it.
    pub(crate) fn width(self) -> f32 {
        match self {
            Self::One(Control::Dial | Control::Toggle) => SIZE.height,
            _ => SIZE.width,
        }
    }

    /// Draws it in the ink given, its corner at `at`.
    pub(crate) fn draw(self, renderer: &mut Renderer, pixels: Pixels, at: Point, ink: Color) {
        let line = pixels.line(1.0);
        let mut pen = Pen { renderer, at, ink };
        match self {
            Self::One(control) => pen.one(control, pixels, line),
            Self::Joint(JointKind::Xy) => {
                pen.frame(SIZE.width, SIZE.height, pixels, 0.0);
                pen.block(line + 4.0, line + 1.0, 2.0, 2.0);
            }
            Self::Joint(JointKind::Colour(colour)) => match colour.size {
                ColourSize::Swatch => {
                    pen.block(0.0, 0.0, SIZE.width, 4.0);
                    for chip in [0.0, 4.0, 8.0] {
                        pen.block(chip, 5.0, 2.0, 2.0);
                    }
                }
                ColourSize::Picker => {
                    pen.frame(SIZE.width, 5.0, pixels, 0.0);
                    pen.block(6.0, 1.0 + line, 1.0, 1.0);
                    pen.block(0.0, SIZE.height - line, SIZE.width, line);
                }
            },
            Self::Joint(JointKind::Span) => {
                let middle = (4.0 - line) / 2.0 + 1.5;
                pen.block(0.0, middle, 3.0, line);
                pen.block(3.0, 1.5, SIZE.width - 6.0, 4.0);
                pen.block(SIZE.width - 3.0, middle, 3.0, line);
            }
            Self::Variable => {
                for (stem, tip, nub) in [(2.0, 3.0, 1.0), (7.0, 6.0, 8.0)] {
                    pen.block(tip, 0.0, 1.0, line);
                    pen.block(stem, 0.0, 1.0, 3.0);
                    pen.block(nub, 3.0, 1.0, 1.0);
                    pen.block(stem, 4.0, 1.0, 3.0);
                    pen.block(tip, SIZE.height - line, 1.0, line);
                }
            }
        }
    }
}

struct Pen<'r> {
    renderer: &'r mut Renderer,
    at: Point,
    ink: Color,
}

impl Pen<'_> {
    fn quad(&mut self, area: Rectangle, border: Border, fill: Color) {
        let bounds = area + (self.at - Point::ORIGIN);
        let quad = renderer::Quad {
            bounds,
            border,
            ..renderer::Quad::default()
        };
        self.renderer.fill_quad(quad, fill);
    }

    fn block(&mut self, x: f32, y: f32, width: f32, height: f32) {
        let area = Rectangle::new(Point::new(x, y), Size::new(width, height));
        self.quad(area, Border::default(), self.ink);
    }

    fn frame(&mut self, width: f32, height: f32, pixels: Pixels, radius: f32) {
        let border = Border {
            color: self.ink,
            width: pixels.line(1.0),
            radius: radius.into(),
        };
        let area = Rectangle::with_size(Size::new(width, height));
        self.quad(area, border, Color::TRANSPARENT);
    }

    fn one(&mut self, control: Control, pixels: Pixels, line: f32) {
        let Size { width, height } = SIZE;
        if control == Control::Enum {
            use crate::control::arrow;
            let corner = Point::new((width - arrow::WIDTH) / 2.0, (height - arrow::HEIGHT) / 2.0);
            let at = self.at + (corner - Point::ORIGIN);
            let area = Rectangle::new(at, Size::new(arrow::WIDTH, arrow::HEIGHT));
            let ink = self.ink;
            pixels::draw_in(self.renderer, pixels, area, |frame| arrow::down(frame, ink));
            return;
        }
        if control == Control::Toggle {
            self.block(0.0, 0.0, height, height);
            return;
        }
        let dial = control == Control::Dial;
        let width = Picture::One(control).width();
        // The filled part inside the frame: from its left, how far, and how wide.
        let inside = width - 2.0 * line;
        let (from, wide) = match control {
            Control::Slider => (0.0, inside / 2.0),
            Control::Dial => ((inside - line) / 2.0, line),
            Control::NumberBox => (inside - 3.0, 2.0),
            Control::Text => (1.0, 2.0),
            Control::Toggle | Control::Enum | Control::Colour => (0.0, inside),
        };
        let tall = (height - 2.0 * line) / if dial { 2.0 } else { 1.0 };
        self.frame(width, height, pixels, if dial { height / 2.0 } else { 0.0 });
        self.block(line + from, line, wide, tall);
    }
}

/// A picture on its own, for a row of widgets.
struct Alone(Picture, Pixels, Color);

impl<M> Widget<M, iced::Theme, Renderer> for Alone {
    fn size(&self) -> Size<Length> {
        Size::new(self.0.width().into(), SIZE.height.into())
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::new(self.0.width(), SIZE.height))
    }
    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &iced::Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        let Self(picture, pixels, ink) = *self;
        picture.draw(renderer, pixels, layout.position(), ink);
    }
}

pub(crate) fn alone<'a, M: 'a>(picture: Picture, pixels: Pixels, ink: Color) -> Element<'a, M> {
    Element::new(Alone(picture, pixels, ink))
}
