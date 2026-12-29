//! Shared atomic content write for regions, drawing and later recording.
use super::{
    Carried, EditReport, LaneContent, LaneKey, PointReplacement, RowWrite, joint_lanes, lane_list,
    lane_row, rehome,
};
use crate::model::*;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

pub(super) fn apply(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    range: Range<BeatTime>,
    lanes: Vec<(LaneKey, LaneContent)>,
    point_policy: PointReplacement,
    carried: Vec<Carried>,
) -> Result<EditReport, ModelError> {
    if range.start >= range.end {
        return Err(ModelError("replacement range must be nonempty".into()));
    }
    let mut seen = HashSet::new();
    // What the lane under each row holds, and its control's values for an empty one.
    let mut rows = HashMap::new();
    let mut several = HashMap::new();
    for (key, content) in &lanes {
        if !seen.insert(key) {
            return Err(ModelError("replacement names a lane more than once".into()));
        }
        match (key, content) {
            (LaneKey::Events(reference), LaneContent::Hits(hits)) => {
                if hits
                    .iter()
                    .any(|h| h.definition != *reference || !range.contains(&h.position))
                {
                    return Err(ModelError(
                        "replacement hits must match their lane and lie inside the range".into(),
                    ));
                }
                if !hits.windows(2).all(|w| w[0].position <= w[1].position) {
                    return Err(ModelError("replacement hits must be sorted".into()));
                }
            }
            (LaneKey::Message(key), LaneContent::Hits(hits)) => {
                if hits.iter().any(|h| {
                    h.definition != HitRef::Message(key.clone()) || !range.contains(&h.position)
                }) {
                    return Err(ModelError(
                        "replacement hits must match their lane and lie inside the range".into(),
                    ));
                }
                if !hits.windows(2).all(|w| w[0].position <= w[1].position) {
                    return Err(ModelError("replacement hits must be sorted".into()));
                }
            }
            (
                LaneKey::Envelope(target),
                LaneContent::Points(points)
                | LaneContent::WholePoints(_, points)
                | LaneContent::Row { points, .. },
            ) => {
                if points.iter().any(|p| !range.contains(&p.time)) {
                    return Err(ModelError(
                        "replacement points must lie inside the range".into(),
                    ));
                }
                if !points.windows(2).all(|w| w[0].time <= w[1].time) {
                    return Err(ModelError("replacement points must be sorted".into()));
                }
                // Validate incoming points before coalescing: an overwritten jump member
                // must not hide invalid values, curves or an oversized incoming jump.
                AutomationEnvelope::validate_points(points)?;
                if let Some(track) = project.track(track) {
                    if let LaneContent::Row { number, .. } = content {
                        let lane = track.lane_numbers(&project.definitions, target)?;
                        check_row(&lane, *number, points)?;
                        let held = joint_lanes::stored(track, &project.definitions, &lane);
                        let held = lane.numbers_of(&held, None);
                        rows.insert(target.clone(), (lane, held));
                    } else {
                        check_kind(track, &project.definitions, target, content)?;
                        if let Ok(lane) = track.lane_numbers(&project.definitions, target)
                            && lane.numbers.len() > 1
                        {
                            several.insert(target.clone(), lane);
                        }
                        track.validate_envelope_values(&project.definitions, target, points)?;
                    }
                }
            }
            _ => {
                return Err(ModelError(
                    "replacement content must match the lane kind".into(),
                ));
            }
        }
    }
    let mut report = EditReport::default();
    let clip = lane_list::get_clip(project, track, slot)?;
    // Clearing the last derived hit must leave its lane in place.
    lane_list::declare_events(clip);
    // Carried message lanes resolve by content, so two copied keys may land on one lane.
    let mut messages = HashSet::new();
    for (key, content) in lanes {
        match (key, content) {
            (LaneKey::Message(key), LaneContent::Hits(mut hits)) => {
                let key = match Carried::message(&carried, &key) {
                    // A copied lane with no hits here and no lane of its message in the clip
                    // has nothing to clear and nothing to add: adopting it would leave an
                    // empty lane nobody asked for.
                    Some(lane)
                        if hits.is_empty()
                            && !clip
                                .lanes
                                .iter()
                                .filter_map(Lane::message)
                                .any(|l| l.same_message(lane)) =>
                    {
                        continue;
                    }
                    Some(lane) => rehome::adopt_message(clip, lane),
                    None if clip
                        .lanes
                        .iter()
                        .filter_map(Lane::message)
                        .any(|l| l.key == key) =>
                    {
                        key
                    }
                    None => {
                        return Err(ModelError(
                            "the clip has no such message lane, and none was carried".into(),
                        ));
                    }
                };
                if !messages.insert(key.clone()) {
                    return Err(ModelError("replacement names a lane more than once".into()));
                }
                let lane = HitRef::Message(key);
                for hit in &mut hits {
                    hit.definition = lane.clone();
                }
                clip.events
                    .retain(|h| h.definition != lane || !range.contains(&h.position));
                clip.events.extend(hits);
            }
            (LaneKey::Events(definition), LaneContent::Hits(hits)) => {
                if !clip.lane_refs().contains(&definition) {
                    clip.lanes.push(Lane::Events(EventLane {
                        definition: definition.clone(),
                    }));
                }
                clip.events
                    .retain(|h| h.definition != definition || !range.contains(&h.position));
                clip.events.extend(hits);
            }
            (LaneKey::Envelope(target), content) => {
                let row = rows.remove(&target);
                let several = several.remove(&target);
                let index = match clip
                    .lanes
                    .iter()
                    .position(|l| l.envelope().is_some_and(|e| e.target == target))
                {
                    Some(index) => index,
                    None => {
                        clip.lanes.push(Lane::Envelope(AutomationEnvelope {
                            region: None,
                            target,
                            points: vec![],
                        }));
                        clip.lanes.len() - 1
                    }
                };
                let Lane::Envelope(envelope) = &mut clip.lanes[index] else {
                    unreachable!()
                };
                match (content, row) {
                    (LaneContent::Row { number, points }, Some((lane, held))) => {
                        let write = RowWrite {
                            number,
                            line: &points,
                            range: &range,
                            policy: point_policy,
                        };
                        let written = write.apply(&lane, &envelope.points, &held);
                        report.cornered_points += lane_row::cornered(&envelope.points, &written);
                        if lane.colour.is_some() {
                            report.wheel_fades += lane_row::rewheeled(&envelope.points, &written);
                        }
                        envelope.points = written;
                    }
                    (LaneContent::Points(points) | LaneContent::WholePoints(_, points), _) => {
                        let old = several.map(|lane| (lane, envelope.points.clone()));
                        point_policy.replace_points(&mut envelope.points, &range, points);
                        if let Some((lane, old)) = old {
                            let reader = lane.reader(&old);
                            reader.keep_ways(&old, &mut envelope.points);
                            if point_policy == PointReplacement::KeepEdges {
                                reader.keep_bends(&old, &mut envelope.points, &range);
                            }
                        }
                    }
                    _ => unreachable!("kinds checked above"),
                }
            }
            _ => unreachable!("kinds checked above"),
        }
    }
    clip.events.sort_by_key(|h| h.position);
    // edit::apply validates the whole candidate (refs, signatures, values and curves)
    // before publishing it. No definition adoption or value conformance here.
    Ok(report)
}

