//! The span's lane: a low and a high on the one range they share, and the band between them.
use super::{Choice, LaneKind, Parts};
use crate::control::pixels::Frame;
use crate::control::{Theme, span, xy_pad};
use iced::{Color, Rectangle};

pub(super) struct Span;

impl LaneKind for Span {
    fn rows(&self) -> &'static [&'static str] {
        &["Low", "High"]
    }

    fn banded(&self) -> bool {
        true
    }

    fn shared_ink(&self, _: &Theme, _: usize, ink: Color) -> Color {
        ink
    }

    fn ground(&self, frame: &mut Frame, theme: &Theme, bounds: Rectangle) {
        span::ground(frame, bounds, theme);
    }

    fn picture(&self, frame: &mut Frame, theme: &Theme, bounds: Rectangle, at: Parts) {
        span::picture(frame, bounds, theme, [at[0], at[1]]);
    }

    fn room(&self, _: Rectangle) -> Option<xy_pad::Room> {
        None
    }

    /// Its row says all that a picture of it would.
    fn thumbnail(&self, _: &mut Frame, _: &Theme, _: Rectangle, _: &[Vec<Parts>], _: Color) {}

    fn choice(&self) -> Option<Choice> {
        None
    }
}
