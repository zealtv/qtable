//! Content clipboard and atomic region edits, shared by keys, menus and both canvases.
use super::*;
use crate::clip_shortcuts::Shortcut;
use crate::inspector::lane_model::{LaneModel, RowKind};
use qtable_engine::edit::{Carried, LaneContent, LaneKey, PointReplacement};
use qtable_engine::model::{LaneNumbers, LaneReader};
use std::ops::Range;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Clipboard {
    pub duration: u64,
    pub lanes: Vec<(LaneKey, LaneContent)>,
    /// Copied from a time range: each envelope's points start with the curve's value at the
    /// range start and end, at `duration`, with its value arriving at the range end.
    pub ranged: bool,
    /// The message lanes the copied hits name, as their own clip held them, so a paste into
    /// another clip lands each hit on the lane holding its message.
    pub carried: Vec<Carried>,
}

fn lane_key(identity: &lanes::Identity) -> LaneKey {
    match identity {
        lanes::Identity::Event(r) => LaneKey::Events(r.clone()),
        lanes::Identity::Message(k) => LaneKey::Message(k.clone()),
        lanes::Identity::Envelope(t) => LaneKey::Envelope(t.clone()),
    }
}
fn identity(key: &LaneKey) -> Option<lanes::Identity> {
    match key {
        LaneKey::Events(r) => Some(lanes::Identity::Event(r.clone())),
        LaneKey::Message(k) => Some(lanes::Identity::Message(k.clone())),
        LaneKey::Envelope(t) => Some(lanes::Identity::Envelope(t.clone())),
    }
}
/// What a copied lane's hits name in `clip`: a message lane resolves by its message, as the
/// engine lands it, so a copied key may name another lane there, or none.
fn landing(clip: &Clip, carried: &[Carried], key: &LaneKey) -> Option<HitRef> {
    let LaneKey::Message(copied) = key else {
        return hit_of(key);
    };
    let Some(lane) = carried.iter().find_map(|c| match c {
        Carried::Message(lane) if lane.key == *copied => Some(lane),
        _ => None,
    }) else {
        return hit_of(key);
    };
    clip.lanes
        .iter()
        .filter_map(qtable_engine::model::Lane::message)
        .find(|l| l.same_message(lane))
        .map(|l| HitRef::Message(l.key.clone()))
}
/// What the hits of a lane name: a Surface's event or a message lane; `None` for an envelope.
fn hit_of(key: &LaneKey) -> Option<HitRef> {
    match key {
        LaneKey::Events(r) => Some(HitRef::Event(r.clone())),
        LaneKey::Message(k) => Some(HitRef::Message(k.clone())),
        LaneKey::Envelope(_) => None,
    }
}
fn points(clip: &Clip, target: &ArgumentRef) -> Vec<Breakpoint> {
    clip.lanes
        .iter()
        .filter_map(|l| l.envelope())
        .find(|e| e.target == *target)
        .map(|e| e.points.clone())
        .unwrap_or_default()
}

/// What a lane on each argument of the clip's track holds, for reading it at a range edge; None
/// where the argument has none.
fn holds(app: &App, key: ClipKey) -> impl Fn(&ArgumentRef) -> Option<LaneNumbers> + '_ {
    let project = app.project();
    move |target| {
        let track = project.track(key.track)?;
        track.lane_numbers(&project.definitions, target).ok()
    }
}

