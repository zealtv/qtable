//! One row of an envelope lane. A slider's lane is one row; a lane whose points hold several
//! numbers has one for each. Every view reads a lane here, through the engine's own reader.
pub(crate) mod paint;
pub(crate) mod strip;

use super::lane_kind::{self, Parts};
use qtable_engine::model::{Axis, BeatTime, Breakpoint, LaneNumber, LaneNumbers, LaneReader};

/// What a lane's points hold, and which of their numbers this row draws.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub(crate) lane: LaneNumbers,
    pub(crate) number: usize,
}

impl Row {
    /// How many rows the lane has: one for each number that is drawn as a line.
    pub(crate) fn rows(&self) -> usize {
        let kind = self.lane.kind.map(lane_kind::of);
        kind.map_or(1, |kind| kind.rows().len())
    }

    /// Whether the lane is drawn as a strip of colour.
    pub(crate) fn painted(&self) -> bool {
        self.lane
            .kind
            .map(lane_kind::of)
            .is_some_and(|k| k.painted())
    }

    /// Whether the lane is a band between two lines.
    pub(crate) fn banded(&self) -> bool {
        self.lane
            .kind
            .map(lane_kind::of)
            .is_some_and(|k| k.banded())
    }

    /// Whether the row's number goes round, its most being its least: a colour's hue.
    pub(crate) fn goes_round(&self) -> bool {
        self.lane.colour.is_some() && self.number == 0
    }

    /// The row's own number.
    pub(crate) fn shown(&self) -> &LaneNumber {
        &self.lane.numbers[self.number]
    }

    /// The axis the row's line lies on: a Stepped number draws unrounded, only a Discrete one
    /// holds.
    pub(crate) fn line_axis(&self) -> Axis {
        self.shown().unrounded().axis
    }

    /// A reader of `points` as their lines lie, except that this row's number is read on `axis`.
    pub(crate) fn reader(&self, points: &[Breakpoint], axis: Axis) -> LaneReader {
        if self.lane.colour.is_some() {
            // Its numbers never step: what its arguments round is what they are sent.
            return self.lane.line_reader(points);
        }
        let numbers = self.lane.numbers.iter();
        let mut numbers: Vec<_> = numbers.map(LaneNumber::unrounded).collect();
        numbers[self.number].axis = axis;
        LaneReader::new(numbers, points)
    }

    /// This row's own line through `points`, each of its number alone.
    pub(crate) fn line(&self, points: &[Breakpoint]) -> Vec<Breakpoint> {
        if self.lane.numbers.len() == 1 {
            return points.to_vec();
        }
        self.lane.split(points).swap_remove(self.number)
    }

    /// Where the lane goes, for a picture of it: each stretch from one jump to the next, as
    /// fractions of the numbers' ranges.
    pub(crate) fn runs(&self, points: &[Breakpoint], length: BeatTime) -> Vec<Vec<Parts>> {
        /// Steps a small picture needs of a whole clip.
        const STEPS: u64 = 96;
        let reader = self.lane.line_reader(points);
        let count = self.lane.numbers.len();
        let mut runs = vec![Vec::new()];
        let mut times: Vec<u64> = points.iter().map(|point| point.time.ticks()).collect();
        times.extend((0..=STEPS).map(|step| length.ticks() * step / STEPS));
        times.sort_unstable();
        times.dedup();
        for time in times {
            let Some(edge) = reader.edge(points, BeatTime(time)) else {
                continue;
            };
            let at = |point: &Breakpoint| {
                let numbers: Vec<_> = point.numbers().take(count).collect();
                lane_kind::parts(&self.lane, &numbers)
            };
            let (before, after) = (at(&edge.arriving), at(&edge.leaving));
            runs.last_mut().expect("never empty").push(before);
            if after != before {
                runs.push(vec![after]);
            }
        }
        runs
    }

    /// The row of one number from `min` to `max`, as a slider's lane.
    #[cfg(test)]
    pub(crate) fn alone(axis: Axis, min: f64, max: f64) -> Self {
        use qtable_engine::model::{ParameterKind, ParameterSpec, Unit};
        let spec = ParameterSpec {
            name: "".into(),
            min,
            max,
            default: min,
            kind: ParameterKind::Continuous,
            unit: Unit::None,
        };
        Self {
            lane: LaneNumbers {
                kind: None,
                numbers: vec![LaneNumber { spec, axis }],
                arguments: Vec::new(),
                colour: None,
            },
            number: 0,
        }
    }
}
