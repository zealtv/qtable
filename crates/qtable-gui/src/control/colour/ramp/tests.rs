//! Each place of a picker's field, its strips and the wheel, against the colour that place picks: read back
//! from what each renderer draws, off screen. Without a graphics card the software one is measured alone.
use super::super::*;
use crate::control::LIVE_DARK;
use crate::control::pixels::screen_tests::{card, shot_in_colour, software};
use crate::control::pixels::{Canvas, Pixels};
use iced::{Renderer, Vector};

/// How far a channel may be off, of 255.
const MOST: f64 = 4.0;

/// What is drawn, over all of a canvas.
#[derive(Clone, Copy, Debug)]
enum Drawn {
    /// A part of the picker, with the handle left out.
    Part(Part, PickedColour),
    Wheel,
}

impl Drawn {
    /// The colour at `at` of an area of `size`, None where something else stands or two colours meet.
    fn meant(self, at: Point, size: Size, soft: f32) -> Option<[f64; 3]> {
        let across = f64::from(at.x / size.width);
        let up = f64::from(1.0 - at.y / size.height);
        let (part, colour) = match self {
            Self::Wheel => return Some(colour(up * 360.0, 1.0, 1.0).rgb()),
            Self::Part(part, colour) => (part, colour),
        };
        let picks = part.into(colour, [across, up]);
        // The strips' own mark stands at their right end.
        if part != Part::Field && at.x > size.width - 7.0 {
            return None;
        }
        if part != Part::Alpha {
            return Some(picks.rgb());
        }
        let near = |at: f32| {
            let line = (at / CHECK).round() * CHECK;
            line > 0.0 && (at - line).abs() < soft
        };
        if near(at.x) || near(at.y) {
            return None;
        }
        let odd = ((at.x / CHECK) as i32 + (at.y / CHECK) as i32) % 2;
        let under = BOARD[usize::from(odd == 0)];
        let under = [under.r, under.g, under.b].map(f64::from);
        let ink = picks.rgb();
        Some(std::array::from_fn(|channel| {
            under[channel] + (ink[channel] - under[channel]) * picks.alpha
        }))
    }
}

/// `Drawn` on a screen's pixels.
struct On(Drawn, Pixels);

impl Program<()> for On {
    type State = ();
    fn draw(
        &self,
        (): &(),
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let area = Rectangle::with_size(bounds.size());
        let mut frame = Frame::new(renderer, self.1, bounds.size());
        let (theme, state) = (&LIVE_DARK, State::default());
        match self.0 {
            Drawn::Wheel => wheel(&mut frame, area),
            Drawn::Part(part, colour) => {
                let picker = Picker {
                    part,
                    colour,
                    clip: None,
                    course: None,
                    in_popup: false,
                };
                match part {
                    Part::Field => picker.field(&mut frame, area, theme, state),
                    _ => picker.strip(&mut frame, area, theme, state),
                }
            }
        }
        vec![frame.into_geometry()]
    }
}

fn colour(hue: f64, saturation: f64, brightness: f64) -> PickedColour {
    PickedColour::new(hue, saturation, brightness)
}

/// The most any channel of any pixel is off, of 255.
fn worst(renderer: &mut Renderer, drawn: Drawn, size: Size, at: f32, scale: f32) -> f64 {
    let pixels = Pixels::of(scale, 1.0);
    let canvas = Canvas::new(pixels, On(drawn, pixels))
        .width(size.width)
        .height(size.height);
    let placed = iced::widget::container(canvas).padding(at);
    let all = Size::new(size.width + 2.0 * at + 2.0, size.height + 2.0 * at + 2.0);
    let shot = shot_in_colour(renderer, placed, scale, all, Vector::ZERO);
    // Where the canvas stands on the screen: on whole pixels, at 100 % too.
    let from = pixels.place(at);
    let size = Size::new(
        pixels.place(at + size.width) - from,
        pixels.place(at + size.height) - from,
    );
    let inside = Rectangle::with_size(size).shrink(1.0 / scale);
    let mut worst: f64 = 0.0;
    let mut seen = 0;
    for (y, row) in shot.iter().enumerate() {
        for (x, shown) in row.iter().enumerate() {
            let middle = |pixel: usize| (pixel as f32 + 0.5) / scale - from;
            let place = Point::new(middle(x), middle(y));
            if !inside.contains(place) {
                continue;
            }
            let Some(meant) = drawn.meant(place, size, 1.0 / scale) else {
                continue;
            };
            seen += 1;
            for (shown, meant) in shown.iter().zip(meant) {
                worst = worst.max((f64::from(*shown) - meant * 255.0).abs());
            }
        }
    }
    assert!(seen > 80, "{seen} pixels of {drawn:?} looked at");
    worst
}

#[test]
fn every_place_shows_the_colour_it_picks() {
    let field = Size::new(109.0, 61.0);
    let strip = Size::new(109.0, STRIP);
    let drawn = [
        (Drawn::Part(Part::Field, colour(0.0, 0.0, 1.0)), field),
        (Drawn::Part(Part::Field, colour(0.0, 0.0, 0.6)), field),
        (Drawn::Part(Part::Brightness, colour(20.0, 1.0, 1.0)), strip),
        (Drawn::Part(Part::Brightness, colour(0.0, 0.0, 1.0)), strip),
        (Drawn::Part(Part::Alpha, colour(20.0, 1.0, 1.0)), strip),
        (Drawn::Part(Part::Alpha, colour(200.0, 0.3, 1.0)), strip),
        (Drawn::Wheel, Size::new(6.0, 61.0)),
        (Drawn::Wheel, Size::new(6.0, 200.0)),
    ];
    let mut far = Vec::new();
    // The software renderer puts nothing on whole pixels, so there only what falls on them is measured.
    for (mut renderer, name, whole) in [
        (card(), "card", false),
        (Some(software()), "software", true),
    ] {
        let Some(renderer) = &mut renderer else {
            continue;
        };
        for (drawn, size) in drawn {
            // Where a canvas may stand: on whole pixels, between two of them, and at the zooms.
            for (scale, at) in [
                (1.0_f32, 3.0_f32),
                (1.0, 3.5),
                (2.0, 3.0),
                (2.0, 3.25),
                (0.75, 3.37),
                (1.25, 3.37),
                (1.5, 3.37),
                (2.5, 3.37),
            ] {
                if whole && at.fract() != 0.0 {
                    continue;
                }
                let off = worst(renderer, drawn, size, at, scale);
                if off > MOST {
                    far.push(format!(
                        "{off:.1} on the {name}, scale {scale} at {at}: {drawn:?}"
                    ));
                }
            }
        }
    }
    assert!(far.is_empty(), "{far:#?}");
}
