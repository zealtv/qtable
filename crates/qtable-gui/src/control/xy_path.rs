//! The path a clip takes over a pad, drawn so that its direction shows: the line runs from one ink to
//! another by time, and where it crosses itself the later part passes over the earlier, with a thin
//! edge of the pad's ground on both sides. A tick stands at every grid step, so close ticks are slow
//! and wide ones fast. A jump is dotted, with no ticks, since nothing travels there; a hold wears a
//! ring. A point is square where the path turns a corner and round where it passes smoothly, and the
//! first of them is hollow (decided 2026-12-28).
//!
//! A `Route` is the path worked out for one pad: it is drawn, and a hand finds its place on it. `Kept` is
//! its drawing, which stands until something it shows changes.
use super::theme::blend;
use super::xy_pad::{Place, Room};
use crate::control::pixels::{Cache, Frame};
use iced::widget::canvas::Geometry;
use iced::widget::canvas::{LineCap, LineDash, LineJoin, Path, Stroke};
use iced::{Color, Point, Rectangle, Renderer, Size};
use qtable_engine::model::{BeatTime, Breakpoint, LaneNumber, LaneReader, Way};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;

/// The line, and how much of the ground shows on each side of it where it passes over itself.
const LINE: f32 = 1.5;
const GAP: f32 = 2.0;
/// Two places worked out next to one another are no further apart than this.
const FINE: f32 = 3.0;
/// The line is laid in lengths of this much, each over what came before it but the last `CARRIES_ON`
/// of its own run, where the line only turns or carries on.
const LENGTH: f32 = 5.0;
const CARRIES_ON: f32 = 25.0;
/// Steps of ink from the start to the end.
const SHADES: f32 = 48.0;
/// Half a tick, and the least between two of them.
const TICK: f32 = 3.0;
const TICKS_APART: f32 = 2.5;
/// A point's half width, the first one's to the middle of its line, and a hold's ring.
const DOT: f32 = 3.5;
const FIRST: f32 = 4.5;
const FIRST_LINE: f32 = 2.0;
const HOLD: f32 = 8.0;

/// How far apart the middles of two points stand where their dots touch; `first` where one of them is the
/// path's first, whose dot is larger.
pub(crate) const fn touching(first: bool) -> f32 {
    DOT + if first { FIRST + FIRST_LINE / 2.0 } else { DOT }
}

/// The ticks' step where no grid gives one.
const SIXTEENTH: u64 = 240;

/// What a path is worked out from: the lane's numbers and points, the stretch of time that is drawn,
/// and the grid step its ticks mark.
#[derive(Clone, Debug)]
pub(crate) struct Course<'a> {
    numbers: Vec<LaneNumber>,
    points: &'a [Breakpoint],
    over: Range<BeatTime>,
    step: u64,
}

/// The line's ink at the start of the stretch and at its end, and the pad's ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Inks {
    pub start: Color,
    pub end: Color,
    pub ground: Color,
}

impl<'a> Course<'a> {
    /// The path of a lane whose points hold X, then Y, as its line lies, before any rounding.
    pub(crate) fn new(
        numbers: &[LaneNumber],
        points: &'a [Breakpoint],
        over: Range<BeatTime>,
        step: Option<u64>,
    ) -> Self {
        Self {
            numbers: numbers.iter().map(LaneNumber::unrounded).collect(),
            points,
            over,
            step: step.unwrap_or(SIXTEENTH),
        }
    }
}

impl Inks {
    /// The inks while the clip drives the pad, or once a hand has it.
    pub(crate) fn of(theme: &super::Theme, overridden: bool) -> Self {
        let (start, end) = if overridden {
            (theme.path_parent, theme.automation_disabled)
        } else {
            (theme.automation_mouse_over, theme.automation_color)
        };
        Self {
            start,
            end,
            ground: theme.field_background,
        }
    }

