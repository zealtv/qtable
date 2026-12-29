//! Making one lane of whole points from a lane for each number, and the other way round.
//!
//! A point has one curve for all its numbers. Lanes whose points stand at the same times need not
//! have the same curves, so a join adds points where one curve can't serve them all. A split keeps
//! every point in every lane, so that joining those again gives the same points back; it adds
//! points where the path bends through smooth ones, which a lane of one number can't hold.
//!
//! A colour's lines are of two sorts. Its arguments' are what is sent (`split_sent`, `join_sent`): what
//! its lane becomes when each argument gets a lane, and is made from. Its numbers' are its rows
//! (`split`, `join`), hue among them, which jumps from one end of its range to the other where it goes
//! round.
use super::curve_fit::{Fit, Part, power};
use super::lane_colour::{is_line, wheel};
use super::lane_cut::standing;
use super::*;
use std::collections::BTreeSet;

/// How far a joined number may leave the line it had, as a share of the change between the two
/// points of its lane it was between.
const JOIN_TOLERANCE: f64 = 0.03;
/// How far a split number may leave the smooth path, as a share of its range.
const SPLIT_TOLERANCE: f64 = 0.01;

impl LaneNumbers {
    /// One lane from `lines`, a lane of points for each number in order. All of them empty makes an
    /// empty lane; the caller gives every other one something to hold.
    ///
    /// Where the control keeps its numbers in order and two lines cross, a point goes in where they do.
    /// Past it the less `firm` line stops at the other, and two as firm as each other trade places, so
    /// that the band between them is the one there was.
    pub(crate) fn join(
        &self,
        lines: &[Vec<Breakpoint>],
        firm: impl Fn(usize) -> Firmness,
    ) -> Vec<Breakpoint> {
        let lines: Vec<_> = self
            .numbers
            .iter()
            .zip(lines)
            .map(|(number, points)| (LaneReader::new(vec![number.clone()], points), points))
            .collect();
        let mut times: BTreeSet<_> = lines
            .iter()
            .flat_map(|(_, points)| points.iter().map(|p| p.time))
            .collect();
        if self.kind.is_some_and(JointKind::keeps_order) {
            let crossings: Vec<_> = crossings(&lines, &times).collect();
            times.extend(crossings);
        }
        let point = |time: BeatTime, values: &mut dyn Iterator<Item = f64>| {
            let mut values: Vec<f64> = values.collect();
            if let Some(kind) = self.kind {
                kind.order(&mut values, &firm);
            }
            self.point(time, values)
        };
        let mut joined: Vec<Breakpoint> = Vec::new();
        let mut times = times.into_iter().peekable();
        while let Some(time) = times.next() {
            let Some(edges) = lines
                .iter()
                .map(|(reader, points)| reader.edge(points, time))
                .collect::<Option<Vec<_>>>()
            else {
                return Vec::new();
            };
            if lines
                .iter()
                .any(|(_, points)| standing(points, time).len() > 1)
            {
                joined.push(point(
                    time,
                    &mut edges.iter().map(|edge| edge.arriving.value),
                ));
            }
            joined.push(point(
                time,
                &mut edges.iter().map(|edge| edge.leaving.value),
            ));
            let Some(&end) = times.peek() else { break };
            let moving: Vec<_> = lines
                .iter()
                .filter_map(|(_, points)| {
                    let next = standing(points, time).end;
                    let (left, right) = (&points[next.checked_sub(1)?], points.get(next)?);
                    (left.value != right.value).then_some((left, right))
                })
                .collect();
            let mut start = time;
            loop {
                let (reached, curve) = stretch(&moving, start, end);
                joined.last_mut().expect("pushed above").curve = curve;
                if reached == end {
                    break;
                }
                let mut cut = lines.iter().map(|(reader, points)| {
                    // No line has a point between two of `times`.
                    let read = reader.read(points, reached.ticks() as f64);
                    read.expect("a line with points")[0]
                });
                joined.push(point(reached, &mut cut));
                start = reached;
            }
        }
        if self.colour.is_some() {
            // Rows are three lines only on a way round the wheel: the way the hue's line goes.
            for i in 1..joined.len() {
                joined[i - 1].way = wheel(point_colour(&joined[i - 1]), point_colour(&joined[i]));
            }
        }
        joined
    }

    /// The arguments' own numbers, as those of a lane that holds nothing else.
    fn sent(&self) -> Self {
        Self {
            kind: None,
            numbers: self.held().to_vec(),
            arguments: self.arguments.clone(),
            colour: None,
        }
    }

