//! Thinning envelope points: Ramer–Douglas–Peucker for sampled paths and for Simplify Envelope.
use super::{Axis, BeatTime, Breakpoint, LaneNumbers, Way};
use std::ops::Range;

/// Ramer–Douglas–Peucker on a function of time: a sample goes when it lies within `tolerance`
/// (in value) of the line between the samples kept either side of it. The first and last
/// samples always stay.
pub fn thin(samples: &[(u64, f64)], tolerance: f64) -> Vec<(u64, f64)> {
    let keep = kept(samples.len(), tolerance, |a, b, i| {
        off_line(samples[a], samples[b], samples[i])
    });
    samples
        .iter()
        .zip(keep)
        .filter_map(|(s, k)| k.then_some(*s))
        .collect()
}

/// How far the sample at the third place lies from the line between the other two.
fn off_line((ta, va): (u64, f64), (tb, vb): (u64, f64), (t, v): (u64, f64)) -> f64 {
    let chord = va + (vb - va) * (t - ta) as f64 / (tb - ta).max(1) as f64;
    (v - chord).abs()
}

/// Which of `count` samples `thin` keeps, where `off(a, b, i)` is how far sample `i` lies from the
/// line between `a` and `b`.
fn kept(count: usize, tolerance: f64, off: impl Fn(usize, usize, usize) -> f64) -> Vec<bool> {
    if count < 3 {
        return vec![true; count];
    }
    let mut keep = vec![false; count];
    keep[0] = true;
    keep[count - 1] = true;
    let mut spans = vec![(0, count - 1)];
    while let Some((a, b)) = spans.pop() {
        let mut worst = (0.0, a);
        for i in a + 1..b {
            let off = off(a, b, i);
            if off > worst.0 {
                worst = (off, i);
            }
        }
        if worst.0 > tolerance {
            keep[worst.1] = true;
            spans.push((a, worst.1));
            spans.push((worst.1, b));
        }
    }
    keep
}

/// How far a point may sit from the straight line between its neighbours and still go: the
/// larger of the argument's `threshold` and 1% of its range `min` to `max`. A whole-step
/// argument tolerates at most half a step, so no rounded value moves.
pub fn simplify_tolerance(threshold: f64, min: f64, max: f64, axis: Axis) -> f64 {
    let tolerance = threshold.max(0.01 * (max - min).abs());
    match axis {
        Axis::Continuous => tolerance,
        Axis::Stepped | Axis::Discrete => tolerance.min(0.5),
    }
}

/// `points` with every removable point strictly inside `scope` gone.
///
/// Never removed: a point outside `scope` (or on its edges), the first and last point, either
/// member of a jump pair (two points at one time) and either end of a curved segment. On a
/// continuous or whole-step argument those points cut the envelope into runs of straight
/// segments, and each run is thinned by [`thin`] with `tolerance`; the result never gains a
/// point and never changes a curved segment. A `Discrete` argument (a choice or switch) holds
/// its value between points, so a point goes when it repeats the value already held before it,
/// or when another point at the same time replaces it at once.
pub fn simplify_points(
    points: &[Breakpoint],
    scope: Range<BeatTime>,
    tolerance: f64,
    axis: Axis,
) -> Vec<Breakpoint> {
    simplify_whole_points(points, scope, &[(tolerance, axis)])
}

/// `simplify_points` for points that hold several numbers, with a tolerance and an axis for each: a
/// point goes only where every number lets it. A smooth point stays, and so do those beside it,
/// which shape its curve.
pub fn simplify_whole_points(
    points: &[Breakpoint],
    scope: Range<BeatTime>,
    numbers: &[(f64, Axis)],
) -> Vec<Breakpoint> {
    let n = points.len();
    let inside =
        |i: usize| i > 0 && i + 1 < n && points[i].time > scope.start && points[i].time < scope.end;
    let mut keep = vec![true; n];
    if numbers.iter().all(|(_, axis)| *axis == Axis::Discrete) {
        let mut held: Option<&Breakpoint> = None;
        for i in 0..n {
            let replaced_at_once = points.get(i + 1).is_some_and(|p| p.time == points[i].time);
            if inside(i)
                && (replaced_at_once
                    || held.is_some_and(|held| held.numbers().eq(points[i].numbers())))
            {
                keep[i] = false;
            } else {
                held = Some(&points[i]);
            }
        }
    } else {
        // Every number is measured in the first one's tolerance.
        let tolerance = numbers[0].0;
        thin_runs(points, &mut keep, inside, tolerance, |a, b, i| {
            let sample = |i: usize, n: usize| (points[i].time.ticks(), points[i].number(n));
            numbers
                .iter()
                .enumerate()
                .map(|(n, (own, _))| {
                    let off = off_line(sample(a, n), sample(b, n), sample(i, n));
                    if n == 0 { off } else { off * tolerance / own }
                })
                .fold(0.0, f64::max)
        });
    }
    only(points, &keep)
}

