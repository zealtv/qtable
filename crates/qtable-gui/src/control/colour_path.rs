//! The way a clip's colours go through the picker's field, hue across and saturation up. It is drawn over
//! picked colours, so its ink is the same in every theme and there is no ground to clear with: where the
//! way crosses itself the earlier part leaves off on both sides of the later one, which so passes over
//! it. The first point is hollow. A cut is dotted, and where the hue goes on past an end of the field the
//! line stops there and goes on from the other.
use super::pixels::{Cache, Frame, Pixels};
use super::theme::{OVER_COLOUR, faded};
use iced::widget::canvas::{Geometry, LineDash, LineJoin, Path, Stroke};
use iced::{Color, Point, Rectangle, Renderer, Size};
use qtable_engine::model::{BeatTime, Breakpoint, LaneNumbers, Way, point_colour};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;

/// How much of its ink the way keeps over the colours.
pub(super) const INK: f32 = 0.6;
const LINE: f32 = 1.0;
/// From the middle of a line to that of one it leaves off beside.
const CLEAR: f32 = 3.5;
/// A line this long doesn't leave off for itself, so that a turn stays whole.
const CARRIES_ON: f32 = 25.0;
/// Two places of the line are no further apart than this.
const FINE: f32 = 1.0;
/// A point's half width, and the first one's to the middle of its line.
const DOT: f32 = 2.0;
const FIRST: f32 = 3.5;

/// What a way is worked out from: the lane, its points and the stretch of time that is drawn.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Course {
    pub(crate) lane: LaneNumbers,
    pub(crate) points: Vec<Breakpoint>,
    pub(crate) over: Range<BeatTime>,
}

#[derive(Debug, Default)]
struct Route {
    /// The line where it shows, each part unbroken.
    parts: Vec<Vec<Point>>,
    cuts: Vec<(Point, Point)>,
    dots: Vec<Point>,
}

/// Where a colour of this hue and saturation stands on the field that fills `area`.
pub(super) fn place(area: Rectangle, hue: f64, saturation: f64) -> Point {
    let across = (hue / 360.0).clamp(0.0, 1.0) as f32;
    let up = saturation.clamp(0.0, 1.0) as f32;
    Point::new(
        area.x + across * area.width,
        area.y + (1.0 - up) * area.height,
    )
}

impl Route {
    fn new(course: &Course, field: Rectangle) -> Self {
        let points = &course.points;
        // The line is whole along an edge.
        let area = field.shrink(LINE / 2.0);
        let reader = course.lane.line_reader(points);
        let read = |ticks: f64| {
            let numbers = reader.read(points, ticks).unwrap_or_default();
            place(area, numbers[0], numbers[1])
        };
        let stands = |point: &Breakpoint| place(area, point.number(0), point.number(1));
        let over = [course.over.start, course.over.end].map(|time| time.ticks() as f64);
        let mut route = Self::default();
        let mut runs = vec![Vec::new()];
        for (index, point) in points.iter().enumerate() {
            let (here, at) = (point.time.ticks() as f64, stands(point));
            if (over[0]..=over[1]).contains(&here) {
                // Whole at every edge, as the handle is.
                let half = if route.dots.is_empty() { FIRST } else { DOT };
                let inside = field.shrink(half);
                route.dots.push(Point::new(
                    at.x.clamp(inside.x, inside.x + inside.width.max(0.0)),
                    at.y.clamp(inside.y, inside.y + inside.height.max(0.0)),
                ));
            }
            let Some(next) = points.get(index + 1) else {
                break;
            };
            let there = next.time.ticks() as f64;
            let (from, to) = (here.max(over[0]), there.min(over[1]));
            if here == there && from == to {
                if at != stands(next) {
                    route.cuts.push((at, stands(next)));
                }
                runs.push(Vec::new());
                continue;
            }
            // A colour that stays goes nowhere, but for a whole turn from a hue to itself.
            if from >= to || (at == stands(next) && point.way != Way::WheelLong) {
                continue;
            }
            // At its own ends a stretch has its points' places: a read there would take the later of two
            // at one time. Black and grey have no hue, so a line to one ends where the fade does, at the
            // hue of the other end, and not across the field at the point.
            let near = (to - from) * 1e-3;
            let own = |point: &Breakpoint, at: f64| match point_colour(point).has_hue() {
                true => stands(point),
                false => read(at),
            };
            let first = if from == here {
                own(point, from + near)
            } else {
                read(from)
            };
            let last = if to == there {
                own(next, to - near)
            } else {
                read(to)
            };
            let run = runs.last_mut().expect("never empty");
            run.push(first);
            fill(run, &read, ((from, first), (to, last)), 0);
            run.push(last);
        }
        let runs = runs.iter().flat_map(|run| broken(run, area.width / 2.0));
        route.lay(&runs.map(|run| even(&run)).collect::<Vec<_>>());
        route
    }