    /// The ink at `share` of the stretch.
    pub(crate) fn at(&self, share: f32) -> Color {
        blend(self.start, self.end, share.clamp(0.0, 1.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Step {
    at: Point,
    ticks: f64,
}

/// One of the lane's points on the pad, by its place in the lane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Dot {
    pub index: usize,
    pub at: Point,
    smooth: bool,
    ticks: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct Route {
    over: (f64, f64),
    /// The line between jumps, in order.
    runs: Vec<Vec<Step>>,
    jumps: Vec<(Step, Point)>,
    holds: Vec<Step>,
    /// Where a tick stands and which way the path goes there.
    ticks: Vec<(Step, [f32; 2])>,
    dots: Vec<Dot>,
}

fn apart(a: Point, b: Point) -> f32 {
    a.distance(b)
}

impl Route {
    pub(crate) fn new(course: &Course, room: Room) -> Self {
        let points = course.points;
        let reader = LaneReader::new(course.numbers.clone(), points);
        // The line begins at the first point and ends at the last, or where the stretch cuts it.
        let ends =
            [points.first(), points.last()].map(|point| point.map_or(BeatTime(0), |p| p.time));
        let over = (
            course.over.start.max(ends[0]).ticks() as f64,
            course.over.end.min(ends[1]).ticks() as f64,
        );
        let place = |values: &[f64]| -> Place {
            std::array::from_fn(|axis| {
                let spec = &course.numbers[axis].spec;
                (values[axis] - spec.min) / (spec.max - spec.min)
            })
        };
        let step = |ticks: f64| Step {
            at: reader
                .read(points, ticks)
                .map_or(Point::ORIGIN, |values| room.point(place(&values))),
            ticks,
        };
        let stands = |point: &Breakpoint| {
            let values: Vec<f64> = point.numbers().collect();
            Step {
                at: room.point(place(&values)),
                ticks: point.time.ticks() as f64,
            }
        };
        let within = |ticks: f64| (over.0..=over.1).contains(&ticks);
        let mut route = Self {
            over,
            runs: vec![Vec::new()],
            jumps: Vec::new(),
            holds: Vec::new(),
            ticks: Vec::new(),
            dots: Vec::new(),
        };
        for (index, point) in points.iter().enumerate() {
            let here = stands(point);
            if within(here.ticks) {
                route.dots.push(Dot {
                    index,
                    at: here.at,
                    smooth: point.way == Way::Smooth,
                    ticks: here.ticks,
                });
            }
            let Some(next) = points.get(index + 1) else {
                break;
            };
            let there = stands(next);
            if here.ticks == there.ticks {
                if within(here.ticks) && here.at != there.at {
                    route.jumps.push((here, there.at));
                    route.runs.push(Vec::new());
                }
                continue;
            }
            let (from, to) = (here.ticks.max(over.0), there.ticks.min(over.1));
            if from >= to {
                continue;
            }
            // At its own ends a stretch has its points' places: a read there would take the later of
            // two at one time.
            let first = if from == here.ticks { here } else { step(from) };
            let last = if to == there.ticks { there } else { step(to) };
            if !(0..2).any(|number| reader.moves(points, index, number)) {
                route.holds.push(here);
                route.run().extend([first, last]);
                continue;
            }
            route.run().push(first);
            route.fill(&step, first, last);
            route.run().push(last);
            route.tick(course.step.max(1), &step, (first, last));
        }
        route.runs.retain(|run| run.len() > 1);
        route.uncover();
        route
    }

    fn run(&mut self) -> &mut Vec<Step> {
        self.runs.last_mut().expect("never empty")
    }

    /// The steps strictly between `from` and `to`, close enough for the line to look smooth. The middle is
    /// looked at even where the two are close, for a stretch may leave a place and come back.
    fn fill(&mut self, step: &impl Fn(f64) -> Step, from: Step, to: Step) {
        fn split(
            into: &mut Vec<Step>,
            step: &impl Fn(f64) -> Step,
            (from, to): (Step, Step),
            depth: usize,
        ) {
            let middle = step((from.ticks + to.ticks) / 2.0);
            let far = apart(from.at, middle.at) + apart(middle.at, to.at);
            if to.ticks - from.ticks < 1.0 || depth > 12 || (far <= FINE && depth > 1) {
                return;
            }
            split(into, step, (from, middle), depth + 1);
            into.push(middle);
            split(into, step, (middle, to), depth + 1);
        }
        split(self.run(), step, (from, to), 0);
    }

    /// The grid steps strictly between the ends of a stretch that moves.
    fn tick(&mut self, grid: u64, step: &impl Fn(f64) -> Step, (from, to): (Step, Step)) {
        let grid = grid as f64;
        let mut ticks = (from.ticks / grid).floor() * grid + grid;
        while ticks < to.ticks {
            let here = step(ticks);
            let near = self.ticks.last().is_some_and(|(last, _)| {
                last.ticks >= from.ticks && apart(last.at, here.at) < TICKS_APART
            });
            if !near {
                let by = (grid / 16.0).max(0.5);
                let (a, b) = (
                    step((ticks - by).max(from.ticks)),
                    step((ticks + by).min(to.ticks)),
                );
                let long = apart(a.at, b.at);
                if long > 0.0 {
                    let way = [(b.at.x - a.at.x) / long, (b.at.y - a.at.y) / long];
                    self.ticks.push((here, way));
                }
            }
            ticks += grid;
        }
    }

    /// Leaves out each tick that a later part of the path passes over, which would show its two ends.
    fn uncover(&mut self) {
        let mut later = Near::default();
        let mut kept = Vec::new();
        let mut ticks = std::mem::take(&mut self.ticks);
        for run in self.runs.iter().rev() {
            let lengths = lengths(run);
            let (mut entered, mut long) = (lengths.len(), 0.0);
            for index in (0..lengths.len()).rev() {
                let length = lengths[index];
                // What follows closely is the tick's own line, going on.
                while entered > index + 1 && long - span(lengths[entered - 1]) >= CARRIES_ON {
                    entered -= 1;
                    long -= span(lengths[entered]);
                    later.enter(lengths[entered]);
                }
                while let Some(tick) = ticks.pop_if(|(tick, _)| tick.ticks >= length[0].ticks) {
                    if !later.meets(&[tick.0]) {
                        kept.push(tick);
                    }
                }
                long += span(length);
            }
            for length in &lengths[..entered] {
                later.enter(length);
            }
        }
        kept.reverse();
        self.ticks = kept;
    }

    fn share(&self, ticks: f64) -> f32 {
        let (start, end) = self.over;
        ((ticks - start) / (end - start).max(1.0)) as f32
    }

    /// The ink of a point's dot, that of the line where it stands.
    pub(crate) fn ink(&self, dot: &Dot, inks: &Inks) -> Color {
        inks.at(self.share(dot.ticks))
    }

    /// When the path passes `at`, no further from it than `reach`: where it passes more than once,
    /// the later time, whose line is on top.
    pub(crate) fn passes(&self, at: Point, reach: f32) -> Option<f64> {
        let mut best: Option<(f32, f64)> = None;
        for pair in self.runs.iter().flat_map(|run| run.windows(2)) {
            let [a, b] = [pair[0], pair[1]];
            let (dx, dy) = (b.at.x - a.at.x, b.at.y - a.at.y);
            let long = dx * dx + dy * dy;
            if long == 0.0 {
                continue;
            }
            let along = ((at.x - a.at.x) * dx + (at.y - a.at.y) * dy) / long;
            let along = along.clamp(0.0, 1.0);
            let off = apart(at, Point::new(a.at.x + dx * along, a.at.y + dy * along));
            if off <= reach && best.is_none_or(|(least, _)| off <= least + 0.5) {
                best = Some((off, a.ticks + (b.ticks - a.ticks) * f64::from(along)));
            }
        }
        best.map(|(_, ticks)| ticks)
    }

    fn draw(&self, frame: &mut Frame, inks: &Inks) {
        self.draw_line(frame, inks);
        for dot in &self.dots {
            self.draw_dot(frame, dot, self.ink(dot, inks), inks.ground);
        }
    }

    /// The line, its ticks, jumps and holds.
    fn draw_line(&self, frame: &mut Frame, inks: &Inks) {
        for (from, to) in &self.jumps {
            let line = Stroke {
                line_dash: LineDash {
                    segments: &[1.5, 3.0],
                    offset: 0,
                },
                ..Stroke::default()
            };
            let ink = inks.at(self.share(from.ticks));
            let line = line.with_color(ink).with_width(1.0);
            frame.stroke(&Path::line(from.at, *to), line);
        }
        self.lay(frame, inks);
        for hold in &self.holds {
            let line = Stroke::default()
                .with_color(inks.at(self.share(hold.ticks)))
                .with_width(1.0);
            frame.stroke(&Path::circle(hold.at, HOLD), line);
        }
    }

    /// Lay the line in lengths, in order. One that comes near an earlier part of the path clears an
    /// edge on both its sides first, and the last of its own run is laid again over that.
    fn lay(&self, frame: &mut Frame, inks: &Inks) {
        let mut earlier = Near::default();
        for run in &self.runs {
            let lengths = lengths(run);
            let mut waiting: Vec<&[Step]> = Vec::new();
            let mut entered = 0;
            for (index, length) in lengths.iter().enumerate() {
                let mut back = index;
                let mut long = 0.0;
                while back > 0 && long < CARRIES_ON {
                    back -= 1;
                    long += span(lengths[back]);
                }
                // What is further back than that is an earlier part of the path.
                while entered < back {
                    earlier.enter(lengths[entered]);
                    entered += 1;
                }
                if earlier.meets(length) {
                    self.ink_in(frame, inks, &waiting);
                    waiting.clear();
                    let ground = Stroke::default()
                        .with_color(inks.ground)
                        .with_width(LINE + 2.0 * GAP)
                        .with_line_join(LineJoin::Round);
                    // From a step before it, so that no seam is left between two that follow.
                    let before = index.checked_sub(1).map(|at| lengths[at]);
                    let before = before.map_or(&[][..], |steps| &steps[steps.len() - 2..]);
                    frame.stroke(&line(&[before, length].concat()), ground);
                    waiting.extend(&lengths[back..index]);
                }
                waiting.push(length);
            }
            self.ink_in(frame, inks, &waiting);
            for length in &lengths[entered..] {
                earlier.enter(length);
            }
        }
    }

    /// Lengths that follow one another, a line for each shade.
    fn ink_in(&self, frame: &mut Frame, inks: &Inks, lengths: &[&[Step]]) {
        let shade = |step: &Step| (self.share(step.ticks) * SHADES).round();
        let mut steps = lengths.iter().enumerate().flat_map(|(at, length)| {
            // Each begins where the last one ended.
            length[usize::from(at > 0)..].iter()
        });
        let Some(&first) = steps.next() else {
            return;
        };
        let mut part = vec![first];
        let mut lay = |part: &[Step], shade: f32| {
            let stroke = Stroke::default()
                .with_color(inks.at(shade / SHADES))
                .with_width(LINE)
                .with_line_cap(LineCap::Round)
                .with_line_join(LineJoin::Round);
            frame.stroke(&line(part), stroke);
        };
        let mut now = shade(&first);
        for &step in steps {
            part.push(step);
            if shade(&step) != now {
                lay(&part, now);
                now = shade(&step);
                part = vec![step];
            }
        }
        lay(&part, now);
        let last = part.last().map_or(first.ticks, |step| step.ticks);
        self.mark(frame, inks, first.ticks..=last);
    }

    /// The ticks on a part of the line, laid with it so that a later part passes over them too.
    fn mark(&self, frame: &mut Frame, inks: &Inks, over: std::ops::RangeInclusive<f64>) {
        let from = self
            .ticks
            .partition_point(|(step, _)| step.ticks < *over.start());
        let ticks = self.ticks[from..].iter();
        for (step, [x, y]) in ticks.take_while(|(step, _)| step.ticks <= *over.end()) {
            let end = |by: f32| Point::new(step.at.x - y * by, step.at.y + x * by);
            let line = Stroke::default()
                .with_color(inks.at(self.share(step.ticks)))
                .with_width(1.0);
            frame.stroke(&Path::line(end(-TICK), end(TICK)), line);
        }
    }

    /// A point of the lane, hollow where it is the path's first.
    pub(crate) fn draw_dot(&self, frame: &mut Frame, dot: &Dot, ink: Color, ground: Color) {
        let first = self.dots.first().is_some_and(|first| first == dot);
        let shape = |half: f32| {
            if dot.smooth {
                Path::circle(dot.at, half)
            } else {
                let corner = Point::new(dot.at.x - half, dot.at.y - half);
                Path::rectangle(corner, Size::new(2.0 * half, 2.0 * half))
            }
        };
        if first {
            frame.fill(&shape(FIRST), ground);
            let line = Stroke::default().with_color(ink).with_width(FIRST_LINE);
            frame.stroke(&shape(FIRST), line);
        } else {
            frame.fill(&shape(if dot.smooth { DOT } else { DOT - 0.5 }), ink);
        }
    }
}

fn line(steps: &[Step]) -> Path {
    Path::new(|path| {
        for (at, step) in steps.iter().enumerate() {
            if at == 0 {
                path.move_to(step.at);
            } else {
                path.line_to(step.at);
            }
        }
        if let [only] = steps {
            path.line_to(only.at);
        }
    })
}

fn span(steps: &[Step]) -> f32 {
    steps
        .windows(2)
        .map(|pair| apart(pair[0].at, pair[1].at))
        .sum()
}

/// `run` in parts at least `LENGTH` long, each from the step the last one ended on.
fn lengths(run: &[Step]) -> Vec<&[Step]> {
    let mut parts = Vec::new();
    let (mut from, mut long) = (0, 0.0);
    for at in 1..run.len() {
        long += apart(run[at - 1].at, run[at].at);
        if long >= LENGTH || at + 1 == run.len() {
            parts.push(&run[from..=at]);
            (from, long) = (at, 0.0);
        }
    }
    parts
}

/// The parts of the path that are laid, by the squares of the pad they pass through.
#[derive(Default)]
struct Near(HashMap<(i32, i32), Vec<Point>>);

impl Near {
    /// As far as a line's cleared edge reaches another line, and the least two steps are apart.
    const REACH: f32 = LINE + GAP + FINE;

    fn square(at: Point) -> (i32, i32) {
        let part = |along: f32| (along / Self::REACH).floor() as i32;
        (part(at.x), part(at.y))
    }

    fn enter(&mut self, steps: &[Step]) {
        for step in steps {
            let there = self.0.entry(Self::square(step.at)).or_default();
            // A line that goes over the same place again and again needs it once.
            if there.iter().all(|at| apart(*at, step.at) > 0.5) {
                there.push(step.at);
            }
        }
    }

    fn meets(&self, steps: &[Step]) -> bool {
        steps.iter().any(|step| {
            let (x, y) = Self::square(step.at);
            (-1..=1).any(|dx| {
                (-1..=1).any(|dy| {
                    let there = self.0.get(&(x + dx, y + dy));
                    there.is_some_and(|there| {
                        there.iter().any(|at| apart(*at, step.at) <= Self::REACH)
                    })
                })
            })
        })
    }
}

/// All that a drawn path shows.
struct Shown {
    numbers: Vec<LaneNumber>,
    points: Vec<Breakpoint>,
    over: Range<BeatTime>,
    step: u64,
    pad: Rectangle,
    inks: Inks,
}

impl Shown {
    fn is(&self, course: &Course, pad: Rectangle, inks: &Inks) -> bool {
        (self.pad, self.inks, self.step) == (pad, *inks, course.step)
            && self.over == course.over
            && self.numbers == course.numbers
            && self.points == course.points
    }
}

/// A path's drawing, worked out again only when what it shows is no longer so.
#[derive(Default)]
pub(crate) struct Kept {
    shown: RefCell<Option<Shown>>,
    cache: Cache,
    /// How often it has been worked out.
    #[cfg(test)]
    times: std::cell::Cell<usize>,
}

impl Kept {
    /// The path on the pad that fills `pad` in a canvas of `size`.
    pub(crate) fn draw(
        &self,
        renderer: &Renderer,
        theme: &super::Theme,
        (size, pad): (Size, Rectangle),
        (course, overridden): (&Course, bool),
    ) -> Geometry {
        let inks = Inks::of(theme, overridden);
        let mut shown = self.shown.borrow_mut();
        if !shown
            .as_ref()
            .is_some_and(|shown| shown.is(course, pad, &inks))
        {
            self.cache.clear();
            *shown = Some(Shown {
                numbers: course.numbers.clone(),
                points: course.points.to_vec(),
                over: course.over.clone(),
                step: course.step,
                pad,
                inks,
            });
        }
        self.cache.draw(renderer, theme.pixels, size, |frame| {
            #[cfg(test)]
            self.times.set(self.times.get() + 1);
            let route = Route::new(course, Room::of(pad));
            frame.with_clip(super::xy_pad::inside(pad), |frame| route.draw(frame, &inks));
        })
    }
}

/// The least rectangle around `places`, on the pad.
pub(crate) fn around(places: impl IntoIterator<Item = Point>) -> Option<Rectangle> {
    let mut places = places.into_iter();
    let first = places.next()?;
    let (least, most) = places.fold((first, first), |(least, most), at| {
        (
            Point::new(least.x.min(at.x), least.y.min(at.y)),
            Point::new(most.x.max(at.x), most.y.max(at.y)),
        )
    });
    Some(Rectangle::new(
        least,
        Size::new(most.x - least.x, most.y - least.y),
    ))
}

#[cfg(test)]
pub(crate) mod tests;