/// Refuse points that can't stand on the row of `lane` they are for.
fn check_row(lane: &LaneNumbers, number: usize, points: &[Breakpoint]) -> Result<(), ModelError> {
    let row = lane
        .numbers
        .get(number)
        .ok_or_else(|| ModelError("the lane has no such row".into()))?;
    let row = LaneNumbers {
        kind: None,
        numbers: vec![row.clone()],
        arguments: Vec::new(),
        colour: None,
    };
    row.check(points)
}

/// Refuse points whose control holds another kind of value than the lane on `target` does. Two
/// kinds can hold as many numbers and mean different things by them.
fn check_kind(
    track: &Track,
    definitions: &Definitions,
    target: &ArgumentRef,
    content: &LaneContent,
) -> Result<(), ModelError> {
    let Ok(lane) = track.lane_numbers(definitions, target) else {
        // Validation says why no lane can stand there.
        return Ok(());
    };
    let point = match content {
        LaneContent::WholePoints(kind, _) if lane.kind.is_some_and(|k| k.holds_as(*kind)) => {
            return Ok(());
        }
        LaneContent::WholePoints(kind, points) if !points.is_empty() => {
            format!("A {} point", kind.value_name())
        }
        LaneContent::Points(points)
            if lane.kind.is_some() && points.iter().any(|point| point.rest.is_empty()) =>
        {
            "A point of one number".into()
        }
        _ => return Ok(()),
    };
    let lane = match lane.kind {
        Some(kind) => format!("a {} lane", kind.value_name()),
        None => {
            let info = track.argument_info(definitions, target);
            let control = info.map_or(Control::Slider, |info| info.field().control);
            let control = match control {
                Control::Slider => "a slider",
                Control::Dial => "a dial",
                Control::NumberBox => "a number box",
                Control::Toggle => "a toggle",
                Control::Enum => "an enum",
                Control::Text => "a text",
                Control::Colour => "a colour",
            };
            format!("{control}'s lane")
        }
    };
    Err(ModelError(format!("{point} can't be pasted on {lane}")))
}

#[cfg(test)]
mod tests;
