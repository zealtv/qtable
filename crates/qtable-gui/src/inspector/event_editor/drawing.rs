//! Draw Mode's commits: each finished stroke becomes exactly one `LaneEdit::ReplaceRange`.
use super::*;
use crate::inspector::draw::Replacement;
use crate::inspector::lane_model::EnvelopeRow;
use crate::inspector::pad_stroke::Drawn;
use crate::status::Severity;
use qtable_engine::edit::{LaneContent, LaneKey, PointReplacement};
use qtable_engine::model::{HitValues, OscArgument, Project};
use std::ops::Range;

/// A finished stroke, at the clip and revision it was started against.
#[derive(Debug, Clone)]
pub(crate) enum Draw {
    Points {
        lane: PointTarget,
        replacement: Replacement,
    },
    /// Whole points, drawn on the control at the left of the lane.
    Places {
        lane: PointTarget,
        drawn: Drawn,
    },
    /// A stroke there that began where the clip ends.
    NoRoom(PointTarget),
    Hits {
        key: ClipKey,
        revision: u64,
        lane: HitRef,
        span: Range<BeatTime>,
        positions: Vec<BeatTime>,
    },
    Erase(HitTarget),
}

fn current(app: &App, key: ClipKey, revision: u64) -> bool {
    crate::detail_switch::clip_editor_shown(app)
        && active(app, key)
        && revision == app.project_revision()
}

/// Whether it landed.
fn replace(
    app: &mut App,
    key: ClipKey,
    range: Range<BeatTime>,
    lane: (LaneKey, LaneContent),
) -> bool {
    run_edit(
        app,
        Command::Edit(ProjectEdit::EditLane {
            track: key.track,
            slot: key.slot,
            edit: LaneEdit::ReplaceRange {
                range,
                lanes: vec![lane],
                point_policy: PointReplacement::KeepEdges,
                carried: Vec::new(),
            },
        }),
    )
}

pub(super) fn commit(app: &mut App, draw: Draw) {
    match draw {
        Draw::Points { lane, replacement } => {
            let known = app.project().track(lane.key.track).is_some_and(|t| {
                t.argument_spec(&app.project().definitions, &lane.target)
                    .is_some()
            });
            if current(app, lane.key, lane.revision) && known {
                let row = EnvelopeRow::of_argument(app.project(), lane.key.track, &lane.target);
                let row = app.clip_view.editor.pressed_row(&row);
                let content = row.content(replacement.points);
                let lane_key = LaneKey::Envelope(lane.target);
                replace(app, lane.key, replacement.range, (lane_key, content));
            }
        }
        Draw::Places { lane, drawn } if current(app, lane.key, lane.revision) => {
            let project = app.project();
            let track = project.track(lane.key.track);
            let numbers = track.map(|t| t.lane_numbers(&project.definitions, &lane.target));
            if let Some(Ok(numbers)) = numbers {
                let content = LaneContent::of_lane(numbers.kind, drawn.points);
                let filled = lanes::Identity::Envelope(lane.target.clone());
                let lane_key = LaneKey::Envelope(lane.target);
                let (start, cut) = (drawn.range.start, drawn.cut);
                if replace(app, lane.key, drawn.range, (lane_key, content)) {
                    // Over a time selection it is one thing there, as a figure is.
                    let before = app.clip_view.editor.content.clone();
                    let over = |s: &content::Selection| {
                        s.range.start == start && s.lanes.contains(&filled)
                    };
                    if before.as_ref().is_some_and(over) {
                        content::filled(app, before.as_ref(), vec![filled]);
                    }
                    if cut {
                        app.status.show(
                            "The clip ended first: the stroke's end was left out. Select time first to fit it all",
                            Severity::Notice,
                        );
                    }
                }
            }
        }
        Draw::NoRoom(lane) if current(app, lane.key, lane.revision) => app.status.show(
            "The clip ends where the stroke began. Select time first to fit it in",
            Severity::Notice,
        ),
        Draw::Hits {
            key,
            revision,
            lane,
            span,
            positions,
        } if current(app, key, revision) => {
            let Some(clip) = clip_owned(app, key) else {
                return;
            };
            let mut hits: Vec<Event> = clip
                .events
                .iter()
                .filter(|e| e.definition == lane && span.contains(&e.position))
                .cloned()
                .collect();
            // Each new hit copies from the nearest earlier hit, the ones just painted included.
            let mut known = clip.events.clone();
            for position in positions {
                let event = Event {
                    position,
                    arguments: new_arguments(app.project(), key.track, &known, &lane, position),
                    definition: lane.clone(),
                    variables: Default::default(),
                    chance: qtable_engine::model::Chance::ALWAYS,
                };
                known.push(event.clone());
                hits.push(event);
            }
            hits.sort_by_key(|e| e.position);
            replace(app, key, span, (lane_key(lane), LaneContent::Hits(hits)));
        }
        Draw::Erase(target) if hits::valid_target(app, target) => {
            let Some(clip) = clip_owned(app, target.key) else {
                return;
            };
            let Some(gone) = clip.events.get(target.index) else {
                return;
            };
            let lane = gone.definition.clone();
            let at = gone.position;
            let rest: Vec<Event> = clip
                .events
                .iter()
                .enumerate()
                .filter(|(i, e)| *i != target.index && e.definition == lane && e.position == at)
                .map(|(_, e)| e.clone())
                .collect();
            content::clear(&mut app.clip_view.editor);
            replace(
                app,
                target.key,
                at..BeatTime(at.ticks() + 1),
                (lane_key(lane), LaneContent::Hits(rest)),
            );
        }
        _ => {}
    }
}

