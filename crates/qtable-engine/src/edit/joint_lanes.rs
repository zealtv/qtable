//! What an edit does to the lanes of a control that takes several arguments (`JointControl`) when
//! that control starts or stops having one lane for all of them. The lanes convert in the edit that
//! changed the control, on every track whose Surfaces share the definition, so one undo brings the
//! old ones back.
use super::EditReport;
use crate::model::*;

/// What a lane of each control on `track` that has one lane for all its arguments holds.
pub(super) fn wholes(track: &Track, definitions: &Definitions) -> Vec<LaneNumbers> {
    let mut found = Vec::new();
    for surface in track.surfaces(definitions) {
        for parameter in surface.parameters() {
            for (first, joint) in JointControl::all(&parameter.fields) {
                if joint.lane != JointLane::One {
                    continue;
                }
                let Some(field) = parameter.fields.get(first) else {
                    continue;
                };
                let target = ArgumentRef {
                    device: DeviceRef::Chain(surface.id()),
                    parameter: ParameterKey(parameter.key.0.clone()),
                    field: field.key.clone(),
                };
                found.extend(track.lane_numbers(definitions, &target));
            }
        }
    }
    found
}

/// Whether two controls hold the same thing in the same arguments, whatever their ranges, and
/// however a colour looks or is sent.
pub(super) fn same(a: &LaneNumbers, b: &LaneNumbers) -> bool {
    a.holds_as(b) && a.arguments == b.arguments
}

/// Whether the two are colours of the same three arguments, and alpha a fourth of one of them. Their
/// points hold the same. A colour in one argument is no part of either.
fn alpha_apart(a: &LaneNumbers, b: &LaneNumbers) -> bool {
    let counts = [a.arguments.len(), b.arguments.len()];
    a.colour.is_some()
        && a.holds_as(b)
        && matches!(counts, [3, 4] | [4, 3])
        && a.arguments.iter().zip(&b.arguments).all(|(a, b)| a == b)
}

/// Whether the lane `envelope` has colours for points, on the control that `parameter` has there.
/// They are no argument's own numbers, so what an argument is changes nothing in them.
pub(super) fn holds_colours(parameter: &ParameterDef, envelope: &AutomationEnvelope) -> bool {
    envelope.points.first().is_some_and(|p| !p.rest.is_empty())
        && LaneNumbers::whole(parameter, &envelope.target).is_some_and(|l| l.colour.is_some())
}

/// `points` take the place of those of the lane on `target`: a stretch of it that a point was put in
/// goes the way it went (`LaneReader::keep_ways`).
pub(super) fn keep_ways(
    track: &Track,
    definitions: &Definitions,
    clip: &Clip,
    target: &ArgumentRef,
    points: &mut [Breakpoint],
) {
    let Some(old) = envelope_at(clip, target).and_then(|index| clip.lanes[index].envelope()) else {
        return;
    };
    if old.points.iter().any(|point| point.way == Way::WheelLong)
        && let Ok(lane) = track.lane_numbers(definitions, target)
    {
        lane.reader(&old.points).keep_ways(&old.points, points);
    }
}

fn envelope_at(clip: &Clip, target: &ArgumentRef) -> Option<usize> {
    clip.lanes
        .iter()
        .position(|lane| lane.envelope().is_some_and(|e| e.target == *target))
}

fn clips(track: &Track) -> impl Iterator<Item = &Clip> {
    track.slots.iter().filter_map(|slot| slot.clip.as_ref())
}

fn clips_mut(track: &mut Track) -> impl Iterator<Item = &mut Clip> {
    track.slots.iter_mut().filter_map(|slot| slot.clip.as_mut())
}

/// How many arguments the envelopes of `clip` drive, a control's one lane counting each it takes.
pub(super) fn driven(track: &Track, definitions: &Definitions, clip: &Clip) -> usize {
    let envelopes = clip.lanes.iter().filter_map(Lane::envelope);
    envelopes
        .map(|envelope| {
            let lane = track.lane_numbers(definitions, &envelope.target);
            lane.map_or(1, |lane| lane.arguments.len())
        })
        .sum()
}