pub(super) fn copy(
    clip: &Clip,
    selection: &content::Selection,
    grid: u64,
    holds: impl Fn(&ArgumentRef) -> Option<LaneNumbers>,
) -> Clipboard {
    let start = selection.range.start.ticks();
    let duration = if selection.picks.is_some() {
        // Picked hits have no duration. Give a lone pick one grid cell, as Live's note row.
        (selection
            .range
            .end
            .ticks()
            .saturating_sub(start)
            .saturating_sub(1)
            .saturating_add(grid))
        .max(1)
    } else {
        selection.range.end.ticks().saturating_sub(start)
    };
    let lanes: Vec<(LaneKey, LaneContent)> = selection
        .lanes
        .iter()
        .map(|id| {
            let value = match id {
                lanes::Identity::Event(_) | lanes::Identity::Message(_) => LaneContent::Hits(
                    selection
                        .hits
                        .iter()
                        .filter_map(|i| clip.events.get(*i))
                        .filter(|e| Some(&e.definition) == id.hit_ref().as_ref())
                        .map(|e| {
                            let mut e = e.clone();
                            e.position = BeatTime(e.position.ticks() - start);
                            e
                        })
                        .collect(),
                ),
                lanes::Identity::Envelope(t) if selection.picks.is_none() => {
                    holds(t).map_or(LaneContent::Points(Vec::new()), |lane| {
                        let points = points(clip, t);
                        let reader = lane.reader(&points);
                        LaneContent::of_lane(lane.kind, reader.range(&points, &selection.range))
                    })
                }
                lanes::Identity::Envelope(t) => {
                    let all = points(clip, t);
                    LaneContent::of_lane(
                        holds(t).and_then(|lane| lane.kind),
                        selection
                            .points
                            .iter()
                            .filter(|(target, _)| target == t)
                            .filter_map(|(_, i)| all.get(*i))
                            .map(|p| {
                                let mut p = p.clone();
                                p.time = BeatTime(p.time.ticks() - start);
                                p
                            })
                            .collect(),
                    )
                }
            };
            (lane_key(id), value)
        })
        .collect();
    let carried = clip
        .lanes
        .iter()
        .filter_map(qtable_engine::model::Lane::message)
        .filter(|m| {
            lanes
                .iter()
                .any(|(k, _)| *k == LaneKey::Message(m.key.clone()))
        })
        .map(|m| Carried::Message(m.clone()))
        .collect();
    Clipboard {
        duration,
        lanes,
        ranged: selection.picks.is_none(),
        carried,
    }
}

pub(super) fn submit(
    app: &mut App,
    key: ClipKey,
    range: Range<BeatTime>,
    (lanes, carried): (Vec<(LaneKey, LaneContent)>, Vec<Carried>),
    point_policy: PointReplacement,
    selection: content::Selection,
) {
    if replace(app, key, range, (lanes, carried), point_policy) {
        content::apply(app, selection);
    }
}

/// One `ReplaceRange` edit; whether it landed.
fn replace(
    app: &mut App,
    key: ClipKey,
    range: Range<BeatTime>,
    (lanes, carried): (Vec<(LaneKey, LaneContent)>, Vec<Carried>),
    point_policy: PointReplacement,
) -> bool {
    if lanes.is_empty() || range.is_empty() {
        return false;
    }
    run_edit(
        app,
        Command::Edit(ProjectEdit::EditLane {
            track: key.track,
            slot: key.slot,
            edit: LaneEdit::ReplaceRange {
                range,
                lanes,
                point_policy,
                carried,
            },
        }),
    )
}

fn point_policy(selection: &content::Selection) -> PointReplacement {
    if selection.picks.is_some() {
        PointReplacement::Exact
    } else {
        PointReplacement::KeepEdges
    }
}

/// Retain all unpicked items, including equal-time siblings. Range clears use the engine's
/// open envelope interior; picked items replace the exact half-open span.
fn deletion(
    clip: &Clip,
    selection: &content::Selection,
) -> (Range<BeatTime>, Vec<(LaneKey, LaneContent)>) {
    let picked = selection.picks.is_some();
    let range = selection.range.clone();
    let lanes = selection
        .lanes
        .iter()
        .map(|id| {
            let data = match id {
                lanes::Identity::Event(_) | lanes::Identity::Message(_) => LaneContent::Hits(
                    clip.events
                        .iter()
                        .enumerate()
                        .filter(|(i, e)| {
                            Some(&e.definition) == id.hit_ref().as_ref()
                                && range.contains(&e.position)
                                && !selection.hits.contains(i)
                        })
                        .map(|(_, e)| e.clone())
                        .collect(),
                ),
                lanes::Identity::Envelope(t) => LaneContent::Points(
                    points(clip, t)
                        .into_iter()
                        .enumerate()
                        .filter(|(i, p)| {
                            point_policy(selection).contains(&range, p.time)
                                && !(if picked {
                                    selection.points.contains(&(t.clone(), *i))
                                } else {
                                    p.time > selection.range.start && p.time < selection.range.end
                                })
                        })
                        .map(|(_, p)| p)
                        .collect(),
                ),
            };
            (lane_key(id), data)
        })
        .collect();
    (range, lanes)
}

