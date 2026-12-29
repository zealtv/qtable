//! Point gestures on one envelope lane, as a pure function from the lane's geometry and
//! pointer events to a preview list and, on release, a commit. Nothing here draws, publishes
//! or edits: the overview timeline drives it today and the one-lane view will drive it
//! unchanged, each giving its own `Plot`.
//!
//! Click or drag is decided on release (as checked in Live 12.1, 2026-10-17): a press that never moves past `DRAG_THRESHOLD` is a click, and a press
//! that does is a drag even if it comes back, so a drag never deletes and a click never moves.
//! Unlike Live, a click on a point selects it for the point fields, and only a click on the
//! point already selected deletes it (choice A: a click that only selects first).
//! `Gesture::preview` is always exactly the list `Gesture::release` would commit.
use crate::control::time_axis::TimeAxis;
use crate::inspector::lane_row::Row;
use iced::Point;
use qtable_engine::model::{Axis, BeatTime, Breakpoint, LaneReader};
use std::ops::RangeInclusive;

/// Pixels a press must travel to count as a drag; the hit timeline's threshold.
pub(crate) const DRAG_THRESHOLD: f32 = 3.0;
/// How near a press must land to a point's centre, and to a drawn line, to grab it.
const POINT_REACH: f32 = 6.0;
const LINE_REACH: f32 = 5.0;
/// How near a press must land to a point's stem to take the point by it.
pub(crate) const STEM_REACH: f32 = 5.0;
/// How near a press must land to a segment to move it: Live 12's band is about 15-20 pt either
/// side (recording). A short lane takes a
/// quarter of its height, so All lanes rows keep room for background clicks.
const SEGMENT_REACH: f32 = 16.0;
/// Pixels of vertical travel for a bend of 1.0 (the full curvature range is ±1).
const BEND_PIXELS: f32 = 40.0;
/// Shift's share of the usual value change per pixel, on Continuous arguments.
const FINE: f64 = 0.1;

/// The modifier keys a gesture reads: Alt bends, Shift refines, ⌘ leaves the grid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Keys {
    pub alt: bool,
    pub shift: bool,
    pub command: bool,
}

/// Where the lane's values and time sit on the canvas: x runs from time 0 to the clip length,
/// y from the maximum (top) to the minimum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Plot {
    pub left: f32,
    pub width: f32,
    pub top: f32,
    pub height: f32,
}

/// One envelope lane as the gestures see it.
#[derive(Clone, Debug)]
pub(crate) struct Lane {
    pub plot: Plot,
    /// Where time sits across the plot; the extent is the clip's closed timeline.
    pub time: TimeAxis,
    pub axis: Axis,
    pub min: f64,
    pub max: f64,
    /// Snap step in ticks; 1 is Off.
    pub grid: u64,
    row: Row,
    points: Vec<Breakpoint>,
    /// Reads `points` as the line is drawn.
    reader: LaneReader,
    /// What each number holds where the lane has no points; empty when that isn't known.
    held: Vec<f64>,
    shape: Shape,
}

/// What of the lane its plot shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// One number's line.
    Line,
    /// A strip of colour, which has times and no heights: a point is taken by its stem and moves in time
    /// alone, and all of the rest is the line.
    Strip,
    /// The band between a span's two lines, whose stretches move both.
    Band,
}

/// What lies under a pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    Point(usize),
    /// The vertical step of a jump pair; it takes no gesture.
    Step,
    /// The line between `points[i]` and `points[i + 1]`.
    Segment(usize),
    /// The line before the first point or after the last, which has no segment to move.
    Line,
    /// A span's band before the first point, which is that point's to move, and after the last.
    Lead,
    Tail,
    Empty,
}