/// Thin each run of `points` that nothing fixes. Fixed are a point not `inside`, either of a jump pair,
/// both ends of a curved segment, and a smooth point with those beside it. `off(a, b, i)` is how far off
/// the lane would be about point `i` with none of those between `a` and `b`.
fn thin_runs(
    points: &[Breakpoint],
    keep: &mut [bool],
    inside: impl Fn(usize) -> bool,
    tolerance: f64,
    off: impl Fn(usize, usize, usize) -> f64,
) {
    let paired = |i: usize| {
        (i > 0 && points[i - 1].time == points[i].time)
            || points.get(i + 1).is_some_and(|p| p.time == points[i].time)
    };
    let curved = |i: usize| points[i].curve != 0.0 || (i > 0 && points[i - 1].curve != 0.0);
    let smooth = |i: usize| points.get(i).is_some_and(|p| p.way == Way::Smooth);
    let shaped = |i: usize| smooth(i) || smooth(i + 1) || (i > 0 && smooth(i - 1));
    let mut anchor = 0;
    for i in 1..points.len() {
        if inside(i) && !paired(i) && !curved(i) && !shaped(i) {
            continue;
        }
        if i - anchor >= 2 {
            let stays = kept(i - anchor + 1, tolerance, |a, b, i| {
                off(anchor + a, anchor + b, anchor + i)
            });
            keep[anchor..=i].copy_from_slice(&stays);
        }
        anchor = i;
    }
}

fn only(points: &[Breakpoint], keep: &[bool]) -> Vec<Breakpoint> {
    points
        .iter()
        .zip(keep)
        .filter(|(_, k)| **k)
        .map(|(p, _)| p.clone())
        .collect()
}

/// In how many places a stretch between two colours is looked at. A whole turn round the wheel is seen
/// every 22.5 degrees, and each of its six corners is 60 from the next.
const PLACES: usize = 16;

/// `simplify_whole_points` for `lane`, a colour's. A colour goes to the next point by its fade and not by
/// its numbers' lines, so what counts is what is sent: a point goes only where each argument stays within
/// 1% of its range (half a step for whole steps) of what it held, all the way between the points that
/// stay. Of a colour in one argument that is each of its channels. The points kept are kept as they are,
/// fades included.
pub fn simplify_colour_points(
    points: &[Breakpoint],
    scope: Range<BeatTime>,
    lane: &LaneNumbers,
) -> Vec<Breakpoint> {
    let n = points.len();
    let inside =
        |i: usize| i > 0 && i + 1 < n && points[i].time > scope.start && points[i].time < scope.end;
    let lane = lane.measured();
    // Before rounding, as a slider's points are measured.
    let reader = lane.line_reader(points);
    let tolerances: Vec<f64> = lane
        .held()
        .iter()
        .map(|held| simplify_tolerance(0.0, held.spec.min, held.spec.max, held.axis))
        .collect();
    // The places from each point's own time until the next one's, and what is sent there.
    let places: Vec<_> = points
        .windows(2)
        .flat_map(|pair| {
            let [from, to] = [0, 1].map(|i| pair[i].time.ticks() as f64);
            (0..PLACES).map(move |place| from + (to - from) * place as f64 / PLACES as f64)
        })
        .map(|ticks| (ticks, reader.sent(points, ticks).unwrap_or_default()))
        .collect();
    let mut keep = vec![true; n];
    thin_runs(points, &mut keep, inside, 1.0, |a, b, i| {
        // Point `i` answers for the places nearer to it than to the next point that could go. At `a`
        // itself nothing changes: a point's own time has its own colour.
        let from = if i == a + 1 {
            a * PLACES + 1
        } else {
            i * PLACES - PLACES / 2
        };
        let to = if i + 1 == b {
            b * PLACES
        } else {
            i * PLACES + PLACES / 2
        };
        places[from..to]
            .iter()
            .filter_map(|(ticks, was)| Some((was, reader.sent_between(points, (a, b), *ticks)?)))
            .flat_map(|(was, now)| {
                let apart = was.iter().zip(now).zip(&tolerances);
                apart.map(|((was, now), tolerance)| (was - now).abs() / tolerance)
            })
            .fold(0.0, f64::max)
    });
    only(points, &keep)
}

#[cfg(test)]
mod tests;
