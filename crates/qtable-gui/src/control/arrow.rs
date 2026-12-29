//! The arrow on a chooser's closed face: one filled triangle, 6 pt wide and 4 pt tall, centred
//! 7 pt from the face's right frame and vertically in it (decided 2026-12-17; Live's choosers
//! carry a solid triangle about a third of the box's height). Iced's own pick list glyph
//! measured about 4 by 2 pt, so every chooser face draws this instead: the boxed pick list
//! (an overlay over its face), the disabled face and the multi-select face (a fixed-size
//! triangle beside their text).
use crate::control::pixels::{Canvas, Frame, Pixels};
use iced::widget::canvas::{Geometry, Path, Program};
use iced::widget::stack;
use iced::{Color, Element, Length, Point, Rectangle, Renderer, Size, mouse};

/// The triangle's width and height.
pub(crate) const WIDTH: f32 = 6.0;
pub(crate) const HEIGHT: f32 = 4.0;
/// The distance from the face's right frame to the triangle's centre.
pub(crate) const CENTRE_INSET: f32 = 7.0;
/// The room a face's text leaves at its right for the arrow: the triangle, the 4 pt frame to
/// text gap the faces use at the left, and the triangle's own inset from the frame.
pub(crate) const TEXT_CLEARANCE: f32 = CENTRE_INSET + WIDTH / 2.0 + 4.0;

/// The triangle's corners in a face `size` points square-on: pointing down, centred
/// `CENTRE_INSET` from the right edge and halfway down.
pub(crate) fn corners(size: Size) -> [Point; 3] {
    let centre = size.width - CENTRE_INSET;
    let top = (size.height - HEIGHT) / 2.0;
    [
        Point::new(centre - WIDTH / 2.0, top),
        Point::new(centre + WIDTH / 2.0, top),
        Point::new(centre, top + HEIGHT),
    ]
}

/// A triangle filling a whole face, laid over the face and answering no pointer.
struct Overlay {
    pixels: Pixels,
    ink: Color,
}

impl<M> Program<M> for Overlay {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, self.pixels, bounds.size());
        paint(&mut frame, bounds.size(), self.ink);
        vec![frame.into_geometry()]
    }
}

/// A triangle alone in a 6 by 4 box, for a face that lays its text and arrow out in a row (its
/// right padding supplies the inset).
struct Alone {
    pixels: Pixels,
    ink: Color,
}

impl<M> Program<M> for Alone {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, self.pixels, bounds.size());
        down(&mut frame, self.ink);
        vec![frame.into_geometry()]
    }
}

/// The triangle in a frame of its own size.
pub(crate) fn down(frame: &mut Frame, ink: Color) {
    let [a, b, c] = [
        Point::new(0.0, 0.0),
        Point::new(WIDTH, 0.0),
        Point::new(WIDTH / 2.0, HEIGHT),
    ];
    frame.fill(&triangle(a, b, c), ink);
}

fn triangle(a: Point, b: Point, c: Point) -> Path {
    Path::new(|path| {
        path.move_to(a);
        path.line_to(b);
        path.line_to(c);
        path.close();
    })
}

fn paint(frame: &mut Frame, size: Size, ink: Color) {
    let [mut a, mut b, c] = corners(size);
    a.y = frame.pixels().edge(a.y);
    b.y = a.y;
    frame.fill(&triangle(a, b, c), ink);
}

/// `face` with the arrow laid over it, `width` wide as the face is. The face keeps the pointer:
/// the overlay draws only.
pub(crate) fn over<'a, M: 'a>(
    face: impl Into<Element<'a, M>>,
    width: impl Into<Length>,
    pixels: Pixels,
    ink: Color,
) -> Element<'a, M> {
    stack![
        face.into(),
        Canvas::new(pixels, Overlay { pixels, ink })
            .width(Length::Fill)
            .height(Length::Fill)
    ]
    .width(width)
    .into()
}

/// The arrow alone, 6 by 4 pt, for a row that holds a face's text beside it.
pub(crate) fn alone<'a, M: 'a>(pixels: Pixels, ink: Color) -> Element<'a, M> {
    Canvas::new(pixels, Alone { pixels, ink })
        .width(Length::Fixed(WIDTH))
        .height(Length::Fixed(HEIGHT))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extent(size: Size) -> (f32, f32, f32, f32) {
        let points = corners(size);
        let (mut left, mut right) = (f32::MAX, f32::MIN);
        let (mut top, mut bottom) = (f32::MAX, f32::MIN);
        for p in points {
            left = left.min(p.x);
            right = right.max(p.x);
            top = top.min(p.y);
            bottom = bottom.max(p.y);
        }
        (
            right - left,
            bottom - top,
            size.width - (left + right) / 2.0,
            top - (size.height - bottom),
        )
    }

    #[test]
    fn the_arrow_measures_the_same_on_every_face_and_sits_7_pt_from_the_right_frame() {
        // A strip chooser, a Detail View chooser and a wide field-sized face.
        for size in [
            Size::new(70.0, 20.0),
            Size::new(110.0, 20.0),
            Size::new(190.0, 20.0),
            Size::new(110.0, 16.0),
        ] {
            let (width, height, inset, off_centre) = extent(size);
            assert_eq!((width, height), (WIDTH, HEIGHT), "{size:?}");
            assert_eq!(inset, CENTRE_INSET, "{size:?}");
            assert_eq!(off_centre, 0.0, "centred vertically in {size:?}");
        }
    }

    #[test]
    fn the_arrow_points_down() {
        let [left, right, tip] = corners(Size::new(100.0, 20.0));
        assert_eq!(left.y, right.y);
        assert!(tip.y > left.y);
        assert_eq!(tip.x, (left.x + right.x) / 2.0);
    }
}