/// Remove the lanes that no value of theirs carries over: a number's or a choice's once its argument holds a
/// whole colour, and a colour's once it doesn't. Called once `split_ended` gave each argument its own.
pub(super) fn drop_uncarried(before: &Project, project: &mut Project, report: &mut EditReport) {
    let Project {
        tracks,
        definitions,
        ..
    } = project;
    for track in tracks {
        let Some(old) = before.track(track.id) else {
            continue;
        };
        let holds = |track: &Track, definitions: &Definitions, target: &ArgumentRef| {
            Some(track.argument(definitions, target)?.2.is_colour())
        };
        let turned: Vec<_> = clips(track)
            .flat_map(|clip| clip.lanes.iter().filter_map(Lane::envelope))
            .map(|envelope| &envelope.target)
            .filter(|target| {
                let now = holds(track, definitions, target);
                now.is_some_and(|now| {
                    holds(old, &before.definitions, target).is_some_and(|was| was != now)
                })
            })
            .cloned()
            .collect();
        if turned.is_empty() {
            continue;
        }
        for clip in clips_mut(track) {
            let count = clip.lanes.len();
            clip.lanes.retain(|lane| {
                lane.envelope()
                    .is_none_or(|envelope| !turned.contains(&envelope.target))
            });
            report.removed(count - clip.lanes.len(), 0);
        }
    }
}

/// Give each argument a lane of its own where the control that held them together went, or changed
/// what it takes. A control whose arguments all went keeps its lane, for the caller to remove as
/// one. Answers the arguments now with lanes of their own, by track.
pub(super) fn split_ended(
    before: &Project,
    project: &mut Project,
    report: &mut EditReport,
) -> Vec<(TrackId, ArgumentRef)> {
    let mut split = Vec::new();
    let Project {
        tracks,
        definitions,
        ..
    } = project;
    for track in tracks {
        let Some(old) = before.track(track.id) else {
            continue;
        };
        let now = wholes(track, definitions);
        for whole in wholes(old, &before.definitions) {
            let first = &whole.arguments[0];
            if whole.arguments.len() == 1 {
                // Its lane is that argument's own already.
                continue;
            }
            if now.iter().any(|now| alpha_apart(now, &whole)) {
                // A lane it now takes goes in when the others do (`join_new`).
                let alpha = whole.arguments.get(3);
                let alpha = alpha.filter(|a| track.argument_info(definitions, a).is_some());
                if let Some(alpha) = alpha {
                    for clip in clips_mut(track) {
                        if let Some(index) = envelope_at(clip, first) {
                            report.converted_points += part_alpha(clip, index, &whole, alpha);
                        }
                    }
                    split.push((track.id, alpha.clone()));
                }
                continue;
            }
            if now.iter().any(|now| same(now, &whole))
                || !clips(track).any(|clip| envelope_at(clip, first).is_some())
                || !whole
                    .arguments
                    .iter()
                    .any(|argument| track.argument_info(definitions, argument).is_some())
            {
                continue;
            }
            for clip in clips_mut(track) {
                if let Some(index) = envelope_at(clip, first) {
                    report.converted_points += split_lane(clip, index, &whole);
                }
            }
            split.extend(whole.arguments.into_iter().map(|a| (track.id, a)));
        }
    }
    split
}

/// Join the lanes of each control that now has one lane and hadn't before.
pub(super) fn join_new(before: &Project, project: &mut Project, report: &mut EditReport) {
    let Project {
        tracks,
        definitions,
        ..
    } = project;
    for track in tracks {
        let Some(old) = before.track(track.id) else {
            continue;
        };
        let stood = wholes(old, &before.definitions);
        for whole in wholes(track, definitions) {
            if stood.iter().any(|stood| same(stood, &whole))
                || !clips(track).any(|clip| takes_any(clip, &whole))
            {
                continue;
            }
            let held = stored(track, definitions, &whole);
            let without = stood.iter().find(|stood| alpha_apart(stood, &whole));
            if without.is_some() && whole.arguments.len() == 3 {
                continue;
            }
            for clip in clips_mut(track) {
                match without.zip(envelope_at(clip, &whole.arguments[0])) {
                    Some((without, index)) => {
                        take_alpha(clip, index, (without, &whole), &held, report);
                    }
                    None => join_lanes(clip, &whole, &held, report),
                }
            }
        }
    }
}