    /// One lane from a lane of points for each argument. What the arguments hold on the way stays as
    /// near as `join` keeps it, and `firm` is as it is there.
    pub(crate) fn join_sent(
        &self,
        lines: &[Vec<Breakpoint>],
        firm: impl Fn(usize) -> Firmness,
    ) -> Vec<Breakpoint> {
        let Some(form) = &self.colour else {
            return self.join(lines, firm);
        };
        let sent = self.sent();
        let joined = sent.join(lines, firm);
        let mut last = None;
        let mut points: Vec<Breakpoint> = Vec::with_capacity(joined.len());
        for (i, point) in joined.iter().enumerate() {
            let from = self.coloured(point, last);
            last = Some(point_colour(&from));
            points.push(from);
            if let Some(next) = joined.get(i + 1).filter(|next| next.time > point.time) {
                self.hold_line(form, &sent, (point, next), &mut points);
                last = points.last().map(point_colour);
            }
        }
        // The first ones have no colour before them to take a hue from.
        let has_hue = |point: &Breakpoint| point_colour(point).has_hue();
        if form.model() == ColourModel::Rgb
            && let Some(first) = points.iter().position(has_hue)
        {
            let hue = points[first].value;
            points[..first].iter_mut().for_each(|p| p.value = hue);
        }
        for i in 1..points.len() {
            let (from, to) = (point_colour(&points[i - 1]), point_colour(&points[i]));
            points[i - 1].way = form.lined(from, to);
        }
        points
    }

    /// The point of this lane whose arguments hold what `sent` does.
    fn coloured(&self, sent: &Breakpoint, last: Option<PickedColour>) -> Breakpoint {
        let values: Vec<_> = sent.numbers().collect();
        let numbers = self.numbers_of(&values, last);
        self.point(sent.time, numbers).curved(sent.curve)
    }

    /// Add to `points`, which end at `from`, those strictly before `to` that keep a colour's arguments
    /// near their straight lines between the two.
    fn hold_line(
        &self,
        form: &ColourForm,
        sent: &Self,
        (from, to): (&Breakpoint, &Breakpoint),
        points: &mut Vec<Breakpoint>,
    ) {
        let left = points.last().expect("it ends at `from`").clone();
        let colour = point_colour(&left);
        let right = self.coloured(to, Some(colour));
        let left = Breakpoint {
            way: form.lined(colour, point_colour(&right)),
            curve: from.curve,
            ..left
        };
        let (start, end) = (from.time.ticks(), to.time.ticks());
        let line = [from.clone(), to.clone()];
        let (whole, own) = (sent.line_reader(&line), [left, right]);
        let reader = self.line_reader(&own);
        let near = |ticks: f64| {
            let (Some(line), Some(own)) = (whole.read(&line, ticks), reader.sent(&own, ticks))
            else {
                return true;
            };
            sent.numbers.iter().enumerate().all(|(i, number)| {
                (line[i] - own[i]).abs() <= SPLIT_TOLERANCE * (number.spec.max - number.spec.min)
            })
        };
        // Close to the ends as well: a point with no hue takes the other's a tick from it.
        let length = (end - start) as f64;
        if PLACES
            .iter()
            .all(|place| near(start as f64 + length * place))
        {
            return;
        }
        let at = |tick: u64| {
            let values = whole
                .read(&line, tick as f64)
                .expect("a line of two points");
            sent.point(BeatTime(tick), values)
        };
        let hued = |tick: u64| self.coloured(&at(tick), None);
        let has_hue = |tick: u64| point_colour(&hued(tick)).has_hue();
        let hues = own.each_ref().map(|point| point_colour(point).has_hue());
        let cut = match hues {
            _ if form.model() == ColourModel::Rgb => start + (end - start) / 2,
            // Nothing shows a hue there, so none is held.
            [false, false] => return,
            [true, true] => start + (end - start) / 2,
            [first, _] => {
                // The tick nearest to the end with no hue where one shows.
                let (mut none, mut some) = if first { (end, start) } else { (start, end) };
                while none.abs_diff(some) > 1 {
                    let middle = none.min(some) + none.abs_diff(some) / 2;
                    if has_hue(middle) {
                        some = middle;
                    } else {
                        none = middle;
                    }
                }
                some
            }
        };
        if cut <= start || cut >= end {
            return;
        }
        let fraction = (cut - start) as f64 / length;
        let middle = at(cut).curved(curve_after(from.curve, fraction));
        self.hold_line(form, sent, (from, &middle), points);
        let last = points.last().map(point_colour);
        points.push(self.coloured(&middle, last));
        self.hold_line(form, sent, (&middle, to), points);
    }