impl Lane {
    pub(crate) fn new(
        plot: Plot,
        (length, grid): (BeatTime, u64),
        row: Row,
        points: &[Breakpoint],
    ) -> Self {
        let shown = row.shown();
        Self {
            plot,
            held: Vec::new(),
            shape: Shape::Line,
            time: TimeAxis::fitted(plot.left, plot.width, length),
            axis: shown.axis,
            min: shown.spec.min,
            max: shown.spec.max,
            grid: grid.max(1),
            reader: row.reader(points, row.line_axis()),
            points: points.to_vec(),
            row,
        }
    }

    /// This lane laid out on `time` (a zoomed window), in place of the fitted axis it starts with.
    pub(crate) fn with_time(mut self, time: TimeAxis) -> Self {
        self.time = time;
        self
    }

    pub(crate) fn with_default(mut self, held: impl IntoIterator<Item = f64>) -> Self {
        self.held = held.into_iter().collect();
        self
    }

    /// This lane as the strip of colour that fills its plot.
    pub(crate) fn on_strip(self) -> Self {
        Self {
            shape: Shape::Strip,
            ..self
        }
    }

    pub(crate) fn is_strip(&self) -> bool {
        self.shape == Shape::Strip
    }

    /// This lane as the band between its two lines.
    pub(crate) fn on_band(self) -> Self {
        Self {
            shape: Shape::Band,
            ..self
        }
    }

    pub(crate) fn is_band(&self) -> bool {
        self.shape == Shape::Band
    }

    /// The numbers an up or down drag of a stretch moves.
    pub(crate) fn moves(&self) -> std::ops::Range<usize> {
        match self.shape {
            Shape::Band => 0..self.row.lane.numbers.len(),
            _ => self.row.number..self.row.number + 1,
        }
    }

    /// Which part of the band `at` is in, between the two lines and past the reach of either. A narrow
    /// band keeps a third of itself.
    pub(crate) fn band_at(&self, at: Point) -> Option<Hit> {
        let ticks = self.ticks_at(at.x);
        let right = self
            .points
            .partition_point(|p| p.time.ticks() as f64 <= ticks);
        let part = match right.checked_sub(1) {
            None => Hit::Lead,
            Some(_) if right == self.points.len() => Hit::Tail,
            Some(left) => Hit::Segment(left),
        };
        let ends = self.reader.read(&self.points, ticks)?;
        let (foot, top) = (self.y(ends[0]), self.y(ends[1]));
        let reach = LINE_REACH.min((foot - top) / 3.0);
        (at.y > top + reach && at.y < foot - reach).then_some(part)
    }

    /// The first and the last of the points that a drag from `hit` moves by the stretch between them, or by
    /// the band on one side of a point.
    fn moved_by(&self, hit: Hit) -> Option<(usize, usize)> {
        let end = self.points.len().checked_sub(1)?;
        match hit {
            Hit::Segment(left) => Some((left, left + 1)),
            Hit::Lead => Some((0, 0)),
            Hit::Tail => Some((end, end)),
            Hit::Point(_) | Hit::Step | Hit::Line | Hit::Empty => None,
        }
    }

    /// What lights up under a pointer at `hit`: the points a drag would move, and the ticks between which
    /// the line goes with them.
    pub(crate) fn stretch(&self, hit: Hit) -> Option<(RangeInclusive<usize>, (f64, f64))> {
        let (first, last) = self.moved_by(hit)?;
        let ticks = |index: usize| self.points[index].time.ticks() as f64;
        let from = if hit == Hit::Lead { 0.0 } else { ticks(first) };
        let to = match hit {
            Hit::Tail => self.length().ticks() as f64,
            _ => ticks(last),
        };
        Some((first..=last, (from, to)))
    }

    pub(crate) fn row(&self) -> &Row {
        &self.row
    }

    pub(crate) fn held(&self) -> &[f64] {
        &self.held
    }

    /// This row's number of `point`.
    pub(crate) fn number(&self, point: &Breakpoint) -> f64 {
        point.number(self.row.number)
    }

    pub(crate) fn points(&self) -> &[Breakpoint] {
        &self.points
    }

    /// The clip's extent: what a point's time snaps and clamps to.
    pub(crate) fn length(&self) -> BeatTime {
        self.time.extent
    }

