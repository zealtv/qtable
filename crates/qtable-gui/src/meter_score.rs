//! What Score reads from the engine: for each strip, its addresses, what each carries
//! (`meter_kinds`), and the sends of the last 2 s as places on a scale, so the box can draw them
//! (`control::meter_score`).
//!
//! **Scales.** A number stands in the range its Surface declares, and a point's x and y in their
//! Particles device's bounds, which never move. One nothing declares stands on one fixed scale (`bent`): 0 to 1 takes the first quarter, and each power of ten
//! after that 15 % more, up to 100,000 at the top. Neither rescales, so one huge value can't flatten
//! the rest. A number outside its declared range is a stray, and has a mark of its own.
//!
//! **What it remembers.** The engine holds just the last 2 s, so a little is kept here from one tick
//! to the next: sends that have only now left the window, so that what they hold runs off the edge
//! and doesn't vanish at it; the state a switch had before that, and where a pad was left; and the
//! place each number was drawn at, so that one hovering between two thicknesses keeps the one it has
//! until it has clearly left it (`steady`).
//!
//! **A flood** is told by its rate: an address that sends more than the feed keeps marks for can't be
//! drawn message by message, so it is grain, whatever it carries (`meter_rows::Flood`).
//!
//! A strip that is quiet keeps its places and its line. Nothing moves in it, so the tick may slow
//! (`animating`).
//!
//! GUI session state; nothing here is saved.
use crate::control::meter_score::{
    COLOUR_GAP, Form, Lane, Look, Points, Score, Send, Tone, WINDOW, Word, plan_at_100,
    steps_at_100,
};
use crate::meter_kinds::{Kind, Kinds, Range, Ranges};
use crate::meter_rows::{Row, colour};
use qtable_engine::meter::{Arg, Band, Mark, Meters, Numbers, StripMeter};
use qtable_engine::model::{Project, TrackId};
use std::collections::HashMap;
use std::time::Instant;

/// How long a send is kept: through the window, and then for as long as it may hold on to the next.
const KEEP: f64 = WINDOW + COLOUR_GAP;

#[derive(Clone, Debug, Default)]
struct Strip {
    rows: Vec<Row>,
    score: Score,
}

/// Every strip's Score, read once per tick from the snapshot's meters.
#[derive(Debug, Default)]
pub(crate) struct Scores {
    strips: HashMap<TrackId, Strip>,
    /// Where the clock of `Send::at` starts.
    epoch: Option<Instant>,
}

/// Seconds from `epoch` to `at`, less than 0 before it.
fn seconds(epoch: Instant, at: Instant) -> f64 {
    match at.checked_duration_since(epoch) {
        Some(after) => after.as_secs_f64(),
        None => -epoch.duration_since(at).as_secs_f64(),
    }
}

impl Scores {
    /// Read the snapshot's marks at `now`. `revision` is `project`'s.
    pub(crate) fn update(
        &mut self,
        project: &Project,
        revision: u64,
        meters: &Meters,
        now: Instant,
    ) {
        let epoch = *self.epoch.get_or_insert(now);
        let mut previous = std::mem::take(&mut self.strips);
        let kinds = Kinds::new(project);
        for meter in &meters.strips {
            if meter.bands.is_empty() && meter.other.is_none() {
                continue;
            }
            let old = previous.remove(&meter.strip).unwrap_or_default();
            let kind = |band: &Band| kinds.of(meter.strip, band);
            let strip = read(meter, &old, revision, &kind, [epoch, now]);
            self.strips.insert(meter.strip, strip);
        }
    }

    /// A new project, or a new engine: whatever was drawn so far is history.
    pub(crate) fn reset(&mut self) {
        self.strips.clear();
        self.epoch = None;
    }

    /// What to draw for a strip; one that has sent nothing has only its line.
    pub(crate) fn score(&self, strip: TrackId) -> Score {
        self.strips
            .get(&strip)
            .map_or_else(Score::default, |strip| strip.score.clone())
    }

    /// Whether anything is in the window: the tick runs at its fast rate until the last send has
    /// gone, and a set that is still costs nothing.
    pub(crate) fn animating(&self) -> bool {
        let mut lanes = self.strips.values().flat_map(|s| s.score.lanes.iter());
        lanes.any(|lane| !lane.sends.is_empty())
    }

    /// Replace a strip's Score, for a capture that holds a picture.
    #[cfg(any(test, feature = "dev-hooks"))]
    pub(crate) fn hold(&mut self, strip: TrackId, score: Score) {
        let rows = Vec::new();
        self.strips.insert(strip, Strip { rows, score });
    }
}