/// The lane a hit edit addresses: a Surface's event, or a message lane by its key.
pub(super) fn lane_key(lane: HitRef) -> LaneKey {
    match lane {
        HitRef::Event(event) => LaneKey::Events(event),
        HitRef::Message(key) => LaneKey::Message(key),
    }
}

/// The arguments of a new hit at `position`: those of the lane's nearest earlier hit, as Live
/// reuses the last velocity, or else its event's field defaults. A hit holds none where its
/// owner holds the message (a message lane, or an event that keeps its own values).
pub(super) fn new_arguments(
    project: &Project,
    track: TrackId,
    events: &[Event],
    lane: &HitRef,
    position: BeatTime,
) -> Vec<OscArgument> {
    let HitRef::Event(event) = lane else {
        return Vec::new();
    };
    events
        .iter()
        .filter(|e| e.definition == *lane && e.position <= position)
        .max_by_key(|e| e.position)
        .map_or_else(
            || {
                project
                    .track(track)
                    .and_then(|t| t.event(&project.definitions, event))
                    .map(|(_, info)| match info.values {
                        HitValues::OnHit(fields) => {
                            fields.iter().map(|field| field.default.clone()).collect()
                        }
                        HitValues::OnEvent(_) | HitValues::OnLane(_) => Vec::new(),
                    })
                    .unwrap_or_default()
            },
            |e| e.arguments.clone(),
        )
}

#[cfg(test)]
mod tests;

/// Unattended capture: Draw Mode on, and for `steps` or `hits` a real stroke committed through
/// the ordinary action handler.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn capture(app: &mut App, scenario: &str) {
    use crate::inspector::draw::{HitStroke, Outcome, Painting};
    use crate::inspector::lane_model::{LaneModel, RowKind};
    use crate::inspector::point_gesture::Keys;
    use iced::Point;
    reconcile(app);
    app.clip_view.editor.draw.on = true;
    let Some((track, slot, id)) = app.clip_view.editor.owner else {
        return;
    };
    let key = ClipKey {
        track,
        slot,
        id,
        epoch: app.clip_view.editor.epoch,
    };
    let Some(clip) = clip_owned(app, key) else {
        return;
    };
    let model = LaneModel::build(app.project(), track, &clip);
    let revision = app.project_revision();
    let draw = match scenario {
        "steps" => model.rows.iter().find_map(|row| {
            let RowKind::Envelope(e) = &row.kind else {
                return None;
            };
            let plot = crate::inspector::point_gesture::Plot {
                left: 0.0,
                width: 400.0,
                top: 0.0,
                height: 100.0,
            };
            let lane = e.lane(plot, clip.length(), 240);
            let keys = Keys::default();
            let at =
                |cell: f32, fraction: f32| Point::new(cell * 25.0 + 5.0, 100.0 * (1.0 - fraction));
            let mut painting = Painting::envelope(&lane, e.threshold, keys, at(0.0, 0.3));
            for (cell, fraction) in [
                (1.0, 0.3),
                (2.0, 0.8),
                (3.0, 0.8),
                (4.0, 0.5),
                (5.0, 0.1),
                (6.0, 0.9),
            ] {
                painting.push(Some(&lane), at(cell, fraction), 0.0, keys);
            }
            let Some(Outcome::Points(replacement)) = painting.finish() else {
                return None;
            };
            Some(Draw::Points {
                lane: PointTarget {
                    key,
                    revision,
                    target: e.target.clone(),
                },
                replacement,
            })
        }),
        "hits" => model.rows.iter().find_map(|row| {
            let RowKind::Event { reference, .. } = &row.kind else {
                return None;
            };
            let existing = clip
                .events
                .iter()
                .filter(|e| &e.definition == reference)
                .map(|e| e.position);
            let stroke = HitStroke::new(240, clip.length(), existing);
            let mut painting = Painting::hits(stroke, 1930.0, None, Point::ORIGIN);
            painting.push(None, Point::new(200.0, 0.0), 3100.0, Keys::default());
            let Some(Outcome::Hits { span, positions }) = painting.finish() else {
                return None;
            };
            Some(Draw::Hits {
                key,
                revision,
                lane: reference.clone(),
                span,
                positions,
            })
        }),
        _ => None,
    };
    if let Some(draw) = draw {
        commit(app, draw);
    }
    crate::detail_switch::focus(app, crate::detail_switch::View::Clip);
}