    pub(crate) fn x(&self, time: BeatTime) -> f32 {
        self.time.x(time)
    }

    pub(crate) fn y(&self, value: f64) -> f32 {
        let span = self.max - self.min;
        let fraction = if span.abs() < f64::EPSILON {
            0.5
        } else {
            ((value - self.min) / span).clamp(0.0, 1.0)
        };
        self.plot.top + self.plot.height * (1.0 - fraction as f32)
    }

    pub(crate) fn ticks_at(&self, x: f32) -> f64 {
        self.time.ticks_at(x)
    }

    /// A time on the grid, or on the tick with ⌘, inside the clip's closed timeline.
    fn snap(&self, ticks: f64, keys: Keys) -> BeatTime {
        let step = if keys.command { 1 } else { self.grid };
        let ticks = if ticks.is_finite() {
            ticks.max(0.0)
        } else {
            0.0
        };
        let snapped = ((ticks / step as f64).round() as u64).saturating_mul(step);
        BeatTime(snapped.min(self.length().ticks()))
    }

    /// The time under `x`, snapped.
    pub(crate) fn time_at(&self, x: f32, keys: Keys) -> BeatTime {
        self.snap(self.ticks_at(x), keys)
    }

    /// A value held to the argument's range, and to whole steps off the Continuous axis.
    pub(crate) fn quantise(&self, value: f64) -> f64 {
        let value = if value.is_finite() { value } else { self.min };
        let value = value.clamp(self.min, self.max);
        if self.axis == Axis::Continuous {
            value
        } else {
            (self.min + (value - self.min).round()).min(self.max)
        }
    }

    /// The value under pixel row `y`, held to the argument's range and steps.
    pub(crate) fn value_at_y(&self, y: f32) -> f64 {
        let fraction = 1.0 - f64::from(y - self.plot.top) / f64::from(self.plot.height.max(1.0));
        self.quantise(self.min + fraction * (self.max - self.min))
    }

    /// The value change for `dy` pixels downward.
    pub(crate) fn delta(&self, dy: f32, keys: Keys) -> f64 {
        let span = self.max - self.min;
        let fine = if keys.shift && self.axis == Axis::Continuous {
            FINE
        } else {
            1.0
        };
        -f64::from(dy) / f64::from(self.plot.height.max(1.0)) * span * fine
    }

    /// Which way the stretch from `a` to `b` runs on this row, or on the first that moves where this
    /// one stays.
    fn rise(&self, a: &Breakpoint, b: &Breakpoint) -> std::cmp::Ordering {
        let rows = 0..self.row.lane.numbers.len();
        std::iter::once(self.row.number)
            .chain(rows)
            .map(|number| b.number(number).total_cmp(&a.number(number)))
            .find(|rise| rise.is_ne())
            .unwrap_or(std::cmp::Ordering::Equal)
    }

    /// The line as drawn, at `ticks`: a Stepped argument's is unrounded.
    pub(crate) fn line_at(&self, ticks: f64) -> Option<f64> {
        self.reader
            .read(&self.points, ticks)
            .map(|values| values[self.row.number])
            .or(self.held.get(self.row.number).copied())
    }

    fn centre(&self, point: &Breakpoint) -> Point {
        Point::new(self.x(point.time), self.y(self.number(point)))
    }

    /// The point whose stem `at` is on: of two at one time `first` if it is one, else the later.
    pub(crate) fn stem_at(&self, at: Point, first: Option<usize>) -> Option<usize> {
        let points = self.points();
        let away = |index: usize| (self.x(points[index].time) - at.x).abs();
        let order = |index: usize| (first != Some(index), std::cmp::Reverse(index));
        (0..points.len())
            .filter(|index| self.time.shows(points[*index].time, 0.0) && away(*index) <= STEM_REACH)
            .min_by(|a, b| {
                let nearer = away(*a).total_cmp(&away(*b));
                nearer.then(order(*a).cmp(&order(*b)))
            })
    }