/// One strip's Score as of `now`, from its meter and what was drawn before.
fn read(
    meter: &StripMeter,
    old: &Strip,
    revision: u64,
    kind_of: &dyn Fn(&Band) -> Kind,
    [epoch, now]: [Instant; 2],
) -> Strip {
    let listed = meter.bands.iter().map(|band| (band, false));
    let listed = listed.chain(meter.other.iter().map(|band| (band, true)));
    let lanes = meter.bands.len() + usize::from(meter.other.is_some());
    let mut marks: Vec<Vec<&Mark>> = vec![Vec::new(); lanes];
    for mark in &meter.marks {
        // Every mark names a row; one past the end falls on the last, "other" if there is one.
        marks[mark.row.min(lanes - 1)].push(mark);
    }
    // Each address with its lane as it was drawn last, while it still carries the same.
    let (rows, before): (Vec<Row>, Vec<Option<&Lane>>) = listed
        .map(|(band, other)| {
            let at = old.rows.iter().position(|row| row.follows(band, other));
            let was = at.map(|at| &old.rows[at]);
            let row = Row::read(band, other, was, revision, kind_of, now);
            let lane = at
                .filter(|at| row.draws_as(&old.rows[*at]))
                .map(|at| &old.score.lanes[at]);
            (row, lane)
        })
        .unzip();
    let forms: Vec<Form> = rows
        .iter()
        .zip(&marks)
        .map(|(row, marks)| row.form(marks.iter().any(|m| !m.numbers.as_slice().is_empty())))
        .collect();
    let plan = plan_at_100(&forms);
    let now = seconds(epoch, now);
    // What the engine still holds starts here; anything drawn before that has left its window.
    let starts = meter.marks.first().map_or(now, |m| seconds(epoch, m.at));
    let lanes = rows
        .iter()
        .zip(before)
        .zip(&marks)
        .enumerate()
        .map(|(n, ((row, before), marks))| {
            let steps = steps_at_100(&plan, &forms, n);
            let mut lane = Lane {
                form: forms[n],
                sends: Vec::with_capacity(marks.len() + 16),
                before: before.and_then(|lane| lane.before),
            };
            let mut drawn = before.map_or(&[][..], |lane| &lane.sends[..]);
            while let [send, rest @ ..] = drawn
                && send.at < starts
            {
                if now - send.at <= KEEP {
                    lane.sends.push(*send);
                } else if let Look::Switch(_) | Look::Pad(_) = send.look {
                    lane.before = Some(send.look);
                }
                drawn = rest;
            }
            for mark in marks {
                let at = seconds(epoch, mark.at);
                while drawn.first().is_some_and(|send| send.at < at) {
                    drawn = &drawn[1..];
                }
                if let [send, rest @ ..] = drawn
                    && send.at == at
                {
                    lane.sends.push(*send);
                    drawn = rest;
                } else if let Some(look) = look(row, &mark.numbers) {
                    let look = steady(look, lane.sends.last(), steps);
                    lane.sends.push(Send { at, look });
                }
            }
            if lane.sends.is_empty() && matches!(lane.form, Form::Switch | Form::Pad) {
                // Nothing in sight says; what it last sent does.
                lane.before = look(row, &row.latest());
            }
            lane
        })
        .collect();
    let words = rows.iter().zip(&meter.bands);
    let words = words.filter(|(row, _)| row.kind == Some(Kind::Word));
    let newest = words
        .map(|(_, band)| band)
        .max_by_key(|band| band.last_send);
    let word = newest.and_then(|band| {
        let text = band.last_args.shown().iter().find_map(|arg| match arg {
            Arg::Text(text) => Some(*text),
            _ => None,
        })?;
        let at = seconds(epoch, band.last_send);
        Some(Word { at, text })
    });
    Strip {
        rows,
        score: Score { now, lanes, word },
    }
}

// ---- scales ----

/// Where a number nothing declares stands: the first quarter for 0 to 1, then 15 % more for each power
/// of ten. A negative number stands by its size.
fn bent(value: f32) -> f32 {
    let size = value.abs();
    let at = if size <= 1.0 {
        size * 0.25
    } else {
        0.25 + 0.15 * size.log10()
    };
    at.clamp(0.0, 1.0)
}

/// How many digits a number has before its point: none under 1.
fn digits(value: f32) -> u8 {
    let size = value.abs();
    if size < 1.0 {
        0
    } else {
        size.log10().floor() as u8 + 1
    }
}

/// Where `value` stands in `range`, from 0 to 1; None outside it, but for a rounding.
fn within(value: f32, range: Range) -> Option<f32> {
    let at = (value - range.low) / (range.high - range.low);
    (-1e-4..=1.0 + 1e-4)
        .contains(&at)
        .then(|| at.clamp(0.0, 1.0))
}

/// A number's place on the scale it has; None for one that isn't a number.
fn place(value: f32, range: Option<Range>) -> Option<Look> {
    if !value.is_finite() {
        // An endless one is still outside any range it was given.
        return (range.is_some() && !value.is_nan()).then_some(Look::Stray { digits: u8::MAX });
    }
    Some(match range {
        Some(range) => match within(value, range) {
            Some(at) => Look::Number {
                at,
                tone: Tone::Declared,
            },
            None => Look::Stray {
                digits: digits(value),
            },
        },
        None => Look::Number {
            at: bent(value),
            tone: tone(value, None),
        },
    })
}

