//! What a point of an envelope lane holds, and how the lane reads between its points.
//!
//! A lane automates one control. Most controls hold one number, and so does each point. A joint
//! control (`JointControl`) with one lane of its own holds several: a pad's point holds a place, X
//! then Y. The lane's target is the first argument the control takes, and every number moves from
//! point to point by the point's one curve.
//!
//! A slider's number, a pad's two and a span's are their arguments' own values. A colour's four are not: they are
//! the colour, and its form (`ColourForm`) says what the arguments hold for it.
use super::lane_colour::{ALPHA, Mixed, Ready, mix, part_way};
use super::*;

/// The most numbers a point holds: a colour's hue, saturation, brightness and alpha.
pub const MAX_LANE_NUMBERS: usize = 4;

/// One number of a lane's points.
#[derive(Clone, Debug, PartialEq)]
pub struct LaneNumber {
    pub spec: ParameterSpec,
    pub axis: Axis,
}

impl LaneNumber {
    /// This number read as it lies on the line, before any rounding to whole steps.
    pub fn unrounded(&self) -> Self {
        Self {
            axis: match self.axis {
                Axis::Stepped => Axis::Continuous,
                axis => axis,
            },
            ..self.clone()
        }
    }
}

/// What each point of a lane holds.
#[derive(Clone, Debug, PartialEq)]
pub struct LaneNumbers {
    /// The joint control the lane belongs to; None for an argument's own lane.
    pub kind: Option<JointKind>,
    /// The numbers in a point's order.
    pub numbers: Vec<LaneNumber>,
    /// The arguments the lane drives, in the parameter's order.
    pub arguments: Vec<ArgumentRef>,
    /// What the arguments hold for a colour's numbers; None where each number is an argument's own
    /// value.
    pub colour: Option<ColourForm>,
}

impl JointKind {
    /// The numbers a point of its lane holds, over arguments that hold `arguments`, and how they
    /// become those where they aren't those.
    fn numbers(self, arguments: Vec<LaneNumber>) -> (Vec<LaneNumber>, Option<ColourForm>) {
        match self {
            Self::Xy | Self::Span => (arguments, None),
            Self::Colour(ColourControl { model, alpha, .. }) => {
                let number = |name: &'static str, max, default| LaneNumber {
                    spec: ParameterSpec {
                        name: name.into(),
                        min: 0.0,
                        max,
                        default,
                        kind: ParameterKind::Continuous,
                        unit: Unit::None,
                    },
                    axis: Axis::Continuous,
                };
                let numbers = vec![
                    number("Hue", 360.0, 0.0),
                    number("Saturation", 1.0, 0.0),
                    number("Brightness", 1.0, 0.0),
                    number("Alpha", 1.0, 1.0),
                ];
                (
                    numbers,
                    Some(ColourForm {
                        model,
                        arguments,
                        alpha,
                    }),
                )
            }
        }
    }
}

impl LaneNumbers {
    /// What a lane of `kind` holds that drives `arguments`, each with what it holds itself.
    pub fn new(
        kind: Option<JointKind>,
        arguments: impl IntoIterator<Item = (ArgumentRef, LaneNumber)>,
    ) -> Self {
        let (arguments, held) = arguments.into_iter().unzip();
        let (numbers, colour) = match kind {
            Some(kind) => kind.numbers(held),
            None => (held, None),
        };
        Self {
            kind,
            numbers,
            arguments,
            colour,
        }
    }

    /// What the one lane of the control on `target`'s argument of `parameter` holds; None where
    /// that argument has no such control.
    pub fn whole(parameter: &ParameterDef, target: &ArgumentRef) -> Option<Self> {
        let fields = &parameter.fields;
        let first = fields.iter().position(|f| f.key == target.field)?;
        let joint = fields[first].joint.as_ref()?;
        if joint.lane != JointLane::One {
            return None;
        }
        let taken = fields.get(joint.positions(first))?.iter().map(|field| {
            let argument = ArgumentRef {
                field: field.key.clone(),
                ..target.clone()
            };
            let held = LaneNumber {
                spec: field.spec(),
                axis: field.axis(),
            };
            (argument, held)
        });
        Some(Self::new(Some(joint.kind), taken))
    }