    pub(crate) fn hit(&self, at: Point) -> Hit {
        let points = self.points();
        if self.is_band() {
            return self.band_at(at).unwrap_or(Hit::Empty);
        }
        if self.is_strip() {
            let rows = self.plot.top..=self.plot.top + self.plot.height;
            return match self.stem_at(at, None) {
                _ if !rows.contains(&at.y) => Hit::Empty,
                Some(index) => Hit::Point(index),
                None => Hit::Line,
            };
        }
        if let Some((index, _)) = points
            .iter()
            .enumerate()
            .map(|(i, p)| (i, self.centre(p).distance(at)))
            .filter(|(_, d)| *d <= POINT_REACH)
            // A zoomed window clips its marks to the plot: a point whose centre is outside
            // it is not drawn there and cannot be grabbed by its sliver.
            .filter(|(i, _)| self.time.shows(points[*i].time, 0.0))
            .min_by(|a, b| a.1.total_cmp(&b.1))
        {
            return Hit::Point(index);
        }
        for pair in points.windows(2) {
            if pair[0].time == pair[1].time {
                let x = self.x(pair[0].time);
                let (a, b) = (self.y(self.number(&pair[0])), self.y(self.number(&pair[1])));
                if (at.x - x).abs() <= LINE_REACH
                    && at.y >= a.min(b) - LINE_REACH
                    && at.y <= a.max(b) + LINE_REACH
                {
                    return Hit::Step;
                }
            }
        }
        // The nearest point of the drawn line within reach, scanned a pixel at a time so a
        // steep segment still reads as near.
        let reach = self.segment_reach();
        let mut best: Option<(f32, f64)> = None;
        for offset in -(reach as i32)..=(reach as i32) {
            let x = at.x + offset as f32;
            if x < self.plot.left || x > self.plot.left + self.plot.width {
                continue;
            }
            let ticks = self.ticks_at(x);
            let Some(value) = self.line_at(ticks) else {
                return Hit::Empty;
            };
            let distance = (offset as f32).hypot(self.y(value) - at.y);
            if best.is_none_or(|(d, _)| distance < d) {
                best = Some((distance, ticks));
            }
        }
        let Some((_, ticks)) = best.filter(|(d, _)| *d <= reach) else {
            return Hit::Empty;
        };
        let right = points.partition_point(|p| p.time.ticks() as f64 <= ticks);
        if right == 0 || right == points.len() {
            if self.on_line(at) {
                Hit::Line
            } else {
                Hit::Empty
            }
        } else {
            Hit::Segment(right - 1)
        }
    }

    /// Capture-only (`QTABLE_CAPTURE_HOVER=segment`): where a pointer hovering the second
    /// segment (else the first) from three quarters of the band below would be (12 pt on a
    /// tall lane), in the lane's own coordinates.
    pub(crate) fn capture_hover(&self) -> Option<Point> {
        if !crate::capture::hover_segment() {
            return None;
        }
        let points = self.points();
        let pair = points.windows(2).nth(1).or(points.windows(2).next())?;
        let ticks = (pair[0].time.ticks() + pair[1].time.ticks()) as f64 / 2.0;
        Some(Point::new(
            self.x(BeatTime(ticks as u64)),
            self.y(self.line_at(ticks)?) + self.segment_reach() * 0.75,
        ))
    }

    /// The segment band either side of the line, in pixels.
    pub(crate) fn segment_reach(&self) -> f32 {
        SEGMENT_REACH.min(self.plot.height / 4.0).max(LINE_REACH)
    }

    /// What a hover over `at` reads: a point's own value, or the line's under the pointer, and in a band both
    /// lines'.
    pub(crate) fn hover(&self, at: Point) -> Option<Readout> {
        if self.is_strip() {
            return None;
        }
        match self.hit(at) {
            Hit::Point(i) => Some(Readout::Value(self.number(&self.points()[i]))),
            Hit::Segment(_) | Hit::Lead | Hit::Tail if self.is_band() => {
                let ends = self.reader.read(&self.points, self.ticks_at(at.x))?;
                Some(Readout::Ends([ends[0], ends[1]]))
            }
            Hit::Segment(_) | Hit::Line => self.line_at(self.ticks_at(at.x)).map(Readout::Value),
            Hit::Step | Hit::Empty | Hit::Lead | Hit::Tail => None,
        }
    }

