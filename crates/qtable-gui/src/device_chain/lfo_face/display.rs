//! The LFO's two drawings: one turn of its wave with a dot where that stands, and a row's bar with the movement
//! over it. Nothing takes hold of either.
use crate::control::moved::{Moves, Travel};
use crate::control::pixels::{Canvas, Frame};
use crate::control::theme::faded;
use crate::control::{ControlKind, Interaction, Slider, State, Theme};
use crate::style::detail;
use iced::widget::canvas::{Geometry, LineJoin, Path, Program, Stroke};
use iced::{Color, Element, Length, Point, Rectangle, Renderer, Size, mouse};
use qtable_engine::model::LfoWave;

/// Between the wave and the edge of its well, enough for the dot at either end.
const MARGIN: Size = Size::new(7.0, 8.0);
const LINE: f32 = 1.5;
const DOT: f32 = 3.5;
/// The well's own colour round the dot, which keeps it clear of the line it stands on.
const CLEAR: f32 = 1.5;
/// How many straight pieces draw a Sine.
const PIECES: usize = 48;

/// One turn of `wave` as straight lines, each point as `(turns, way)` from 0 to 1.
pub(super) fn outline(wave: LfoWave) -> Vec<(f64, f64)> {
    match wave {
        LfoWave::Sine => {
            let turns = (0..=PIECES).map(|piece| piece as f64 / PIECES as f64);
            turns.map(|turns| (turns, wave.way(turns))).collect()
        }
        LfoWave::Triangle => vec![(0.0, 0.5), (0.25, 1.0), (0.75, 0.0), (1.0, 0.5)],
        LfoWave::SawUp => vec![(0.0, 0.0), (1.0, 1.0), (1.0, 0.0)],
        LfoWave::SawDown => vec![(0.0, 0.0), (0.0, 1.0), (1.0, 0.0)],
        LfoWave::Square => vec![(0.0, 1.0), (0.5, 1.0), (0.5, 0.0), (1.0, 0.0), (1.0, 1.0)],
        // No build that draws these opens them.
        LfoWave::Jump | LfoWave::Glide | LfoWave::Wander => vec![(0.0, 0.5), (1.0, 0.5)],
    }
}

struct Wave {
    theme: Theme,
    wave: LfoWave,
    /// Where it stands, in turns; None where the engine tells of no place.
    place: Option<f64>,
    on: bool,
}

/// `wave` in its well, filling its place.
pub(super) fn wave<'a, M: 'a>(
    theme: Theme,
    wave: LfoWave,
    place: Option<f64>,
    on: bool,
) -> Element<'a, M> {
    let drawn = Wave {
        theme,
        wave,
        place,
        on,
    };
    Canvas::new(theme.pixels, drawn)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// Where a point of the wave falls in a well of `size`.
pub(super) fn on_well(size: Size, (turns, way): (f64, f64)) -> Point {
    let across = size.width - 2.0 * MARGIN.width;
    let down = size.height - 2.0 * MARGIN.height;
    Point::new(
        MARGIN.width + turns as f32 * across,
        MARGIN.height + (1.0 - way as f32) * down,
    )
}

/// What the movement is drawn in: its own colour, and while it is off an ink that reads on every ground here.
fn ink(theme: &Theme, on: bool) -> Color {
    if on {
        theme.modulation
    } else {
        theme.text_disabled
    }
}

impl<M> Program<M> for Wave {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let theme = &self.theme;
        let size = bounds.size();
        let mut frame = Frame::new(renderer, theme.pixels, size);
        let well = Rectangle::with_size(size);
        frame.fill_rounded(well, detail::CORNER_CELL, theme.field_background);
        let ink = ink(theme, self.on);
        let line = Path::new(|path| {
            for (index, point) in outline(self.wave).into_iter().enumerate() {
                match index {
                    0 => path.move_to(on_well(size, point)),
                    _ => path.line_to(on_well(size, point)),
                }
            }
        });
        let stroke = Stroke::default()
            .with_color(ink)
            .with_width(LINE)
            .with_line_join(LineJoin::Round);
        frame.stroke(&line, stroke);
        if let Some(turns) = self.place {
            let at = on_well(size, (turns, self.wave.way(turns)));
            frame.fill(&Path::circle(at, DOT + CLEAR), theme.field_background);
            frame.fill(&Path::circle(at, DOT), ink);
        }
        vec![frame.into_geometry()]
    }
}

struct Bar {
    theme: Theme,
    travel: Option<Travel>,
    on: bool,
}

/// A row's bar, painted as its control's slider would be, with the movement over it. Without a travel it is an empty well.
pub(super) fn bar<'a, M: 'a>(theme: Theme, travel: Option<Travel>, on: bool) -> Element<'a, M> {
    Canvas::new(theme.pixels, Bar { theme, travel, on })
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

impl<M> Program<M> for Bar {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let theme = &self.theme;
        let mut frame = Frame::new(renderer, theme.pixels, bounds.size());
        let area = Rectangle::with_size(bounds.size());
        // Off, in a grey that reads on the bar's own.
        let ink = if self.on {
            theme.modulation
        } else {
            faded(theme.control_foreground, 0.6)
        };
        let slider = Slider {
            fraction: self.travel.map_or(0.0, |travel| travel.hand),
            moved: self.travel.map(|travel| Moves { travel, ink }),
            ..Slider::default()
        };
        let state = State {
            inactive: !self.on,
            ..State::default()
        };
        let look = slider.look(theme, state, Interaction::Idle);
        slider.paint(&mut frame, area, &look);
        vec![frame.into_geometry()]
    }
}