    /// Whether a point here holds what one of `other`'s does.
    pub fn holds_as(&self, other: &Self) -> bool {
        match (self.kind, other.kind) {
            (Some(kind), Some(other)) => kind.holds_as(other),
            (None, None) => true,
            _ => false,
        }
    }

    /// What each argument itself holds, in order.
    pub fn held(&self) -> &[LaneNumber] {
        match &self.colour {
            Some(form) => &form.arguments,
            None => &self.numbers,
        }
    }

    /// The numbers of a point whose arguments hold `values`. What a colour's arguments can't say, a
    /// black's hue, is taken from `last`.
    pub fn numbers_of(&self, values: &[f64], last: Option<PickedColour>) -> Vec<f64> {
        match &self.colour {
            Some(form) => form.colour(values, last).numbers().into(),
            None => values.to_vec(),
        }
    }

    /// The value each argument holds at a point of `numbers`: `numbers_of` the other way round.
    pub fn values_of(&self, numbers: &[f64]) -> Vec<f64> {
        match &self.colour {
            Some(form) => {
                let mut four = [0.0, 0.0, 0.0, 1.0];
                four.iter_mut()
                    .zip(numbers)
                    .for_each(|(four, n)| *four = *n);
                form.sent(colour_of(four))[..self.arguments.len()].into()
            }
            None => numbers.to_vec(),
        }
    }

    /// The least and the most that `number` of `point` may be with the point's others as they are: its
    /// range, and where the control keeps its numbers in order as far as the other end.
    pub fn room(&self, point: &Breakpoint, number: usize) -> [f64; 2] {
        let spec = &self.numbers[number].spec;
        if !self.kind.is_some_and(JointKind::keeps_order) {
            return [spec.min, spec.max];
        }
        match number {
            0 => [spec.min, point.number(1).max(spec.min)],
            _ => [point.number(0).min(spec.max), spec.max],
        }
    }

    /// A reader of `points`, each number and argument on its own axis.
    pub fn reader(&self, points: &[Breakpoint]) -> LaneReader {
        LaneReader::sending(self.numbers.clone(), self.colour.clone(), points)
    }

    /// The same as the lines lie, before any rounding to whole steps.
    pub fn line_reader(&self, points: &[Breakpoint]) -> LaneReader {
        let numbers = self.numbers.iter().map(LaneNumber::unrounded).collect();
        LaneReader::sending(
            numbers,
            self.colour.as_ref().map(ColourForm::unrounded),
            points,
        )
    }

    /// This lane as two of its values can be measured against each other. One argument that holds a whole
    /// colour holds a packed number, and how far apart two of those lie says little of the colours: there
    /// each channel is a value of its own.
    pub(super) fn measured(&self) -> Self {
        let mut lane = self.clone();
        if let Some(form) = lane.colour.as_mut().filter(|form| form.is_one()) {
            *form = form.by_channel();
        }
        lane
    }

    /// Whether `points` hold what this lane's do: how many numbers, each within its range and on
    /// its steps, in order where the control keeps one, and a way through that it offers. Between two
    /// points in order the lane is in order too, since one curve paces both numbers.
    pub fn check(&self, points: &[Breakpoint]) -> ModelResult {
        let ways = self.kind.map_or(&[Way::Plain][..], JointKind::ways);
        for point in points {
            require(
                point.numbers().len() == self.numbers.len(),
                &format!(
                    "each point of this lane holds {}",
                    match self.numbers.len() {
                        1 => "one number".into(),
                        count => format!("{count} numbers"),
                    }
                ),
            )?;
            require(
                ways.contains(&point.way),
                match point.way {
                    Way::Smooth => "a point of this lane can't be smooth",
                    _ => "a point of this lane has no such fade",
                },
            )?;
            for (value, number) in point.numbers().zip(&self.numbers) {
                require(
                    number.spec.check(value).map_err(ModelError)? == value,
                    "envelope values must fit the argument's steps",
                )?;
            }
            if let Some(kind) = self.kind.filter(|kind| kind.keeps_order()) {
                let ends = [point.number(0), point.number(1)];
                kind.check_order(&ends, || {
                    let keys: Vec<_> = self.arguments.iter().map(|a| a.field.0.as_str()).collect();
                    let beat = point.time.ticks() as f64 / TICKS_PER_BEAT as f64;
                    let parameter = self.arguments.first().map_or("", |a| &a.parameter.0);
                    format!(
                        "{parameter} ({}), its lane's point at beat {beat}",
                        keys.join(" ")
                    )
                })?;
            }
        }
        Ok(())
    }
}

