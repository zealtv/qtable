//! Cutting a lane at a time or to a range, whole points in and whole points out.
use super::*;
use std::ops::Range;

/// The most passes of a lane's own loop that `LaneReader::replayed` writes out. A loop a tick long
/// under a clip of an hour would otherwise make millions of points.
const MOST_PASSES: usize = 1000;

/// How far from its path a cut stretch may go, as a share of a number's range, before `keep_bends` gives it
/// a point.
const STRAIGHTENED: f64 = 0.01;

/// What a cut at one time meets: the point that arrives from the left and the one that leaves to
/// the right, both at that time. They differ only at a jump.
#[derive(Clone, Debug, PartialEq)]
pub struct LaneEdge {
    pub arriving: Breakpoint,
    /// It carries the curve of what follows. A cut curved segment splits there (`curve_after`).
    pub leaving: Breakpoint,
}

/// The indices of the points at `time`: with none there, the empty range where one would go.
pub(super) fn standing(points: &[Breakpoint], time: BeatTime) -> Range<usize> {
    points.partition_point(|p| p.time < time)..points.partition_point(|p| p.time <= time)
}

impl LaneReader {
    /// `None` for a lane with no points. A cut inside a stretch that bends is smooth, which stays
    /// near the path but not on it: the shape of a smooth stretch comes from its neighbours.
    pub fn edge(&self, points: &[Breakpoint], time: BeatTime) -> Option<LaneEdge> {
        let discrete = |number: usize| self.numbers()[number].axis == Axis::Discrete;
        let Range {
            start: from,
            end: to,
        } = standing(points, time);
        if from < to {
            let mut arriving = points[from].clone();
            if let Some(held) = from.checked_sub(1).map(|i| &points[i]) {
                // A Discrete line holds the previous level right up to the point.
                for number in (0..self.numbers().len()).filter(|&n| discrete(n)) {
                    *arriving.number_mut(number) = held.number(number);
                }
            }
            return Some(LaneEdge {
                arriving: arriving.curved(0.0),
                leaving: points[to - 1].clone(),
            });
        }
        let ticks = time.ticks() as f64;
        let values = self.read(points, ticks)?;
        let mut cut = Breakpoint::new(time, values[0]).with_rest(&values[1..self.numbers().len()]);
        if let (Some(left), Some(right)) = (from.checked_sub(1), points.get(from)) {
            if self.bends(left) {
                cut.way = Way::Smooth;
            } else if self.is_colour() {
                cut.way = self.way_between(points, left, time, right.time);
            }
            let left = &points[left];
            if !(0..self.numbers().len()).all(discrete) {
                let length = (right.time.ticks() - left.time.ticks()) as f64;
                let fraction = (ticks - left.time.ticks() as f64) / length;
                cut.curve = curve_after(left.curve, fraction);
            }
        }
        Some(LaneEdge {
            arriving: cut.clone().curved(0.0),
            leaving: cut,
        })
    }

    /// The lane's content over `range`, from time 0, as Live copies a time range: what the line
    /// holds at the start, the points inside, and what arrives at the end, so a copy between two
    /// points still carries the line between them. Empty for a lane with no points.
    pub fn range(&self, points: &[Breakpoint], range: &Range<BeatTime>) -> Vec<Breakpoint> {
        let (Some(first), Some(last)) =
            (self.edge(points, range.start), self.edge(points, range.end))
        else {
            return Vec::new();
        };
        let inside = points
            .iter()
            .filter(|p| p.time > range.start && p.time < range.end);
        let mut copy: Vec<Breakpoint> = std::iter::once(&first.leaving)
            .chain(inside)
            .chain([&last.arriving])
            .cloned()
            .collect();
        self.end_way(points, &mut copy);
        for point in &mut copy {
            point.time = BeatTime(point.time.ticks() - range.start.ticks());
        }
        copy
    }