pub(crate) fn shortcut(app: &mut App, command: Shortcut) {
    if !crate::detail_switch::clip_editor_shown(app)
        || !app.clip_view.editor.focused
        || app.pending_field.is_some()
    {
        return;
    }
    app.close_overlay();
    reconcile(app);
    let Some(selection) = app.clip_view.editor.content.clone() else {
        return;
    };
    let Some(clip) = clip_owned(app, selection.key) else {
        return;
    };
    match command {
        Shortcut::Copy | Shortcut::Cut if !selection.range.is_empty() => {
            let copied = copy(
                &clip,
                &selection,
                app.clip_view.editor.grid.ticks(),
                holds(app, selection.key),
            );
            app.clip_view.editor.clipboard = Some(copied);
            if command == Shortcut::Cut {
                delete(app, &clip, selection);
            }
        }
        Shortcut::Delete => delete(app, &clip, selection),
        Shortcut::Paste => {
            if let Some(copied) = app.clip_view.editor.clipboard.clone() {
                paste(app, selection.key, selection.range.start, copied, true);
            }
        }
        Shortcut::Duplicate if !selection.range.is_empty() => {
            let copied = copy(
                &clip,
                &selection,
                app.clip_view.editor.grid.ticks(),
                holds(app, selection.key),
            );
            let at = BeatTime(
                selection
                    .range
                    .start
                    .ticks()
                    .saturating_add(copied.duration),
            );
            paste(app, selection.key, at, copied, false);
        }
        _ => {}
    }
}
fn delete(app: &mut App, clip: &Clip, selection: content::Selection) {
    if selection.range.is_empty() {
        return;
    }
    let policy = point_policy(&selection);
    let (range, lanes) = deletion(clip, &selection);
    let marker = content::Selection::time(
        selection.key,
        selection.range.start..selection.range.start,
        selection.lanes,
    );
    submit(app, selection.key, range, (lanes, vec![]), policy, marker);
}
/// Whether it landed.
pub(super) fn paste(
    app: &mut App,
    key: ClipKey,
    at: BeatTime,
    mut copied: Clipboard,
    remap: bool,
) -> bool {
    let Some(end) = at.ticks().checked_add(copied.duration).map(BeatTime) else {
        return false;
    };
    let events_only = app
        .clip_view
        .editor
        .views
        .choice(app.project(), key.track, key.id)
        .tab
        == super::super::lane_view::EditorTab::Events;
    if events_only {
        copied.lanes.retain(|(key, _)| hit_of(key).is_some());
        if copied.lanes.is_empty() {
            app.status.show(
                "Events can only paste event hits",
                crate::status::Severity::Notice,
            );
            return false;
        }
    }
    let one = app
        .clip_view
        .editor
        .views
        .choice(app.project(), key.track, key.id)
        .one_lane()
        .cloned();
    let Some(clip) = clip_owned(app, key) else {
        return false;
    };
    if one.is_none() {
        copied.lanes.retain(|(key, _)| {
            !clip
                .lanes
                .iter()
                .filter_map(|l| l.envelope())
                .any(|e| e.region.is_some() && *key == LaneKey::Envelope(e.target.clone()))
        });
        if copied.lanes.is_empty() {
            app.status.show(
                "Unlinked lanes can only be pasted in their One lane view",
                crate::status::Severity::Notice,
            );
            return false;
        }
    }
    if remap
        && copied.lanes.len() == 1
        && let (Some(target), LaneKey::Envelope(_)) = (one, &copied.lanes[0].0)
        && copied.lanes[0].1.points().is_some()
    {
        copied.lanes[0].0 = LaneKey::Envelope(target);
    }
    // Plain numbers on a lane of several go to the row last pressed.
    let holds_there = holds(app, key);
    for (lane, data) in &mut copied.lanes {
        if let (LaneKey::Envelope(target), LaneContent::Points(points)) = (lane, &mut *data)
            && points.iter().all(|point| point.rest.is_empty())
            && let Some(there) = holds_there(target).filter(|there| there.kind.is_some())
        {
            *data = LaneContent::Row {
                number: app.clip_view.editor.row.min(there.numbers.len() - 1),
                points: std::mem::take(points),
            };
        }
    }
    drop(holds_there);
    for (_, data) in &mut copied.lanes {
        match data {
            LaneContent::Hits(hits) => {
                for h in hits {
                    h.position = BeatTime(h.position.ticks().saturating_add(at.ticks()));
                }
            }
            LaneContent::Points(points)
            | LaneContent::WholePoints(_, points)
            | LaneContent::Row { points, .. } => {
                for p in points {
                    p.time = BeatTime(p.time.ticks().saturating_add(at.ticks()));
                }
            }
        }
    }
    // A range copy ends on its own last value, so the write reaches one tick past the end and
    // puts back what stood there, as Draw Mode's steps do.
    let reach = copied.ranged
        && copied.lanes.iter().any(|(_, data)| {
            data.points()
                .and_then(|points| points.last())
                .is_some_and(|p| p.time == end)
        });
    if copied.ranged {
        let holds = holds(app, key);
        for (lane, data) in &mut copied.lanes {
            match (lane, data) {
                (
                    LaneKey::Envelope(target),
                    LaneContent::Points(incoming) | LaneContent::WholePoints(_, incoming),
                ) => {
                    let existing = points(&clip, target);
                    if let Some(lane) = holds(target) {
                        lane.reader(&existing)
                            .seam(&existing, incoming, at..end, reach);
                    }
                }
                (
                    LaneKey::Envelope(target),
                    LaneContent::Row {
                        number,
                        points: incoming,
                    },
                ) => {
                    if let Some(lane) = holds(target) {
                        let line = lane.split(&points(&clip, target)).swap_remove(*number);
                        LaneReader::new(vec![lane.numbers[*number].clone()], &line).seam(
                            &line,
                            incoming,
                            at..end,
                            reach,
                        );
                    }
                }
                (lane, LaneContent::Hits(hits)) if reach => {
                    // What stands at the end on the lane this copy lands on, named as the copy
                    // names it; a lane the clip lacks has nothing there to keep.
                    let (Some(here), Some(copied)) =
                        (landing(&clip, &copied.carried, lane), hit_of(lane))
                    else {
                        continue;
                    };
                    hits.extend(
                        clip.events
                            .iter()
                            .filter(|e| e.definition == here && e.position == end)
                            .map(|e| Event {
                                definition: copied.clone(),
                                ..e.clone()
                            }),
                    )
                }
                _ => {}
            }
        }
    }
    let range = if reach {
        at..BeatTime(end.ticks() + 1)
    } else {
        at..end
    };
    let copied_keys: Vec<_> = copied.lanes.iter().map(|(k, _)| k.clone()).collect();
    let carried = copied.carried.clone();
    if replace(
        app,
        key,
        range,
        (copied.lanes, copied.carried),
        PointReplacement::KeepEdges,
    ) {
        // Select the lanes the paste landed on, found by message after the edit: a copied key
        // may name another lane here, or a lane the paste added under a fresh key.
        let Some(clip) = clip_owned(app, key) else {
            return false;
        };
        let lanes = copied_keys
            .iter()
            .filter_map(|k| match k {
                LaneKey::Message(_) => match landing(&clip, &carried, k)? {
                    HitRef::Message(key) => Some(lanes::Identity::Message(key)),
                    HitRef::Event(_) => None,
                },
                _ => identity(k),
            })
            .collect();
        content::apply(app, content::Selection::time(key, at..end, lanes));
        return true;
    }
    false
}