impl Track {
    /// The argument whose lane drives `argument`: the first of a control that has one lane for all
    /// it takes, else the argument itself.
    pub fn lane_target(&self, definitions: &Definitions, argument: &ArgumentRef) -> ArgumentRef {
        let first = || {
            let (_, parameter) = self.argument_parameter(definitions, argument)?;
            let fields = &parameter.fields;
            let position = fields.iter().position(|f| f.key == argument.field)?;
            let (first, joint) = JointControl::taking(fields, position)?;
            (joint.lane == JointLane::One).then(|| fields[first].key.clone())
        };
        ArgumentRef {
            field: first().unwrap_or_else(|| argument.field.clone()),
            ..argument.clone()
        }
    }

    /// What the lane on `target` goes by: its argument's name, but the one lane of a control that
    /// takes several goes by the parameter's, with the arguments' own where it doesn't take them
    /// all. None where the argument isn't on this track.
    pub fn lane_name(&self, definitions: &Definitions, target: &ArgumentRef) -> Option<String> {
        let info = self.argument_info(definitions, target)?;
        let whole = self.lane_numbers(definitions, target).ok();
        let Some(lane) = whole.filter(|lane| lane.kind.is_some()) else {
            return Some(info.name());
        };
        let fields = info.parameter.fields.iter();
        let fields = fields.filter(|field| field.variable.is_none());
        let (taken, rest): (Vec<_>, Vec<_>) =
            fields.partition(|field| lane.arguments.iter().any(|a| a.field == *field.key));
        let mut name = info.parameter.name.to_string();
        for field in taken.iter().filter(|_| !rest.is_empty()) {
            name.push(' ');
            name.push_str(&field.name);
        }
        Some(name)
    }

    /// What a lane on `target` holds. An error where no lane can stand there: the argument isn't
    /// on this track or has no control of its own, or a joint control with one lane takes it and
    /// that lane is on its first argument.
    pub fn lane_numbers(
        &self,
        definitions: &Definitions,
        target: &ArgumentRef,
    ) -> Result<LaneNumbers, ModelError> {
        let missing =
            || ModelError("an envelope targets an argument that isn't on its track".into());
        let Some((_, parameter)) = self.argument_parameter(definitions, target) else {
            // Not a Surface's own entry: Device On, a path's variable or a generator's parameter,
            // none of which a joint control takes.
            let info = self
                .argument_info(definitions, target)
                .ok_or_else(missing)?;
            require(
                self.takes_lane(target),
                "an LFO's rate in Hz takes no envelope",
            )?;
            let field = info.field();
            let held = LaneNumber {
                spec: field.spec.clone().into_owned(),
                axis: field.axis,
            };
            return Ok(LaneNumbers::new(None, [(target.clone(), held)]));
        };
        // Read from the definition, not through `argument_info`: that describes the whole
        // parameter for one argument, and playback asks this of every lane at each sync.
        let fields = &parameter.fields;
        let position = fields
            .iter()
            .position(|f| f.key == target.field)
            .ok_or_else(missing)?;
        let whole = JointControl::taking(fields, position)
            .filter(|(_, joint)| joint.lane == JointLane::One);
        if let Some((first, joint)) = whole {
            require(
                position == first,
                &format!(
                    "{} takes that argument; its one lane is on its first",
                    joint.kind.name()
                ),
            )?;
        }
        let taken = whole.map_or(position..position + 1, |(first, joint)| {
            joint.positions(first)
        });
        let argument = |position: usize| {
            let field = fields.get(position).filter(|f| f.variable.is_none())?;
            let argument = ArgumentRef {
                field: field.key.clone(),
                ..target.clone()
            };
            let held = LaneNumber {
                spec: parameter.field_spec(position)?,
                axis: field.axis(),
            };
            Some((argument, held))
        };
        let arguments: Option<Vec<_>> = taken.map(argument).collect();
        let kind = whole.map(|(_, joint)| joint.kind);
        Ok(LaneNumbers::new(kind, arguments.ok_or_else(missing)?))
    }
}