    /// Give the last stretch of `copy`, cut from `points` where its last point stands, the way it goes
    /// that far.
    fn end_way(&self, points: &[Breakpoint], copy: &mut [Breakpoint]) {
        let [.., from, to] = copy else { return };
        let left = points.partition_point(|p| p.time <= from.time);
        if self.is_colour()
            && from.time < to.time
            && let Some(left) = left.checked_sub(1).filter(|&i| i + 1 < points.len())
        {
            from.way = self.way_between(points, left, from.time, to.time);
        }
    }

    /// Join a range copy that lands on `range` to the lane there with a jump at each end: the
    /// lane's value arriving at the start, then the copy; the copy's last value, then what leaves
    /// the end, shaped like the lane's own segment. `reach` writes the end tick too, so points
    /// already there are put back when the copy has none of its own there.
    ///
    /// On a lane of several numbers an end where the copy goes as the lane does gets no cut
    /// (`goes_on`), so a copy put back where it came from changes nothing. A slider's lane is straight
    /// or curved by its own points, so a cut moves nothing there, and it gets one.
    pub fn seam(
        &self,
        existing: &[Breakpoint],
        incoming: &mut Vec<Breakpoint>,
        range: Range<BeatTime>,
        reach: bool,
    ) {
        let ends_here = incoming.last().is_some_and(|p| p.time == range.end);
        let [starts_on, ends_on] = self.goes_on(existing, incoming, &range);
        if starts_on {
            incoming.remove(0);
        }
        if ends_on {
            incoming.pop();
            // The point before it was copied with the way as far as the cut, and goes all of it again.
            let before = existing.iter().rfind(|p| p.time < range.end);
            if let (Some(last), Some(before)) = (incoming.last_mut(), before) {
                last.way = before.way;
            }
        }
        if !incoming.is_empty()
            && !starts_on
            && let Some(start) = self.edge(existing, range.start)
        {
            incoming.insert(0, start.arriving);
        }
        if ends_here && !ends_on {
            incoming.extend(self.edge(existing, range.end).map(|end| end.leaving));
        } else if reach {
            incoming.extend(existing.iter().filter(|p| p.time == range.end).cloned());
        }
    }

    /// `new` is `old`, the lane this reads, with `range` written, by content that `seam` joined to it. Where
    /// the write cut a smooth stretch and left the part outside the range alone between a cut and the
    /// end of its path, that part has no neighbour to bend by and would be a straight line. It gets a smooth
    /// point halfway, where that brings it nearer the path there was (2026-12-29).
    pub fn keep_bends(
        &self,
        old: &[Breakpoint],
        new: &mut Vec<Breakpoint>,
        range: &Range<BeatTime>,
    ) {
        if self.is_colour() || self.numbers().len() < 2 {
            return;
        }
        let last = BeatTime(range.end.ticks().saturating_sub(1));
        // The later one first, so that a point put in there moves nothing at the other.
        for (cut, before) in [(last, false), (range.start, true)] {
            let (here, was) = (standing(new, cut), standing(old, cut).start);
            let inside = was > 0 && was < old.len() && old[was].time != cut;
            if here.len() != 2 || !inside || !self.bends(was - 1) {
                continue;
            }
            // The part goes from the point there was to the cut, or from the cut to that point.
            let (right, far, stood) = if before {
                (here.start, here.start.checked_sub(1), was - 1)
            } else {
                (here.end, Some(here.end), was)
            };
            let Some(far) = far.filter(|&far| new.get(far) == Some(&old[stood])) else {
                continue;
            };
            let ends = far == 0 || far + 1 == new.len() || standing(new, new[far].time).len() == 2;
            let (start, end) = (new[right - 1].time.ticks(), new[right].time.ticks());
            let middle = BeatTime(start + (end - start) / 2);
            let Some(halfway) = self.edge(old, middle).filter(|_| ends && end - start > 1) else {
                continue;
            };
            let mut bent = new.clone();
            bent.insert(right, halfway.leaving);
            let straight = self.strays(old, new, start..end);
            if straight > STRAIGHTENED && self.strays(old, &bent, start..end) < straight {
                *new = bent;
            }
        }
    }