    /// Alt-double-click: straighten the segment under `at`. `None` when it is already
    /// straight, the argument is Discrete, or no segment lies there.
    pub(crate) fn straighten(&self, at: Point) -> Option<Commit> {
        let Hit::Segment(i) = self.hit(at) else {
            return None;
        };
        if !self.bends() || self.points()[i].curve == 0.0 {
            return None;
        }
        let mut points = self.points().to_vec();
        points[i].curve = 0.0;
        Some(Commit {
            points,
            select: None,
        })
    }

    /// Whether a stretch takes a curve: a Discrete number holds, so one alone has none to bend.
    fn bends(&self) -> bool {
        let numbers = &self.row.lane.numbers;
        numbers.iter().any(|number| number.axis != Axis::Discrete)
    }

    /// How a point at `time` stands on the lane as it reads now. One that holds several numbers
    /// also goes on by the stretch's curve and its way through, so the lines stay as they were,
    /// or on a smooth stretch very near it.
    fn on_line_at(&self, time: BeatTime) -> Option<Breakpoint> {
        if self.row.lane.numbers.len() == 1 {
            let value = self.quantise(self.line_at(time.ticks() as f64)?);
            return Some(Breakpoint::new(time, value));
        }
        let mut point = match self.reader.edge(&self.points, time) {
            Some(edge) => edge.leaving,
            None => {
                let (first, rest) = self.held.split_first()?;
                Breakpoint::new(time, *first).with_rest(rest)
            }
        };
        for (i, number) in self.row.lane.numbers.iter().enumerate() {
            let spec = &number.spec;
            let value = point.number(i).clamp(spec.min, spec.max);
            *point.number_mut(i) = spec.check(value).ok()?;
        }
        Some(point)
    }

    /// A point put in at `ticks` where the lane passes then, which leaves its line as it was. None at a
    /// time that has one.
    pub(crate) fn add_at(&self, ticks: f64) -> Option<Commit> {
        let time = BeatTime(ticks.max(0.0).round() as u64).min(self.length());
        if self.points.iter().any(|point| point.time == time) {
            return None;
        }
        let (points, index) = self.insert(self.on_line_at(time)?)?;
        Some(Commit {
            points,
            select: Some(index),
        })
    }

    /// `point` put in after any point already at its time. `None` where two points already share
    /// the time, so no time ever holds three.
    fn insert(&self, point: Breakpoint) -> Option<(Vec<Breakpoint>, usize)> {
        let time = point.time;
        let mut points = self.points().to_vec();
        if points.iter().filter(|p| p.time == time).count() >= 2 {
            return None;
        }
        let at = points.partition_point(|p| p.time <= time);
        points.insert(at, point);
        // As the edit will, so that what is shown until then is the same.
        self.reader.keep_ways(&self.points, &mut points);
        Some((points, at))
    }
}

/// What a release publishes: the whole list (one `SetPoints`) and the point to select.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Commit {
    pub points: Vec<Breakpoint>,
    pub select: Option<usize>,
}

/// What a click does when it never moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Click {
    /// A point not yet selected: select it, so the fields show it.
    Select(usize),
    Delete(usize),
    AddOnLine,
    Nothing,
}

/// What a moving press does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    /// `upright` takes it in time only.
    Point {
        index: usize,
        upright: bool,
    },
    /// All the points from `first` to `last`, up or down together.
    Segment {
        first: usize,
        last: usize,
    },
    Bend {
        left: usize,
        up: f32,
    },
    Nothing,
}

impl Lane {
    fn point_drag(&self, index: usize) -> Drag {
        Drag::Point {
            index,
            upright: self.is_strip(),
        }
    }
}

