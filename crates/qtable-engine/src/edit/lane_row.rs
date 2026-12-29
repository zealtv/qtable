//! Writing one number of a lane whose points hold several: a shape or a stroke on one row.
//!
//! The written number follows its new line exactly (one end of a span stops at the other) and the
//! others go on as they were, within the tolerance a joined lane keeps. That takes points where only one of them had any, and more where
//! one curve can't serve them all, as far as the next points outside the range. Those two and every
//! point between them become corners: a smooth one would bend the written line round its neighbours.
//! Points further out stay as they are, so a smooth path eases a little differently into the corner.
//! A point that stands where the range ends is outside it too: the way on from there stays its own
//! (2026-12-29), and only its written number may be another.
//!
//! A colour's rows are three lines only on a way round the wheel, so those stretches become that, each
//! the way round that the hue's line goes.
use super::PointReplacement;
use crate::model::*;
use std::ops::Range;

/// One row to write: which number of the lane, its new points, each of that number alone, and the
/// range they replace.
#[derive(Clone, Copy, Debug)]
pub struct RowWrite<'a> {
    pub number: usize,
    pub line: &'a [Breakpoint],
    pub range: &'a Range<BeatTime>,
    pub policy: PointReplacement,
}

impl RowWrite<'_> {
    /// `points` of `lane` with the row written, as a `LaneContent::Row` leaves them, so a client can
    /// show what an edit will do. A lane with no points holds `held` in its other numbers.
    pub fn apply(
        &self,
        lane: &LaneNumbers,
        points: &[Breakpoint],
        held: &[f64],
    ) -> Vec<Breakpoint> {
        let mut written = points.to_vec();
        if lane.numbers.len() == 1 {
            self.policy
                .replace_points(&mut written, self.range, self.line.iter().cloned());
            return written;
        }
        let mut lines = lane.split(points);
        self.policy.replace_points(
            &mut lines[self.number],
            self.range,
            self.line.iter().cloned(),
        );
        let Some(start) = lines.iter().flatten().map(|point| point.time).min() else {
            return Vec::new();
        };
        for (line, &value) in lines.iter_mut().zip(held) {
            if line.is_empty() {
                line.push(Breakpoint::new(start, value));
            }
        }
        // The points on either side of the range stand still, but the way to and from them may
        // take more points now, and a smooth one would swing toward those.
        let before = points.partition_point(|p| p.time <= self.range.start);
        let after = points.partition_point(|p| p.time < self.range.end);
        let from = before
            .checked_sub(1)
            .map_or(BeatTime(0), |i| points[i].time);
        // The range reaches a tick past the time it ends at, to write that as well.
        let last = BeatTime(self.range.end.ticks().saturating_sub(1));
        let end = after.checked_sub(1).map(|i| &points[i]).filter(|end| {
            self.policy == PointReplacement::KeepEdges
                && end.time == last
                && last > self.range.start
        });
        let to = end.or(points.get(after)).map(|point| point.time);
        let within = |time: BeatTime| time >= from && to.is_none_or(|to| time < to);
        let next = written.get_mut(after).filter(|_| end.is_none());
        if let Some(next) = next.filter(|p| p.way == Way::Smooth) {
            next.way = Way::Plain;
        }
        written.retain(|point| !within(point.time) && end.is_none_or(|end| point.time != end.time));
        let mut stretch = lane.join(&lines, |number| u8::from(number != self.number));
        if let Some(end) = end {
            stretch.retain(|point| point.time <= end.time);
            let jumps = matches!(&stretch[..], [.., a, b] if a.time == b.time);
            if let Some(leaving) = stretch.last_mut().filter(|p| p.time == end.time) {
                leaving.curve = end.curve;
                leaving.way = match end.way {
                    // With no jump it would bend the written line.
                    Way::Smooth if !jumps => Way::Plain,
                    way => way,
                };
            }
        } else {
            stretch.retain(|point| within(point.time));
        }
        stretch.retain(|point| point.time >= from);
        PointReplacement::KeepEdges.replace_points(&mut written, &(from..from), stretch);
        written
    }
}

/// How many stretches of `before` with a fade other than round the wheel have one no longer in
/// `after`, where a row was written between.
pub(super) fn rewheeled(before: &[Breakpoint], after: &[Breakpoint]) -> usize {
    let wheel = |point: &Breakpoint| matches!(point.way, Way::WheelShort | Way::WheelLong);
    // From a point to one at the same time, a jump, nothing fades.
    let fades = |pair: &[Breakpoint]| pair[0].time < pair[1].time && !wheel(&pair[0]);
    let faded = |points: &[Breakpoint]| points.windows(2).filter(|pair| fades(pair)).count();
    faded(before).saturating_sub(faded(after))
}

/// How many points of `before` pass smoothly and no longer do in `after`.
pub(super) fn cornered(before: &[Breakpoint], after: &[Breakpoint]) -> usize {
    let smooth = |points: &[Breakpoint]| points.iter().filter(|p| p.way == Way::Smooth).count();
    smooth(before).saturating_sub(smooth(after))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two bars of one fade each, with a jump of colour between them.
    fn two_bars(first: Way) -> Vec<Breakpoint> {
        let point = |time, way| {
            let mut point = Breakpoint::new(BeatTime(time), 0.0);
            point.way = way;
            point
        };
        vec![
            point(0, first),
            point(3840, first),
            point(3840, Way::Plain),
            point(7680, Way::Plain),
        ]
    }

    #[test]
    fn a_jump_between_two_bars_is_no_fade_of_its_own() {
        let was = two_bars(Way::Plain);
        assert_eq!(rewheeled(&was, &two_bars(Way::WheelShort)), 1);
        assert_eq!(rewheeled(&was, &was), 0);
    }
}
