//! The strip of a colour's lane: painted with the colour that is sent at each moment, read through the
//! engine's own reader, so that it can't show another. A cut is a hard edge.
use crate::control::Theme;
use crate::control::colour::{board, framed};
use crate::control::pixels::{Cache, Frame};
use crate::control::theme::{OVER_COLOUR, faded, led, picked};
use crate::control::time_axis::TimeAxis;
use crate::inspector::point_gesture::Lane;
use iced::widget::canvas::{Geometry, Path, gradient::Linear};
use iced::{Color, Point, Rectangle, Renderer, Size};
use qtable_engine::model::{Breakpoint, LaneNumbers};
use std::cell::RefCell;

/// How much of its ink the light half of a stem keeps, and the dark half, over the colours.
const STEM: [f32; 2] = [0.9, 0.6];

fn area(lane: &Lane) -> Rectangle {
    let plot = lane.plot;
    Rectangle::new(
        Point::new(plot.left, plot.top),
        Size::new(plot.width, plot.height),
    )
}

/// How far, of a whole channel, the middle of a column may lie from halfway between its sides for the column
/// to be a fade. Past it there is a cut in the column.
const EVEN: f32 = 4.0 / 255.0;

/// A part of the strip, from one place across to another.
#[derive(Clone, Debug, PartialEq)]
struct Stretch {
    from: f32,
    to: f32,
    /// What is sent at its middle.
    ink: Color,
    /// Where the colour fades: the ones at its ends.
    fade: Option<[Color; 2]>,
}

/// The ends of a column's fade by the colours a quarter, a half and three quarters of the way through it,
/// so that a cut on its edge is not in it. None where it shows one colour, or a cut.
fn fade([before, middle, after]: [Color; 3]) -> Option<[Color; 2]> {
    if before.into_rgba8() == after.into_rgba8() {
        return None;
    }
    let parts = |ink: Color| [ink.r, ink.g, ink.b, ink.a];
    let [low, at, high] = [before, middle, after].map(parts);
    if (0..4).any(|part| (at[part] - (low[part] + high[part]) / 2.0).abs() > EVEN) {
        return None;
    }
    // Half the column on from its middle, which is as far as from the one side to the other.
    Some([-1.0, 1.0].map(|part| led(middle, [before, after], part)))
}

/// The stretches of `lane`'s plot: one for all the columns a colour stays in, and one for each column that
/// fades. A column is a point wide, whatever the screen's pixels.
fn stretches(
    numbers: &LaneNumbers,
    points: &[Breakpoint],
    lane: &Lane,
    at: impl Fn(f64) -> Option<f64>,
) -> Vec<Stretch> {
    let time = &lane.time;
    let (left, right) = (
        lane.plot.left,
        time.x_at(time.extent.ticks() as f64)
            .min(lane.plot.left + lane.plot.width),
    );
    let steps = (right - left).max(0.0).floor() as usize;
    let mut edges: Vec<f32> = (0..=steps).map(|step| left + step as f32).collect();
    edges.push(right);
    let reader = numbers.reader(points);
    let mut stretches: Vec<Stretch> = Vec::new();
    for pair in edges.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let sent = |part: f32| {
            let ticks = at(time.unclamped_ticks_at(from + (to - from) * part))?;
            let colour = reader.colour(points, ticks)?;
            Some(faded(picked(colour.rgb()), colour.alpha as f32))
        };
        let Some(ink) = sent(0.5) else {
            continue;
        };
        let sides = sent(0.25).zip(sent(0.75));
        let fade = sides.and_then(|(before, after)| fade([before, ink, after]));
        match stretches.last_mut() {
            Some(last)
                if last.fade.or(fade).is_none() && last.ink.into_rgba8() == ink.into_rgba8() =>
            {
                last.to = to;
            }
            _ => stretches.push(Stretch {
                from,
                to,
                ink,
                fade,
            }),
        }
    }
    stretches
}