/// Several numbers have no strays among them: one outside its range stands at the end it passed.
pub(crate) fn dot(value: f32, range: Option<Range>) -> f32 {
    match range {
        _ if value.is_nan() => 0.0,
        Some(range) => ((value - range.low) / (range.high - range.low)).clamp(0.0, 1.0),
        None => bent(value),
    }
}

/// Whose number `value` is.
fn tone(value: f32, range: Option<Range>) -> Tone {
    match range {
        Some(_) => Tone::Declared,
        None if value < 0.0 => Tone::Negative,
        None => Tone::Bare,
    }
}

/// Each of `numbers` in its own range.
fn points(numbers: &[f32], ranges: &Ranges) -> Points {
    let mut points = Points::default();
    for ((slot, value), range) in points.at.iter_mut().zip(numbers).zip(ranges) {
        *slot = (dot(*value, *range), tone(*value, *range));
        points.count += 1;
    }
    points
}

/// A flood's numbers. Where some have a range the others are left out: a particle's number beside its
/// place says nothing.
fn grain(numbers: &[f32], ranges: &Ranges) -> Points {
    let all = points(numbers, ranges);
    let mut declared = Points::default();
    for point in all.as_slice().iter().filter(|p| p.1 == Tone::Declared) {
        declared.at[usize::from(declared.count)] = *point;
        declared.count += 1;
    }
    if declared.count > 0 { declared } else { all }
}

/// The ranges of the numbers of a message that carries `kind`.
fn ranges_of(kind: Kind) -> Ranges {
    let mut ranges = Ranges::default();
    let mut declare = |at: usize, own: &[Option<Range>]| {
        for (slot, range) in ranges.iter_mut().skip(at).zip(own) {
            *slot = *range;
        }
    };
    match kind {
        Kind::Hit { ranges } | Kind::Numbers { ranges, .. } => return ranges,
        Kind::Number { at, range } => declare(at, &[range]),
        Kind::Span { at, range } => declare(at, &[Some(range); 2]),
        Kind::Pad { at, ranges } => declare(at, &ranges.map(Some)),
        Kind::Colour { at, ranges, .. } => declare(at, &ranges.map(Some)),
        Kind::Switch { .. } | Kind::Word => {}
    }
    ranges
}

/// What one message of an address draws. None where it hasn't the numbers for what the address
/// carries.
fn look(row: &Row, numbers: &Numbers) -> Option<Look> {
    let numbers = numbers.as_slice();
    let pair = |at: usize| <[f32; 2]>::try_from(numbers.get(at..at + 2)?).ok();
    let Some(kind) = row.kind else {
        // "Other" sums unlike things, so only where its first number stands on the fixed scale.
        let first = &numbers[..numbers.len().min(1)];
        return Some(Look::Points(points(first, &Ranges::default())));
    };
    Some(match kind {
        Kind::Colour { at, model, ranges } => {
            Look::Colour(colour(numbers.get(at..at + 3)?, model, ranges)?)
        }
        Kind::Switch { at } => Look::Switch(*numbers.get(at)? != 0.0),
        Kind::Word => Look::Said,
        _ if row.flood.on => Look::Points(grain(numbers, &ranges_of(kind))),
        Kind::Number { at, range } => place(*numbers.get(at)?, range)?,
        Kind::Span { at, range } => Look::Span(pair(at)?.map(|end| dot(end, Some(range)))),
        Kind::Pad { at, ranges } => {
            let [x, y] = pair(at)?;
            Look::Pad([dot(x, Some(ranges[0])), dot(y, Some(ranges[1]))])
        }
        Kind::Numbers { ranges, .. } | Kind::Hit { ranges } => {
            Look::Points(points(numbers, &ranges))
        }
    })
}

/// How far from the middle of the cell it was drawn in a value may go and still be drawn there, in
/// cells. Half would be no hold at all; more than this and a lane of three cells hides real movement.
const HOLD: f32 = 0.75;

/// `look`, or the place what came before it was drawn at, while it hasn't clearly left the cell that
/// is in, of the `steps` its lane has. Its scale's ends are always reached.
fn steady(look: Look, before: Option<&Send>, steps: Option<i32>) -> Look {
    let (Some(steps), Some(before)) = (steps, before.map(|send| send.look)) else {
        return look;
    };
    let hold = |at: f32, held: f32| {
        let steps = steps.max(1) as f32;
        let cell = (held * steps).round();
        if at > 0.0 && at < 1.0 && (at * steps - cell).abs() < HOLD {
            held
        } else {
            at
        }
    };
    match (look, before) {
        (
            Look::Number { at, tone },
            Look::Number {
                at: held,
                tone: was,
            },
        ) if tone == was => Look::Number {
            at: hold(at, held),
            tone,
        },
        (Look::Span([a, b]), Look::Span([held_a, held_b])) => {
            Look::Span([hold(a, held_a), hold(b, held_b)])
        }
        (Look::Pad([a, b]), Look::Pad([held_a, held_b])) => {
            Look::Pad([hold(a, held_a), hold(b, held_b)])
        }
        _ => look,
    }
}

#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) mod capture;
#[cfg(test)]
mod live;
#[cfg(test)]
mod tests;