    /// A lane of points for each argument, from `points` of this lane: what each one is sent.
    pub fn split_sent(&self, points: &[Breakpoint]) -> Vec<Vec<Breakpoint>> {
        let Some(form) = &self.colour else {
            return self.split(points);
        };
        let reader = self.line_reader(points);
        let lines = Lines {
            lane: &self.sent(),
            hue: form.model() == ColourModel::Hsv,
            at: &|point| reader.sent_at(point),
            read: &|ticks| reader.sent(points, ticks).expect("a lane with points"),
            straight: &|left| form.is_line(&points[left], &points[left + 1]),
            places: &PLACES,
            bent: true,
        };
        lines.split(points)
    }

    /// A lane of points for each number, from `points` of this lane.
    pub fn split(&self, points: &[Breakpoint]) -> Vec<Vec<Breakpoint>> {
        let reader = self.line_reader(points);
        let numbers = |point: &Breakpoint| {
            let mut numbers = [0.0; MAX_LANE_NUMBERS];
            numbers
                .iter_mut()
                .zip(point.numbers())
                .for_each(|(to, n)| *to = n);
            numbers
        };
        let lines = Lines {
            lane: self,
            hue: self.colour.is_some(),
            at: &numbers,
            read: &|ticks| reader.read(points, ticks).expect("a lane with points"),
            straight: &|left| match self.colour {
                Some(_) => is_line(ColourModel::Hsv, true, &points[left], &points[left + 1]),
                None => !reader.bends(left),
            },
            places: if self.colour.is_some() {
                &PLACES
            } else {
                &EIGHTHS
            },
            bent: self.colour.is_some(),
        };
        lines.split(points)
    }

    /// A point at `time` holding `values`, each brought to its range and steps.
    fn point(&self, time: BeatTime, values: impl IntoIterator<Item = f64>) -> Breakpoint {
        let mut values = values
            .into_iter()
            .zip(&self.numbers)
            .map(|(value, number)| {
                let spec = &number.spec;
                spec.check(value.clamp(spec.min, spec.max))
                    .expect("a finite value in the range")
            });
        let first = values.next().expect("a lane holds a number");
        Breakpoint::new(time, first).with_rest(values.collect::<Vec<_>>())
    }
}

type Line<'a> = (LaneReader, &'a Vec<Breakpoint>);

/// The first tick past each place where the first two of `lines` cross between two of `times`.
fn crossings<'a>(
    lines: &'a [Line<'a>],
    times: &'a BTreeSet<BeatTime>,
) -> impl Iterator<Item = BeatTime> + 'a {
    times
        .iter()
        .zip(times.iter().skip(1))
        .filter_map(|(&from, &to)| {
            let edges = |time| {
                let edge = |line: &Line| line.0.edge(line.1, time);
                Some([edge(&lines[0])?, edge(&lines[1])?])
            };
            let [low, high] = edges(from)?;
            let starts = low.leaving.value - high.leaving.value;
            let [low, high] = edges(to)?;
            let ends = low.arriving.value - high.arriving.value;
            if starts * ends >= 0.0 {
                return None;
            }
            // Neither line has a point between them, so one crossing is there to be halved toward.
            let (mut before, mut past) = (from.ticks(), to.ticks());
            while past - before > 1 {
                let middle = before + (past - before) / 2;
                let read = |line: &Line| Some(line.0.read(line.1, middle as f64)?[0]);
                let apart = read(&lines[0])? - read(&lines[1])?;
                if apart * starts > 0.0 {
                    before = middle;
                } else {
                    past = middle;
                }
            }
            (past < to.ticks()).then_some(BeatTime(past))
        })
}

/// What the points of a lane become a line each of.
struct Lines<'a> {
    /// What each line holds.
    lane: &'a LaneNumbers,
    /// The first of them is a hue, which goes round.
    hue: bool,
    at: &'a dyn Fn(&Breakpoint) -> [f64; MAX_LANE_NUMBERS],
    read: &'a dyn Fn(f64) -> [f64; MAX_LANE_NUMBERS],
    /// Whether every number goes straight on from the point at this index, by its curve.
    straight: &'a dyn Fn(usize) -> bool,
    /// Where a line is held against the way, 0 to 1 along it.
    places: &'a [f64],
    /// Lines keep the curve of the stretch they are part of. A strong one can do most of its way within
    /// a tick, where no point can stand.
    bent: bool,
}