/// Pixel deltas become content deltas once, shared by preview and release. The earliest
/// selected time limits a leftward move; vertical movement uses each parameter's own scale.
pub(crate) fn deltas(
    selection: &content::Selection,
    gesture: &content::Move,
    grid: Grid,
    command: bool,
) -> (i64, f64) {
    let dx = gesture.to.x - gesture.from.x;
    let dy = gesture.to.y - gesture.from.y;
    let start = selection.range.start.ticks() as f64;
    let step = if command { 1 } else { grid.ticks() } as f64;
    let at = if dx.abs() < super::super::point_gesture::DRAG_THRESHOLD {
        start
    } else {
        ((start + f64::from(dx) * gesture.time_scale) / step).round() * step
    };
    (
        (at.max(0.0) - start).clamp(i64::MIN as f64, i64::MAX as f64) as i64,
        if dy.abs() < super::super::point_gesture::DRAG_THRESHOLD {
            0.0
        } else {
            -f64::from(dy) * gesture.value_scale
        },
    )
}
fn shifted(at: BeatTime, delta: i64) -> BeatTime {
    BeatTime(at.ticks().saturating_add_signed(delta))
}

/// Build one union write, preserving unselected content between the old and new spans.
/// `preview` returns the very same replacement lists the release will send to the engine.
pub(crate) fn move_plan(
    model: &LaneModel,
    clip: &Clip,
    selection: &content::Selection,
    gesture: &content::Move,
    grid: Grid,
    command: bool,
) -> (
    Range<BeatTime>,
    Vec<(LaneKey, LaneContent)>,
    content::Selection,
) {
    plan_move(
        model,
        clip,
        selection,
        deltas(selection, gesture, grid, command),
        gesture.copy,
        gesture.row,
    )
}