    /// The furthest that any number of `new` is from what `old`, the lane this reads, holds in sixteen
    /// places between two times, as a share of its range.
    fn strays(&self, old: &[Breakpoint], new: &[Breakpoint], ticks: Range<u64>) -> f64 {
        let reader = LaneReader::new(self.numbers().to_vec(), new);
        let length = (ticks.end - ticks.start) as f64;
        let mut furthest = 0.0_f64;
        for part in 1..16 {
            let at = ticks.start as f64 + length * f64::from(part) / 16.0;
            let (Some(was), Some(now)) = (self.read(old, at), reader.read(new, at)) else {
                continue;
            };
            for (i, number) in self.numbers().iter().enumerate() {
                let range = number.spec.max - number.spec.min;
                furthest = furthest.max((was[i] - now[i]).abs() / range);
            }
        }
        furthest
    }

    /// Whether `incoming`, which lands on `range`, goes as the lane itself does from the range's start,
    /// and as far as its end, where no point of the lane stands there. A cut there would do nothing but
    /// bend a smooth path. The path near an end is shaped by the two points next to it.
    fn goes_on(
        &self,
        existing: &[Breakpoint],
        incoming: &[Breakpoint],
        range: &Range<BeatTime>,
    ) -> [bool; 2] {
        if self.numbers().len() < 2 {
            return [false; 2];
        }
        let mut own = self.range(existing, range);
        for point in &mut own {
            point.time = BeatTime(point.time.ticks() + range.start.ticks());
        }
        let whole = own == incoming;
        let near = 3;
        let open = |time| !own.is_empty() && standing(existing, time).is_empty();
        let part = own.len() > near && incoming.len() > near;
        [
            open(range.start) && (whole || part && own[..near] == incoming[..near]),
            open(range.end)
                && (whole || part && own[own.len() - near..] == incoming[incoming.len() - near..]),
        ]
    }

    /// The line a lane that loops by `own` draws while a lane that loops by `within` plays each
    /// part of its content once: its points at `within`'s times. Both are normalised.
    pub fn replayed(
        &self,
        points: &[Breakpoint],
        own: region::Region,
        within: region::Region,
    ) -> Vec<Breakpoint> {
        let mut line: Vec<Breakpoint> = Vec::new();
        let first = within.first_length();
        // The loop before Start is played after the first pass, the rest in it.
        let before = (within.repeat_start() < within.start)
            .then_some((within.repeat_start()..within.start, first));
        let mut passes = 0;
        for (content, mut elapsed) in before
            .into_iter()
            .chain([(within.start..within.limit(), 0)])
        {
            let mut at = content.start.ticks();
            while at < content.end.ticks() {
                let left = content.end.ticks() - at;
                passes += 1;
                let place = match elapsed.checked_sub(own.first_length()) {
                    _ if passes > MOST_PASSES => None,
                    None => Some((own.start.ticks() + elapsed, own.first_length() - elapsed)),
                    Some(past) if own.looping && own.period() > 0 => {
                        let into = past % own.period();
                        Some((own.loop_start.ticks() + into, own.period() - into))
                    }
                    Some(_) => None,
                };
                let Some((from, length)) = place else {
                    // A one-shot holds at its End.
                    if let Some(end) = self.edge(points, own.limit()) {
                        for time in [at, content.end.ticks()] {
                            append(
                                &mut line,
                                vec![end.arriving.clone()],
                                own.limit().ticks(),
                                time,
                            );
                        }
                    }
                    break;
                };
                let length = length.min(left);
                let part = self.range(points, &(BeatTime(from)..BeatTime(from + length)));
                append(&mut line, part, 0, at);
                at += length;
                elapsed += length;
            }
        }
        line
    }
}

/// Add `part` to `line`, moved from `from` to `to`. Where they meet at one time, equal places
/// become one point and different ones a jump.
fn append(line: &mut Vec<Breakpoint>, part: Vec<Breakpoint>, from: u64, to: u64) {
    for mut point in part {
        point.time = BeatTime(point.time.ticks() - from + to);
        let here = line.iter().rev().take_while(|p| p.time == point.time);
        let (count, same) = (
            here.clone().count(),
            here.take(1).any(|p| p.numbers().eq(point.numbers())),
        );
        if same || count == 2 {
            line.pop();
        }
        line.push(point);
    }
}