/// A lane ready to be read at any time: what `Smooth` points need worked out once, so that a read
/// costs one search and one power however many numbers a point holds. It belongs to the points it
/// was made from, and every read takes them again.
#[derive(Clone, Debug, PartialEq)]
pub struct LaneReader {
    numbers: Vec<LaneNumber>,
    /// The direction the path takes through each point that bends it; empty where none does.
    tangents: Vec<Option<[f64; MAX_LANE_NUMBERS]>>,
    /// A colour's form, with each point ready to blend.
    colour: Option<(ColourForm, Vec<Ready>)>,
}

impl LaneReader {
    /// A reader of a lane whose numbers are its arguments' own values.
    pub fn new(numbers: Vec<LaneNumber>, points: &[Breakpoint]) -> Self {
        Self::sending(numbers, None, points)
    }

    fn sending(
        numbers: Vec<LaneNumber>,
        colour: Option<ColourForm>,
        points: &[Breakpoint],
    ) -> Self {
        Self {
            tangents: tangents(numbers.len(), points),
            numbers,
            colour: colour.map(|form| {
                let alpha = form.sends_alpha();
                let ready = |point| Ready::new(point_colour(point), alpha);
                let points = points.iter().map(ready).collect();
                (form, points)
            }),
        }
    }

    /// What each argument the lane drives holds itself, in order.
    pub fn held(&self) -> &[LaneNumber] {
        match &self.colour {
            Some((form, _)) => &form.arguments,
            None => &self.numbers,
        }
    }

    /// The value each argument holds at a point of the lane, first to last.
    pub fn sent_at(&self, point: &Breakpoint) -> [f64; MAX_LANE_NUMBERS] {
        if let Some((form, _)) = &self.colour {
            return form.sent(point_colour(point));
        }
        let mut values = [0.0; MAX_LANE_NUMBERS];
        for (value, number) in values.iter_mut().zip(point.numbers()) {
            *value = number;
        }
        values
    }

    /// The value each argument holds at `ticks`, first to last; None with no points. For a colour this
    /// is where the blend becomes what is sent: a lane's strip, its control and the face paint the
    /// same. Allocates nothing.
    pub fn sent(&self, points: &[Breakpoint], ticks: f64) -> Option<[f64; MAX_LANE_NUMBERS]> {
        match &self.colour {
            Some((form, _)) => Some(form.sent_mixed(self.mixed(points, ticks)?)),
            None => self.read(points, ticks),
        }
    }

    /// What a colour's arguments would hold at `ticks` with none of the points between `from` and `to`;
    /// None on a lane of another kind.
    pub(super) fn sent_between(
        &self,
        points: &[Breakpoint],
        (from, to): (usize, usize),
        ticks: f64,
    ) -> Option<[f64; MAX_LANE_NUMBERS]> {
        let (form, ready) = self.colour.as_ref()?;
        let [left, right] = [from, to].map(|i| (&points[i], &ready[i]));
        let pace = left.0.pace(right.0, ticks);
        Some(form.sent_mixed(mix(left, right, pace)))
    }

    pub(super) fn is_colour(&self) -> bool {
        self.colour.is_some()
    }

    /// The colour at `ticks`; None with no points or on a lane of another kind.
    pub fn colour(&self, points: &[Breakpoint], ticks: f64) -> Option<PickedColour> {
        Some(self.mixed(points, ticks)?.colour())
    }