fn plan_move(
    model: &LaneModel,
    clip: &Clip,
    selection: &content::Selection,
    (dt, dv): (i64, f64),
    copy: bool,
    row_pressed: usize,
) -> (
    Range<BeatTime>,
    Vec<(LaneKey, LaneContent)>,
    content::Selection,
) {
    let source = &selection.range;
    let dest = shifted(source.start, dt)..shifted(source.end, dt);
    let mut range = source.start.min(dest.start)..source.end.max(dest.end);
    // Preserve the established time-range move rule; picked items need no margin.
    if selection.picks.is_none() {
        range.start = BeatTime(range.start.ticks().saturating_sub(1));
    }
    // A figure's last point stands at the end, beside the lane's own there.
    if selection.lanes.iter().any(|lane| selection.figure_on(lane)) {
        range.end = BeatTime(range.end.ticks().saturating_add(1));
    }
    // A time selection writes its envelopes whole. A write of a range alone keeps what stands at its start,
    // and would leave a second point at the start of the clip.
    let written = move_range(clip, selection, &range);
    let data = selection
        .lanes
        .iter()
        .map(|id| {
            let data = match id {
                lanes::Identity::Event(_) | lanes::Identity::Message(_) => {
                    let r = id.hit_ref();
                    let mut hits: Vec<_> = clip
                        .events
                        .iter()
                        .enumerate()
                        .filter(|(i, e)| {
                            Some(&e.definition) == r.as_ref()
                                && written.contains(&e.position)
                                && (copy || !selection.hits.contains(i))
                                && !dest.contains(&e.position)
                        })
                        .map(|(_, e)| e.clone())
                        .collect();
                    hits.extend(
                        selection
                            .hits
                            .iter()
                            .filter_map(|i| clip.events.get(*i))
                            .filter(|e| Some(&e.definition) == r.as_ref())
                            .map(|e| {
                                let mut e = e.clone();
                                e.position = shifted(e.position, dt);
                                e
                            }),
                    );
                    hits.sort_by_key(|e| e.position);
                    LaneContent::Hits(hits)
                }
                lanes::Identity::Envelope(t) => {
                    let all = points(clip, t);
                    let Some(row) = model.rows.iter().find_map(|r| match &r.kind {
                        RowKind::Envelope(e) if e.target == *t => Some(e),
                        _ => None,
                    }) else {
                        return (lane_key(id), LaneContent::Points(vec![]));
                    };
                    // An up or down drag changes the number of the row it is in, or by a span's band both.
                    let count = row.row.lane.numbers.len();
                    let numbers = match row_pressed {
                        band if row.row.banded() && band == count => 0..count,
                        number if number < count => number..number + 1,
                        _ => 0..1,
                    };
                    let row = row.on(numbers.start);
                    let reader = row.row.lane.reader(&all);
                    // The line within a time selection is cut out of the lane at its two ends.
                    let line = selection.whole_ends(id) && !selection.figure_on(id);
                    let chosen: Vec<_> = if line {
                        let mut line = reader.range(&all, source);
                        for point in &mut line {
                            point.time = BeatTime(source.start.ticks() + point.time.ticks());
                        }
                        line
                    } else {
                        let points = all.iter().enumerate();
                        points
                            .filter(|(i, _)| selection.points.contains(&(t.clone(), *i)))
                            .map(|(_, p)| p.clone())
                            .collect()
                    };
                    // They move as one figure, so the first to reach the range stops them, or the first of
                    // one end of a span to reach the other end.
                    let room = |point: &Breakpoint, number| match numbers.len() {
                        1 => row.row.lane.room(point, number),
                        _ => [row.min, row.max],
                    };
                    let mut delta = dv * (row.max - row.min);
                    for point in &chosen {
                        for number in numbers.clone() {
                            let [least, most] = room(point, number);
                            let at = point.number(number);
                            delta = delta.min(most - at).max(least - at);
                        }
                    }
                    let lane = row.lane(
                        super::super::point_gesture::Plot {
                            left: 0.0,
                            width: 1.0,
                            top: 0.0,
                            height: 1.0,
                        },
                        clip.end,
                        1,
                    );
                    let moved = |p: &Breakpoint| {
                        let mut p = p.clone();
                        p.time = shifted(p.time, dt);
                        for number in numbers.clone() {
                            let [least, most] = room(&p, number);
                            let to = lane.quantise(p.number(number) + delta);
                            *p.number_mut(number) = to.clamp(least, most);
                        }
                        p
                    };
                    if line {
                        let left = if copy {
                            all.clone()
                        } else {
                            let [mut before, after] = outside(&row.row.lane, &all, source);
                            // With no point within, the gap goes round the wheel as the line there did.
                            if row.row.lane.colour.is_some()
                                && let (Some(cut), [first, _]) = (before.last_mut(), &chosen[..])
                            {
                                cut.way = first.way;
                            }
                            [before, after].concat()
                        };
                        let [before, after] = outside(&row.row.lane, &left, &dest);
                        let whole = before.into_iter().chain(chosen.iter().map(moved));
                        let whole = joined(whole.chain(after), &written);
                        return (lane_key(id), LaneContent::Points(whole));
                    }
                    let mut result: Vec<_> = all
                        .iter()
                        .enumerate()
                        .filter(|(i, p)| {
                            point_policy(selection).contains(&range, p.time)
                                && (copy || !selection.points.contains(&(t.clone(), *i)))
                                && !(p.time > dest.start && p.time < dest.end)
                        })
                        .map(|(_, p)| p.clone())
                        .collect();
                    result.extend(chosen.iter().map(moved));
                    // A figure's last point arrives there, so it comes before what the lane leaves with.
                    if selection.figure_on(id)
                        && !chosen.is_empty()
                        && result.last().is_some_and(|p| p.time == dest.end)
                        && let Some(last) = result.pop()
                    {
                        result.insert(0, last);
                    }
                    result.sort_by_key(|p| p.time);
                    if selection.picks.is_none() {
                        let mut whole = all.clone();
                        PointReplacement::KeepEdges.replace_points(&mut whole, &range, result);
                        reader.keep_bends(&all, &mut whole, &range);
                        if range.start == BeatTime(0) && !row.row.banded() && count == 1 {
                            only_last_at_the_start(&mut whole);
                        }
                        result = whole;
                    }
                    LaneContent::Points(result)
                }
            };
            (lane_key(id), data)
        })
        .collect();
    let mut next = content::Selection::time(selection.key, dest.clone(), selection.lanes.clone());
    next.figure = selection.figure.clone();
    next.short = selection.short.clone();
    if let Some(picks) = &selection.picks {
        next.picks = Some(
            picks
                .iter()
                .map(|pick| {
                    let time = shifted(pick.time, dt);
                    let preceding = picks
                        .iter()
                        .filter(|p| {
                            p.lane == pick.lane && p.time == pick.time && p.ordinal < pick.ordinal
                        })
                        .count();
                    // Destination boundary points survive and sort before the moved picks. Event
                    // destinations are half-open and are overwritten, so their ordinal starts at zero.
                    let retained = match &pick.lane {
                        lanes::Identity::Event(_) | lanes::Identity::Message(_) => 0,
                        lanes::Identity::Envelope(t) => points(clip, t)
                            .iter()
                            .enumerate()
                            .filter(|(i, p)| {
                                p.time == time
                                    && !(p.time > dest.start && p.time < dest.end)
                                    && (copy || !selection.points.contains(&(t.clone(), *i)))
                            })
                            .count(),
                    };
                    content::Item {
                        lane: pick.lane.clone(),
                        time,
                        ordinal: retained + preceding,
                    }
                })
                .collect(),
        );
    }
    (written, data, next)
}