/// What the readout beside a gesture shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Readout {
    Value(f64),
    /// Both ends of a span.
    Ends([f64; 2]),
    Curve(f32),
    Time(BeatTime),
}

/// One press-to-release gesture.
#[derive(Clone, Debug)]
pub(crate) struct Gesture {
    click: Click,
    drag: Drag,
    origin: Point,
    moved: bool,
    base: Vec<Breakpoint>,
    now: Vec<Breakpoint>,
    grabbed: Option<usize>,
    pointer: Point,
}

impl Gesture {
    /// A press at `at`, with `selected` the lane's selected point. `None` for what takes no
    /// gesture (a jump pair's step).
    pub(crate) fn press(
        lane: &Lane,
        at: Point,
        keys: Keys,
        selected: Option<usize>,
    ) -> Option<Self> {
        let base = lane.points().to_vec();
        let hit = lane.hit(at);
        let (click, drag) = match hit {
            Hit::Step => return None,
            Hit::Point(index) => {
                let click = if selected == Some(index) {
                    Click::Delete(index)
                } else {
                    Click::Select(index)
                };
                (click, lane.point_drag(index))
            }
            Hit::Segment(left) if keys.alt => (
                Click::Nothing,
                // Alt-drag up bends upward whichever way the segment runs: the sign picks the
                // curve value that raises its middle (positive starts slowly, so it lowers a
                // rising segment and raises a falling one). A flat segment bends nothing.
                // Where this row's number stays, the first that moves says which way is up.
                match lane.rise(&base[left], &base[left + 1]) {
                    _ if !lane.bends() => Drag::Nothing,
                    std::cmp::Ordering::Greater => Drag::Bend { left, up: -1.0 },
                    std::cmp::Ordering::Less => Drag::Bend { left, up: 1.0 },
                    std::cmp::Ordering::Equal => Drag::Nothing,
                },
            ),
            Hit::Segment(_) if !lane.is_band() && lane.on_line(at) => {
                return Self::new_point(lane, at, keys);
            }
            // One point has no curve to bend.
            Hit::Line | Hit::Lead | Hit::Tail if keys.alt => (Click::Nothing, Drag::Nothing),
            Hit::Segment(_) | Hit::Lead | Hit::Tail => {
                let (first, last) = lane.moved_by(hit)?;
                (Click::Nothing, Drag::Segment { first, last })
            }
            Hit::Line => return Self::new_point(lane, at, keys),
            Hit::Empty => return None,
        };
        Some(Self {
            click,
            drag,
            origin: at,
            moved: false,
            now: base.clone(),
            base,
            grabbed: None,
            pointer: at,
        })
    }

    /// A press on the cap of the stem at `index`: it moves the point in time and nothing else, and
    /// a click selects and deletes as on the point's dot.
    pub(crate) fn press_cap(lane: &Lane, at: Point, index: usize, selected: Option<usize>) -> Self {
        let base = lane.points().to_vec();
        Self {
            click: if selected == Some(index) {
                Click::Delete(index)
            } else {
                Click::Select(index)
            },
            drag: Drag::Point {
                index,
                upright: true,
            },
            origin: at,
            moved: false,
            now: base.clone(),
            base,
            grabbed: None,
            pointer: at,
        }
    }

    fn new_point(lane: &Lane, at: Point, keys: Keys) -> Option<Self> {
        let time = lane.time_at(at.x, keys);
        if lane.points().iter().any(|p| p.time == time) {
            return None;
        }
        let (points, index) = lane.insert(lane.on_line_at(time)?)?;
        Some(Self {
            click: Click::AddOnLine,
            drag: lane.point_drag(index),
            origin: at,
            moved: false,
            base: points.clone(),
            now: points,
            grabbed: Some(index),
            pointer: at,
        })
    }