/// A bent stretch does most of its way close to one end, so a colour's is held there too (`PLACES`).
const EIGHTHS: [f64; 7] = [0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875];

impl Lines<'_> {
    fn split(&self, points: &[Breakpoint]) -> Vec<Vec<Breakpoint>> {
        let count = self.lane.numbers.len();
        let own = |point: &Breakpoint| {
            let values = (self.at)(point).into_iter().take(count);
            self.lane.point(point.time, values).curved(point.curve)
        };
        let mut plain: Vec<Breakpoint> = Vec::with_capacity(points.len());
        for (i, point) in points.iter().enumerate() {
            plain.push(own(point));
            if let Some(next) = points.get(i + 1)
                && !(self.straight)(i)
            {
                let first = plain.last_mut().expect("just pushed");
                first.curve = if self.bent { point.curve } else { 0.0 };
                let mut from = first.clone();
                for (arriving, leaving) in self.turns(point, next) {
                    self.straighten((&from, &arriving), &mut plain);
                    let length = (next.time.ticks() - from.time.ticks()) as f64;
                    let done = (leaving.time.ticks() - from.time.ticks()) as f64;
                    from = leaving.curved(curve_after(from.curve, done / length));
                    plain.extend([arriving, from.clone()]);
                }
                self.straighten((&from, &own(next)), &mut plain);
            }
        }
        (0..count)
            .map(|number| {
                plain
                    .iter()
                    .map(|p| Breakpoint::new(p.time, p.number(number)).curved(p.curve))
                    .collect()
            })
            .collect()
    }

    /// Where the hue goes past an end of its range between two points, each as the jump that a line of
    /// its own makes there.
    fn turns(&self, from: &Breakpoint, to: &Breakpoint) -> Vec<(Breakpoint, Breakpoint)> {
        /// Close enough that no whole turn hides between two of them.
        const STEPS: u64 = 64;
        if !self.hue {
            return Vec::new();
        }
        let spec = &self.lane.numbers[0].spec;
        let span = spec.max - spec.min;
        let (start, end) = (from.time.ticks(), to.time.ticks());
        let hue = |tick: u64| (self.read)(tick as f64)[0];
        let leaps = |a: u64, b: u64| (hue(a) - hue(b)).abs() > span / 2.0;
        // Even steps of the way, not of the time: a bent stretch does most of it at one end.
        let place = |step: u64| {
            let pace = (step as f64 / STEPS as f64).powf(1.0 / power(from.curve));
            start + ((end - start) as f64 * pace).round() as u64
        };
        let mut found: Vec<(Breakpoint, Breakpoint)> = Vec::new();
        if end - start < 3 {
            return found;
        }
        let stored = [from, to].map(|point| (self.at)(point)[0]);
        // Which of the two has a hue the way beside it doesn't take, having none to show.
        let lent = [from, to].map(|point| !point_colour(point).has_hue());
        let mut turn = |tick: u64, [before, after]: [f64; 2]| {
            if found
                .last()
                .is_some_and(|(last, _)| last.time.ticks() >= tick)
            {
                return;
            }
            let near = |value: f64, end: f64| (value - end).abs() < span / 8.0;
            let ends = if near(before, spec.max) && near(after, spec.min) {
                [spec.max, spec.min]
            } else if near(before, spec.min) && near(after, spec.max) {
                [spec.min, spec.max]
            } else {
                // Past a grey, from one side of the wheel to another.
                [before, after]
            };
            let count = self.lane.numbers.len();
            let [arriving, leaving] = ends.map(|hue| {
                let mut values = (self.read)(tick as f64);
                values[0] = hue;
                let values = values.into_iter().take(count);
                self.lane.point(BeatTime(tick), values)
            });
            found.push((arriving, leaving));
        };
        let far = |lent: bool, a: f64, b: f64| {
            (a - b).abs()
                > if lent {
                    SPLIT_TOLERANCE * span
                } else {
                    span / 2.0
                }
        };
        let next = hue(start + 1);
        if far(lent[0], stored[0], next) {
            turn(start + 1, [stored[0], next]);
        }
        for step in 0..STEPS {
            // Not the points themselves: what is stored there can be a turn from the way beside it.
            let (mut a, mut b) = (
                place(step).max(start + 1),
                place(step + 1).min(end.saturating_sub(1)),
            );
            if a >= b || !leaps(a, b) {
                continue;
            }
            while b - a > 1 {
                let middle = a + (b - a) / 2;
                if leaps(a, middle) {
                    b = middle;
                } else {
                    a = middle;
                }
            }
            turn(b, [hue(a), hue(b)]);
        }
        let last = hue(end - 1);
        if far(lent[1], last, stored[1]) {
            turn(end - 1, [last, stored[1]]);
        }
        found
    }

    /// Add to `plain` the points strictly between `from` and `to` that keep every number's
    /// straight lines near the path.
    fn straighten(&self, (from, to): (&Breakpoint, &Breakpoint), plain: &mut Vec<Breakpoint>) {
        let (start, end) = (from.time.ticks(), to.time.ticks());
        let numbers = &self.lane.numbers;
        let near = self.places.iter().all(|&f| {
            let path = (self.read)(start as f64 + (end - start) as f64 * f);
            let pace = f.powf(power(from.curve));
            numbers.iter().enumerate().all(|(i, number)| {
                let share = SPLIT_TOLERANCE * (number.spec.max - number.spec.min);
                let tolerance = match number.axis {
                    Axis::Continuous => share,
                    // No nearer than the whole steps its points stand on.
                    Axis::Stepped | Axis::Discrete => share.max(1.0),
                };
                let line = from.number(i) + (to.number(i) - from.number(i)) * pace;
                (line - path[i]).abs() <= tolerance
            })
        });
        let middle = start + (end - start) / 2;
        if near || middle == start {
            return;
        }
        let path = (self.read)(middle as f64).into_iter().take(numbers.len());
        let middle = self
            .lane
            .point(BeatTime(middle), path)
            .curved(curve_after(from.curve, 0.5));
        self.straighten((from, &middle), plain);
        plain.push(middle.clone());
        self.straighten((&middle, to), plain);
    }
}