/// The range that moving `selection` writes: `range`, or for a time selection with envelopes in it all that
/// those hold too.
fn move_range(
    clip: &Clip,
    selection: &content::Selection,
    range: &Range<BeatTime>,
) -> Range<BeatTime> {
    let targets = selection.lanes.iter().filter_map(|lane| match lane {
        lanes::Identity::Envelope(target) if selection.picks.is_none() => Some(target),
        _ => None,
    });
    let last = targets.map(|target| points(clip, target).last().map(|point| point.time));
    // One tick past the last, and past the end of what moves, where the line within has a point.
    let end = last.max().map(|last| last.max(Some(range.end)));
    match end.flatten() {
        Some(end) => BeatTime(0)..BeatTime(end.ticks().saturating_add(1)),
        None => range.clone(),
    }
}

/// What `lane` holds before `range` and after it, each up to a point of its own at that end. Before the start
/// of the clip there is nothing.
fn outside(
    lane: &LaneNumbers,
    points: &[Breakpoint],
    range: &Range<BeatTime>,
) -> [Vec<Breakpoint>; 2] {
    let reader = lane.reader(points);
    let edge = |time| reader.edge(points, time);
    let before = points.iter().filter(|p| p.time < range.start).cloned();
    let start = edge(range.start).filter(|_| range.start > BeatTime(0));
    let mut before: Vec<_> = before.chain(start.map(|start| start.arriving)).collect();
    // Part of the long way round the wheel is often the short way.
    reader.keep_ways(points, &mut before);
    let after = points.iter().filter(|p| p.time > range.end).cloned();
    let end = edge(range.end).map(|end| end.leaving);
    [before, end.into_iter().chain(after).collect()]
}