    /// The pointer moved to `to`, with `keys` down now.
    pub(crate) fn drag(&mut self, lane: &Lane, to: Point, keys: Keys) {
        self.pointer = to;
        let (dx, dy) = (to.x - self.origin.x, to.y - self.origin.y);
        self.moved |= dx.hypot(dy) >= DRAG_THRESHOLD;
        if !self.moved {
            return;
        }
        // Each axis keeps its exact start until it has travelled past the threshold, so a
        // purely vertical drag never snaps an off-grid time, nor a horizontal one a value.
        let (dx, dy) = (
            if dx.abs() < DRAG_THRESHOLD { 0.0 } else { dx },
            if dy.abs() < DRAG_THRESHOLD { 0.0 } else { dy },
        );
        match self.drag {
            Drag::Nothing => {}
            Drag::Point { index, upright } => {
                let mut to = self.base[index].clone();
                let from = &self.base[index];
                to.time = if dx == 0.0 {
                    from.time
                } else {
                    let ticks = from.time.ticks() as f64 + lane.time.delta_ticks(dx);
                    lane.snap(ticks, keys)
                };
                if dy != 0.0 && !upright {
                    let [least, most] = lane.row.lane.room(from, lane.row.number);
                    let value = lane.quantise(lane.number(from) + lane.delta(dy, keys));
                    *to.number_mut(lane.row.number) = value.clamp(least, most);
                }
                let (points, at) = move_point(&self.base, index, to);
                self.now = points;
                self.grabbed = Some(at);
            }
            Drag::Segment { first, last } => {
                let mut delta = lane.delta(dy, keys);
                if lane.axis != Axis::Continuous {
                    delta = delta.round();
                }
                // All that moves goes together, so the shift stops where the first reaches the range, or on
                // one of a span's lines the other end.
                let room = |point: &Breakpoint, number| match lane.is_band() {
                    true => [lane.min, lane.max],
                    false => lane.row.lane.room(point, number),
                };
                for point in &self.base[first..=last] {
                    for number in lane.moves() {
                        let [least, most] = room(point, number);
                        let at = point.number(number);
                        delta = delta.min(most - at).max(least - at);
                    }
                }
                let mut points = self.base.clone();
                for point in &mut points[first..=last] {
                    for number in lane.moves() {
                        let [least, most] = room(point, number);
                        let to = (point.number(number) + delta).clamp(least, most);
                        *point.number_mut(number) = to;
                    }
                }
                self.now = points;
            }
            Drag::Bend { left, up } => {
                let mut points = self.base.clone();
                let curve = f64::from(points[left].curve) + f64::from(up * -dy / BEND_PIXELS);
                points[left].curve = curve.clamp(-1.0, 1.0) as f32;
                self.now = points;
            }
        }
    }

    /// A click in the wider segment band places the insert marker; dragging still offsets.
    pub(crate) fn marker_click(&self, at: Point) -> bool {
        !self.moved
            && self.origin.distance(at) < DRAG_THRESHOLD
            && matches!(self.drag, Drag::Segment { .. })
            && self.click == Click::Nothing
    }

    /// Where the pointer last was.
    pub(crate) fn pointer(&self) -> Point {
        self.pointer
    }

    /// Whether the press has become a drag that edits something; only then is there a preview.
    pub(crate) fn previewing(&self) -> bool {
        (self.moved || self.click == Click::AddOnLine) && self.drag != Drag::Nothing
    }

    /// The list a release would commit, while the gesture is a drag.
    pub(crate) fn preview(&self) -> Option<&[Breakpoint]> {
        self.previewing().then_some(self.now.as_slice())
    }

    /// The index in `preview` of the point being dragged.
    pub(crate) fn grabbed(&self) -> Option<usize> {
        self.previewing().then_some(self.grabbed).flatten()
    }