fn takes_any(clip: &Clip, whole: &LaneNumbers) -> bool {
    whole
        .arguments
        .iter()
        .any(|argument| envelope_at(clip, argument).is_some())
}

/// Give alpha a lane of its own beside the colour's at `index`, which sends it no more. Answers how
/// many points it has.
fn part_alpha(clip: &mut Clip, index: usize, whole: &LaneNumbers, alpha: &ArgumentRef) -> usize {
    let Lane::Envelope(envelope) = &mut clip.lanes[index] else {
        unreachable!("an envelope's index")
    };
    // Whatever its fade, a colour's alpha goes straight from point to point.
    let held = |point: &Breakpoint| {
        let numbers: Vec<_> = point.numbers().collect();
        Breakpoint::new(point.time, whole.values_of(&numbers)[3]).curved(point.curve)
    };
    let points: Vec<_> = envelope.points.iter().map(held).collect();
    for point in &mut envelope.points {
        *point.number_mut(3) = 1.0;
    }
    let count = points.len();
    let lane = AutomationEnvelope {
        target: alpha.clone(),
        points,
        region: envelope.region,
    };
    clip.lanes.insert(index + 1, Lane::Envelope(lane));
    count
}

/// Put alpha's own lane, or with none the value it holds, into the colour's lane at `index`, which
/// `without` sent no alpha and `whole` does. Where the two lanes' points don't go together the
/// colour's becomes a lane an argument first, and all of them one.
fn take_alpha(
    clip: &mut Clip,
    index: usize,
    (without, whole): (&LaneNumbers, &LaneNumbers),
    held: &[f64],
    report: &mut EditReport,
) {
    let own = envelope_at(clip, &whole.arguments[3]);
    let envelope = |index: usize| clip.lanes[index].envelope().expect("an envelope's index");
    let colours = envelope(index);
    let alphas: Option<Vec<f64>> = match own.map(envelope).filter(|e| !e.points.is_empty()) {
        None => Some(vec![held[3]; colours.points.len()]),
        Some(alpha) => {
            let paced = |a: &Breakpoint, b: &Breakpoint| (a.time, a.curve) == (b.time, b.curve);
            let together = alpha.points.len() == colours.points.len()
                && alpha.region == colours.region
                && alpha
                    .points
                    .iter()
                    .zip(&colours.points)
                    .all(|(a, b)| paced(a, b));
            together.then(|| alpha.points.iter().map(|point| point.value).collect())
        }
    };
    let Some(alphas) = alphas else {
        split_lane(clip, index, without);
        return join_lanes(clip, whole, held, report);
    };
    if own.is_none() && !alphas.is_empty() {
        report.joined_held += 1;
    }
    let Lane::Envelope(colours) = &mut clip.lanes[index] else {
        unreachable!("found above")
    };
    for (point, alpha) in colours.points.iter_mut().zip(alphas) {
        let mut values = whole.values_of(&point.numbers().collect::<Vec<_>>());
        values[3] = alpha;
        *point.number_mut(3) = whole.numbers_of(&values, None)[3];
    }
    if let Some(own) = own {
        report.converted_points += colours.points.len();
        clip.lanes.remove(own);
    }
}

/// The value each argument of `whole` holds on `track`.
pub(super) fn stored(track: &Track, definitions: &Definitions, whole: &LaneNumbers) -> Vec<f64> {
    whole
        .arguments
        .iter()
        .zip(whole.held())
        .map(|(argument, number)| {
            let spec = &number.spec;
            track
                .argument_info(definitions, argument)
                .and_then(|info| {
                    let value = info.field().value;
                    spec.check(value.clamp(spec.min, spec.max)).ok()
                })
                .unwrap_or(spec.default)
        })
        .collect()
}

