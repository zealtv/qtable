//! Colours that go evenly from one to the next over an area, so that each place shows the colour it stands
//! for.
//!
//! iced 0.14 blends evenly between a gradient's stops in its software renderer alone. On a graphics card it
//! eases from each to the next, by up to a tenth of the way between them, and it takes eight stops at most.
//! So a ramp here has many stops, near each other in colour, and goes on from gradient to gradient. No edge
//! shows where two meet, wherever it falls between two pixels: they lie over each other there, in one
//! colour.
use crate::control::pixels::Frame;
use crate::control::theme::{blend, faded};
use iced::widget::canvas::{Path, gradient::Linear};
use iced::{Color, Point, Rectangle, Size, Vector};

/// The stops of one of iced's gradients.
const STOPS: usize = 8;
/// A channel that goes all the way takes this many of them. Between two of its stops a colour is then off by
/// little more than 1 of 255.
const GRADIENTS: usize = 3;
/// How many points a gradient goes on for under the next one.
const OVER: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Toward {
    Right,
    Top,
    Foot,
}

/// An area, and the way colours go over it. A place on the way is a part of it, from 0 to 1.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ramp {
    pub area: Rectangle,
    pub toward: Toward,
}

impl Ramp {
    /// Opaque colours, each at its place, the first at 0 and the last at 1.
    pub(super) fn even(self, frame: &mut Frame, stops: impl IntoIterator<Item = (f32, Color)>) {
        let mut stops = stops.into_iter();
        let mut fine: Vec<_> = stops.next().into_iter().collect();
        for (to, ink) in stops {
            let Some(&(from, before)) = fine.last() else {
                break;
            };
            let far = [ink.r - before.r, ink.g - before.g, ink.b - before.b];
            let far = far.into_iter().map(f32::abs).fold(0.0, f32::max);
            let steps = (far * (GRADIENTS * (STOPS - 1)) as f32).ceil().max(1.0);
            fine.extend((1..=steps as usize).map(|step| {
                let part = step as f32 / steps;
                (from + (to - from) * part, blend(before, ink, part))
            }));
        }
        let over = OVER / self.length().max(OVER);
        let mut rest = fine.as_slice();
        while rest.len() > 1 {
            let last = rest.len().min(STOPS) - 1;
            self.fill(frame, &rest[..=last], rest[last].0 + over);
            rest = &rest[last..];
        }
    }

    /// `ink` from clear at 0 to itself at 1.
    pub(super) fn fade_in(self, frame: &mut Frame, ink: Color) {
        // Clear ones side by side would show where they meet. So each goes its part of the way and stays,
        // and the next begins clear over it: a part of the ink over what the ones before leave of the
        // ground comes to an even way.
        for layer in 0..GRADIENTS {
            let strength = 1.0 / (GRADIENTS - layer) as f32;
            let stops = std::array::from_fn::<_, STOPS, _>(|stop| {
                let part = stop as f32 / (STOPS - 1) as f32;
                let at = (layer as f32 + part) / GRADIENTS as f32;
                (at, faded(ink, part * strength))
            });
            self.fill(frame, &stops, 1.0);
        }
    }

    /// One gradient, from its first stop to its last, whose colour goes on to `end`.
    fn fill(self, frame: &mut Frame, stops: &[(f32, Color)], end: f32) {
        let [(from, _), .., (to, _)] = *stops else {
            return;
        };
        let gradient = Linear::new(self.at(from), self.at(to));
        let gradient = stops.iter().fold(gradient, |gradient, (at, ink)| {
            gradient.add_stop((at - from) / (to - from), *ink)
        });
        let part = self.part(frame, from, end.min(1.0));
        frame.fill(&Path::rectangle(part.position(), part.size()), gradient);
    }

    fn length(self) -> f32 {
        match self.toward {
            Toward::Right => self.area.width,
            Toward::Top | Toward::Foot => self.area.height,
        }
    }

    fn at(self, place: f32) -> Point {
        let Rectangle { x, y, .. } = self.area;
        let along = place * self.length();
        match self.toward {
            Toward::Right => Point::new(x + along, y),
            Toward::Top => Point::new(x, y + self.area.height - along),
            Toward::Foot => Point::new(x, y + along),
        }
    }

    /// The part of the area between two places, on whole pixels as the area is.
    fn part(self, frame: &Frame, from: f32, to: f32) -> Rectangle {
        let pixels = frame.pixels();
        let all = pixels.area(self.area);
        let far = all.position() + Vector::new(all.width, all.height);
        let edge = |place: f32| {
            let at = self.at(place);
            let at = Point::new(pixels.edge(at.x), pixels.edge(at.y));
            match (self.toward, place) {
                (Toward::Right, ..=0.0) => all.x,
                (Toward::Right, 1.0..) => far.x,
                (Toward::Right, _) => at.x.clamp(all.x, far.x),
                (Toward::Top, 1.0..) | (Toward::Foot, ..=0.0) => all.y,
                (Toward::Top, ..=0.0) | (Toward::Foot, 1.0..) => far.y,
                (Toward::Top | Toward::Foot, _) => at.y.clamp(all.y, far.y),
            }
        };
        let (a, b) = (edge(from), edge(to));
        let (start, length) = (a.min(b), (b - a).abs());
        match self.toward {
            Toward::Right => {
                Rectangle::new(Point::new(start, all.y), Size::new(length, all.height))
            }
            Toward::Top | Toward::Foot => {
                Rectangle::new(Point::new(all.x, start), Size::new(all.width, length))
            }
        }
    }
}

#[cfg(test)]
mod tests;