/// The strip that fills `lane`'s plot. `at` is the lane's own time at one of the clip's, None where it
/// has none.
pub(crate) fn paint(
    frame: &mut Frame,
    theme: &Theme,
    numbers: &LaneNumbers,
    points: &[Breakpoint],
    lane: &Lane,
    at: impl Fn(f64) -> Option<f64>,
) {
    let area = area(lane);
    let stretches = stretches(numbers, points, lane, at);
    let clear = stretches.iter().filter(|stretch| stretch.ink.a < 1.0);
    let ends = clear.fold(None, |ends: Option<(f32, f32)>, clear| {
        Some((ends.map_or(clear.from, |ends| ends.0), clear.to))
    });
    // Each begins where the one before ends, on the screen too.
    let pixels = frame.pixels();
    let part = |from: f32, to: f32| {
        let (from, to) = (pixels.edge(from), pixels.edge(to));
        Rectangle {
            x: from,
            width: to - from,
            ..pixels.area(area)
        }
    };
    if let Some((from, to)) = ends {
        board(frame, part(from, to));
    }
    for Stretch {
        from,
        to,
        ink,
        fade,
    } in stretches
    {
        let part = part(from, to);
        let path = Path::rectangle(part.position(), part.size());
        // A graphics card eases a gradient, but in one column that comes to nothing.
        match fade {
            Some([before, after]) => {
                let across = Linear::new(Point::new(from, part.y), Point::new(to, part.y));
                frame.fill(&path, across.add_stop(0.0, before).add_stop(1.0, after));
            }
            None => frame.fill(&path, ink),
        }
    }
    framed(frame, theme, area);
}

/// The points' stems across the strip, light beside dark so that they stand on any colour, and the
/// `chosen` ones twice as wide, in the ink of what is chosen.
pub(crate) fn stems(
    frame: &mut Frame,
    theme: &Theme,
    lane: &Lane,
    points: &[Breakpoint],
    chosen: &[usize],
) {
    let (top, foot) = (lane.plot.top, lane.plot.top + lane.plot.height);
    let line = frame.pixels().line(1.0);
    let mut stem = |point: &Breakpoint, inks: [Color; 2]| {
        if lane.time.shows(point.time, 0.0) {
            let x = lane.x(point.time);
            for (at, ink) in [x, x + line].into_iter().zip(inks) {
                frame.rule(Point::new(at, top), Point::new(at, foot), ink, 1.0);
            }
        }
    };
    let [light, dark] = [0, 1].map(|at| faded(OVER_COLOUR[at], STEM[at]));
    for point in points {
        stem(point, [light, dark]);
    }
    for point in chosen.iter().filter_map(|index| points.get(*index)) {
        stem(point, [theme.selection_ink; 2]);
    }
}

/// What a drawn strip shows.
type Shown = (LaneNumbers, Vec<Breakpoint>, TimeAxis, Theme);

/// A strip's drawing, worked out again only when what it shows is no longer so.
#[derive(Default)]
pub(crate) struct Kept {
    shown: RefCell<Option<Shown>>,
    cache: Cache,
}

impl Kept {
    pub(crate) fn draw(
        &self,
        renderer: &Renderer,
        (theme, size): (&Theme, Size),
        numbers: &LaneNumbers,
        points: &[Breakpoint],
        lane: &Lane,
    ) -> Geometry {
        let mut shown = self.shown.borrow_mut();
        let same = |(has, on, time, looks): &Shown| {
            has == numbers && on == points && *time == lane.time && looks == theme
        };
        if !shown.as_ref().is_some_and(same) {
            self.cache.clear();
            *shown = Some((numbers.clone(), points.to_vec(), lane.time, *theme));
        }
        self.cache.draw(renderer, theme.pixels, size, |frame| {
            frame.with_clip(area(lane), |frame| {
                paint(frame, theme, numbers, points, lane, Some)
            });
        })
    }
}

#[cfg(test)]
mod tests;