/// Put a lane for each argument of `whole` in place of its lane at `index`, each with that lane's
/// own loop. Answers how many points each has.
pub(super) fn split_lane(clip: &mut Clip, index: usize, whole: &LaneNumbers) -> usize {
    let Lane::Envelope(envelope) = clip.lanes.remove(index) else {
        unreachable!("an envelope's index")
    };
    let lines = whole.split_sent(&envelope.points);
    let count = lines.first().map_or(0, Vec::len);
    let lanes = whole.arguments.iter().zip(lines).map(|(target, points)| {
        Lane::Envelope(AutomationEnvelope {
            target: target.clone(),
            points,
            region: envelope.region,
        })
    });
    clip.lanes.splice(index..index, lanes);
    count
}

/// Put one lane in place of those `clip` has for the arguments of `whole`, where the first of them
/// stood. It takes the loop of the first argument with points; another whose loop differs is
/// written out as one pass of that loop hears it, and an argument with no points holds its value
/// in `held` throughout.
pub(super) fn join_lanes(
    clip: &mut Clip,
    whole: &LaneNumbers,
    held: &[f64],
    report: &mut EditReport,
) {
    let found: Vec<_> = whole
        .arguments
        .iter()
        .map(|argument| envelope_at(clip, argument))
        .collect();
    let Some(place) = found.iter().flatten().min().copied() else {
        return;
    };
    let own: Vec<Option<&AutomationEnvelope>> = found
        .iter()
        .map(|index| clip.lanes[(*index)?].envelope())
        .collect();
    let loops = |envelope: &AutomationEnvelope| {
        envelope
            .region
            .unwrap_or_else(|| clip.region())
            .normalised()
    };
    let with_points = |envelope: &&AutomationEnvelope| !envelope.points.is_empty();
    let leader = own.iter().flatten().copied().find(with_points);
    let (points, region) = if let Some(leader) = leader {
        let within = loops(leader);
        let hold = |value: f64| vec![Breakpoint::new(leader.points[0].time, value)];
        let lines: Vec<_> = own
            .iter()
            .zip(held)
            .zip(whole.held())
            .map(|((envelope, &held), number)| {
                let Some(envelope) = envelope.filter(with_points) else {
                    report.joined_held += 1;
                    return hold(held);
                };
                if loops(envelope) == within {
                    return envelope.points.clone();
                }
                report.joined_loops += 1;
                let reader = LaneReader::new(vec![number.clone()], &envelope.points);
                let line = reader.replayed(&envelope.points, loops(envelope), within);
                if line.is_empty() { hold(held) } else { line }
            })
            .collect();
        // An end with no line of its own stands, and the other stops at it, as it does when they play.
        let stands = |number: usize| u8::from(own[number].filter(with_points).is_none());
        (whole.join_sent(&lines, stands), leader.region)
    } else {
        (
            Vec::new(),
            own.iter().flatten().next().and_then(|e| e.region),
        )
    };
    report.converted_points += points.len();
    let mut index = 0;
    clip.lanes.retain(|_| {
        index += 1;
        !found.contains(&Some(index - 1))
    });
    let lane = AutomationEnvelope {
        target: whole.arguments[0].clone(),
        points,
        region,
    };
    clip.lanes.insert(place, Lane::Envelope(lane));
}

/// Join the lanes of `clip` that landed on a control of `track` with one lane, where they came from
/// one with a lane each.
pub(super) fn join_landed(
    track: &Track,
    definitions: &Definitions,
    clip: &mut Clip,
    report: &mut EditReport,
) {
    for whole in wholes(track, definitions) {
        let joined = envelope_at(clip, &whole.arguments[0])
            .and_then(|index| clip.lanes[index].envelope()?.points.first())
            .is_some_and(|point| point.numbers().len() == whole.numbers.len());
        if !joined && takes_any(clip, &whole) {
            let held = stored(track, definitions, &whole);
            join_lanes(clip, &whole, &held, report);
        }
    }
}