    fn mixed(&self, points: &[Breakpoint], ticks: f64) -> Option<Mixed> {
        let (_, ready) = self.colour.as_ref()?;
        let first = points.first()?;
        let right = points.partition_point(|p| p.time.ticks() as f64 <= ticks);
        let Some(left) = right.checked_sub(1) else {
            return Some(Mixed::Wheel(point_colour(first)));
        };
        let from = &points[left];
        // At its own time a point's colour is as stored, and so past the last one.
        let moving = points
            .get(right)
            .filter(|_| ticks > from.time.ticks() as f64);
        Some(match moving {
            Some(to) => mix(
                (from, &ready[left]),
                (to, &ready[right]),
                from.pace(to, ticks),
            ),
            None => Mixed::Wheel(point_colour(from)),
        })
    }

    pub fn numbers(&self) -> &[LaneNumber] {
        &self.numbers
    }

    fn tangent(&self, point: usize) -> Option<&[f64; MAX_LANE_NUMBERS]> {
        self.tangents.get(point)?.as_ref()
    }

    /// Each number at `ticks`, in the points' order, each by its own axis; None with no points.
    /// Before the first point and after the last the lane holds. A smooth path can swing past an
    /// argument's range and is held to it. Allocates nothing.
    pub fn read(&self, points: &[Breakpoint], ticks: f64) -> Option<[f64; MAX_LANE_NUMBERS]> {
        if self.colour.is_some() {
            return Some(self.colour(points, ticks)?.numbers());
        }
        let first = points.first()?;
        let right = points.partition_point(|p| p.time.ticks() as f64 <= ticks);
        let mut values = [0.0; MAX_LANE_NUMBERS];
        let left = right.saturating_sub(1);
        let from = if right == 0 { first } else { &points[left] };
        let next = points.get(right).filter(|_| right > 0);
        let pace = next.map_or(0.0, |next| from.pace(next, ticks));
        let ends = [self.tangent(left), self.tangent(right)];
        for (i, (value, number)) in values.iter_mut().zip(&self.numbers).enumerate() {
            let a = from.number(i);
            *value = match next {
                Some(next) if number.axis != Axis::Discrete => {
                    let chord = next.number(i) - a;
                    if ends == [None, None] {
                        a + chord * pace
                    } else {
                        let [out, into] = ends.map(|end| end.map_or(chord, |t| t[i]));
                        let curved = a + bend(chord, out, into, pace);
                        curved.clamp(number.spec.min, number.spec.max)
                    }
                }
                _ => a,
            };
            if number.axis == Axis::Stepped {
                *value = value.round();
            }
        }
        Some(values)
    }

    /// Whether the path between the points `left` and `left + 1` is shaped by its neighbours.
    pub(super) fn bends(&self, left: usize) -> bool {
        self.tangent(left).is_some() || self.tangent(left + 1).is_some()
    }

    /// Whether the value of the argument at `argument` moves between the points `left` and `left + 1`.
    /// A smooth path can leave a value and come back to it, and a colour can go round the wheel, so equal
    /// ends aren't enough.
    pub fn moves(&self, points: &[Breakpoint], left: usize, argument: usize) -> bool {
        let (a, b) = (&points[left], &points[left + 1]);
        if a.time == b.time {
            return self.differs(a, b, argument);
        }
        if let Some((form, _)) = &self.colour {
            return if form.is_line(a, b) || (argument == ALPHA && !form.is_one()) {
                self.differs(a, b, argument)
            } else {
                // A blend may leave a value that both ends hold.
                true
            };
        }
        let swings = |point| self.tangent(point).is_some_and(|t| t[argument] != 0.0);
        a.number(argument) != b.number(argument) || swings(left) || swings(left + 1)
    }

    /// Whether the argument at `argument` holds different values at two points.
    pub fn differs(&self, a: &Breakpoint, b: &Breakpoint, argument: usize) -> bool {
        self.apart(
            self.sent_at(a)[argument],
            self.sent_at(b)[argument],
            argument,
        )
    }

    /// Whether two values that `sent` gives for the argument at `argument` are different ones.
    pub fn apart(&self, a: f64, b: f64, argument: usize) -> bool {
        match &self.colour {
            None => a != b,
            Some((form, _)) => {
                if form.is_one() {
                    return a != b;
                }
                // Two colours can share a channel but for how each was worked out.
                let spec = &form.arguments[argument].spec;
                (a - b).abs() > (spec.max - spec.min) * 1e-9
            }
        }
    }