    /// Takes the runs in, but for what a later part passes over and what the points stand on.
    fn lay(&mut self, runs: &[Vec<Point>]) {
        let mut later = Near::default();
        for run in runs.iter().rev() {
            let mut part = Vec::new();
            let mut end = run.len();
            for index in (0..run.len()).rev() {
                let at = run[index];
                // What follows closely is the same line, going on.
                while (end - index) as f32 * FINE > CARRIES_ON {
                    end -= 1;
                    later.enter(run[end]);
                }
                let covered = later.meets(at)
                    || self.dots.iter().enumerate().any(|(dot, to)| {
                        let half = if dot == 0 { FIRST } else { DOT };
                        (at.x - to.x).abs() < half && (at.y - to.y).abs() < half
                    });
                if !covered {
                    part.push(at);
                } else if !part.is_empty() {
                    self.parts.push(std::mem::take(&mut part));
                }
            }
            self.parts.push(part);
            for at in &run[..end] {
                later.enter(*at);
            }
        }
        self.parts.retain(|part| part.len() > 1);
    }

    fn draw(&self, frame: &mut Frame) {
        let ink = ink();
        let line = Stroke::default().with_color(ink).with_width(LINE);
        for (from, to) in &self.cuts {
            let dash = LineDash {
                segments: &[1.5, 3.0],
                offset: 0,
            };
            let line = Stroke {
                line_dash: dash,
                ..line
            };
            frame.stroke(&Path::line(*from, *to), line);
        }
        for part in &self.parts {
            let path = Path::new(|path| {
                path.move_to(part[0]);
                part[1..].iter().for_each(|at| path.line_to(*at));
            });
            frame.stroke(&path, line.with_line_join(LineJoin::Round));
        }
        for (index, at) in self.dots.iter().enumerate() {
            let square = |half: f32| {
                let corner = Point::new(at.x - half, at.y - half);
                Rectangle::new(corner, Size::new(2.0 * half, 2.0 * half))
            };
            if index == 0 {
                frame.outline(square(FIRST), ink, 1.5);
            } else {
                frame.fill_area(square(DOT), ink);
            }
        }
    }
}

fn ink() -> Color {
    faded(OVER_COLOUR[1], INK)
}

/// The places strictly between the ends of a stretch, close enough for the line to look smooth. The middle
/// is looked at even where the two are close, for a stretch may leave a place and come back.
fn fill(
    into: &mut Vec<Point>,
    read: &impl Fn(f64) -> Point,
    (from, to): ((f64, Point), (f64, Point)),
    depth: usize,
) {
    let middle = (from.0 + to.0) / 2.0;
    let at = read(middle);
    let far = from.1.distance(at) + at.distance(to.1);
    if to.0 - from.0 < 0.1 || depth > 14 || (far <= 3.0 && depth > 2) {
        return;
    }
    fill(into, read, (from, (middle, at)), depth + 1);
    into.push(at);
    fill(into, read, ((middle, at), to), depth + 1);
}

/// `run` in the parts between its steps wider than `most`, where the hue goes on at the field's other end.
fn broken(run: &[Point], most: f32) -> Vec<Vec<Point>> {
    let parts = run.chunk_by(|a, b| (a.x - b.x).abs() <= most);
    parts.map(<[Point]>::to_vec).collect()
}

/// `run` with its places `FINE` apart.
fn even(run: &[Point]) -> Vec<Point> {
    let mut places: Vec<Point> = run.first().copied().into_iter().collect();
    for to in run {
        while let Some(&from) = places.last() {
            let far = from.distance(*to);
            if far < FINE {
                break;
            }
            let part = FINE / far;
            let (dx, dy) = ((to.x - from.x) * part, (to.y - from.y) * part);
            places.push(Point::new(from.x + dx, from.y + dy));
        }
    }
    places
}

/// The later parts of the line, by the squares of the field they pass through.
#[derive(Default)]
struct Near(HashMap<(i32, i32), Vec<Point>>);

impl Near {
    fn square(at: Point) -> (i32, i32) {
        let part = |along: f32| (along / CLEAR).floor() as i32;
        (part(at.x), part(at.y))
    }

    fn enter(&mut self, at: Point) {
        let there = self.0.entry(Self::square(at)).or_default();
        // A line that goes over the same place again and again needs it once.
        if there.iter().all(|has| has.distance(at) > FINE / 2.0) {
            there.push(at);
        }
    }

    fn meets(&self, at: Point) -> bool {
        let (x, y) = Self::square(at);
        let mut squares = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (x + dx, y + dy)));
        squares.any(|square| {
            let there = self.0.get(&square);
            there.is_some_and(|there| there.iter().any(|has| has.distance(at) < CLEAR))
        })
    }
}

/// A way's drawing, worked out again only when what it shows is no longer so.
#[derive(Default)]
pub(super) struct Kept {
    shown: RefCell<Option<(Course, Rectangle)>>,
    cache: Cache,
}

impl Kept {
    /// The way over the field that fills `area` in a canvas of `size`.
    pub(super) fn draw(
        &self,
        renderer: &Renderer,
        pixels: Pixels,
        (size, area): (Size, Rectangle),
        course: &Course,
    ) -> Geometry {
        let mut shown = self.shown.borrow_mut();
        let same = |(has, on): &(Course, Rectangle)| has == course && *on == area;
        if !shown.as_ref().is_some_and(same) {
            self.cache.clear();
            *shown = Some((course.clone(), area));
        }
        self.cache.draw(renderer, pixels, size, |frame| {
            let route = Route::new(course, area);
            frame.with_clip(area, |frame| route.draw(frame));
        })
    }
}

#[cfg(test)]
mod tests;