/// Where a fitted curve is held against the lines: close together near the ends, where a strong
/// bend is steep.
static PLACES: [f64; 20] = {
    let near = [
        0.0001, 0.0005, 0.002, 0.008, 0.03, 0.08, 0.15, 0.25, 0.37, 0.5,
    ];
    let mut places = [0.0; 20];
    let mut i = 0;
    while i < near.len() {
        places[i] = near[i];
        places[19 - i] = 1.0 - near[i];
        i += 1;
    }
    places
};

type Segment<'a> = (&'a Breakpoint, &'a Breakpoint);

/// How far from `start` one curve serves every segment of `moving` at once, at most to `end`, and
/// the curve nearest them all that far. It always reaches the next tick, where a point can stand,
/// however far off the nearest is there.
fn stretch(moving: &[Segment], start: BeatTime, end: BeatTime) -> (BeatTime, f32) {
    let Some(&(first, _)) = moving.first() else {
        return (end, 0.0);
    };
    let whole = |&(left, _): &Segment| left.time == start && left.curve == first.curve;
    let straight = |&(left, _): &Segment| left.curve == 0.0;
    if moving.iter().all(whole) || moving.iter().all(straight) {
        // Cut short at its end, a segment keeps its curve exactly; a straight one does anywhere.
        return (end, first.curve);
    }
    let serves = |to: u64| fit(moving, start.ticks(), to).within(JOIN_TOLERANCE);
    let (mut reached, mut past) = (start.ticks() + 1, end.ticks());
    if past > reached && serves(past) {
        reached = past;
    }
    while past - reached > 1 {
        let middle = reached + (past - reached) / 2;
        if serves(middle) {
            reached = middle;
        } else {
            past = middle;
        }
    }
    let curve = fit(moving, start.ticks(), reached).nearest();
    (BeatTime(reached), curve)
}

/// The parts of `moving` between `start` and `end`, each as a share of its own segment's change.
fn fit(moving: &[Segment], start: u64, end: u64) -> Fit<'static, 20> {
    let part = |&(left, right): &Segment| {
        let (from, length) = (left.time.ticks(), right.time.ticks() - left.time.ticks());
        let power = power(left.curve);
        let along = |ticks: f64| (ticks / length as f64).powf(power);
        let (first, last) = ((start - from) as f64, (end - from) as f64);
        let risen = along(first);
        Part {
            rise: along(last) - risen,
            risen: PLACES.map(|place| along(first + (last - first) * place) - risen),
        }
    };
    Fit {
        places: &PLACES,
        parts: moving.iter().map(part).collect(),
    }
}

#[cfg(test)]
mod tests;