    /// The way on from a cut at `since` in the stretch that starts at the point `left`, as far as
    /// `until`.
    pub(super) fn way_between(
        &self,
        points: &[Breakpoint],
        left: usize,
        since: BeatTime,
        until: BeatTime,
    ) -> Way {
        let (from, to) = (&points[left], &points[left + 1]);
        if self.colour.is_none() || from.time == to.time {
            return from.way;
        }
        let pace = |time: BeatTime| from.pace(to, time.ticks() as f64);
        part_way(from, to, pace(since), pace(until))
    }

    /// `new` is `old`, the points this reads, after an edit. A stretch that a point was put in keeps
    /// going the way it went as far as that: half of a way round the long side of the wheel isn't the
    /// long side itself.
    pub fn keep_ways(&self, old: &[Breakpoint], new: &mut [Breakpoint]) {
        if self.colour.is_none() || old.iter().all(|point| point.way != Way::WheelLong) {
            return;
        }
        for i in 1..new.len() {
            let until = new[i].time;
            let from = &new[i - 1];
            // The last of two at one time is the one a stretch leaves.
            let Some(left) = old
                .partition_point(|point| point.time <= from.time)
                .checked_sub(1)
            else {
                continue;
            };
            let Some(next) = old.get(left + 1) else {
                continue;
            };
            if old[left] != *from || from.time >= until || until >= next.time {
                continue;
            }
            // Not one whose end only moved: put in between, or cut off on the way there.
            let stands = || new[i..].iter().any(|point| point == next);
            let on_the_way = || {
                self.colour(old, until.ticks() as f64)
                    .is_some_and(|colour| colour == point_colour(&new[i]))
            };
            if stands() || on_the_way() {
                new[i - 1].way = self.way_between(old, left, from.time, until);
            }
        }
    }
}

/// The cubic from 0 to `chord` that leaves by `out` and arrives by `into`, at `f` of the way.
/// With both equal to the chord it is the straight line.
fn bend(chord: f64, out: f64, into: f64, f: f64) -> f64 {
    let (f2, f3) = (f * f, f * f * f);
    (f3 - 2.0 * f2 + f) * out + (3.0 * f2 - 2.0 * f3) * chord + (f3 - f2) * into
}

/// The direction through each smooth point: half the way from the point before it to the one
/// after. A jump cuts the path into runs, and a run that ends where it began closes on itself, so
/// a circle has no corner where it meets. A smooth point is a corner all the same at the end of an
/// open run, and beside a point at the same place, so that a hold never moves.
fn tangents(numbers: usize, points: &[Breakpoint]) -> Vec<Option<[f64; MAX_LANE_NUMBERS]>> {
    if points.iter().all(|point| point.way != Way::Smooth) {
        return Vec::new();
    }
    let same = |a: &Breakpoint, b: &Breakpoint| a.value == b.value && a.rest == b.rest;
    let mut found = Vec::with_capacity(points.len());
    for run in points.chunk_by(|a, b| a.time != b.time) {
        let last = run.len() - 1;
        let closed = run.len() > 3 && same(&run[0], &run[last]);
        for (i, point) in run.iter().enumerate() {
            let before = match i {
                0 => closed.then(|| &run[last - 1]),
                _ => Some(&run[i - 1]),
            };
            let after = match i {
                _ if i < last => Some(&run[i + 1]),
                _ => closed.then(|| &run[1]),
            };
            found.push(match (before, after) {
                (Some(before), Some(after))
                    if point.way == Way::Smooth && !same(before, point) && !same(after, point) =>
                {
                    let mut tangent = [0.0; MAX_LANE_NUMBERS];
                    for (n, t) in tangent.iter_mut().enumerate().take(numbers) {
                        *t = (after.number(n) - before.number(n)) / 2.0;
                    }
                    Some(tangent)
                }
                _ => None,
            });
        }
    }
    found
}

#[cfg(test)]
mod tests;