/// `points`, in order, with one alone where two at one time are the same.
fn joined(
    points: impl IntoIterator<Item = Breakpoint>,
    range: &Range<BeatTime>,
) -> Vec<Breakpoint> {
    let mut joined = Vec::new();
    PointReplacement::KeepEdges.replace_points(&mut joined, range, points);
    joined
}

/// Nothing arrives at the start of a clip, so of the points there only the last is heard.
fn only_last_at_the_start(points: &mut Vec<Breakpoint>) {
    let there = points.partition_point(|point| point.time == BeatTime(0));
    points.drain(..there.saturating_sub(1));
}

/// How the write of a move replaces points: with the very ones it holds.
const MOVED: PointReplacement = PointReplacement::Exact;

pub(super) fn commit_move(app: &mut App, gesture: content::Move) {
    if !active(app, gesture.key) || gesture.revision != app.project_revision() || !gesture.moved {
        return;
    }
    let Some(selection) = app
        .clip_view
        .editor
        .content
        .clone()
        .filter(|s| s.key == gesture.key)
    else {
        return;
    };
    if deltas(
        &selection,
        &gesture,
        app.clip_view.editor.grid,
        app.clip_view.editor.command_down,
    ) == (0, 0.0)
        && !gesture.copy
    {
        return;
    }
    let Some(clip) = clip_owned(app, gesture.key) else {
        return;
    };
    let model = LaneModel::build(app.project(), gesture.key.track, &clip);
    let (range, lanes, next) = move_plan(
        &model,
        &clip,
        &selection,
        &gesture,
        app.clip_view.editor.grid,
        app.clip_view.editor.command_down,
    );
    submit(app, gesture.key, range, (lanes, vec![]), MOVED, next);
}