    /// What to read out beside the pointer: the dragged point's value, the curve being bent,
    /// or the line's value under a segment drag.
    pub(crate) fn readout(&self, lane: &Lane) -> Option<Readout> {
        if !self.previewing() {
            return None;
        }
        match self.drag {
            Drag::Point { upright, .. } => self.grabbed.map(|i| match upright {
                true => Readout::Time(self.now[i].time),
                false => Readout::Value(lane.number(&self.now[i])),
            }),
            Drag::Bend { left, .. } => Some(Readout::Curve(self.now[left].curve)),
            Drag::Segment { .. } => lane
                .row
                .reader(&self.now, lane.row.line_axis())
                .read(&self.now, lane.ticks_at(self.pointer.x))
                .map(|values| match lane.is_band() {
                    true => Readout::Ends([values[0], values[1]]),
                    false => Readout::Value(values[lane.row.number]),
                }),
            Drag::Nothing => None,
        }
    }

    /// The release at `at`: the final drag, then the click or drag decided. `None` commits
    /// nothing.
    pub(crate) fn release(mut self, lane: &Lane, at: Point, keys: Keys) -> Option<Commit> {
        self.drag(lane, at, keys);
        if self.moved {
            return (self.drag != Drag::Nothing
                && (self.now != self.base || self.click == Click::AddOnLine))
                .then_some(Commit {
                    select: self.grabbed,
                    points: self.now,
                });
        }
        match self.click {
            Click::Nothing => None,
            // The unchanged list: publishing it selects without an edit.
            Click::Select(index) => Some(Commit {
                points: self.base,
                select: Some(index),
            }),
            Click::Delete(index) => {
                let mut points = self.base;
                points.remove(index);
                Some(Commit {
                    points,
                    select: None,
                })
            }
            Click::AddOnLine => Some(Commit {
                points: self.now,
                select: self.grabbed,
            }),
        }
    }
}

impl Lane {
    pub(crate) fn on_line(&self, at: Point) -> bool {
        // A narrow stroke creates points; the wider hit band offsets a segment.
        self.line_at(self.ticks_at(at.x))
            .is_some_and(|v| (self.y(v) - at.y).abs() <= 1.5)
    }
}
/// `points` with `points[index]` replaced by `to`, at a time of its own, and the index it ends at.
///
/// Nothing clamps it by its neighbours (Live 12.1 check, 2026-10-21): each neighbour it
/// passes is gone from the result, landing on a neighbour's exact time makes a vertical step
/// with it (the dragged point on the side it came from, as it has not passed it), and where
/// two points already share the landing time the nearer one counts as passed, so no time ever
/// holds three. Typed positions go through the same function.
pub(crate) fn move_point(
    points: &[Breakpoint],
    index: usize,
    to: Breakpoint,
) -> (Vec<Breakpoint>, usize) {
    let (from, time) = (points[index].time, to.time);
    let passed = |p: &Breakpoint| {
        if time > from {
            p.time > from && p.time < time
        } else {
            p.time < from && p.time > time
        }
    };
    let mut kept: Vec<(usize, Breakpoint)> = points
        .iter()
        .cloned()
        .enumerate()
        .filter(|(i, p)| *i != index && !passed(p))
        .collect();
    if time != from {
        let landing: Vec<usize> = kept
            .iter()
            .filter(|(_, p)| p.time == time)
            .map(|(i, _)| *i)
            .collect();
        if landing.len() >= 2 {
            // Moving right meets the earlier of the pair first; moving left, the later.
            let nearer = if time > from {
                landing[0]
            } else {
                landing[landing.len() - 1]
            };
            kept.retain(|(i, _)| *i != nearer);
        }
    }
    let at = match time.cmp(&from) {
        // It has not passed a neighbour it lands on, so it stays on the side it came from:
        // moving right it goes before the points at that time, moving left after them.
        std::cmp::Ordering::Greater => kept.iter().filter(|(_, p)| p.time < time).count(),
        std::cmp::Ordering::Less => kept.iter().filter(|(_, p)| p.time <= time).count(),
        std::cmp::Ordering::Equal => index,
    };
    let mut result: Vec<Breakpoint> = kept.into_iter().map(|(_, p)| p).collect();
    result.insert(at, to);
    (result, at)
}

#[cfg(test)]
mod tests;