/// Single-hit legacy canvas messages join the same transaction path.
pub(super) fn move_hit(app: &mut App, target: HitTarget, at: BeatTime, copy: bool) {
    if !valid_target(app, target) {
        return;
    }
    let Some(clip) = clip_owned(app, target.key) else {
        return;
    };
    app.clip_view
        .editor
        .select_hit(&clip, target.key, Some(target.index));
    let from = clip.events[target.index].position.ticks();
    let selection = app.clip_view.editor.content.clone().unwrap();
    let dt = (i128::from(at.ticks()) - i128::from(from))
        .clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
    let model = LaneModel::build(app.project(), target.key.track, &clip);
    let (range, lanes, next) = plan_move(&model, &clip, &selection, (dt, 0.0), copy, 0);
    submit(app, target.key, range, (lanes, vec![]), MOVED, next);
}

/// Apply the planned transaction to presentation copies only. Stale gestures never preview.
pub(crate) fn preview(
    model: &LaneModel,
    clip: &Clip,
    selection: &content::Selection,
    gesture: &content::Move,
    grid: Grid,
    command: bool,
) -> (Clip, LaneModel, content::Selection) {
    let (range, data, mut next) = move_plan(model, clip, selection, gesture, grid, command);
    let mut clip = clip.clone();
    for (key, data) in data {
        match (key, data) {
            (lane, LaneContent::Hits(hits)) => {
                let r = hit_of(&lane);
                clip.events
                    .retain(|e| Some(&e.definition) != r.as_ref() || !range.contains(&e.position));
                clip.events.extend(hits);
            }
            (
                LaneKey::Envelope(t),
                LaneContent::Points(points) | LaneContent::WholePoints(_, points),
            ) => {
                if let Some(e) = clip
                    .lanes
                    .iter_mut()
                    .filter_map(|l| match l {
                        qtable_engine::model::Lane::Envelope(e) => Some(e),
                        _ => None,
                    })
                    .find(|e| e.target == t)
                {
                    MOVED.replace_points(&mut e.points, &range, points);
                }
            }
            _ => unreachable!(),
        }
    }
    clip.events.sort_by_key(|e| e.position);
    next.resolve(&clip);
    let mut model = model.clone();
    for row in &mut model.rows {
        if let RowKind::Envelope(e) = &mut row.kind {
            std::rc::Rc::make_mut(e).points = points(&clip, &e.target);
        }
    }
    (clip, model, next)
}

#[cfg(test)]
pub(in crate::inspector) mod tests;
