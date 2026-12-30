//! The content half of the editor selection. Ranges resolve items afresh after edits;
//! individual picks use lane identity, time and equal-time ordinal, never a lasting index.
use super::*;
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Item {
    pub lane: lanes::Identity,
    pub time: BeatTime,
    pub ordinal: usize,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Selection {
    pub key: ClipKey,
    pub range: Range<BeatTime>,
    pub lanes: Vec<lanes::Identity>,
    /// None is a time selection (including the empty insert marker); Some is explicit picks.
    pub picks: Option<Vec<Item>>,
    pub hits: Vec<usize>,
    pub points: Vec<(ArgumentRef, usize)>,
    /// What a figure has just been put into this time selection, if one has.
    pub figure: Option<Figure>,
    /// Its lanes that a time selection takes short of its end: a path's, but for a figure on it, and one
    /// that holds each value to the next point. Of any other envelope both ends are inside (`whole_ends`).
    pub short: Vec<lanes::Identity>,
}

/// The paths that a figure, a shape or a stroke fills over a time selection. On these lanes the selection
/// holds what went in as one thing: the point at its end too, and not the lane's own point that leads into
/// it. A hand on the box around it then sizes all of it (decided 2026-12-28). What copy, delete and paste
/// take goes by the range, as ever.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Figure {
    lanes: Vec<lanes::Identity>,
    /// The set's content when it went in (`Engine::content_id`), which counts up but for an undo.
    since: u64,
    /// An undo has taken it out again; a redo brings it back.
    undone: bool,
}

impl Selection {
    pub(crate) fn time(key: ClipKey, range: Range<BeatTime>, lanes: Vec<lanes::Identity>) -> Self {
        Self {
            key,
            range,
            lanes,
            picks: None,
            hits: vec![],
            points: vec![],
            figure: None,
            short: vec![],
        }
    }
    /// Whether both ends of a time selection count as inside on `lane`, as in Live (decided 2026-12-30): the
    /// line within has a point of its own at each end, and what is outside keeps its shape.
    pub(crate) fn whole_ends(&self, lane: &lanes::Identity) -> bool {
        self.picks.is_none()
            && !self.range.is_empty()
            && matches!(lane, lanes::Identity::Envelope(_))
            && (self.figure_on(lane) || !self.short.contains(lane))
    }
    /// Finds which of its lanes are `short`.
    fn note_short(&mut self, project: &qtable_engine::model::Project) {
        let track = project.track(self.key.track);
        let holds = |target| track?.lane_numbers(&project.definitions, target).ok();
        let short = self.lanes.iter().filter(|lane| {
            let lanes::Identity::Envelope(target) = lane else {
                return false;
            };
            holds(target).is_some_and(|lane| {
                let kind = lane.kind.map(super::super::lane_kind::of);
                let held = |number: &qtable_engine::model::LaneNumber| {
                    number.axis == qtable_engine::model::Axis::Discrete
                };
                kind.is_some_and(|kind| kind.figures().is_some()) || lane.numbers.iter().all(held)
            })
        });
        self.short = short.cloned().collect();
    }
    /// Whether what stands on `lane` is held as one figure.
    pub(crate) fn figure_on(&self, lane: &lanes::Identity) -> bool {
        let figure = self.figure.as_ref().filter(|figure| !figure.undone);
        self.picks.is_none() && figure.is_some_and(|figure| figure.lanes.contains(lane))
    }
    /// Those of `all` that a time selection holds.
    fn within<'a>(&'a self, all: &'a [(Item, usize)]) -> impl Iterator<Item = &'a (Item, usize)> {
        all.iter().enumerate().filter_map(|(place, found)| {
            let (item, _) = found;
            let held = if !self.lanes.contains(&item.lane) {
                false
            } else if !self.whole_ends(&item.lane) {
                self.range.contains(&item.time)
            } else if item.time == self.range.start {
                // Of a jump there, the side that leaves is inside.
                all.get(place + 1)
                    .is_none_or(|(next, _)| (&next.lane, next.time) != (&item.lane, item.time))
            } else if item.time == self.range.end {
                // And here the side that arrives.
                item.ordinal == 0
            } else {
                self.range.contains(&item.time)
            };
            held.then_some(found)
        })
    }
    pub(crate) fn items(clip: &Clip) -> Vec<(Item, usize)> {
        let mut all = vec![];
        let mut ordinals = std::collections::HashMap::new();
        for (i, event) in clip.events.iter().enumerate() {
            let ordinal = ordinals
                .entry((&event.definition, event.position))
                .or_insert(0);
            let occurrence = *ordinal;
            *ordinal += 1;
            all.push((
                Item {
                    lane: lanes::Identity::of_hit(&event.definition),
                    time: event.position,
                    ordinal: occurrence,
                },
                i,
            ));
        }
        for envelope in clip.lanes.iter().filter_map(|l| l.envelope()) {
            let mut previous = None;
            let mut ordinal = 0;
            for (i, point) in envelope.points.iter().enumerate() {
                ordinal = if previous == Some(point.time) {
                    ordinal + 1
                } else {
                    0
                };
                previous = Some(point.time);
                all.push((
                    Item {
                        lane: lanes::Identity::Envelope(envelope.target.clone()),
                        time: point.time,
                        ordinal,
                    },
                    i,
                ));
            }
        }
        all
    }
    pub(crate) fn resolve(&mut self, clip: &Clip) {
        self.hits.clear();
        self.points.clear();
        let all = Self::items(clip);
        if let Some(picks) = &mut self.picks {
            picks.retain(|p| all.iter().any(|(item, _)| item == p));
            self.lanes.clear();
            for item in picks.iter() {
                if !self.lanes.contains(&item.lane) {
                    self.lanes.push(item.lane.clone());
                }
            }
            if let (Some(start), Some(end)) = (
                picks.iter().map(|i| i.time).min(),
                picks.iter().map(|i| i.time).max(),
            ) {
                self.range = start..BeatTime(end.ticks().saturating_add(1));
            }
        }
        let chosen: Vec<_> = match &self.picks {
            Some(picks) => all.iter().filter(|(i, _)| picks.contains(i)).collect(),
            None => self.within(&all).collect(),
        };
        let chosen: Vec<_> = chosen.into_iter().cloned().collect();
        for (item, index) in chosen {
            match item.lane {
                lanes::Identity::Event(_) | lanes::Identity::Message(_) => self.hits.push(index),
                lanes::Identity::Envelope(target) => self.points.push((target, index)),
            }
        }
    }
    pub(crate) fn contains(&self, lane: &lanes::Identity, at: BeatTime) -> bool {
        self.picks.is_none()
            && !self.range.is_empty()
            && self.lanes.contains(lane)
            && self.range.contains(&at)
    }
    /// Only a zero-width time selection is an insert marker; picked items are not.
    pub(crate) fn insert_mark(&self) -> Option<BeatTime> {
        (self.picks.is_none() && self.range.is_empty()).then_some(self.range.start)
    }
    pub(crate) fn count(&self) -> usize {
        self.hits.len() + self.points.len()
    }
    pub(crate) fn summary(&self, signature: qtable_engine::model::TimeSignature) -> Option<String> {
        (self.count() != 1
            && (self.count() > 1 || (self.picks.is_none() && !self.range.is_empty())))
        .then(|| {
            format!(
                "{} hits, {} points · {} – {}",
                self.hits.len(),
                self.points.len(),
                super::super::musical_time::format_position(self.range.start, signature),
                super::super::musical_time::format_position(self.range.end, signature)
            )
        })
    }
}

/// A region gesture is routed here for region edits to commit. It never falls through to
/// a one-point or one-hit edit. Identity and revision guard the eventual command.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Move {
    pub key: ClipKey,
    pub revision: u64,
    pub from: iced::Point,
    pub to: iced::Point,
    pub copy: bool,
    pub moved: bool,
    pub time_scale: f64,
    pub value_scale: f64,
    /// The row it was pressed in, whose number an up or down drag changes.
    pub row: usize,
}

impl Move {
    pub(crate) fn follow(
        &mut self,
        event: &iced::widget::canvas::Event,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) {
        use iced::{mouse, widget::canvas};
        let pointer = match event {
            // The cursor, as at the press: inside the lanes' scrollable it is shifted by the
            // scroll offset, while the event's own position stays in window coordinates.
            canvas::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                Some(cursor.land().position().unwrap_or(*position))
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                cursor.position()
            }
            _ => None,
        };
        if let Some(p) = pointer {
            self.to = iced::Point::new(p.x - bounds.x, p.y - bounds.y);
            self.moved |= self.from.distance(self.to) > super::super::point_gesture::DRAG_THRESHOLD;
        }
    }
}

pub(super) fn apply(app: &mut App, mut selection: Selection) {
    if !active(app, selection.key) {
        return;
    }
    // An edit made while it was undone leaves nothing to redo.
    selection.figure.take_if(|figure| figure.undone);
    // Point fields are keyed by clip, so a new content pick must not inherit another
    // point's draft (especially a refused value) when the single-point strip reappears.
    points::forget_drafts(app, selection.key.track, selection.key.slot);
    let project = app.engine.project();
    let Some(clip) = clip(project, selection.key.track, selection.key.slot) else {
        return;
    };
    selection.note_short(project);
    selection.resolve(clip);
    if let Some(at) = selection.insert_mark() {
        let position = super::super::musical_time::format_position(at, project.time_signature);
        app.status.show(
            format!("Insert Mark {}", position.replace(". ", ".")),
            crate::status::Severity::Plain,
        );
    }
    let editor = &mut app.clip_view.editor;
    editor.lanes = None;
    editor.selected = None;
    editor.point = None;
    editor.hover = None;
    editor.content = Some(selection);
    sync(editor, clip, project);
    super::focus(app);
}

/// A figure has just gone into the time selection on `lanes`. `before` is the selection it went into: where
/// that held a figure already, an undo gives that one back.
pub(super) fn filled(app: &mut App, before: Option<&Selection>, lanes: Vec<lanes::Identity>) {
    let Some(mut selection) = app.clip_view.editor.content.clone() else {
        return;
    };
    if lanes.is_empty() || selection.picks.is_some() || selection.range.is_empty() {
        return;
    }
    let earlier = before.filter(|before| before.range == selection.range);
    let earlier = earlier.and_then(|before| before.figure.as_ref());
    let earlier = earlier.filter(|figure| !figure.undone && figure.lanes == lanes);
    selection.figure = Some(Figure {
        since: earlier.map_or(app.engine.content_id(), |figure| figure.since),
        lanes,
        undone: false,
    });
    apply(app, selection);
}

/// After an undo or a redo: whether the selection's figure is in the set, whose content is now `content_id`.
pub(super) fn follow_history(editor: &mut State, content_id: u64) {
    if let Some(figure) = editor.content.as_mut().and_then(|s| s.figure.as_mut()) {
        figure.undone = content_id < figure.since;
    }
}

/// Carry visible event selections into Events, leaving hidden envelopes out of edits and fields.
pub(crate) fn events_only(app: &mut App, track: TrackId, slot: usize) {
    points::forget_drafts(app, track, slot);
    let project = app.engine.project();
    let Some(clip) = clip(project, track, slot) else {
        return;
    };
    let editor = &mut app.clip_view.editor;
    if editor.content.is_some() {
        sync(editor, clip, project);
        if editor.content.as_ref().is_some_and(|s| s.lanes.is_empty()) {
            editor.content = None;
        }
    }
    if let Some(selection) = &mut editor.lanes {
        selection.items.retain(|id| id.hit_ref().is_some());
        if let Some(first) = selection.items.first() {
            if !selection.items.contains(&selection.anchor) {
                selection.anchor = first.clone();
            }
        } else {
            editor.lanes = None;
        }
    }
    editor.point = None;
    editor.hover = None;
}

pub(super) fn sync(editor: &mut State, clip: &Clip, project: &qtable_engine::model::Project) {
    let Some(content) = &mut editor.content else {
        return;
    };

    if editor.views.choice(project, content.key.track, clip.id).tab
        == super::super::lane_view::EditorTab::Events
    {
        content
            .lanes
            .retain(|id| !matches!(id, lanes::Identity::Envelope(_)));
        if let Some(picks) = &mut content.picks {
            picks.retain(|p| !matches!(p.lane, lanes::Identity::Envelope(_)));
        }
    }
    let ids = lanes::displayed(&project.definitions, project.track(content.key.track), clip);
    content.lanes.retain(|id| match id {
        lanes::Identity::Event(_) | lanes::Identity::Message(_) => ids.contains(id),
        lanes::Identity::Envelope(t) => project
            .track(content.key.track)
            .is_some_and(|track| track.argument_spec(&project.definitions, t).is_some()),
    });
    // Unlinked content has launch-time coordinates in the overview and is editable only
    // in its source-coordinate One lane view, including keyboard range operations.
    if editor
        .views
        .choice(project, content.key.track, clip.id)
        .one_lane()
        .is_none()
    {
        let editable =
            |id: &lanes::Identity| {
                !clip.lanes.iter().filter_map(|l| l.envelope()).any(|e| {
                    e.region.is_some() && *id == lanes::Identity::Envelope(e.target.clone())
                })
            };
        content.lanes.retain(editable);
        if let Some(picks) = &mut content.picks {
            picks.retain(|p| editable(&p.lane));
        }
    }
    content.note_short(project);
    content.resolve(clip);
    editor.selected = None;
    editor.point = None;
    editor.lanes = None;
    // These are adapters for the existing strip and single-item commands, not selections.
    if content.count() == 1 {
        if let Some(&index) = content.hits.first() {
            editor.selected = Some((content.key, index));
        }
        if let Some((target, index)) = content.points.first() {
            editor.point = Some(PointSelection {
                lane: PointTarget {
                    key: content.key,
                    revision: editor.revision,
                    target: target.clone(),
                },
                index: *index,
            });
        }
    }
}

pub(super) fn pick(app: &mut App, key: ClipKey, item: Item, toggle: bool) {
    let Some(clip) = clip_owned(app, key) else {
        return;
    };
    let mut picks = if toggle {
        app.clip_view
            .editor
            .content
            .as_ref()
            .filter(|s| s.key == key)
            .map(|s| {
                s.picks.clone().unwrap_or_else(|| {
                    s.within(&Selection::items(&clip))
                        .map(|(i, _)| i.clone())
                        .collect()
                })
            })
            .unwrap_or_default()
    } else {
        vec![]
    };
    if let Some(index) = picks.iter().position(|i| i == &item) {
        picks.remove(index);
    } else {
        picks.push(item.clone());
    }
    let mut selection = Selection::time(key, item.time..item.time, vec![item.lane]);
    if !picks.is_empty() {
        selection.picks = Some(picks);
    }
    apply(app, selection);
}

pub(crate) fn clear(editor: &mut State) {
    editor.content = None;
    editor.lanes = None;
    editor.selected = None;
    editor.point = None;
    editor.hover = None;
}

pub(crate) fn keyboard(
    app: &mut App,
    key: &iced::keyboard::Key,
    modifiers: iced::keyboard::Modifiers,
    repeat: bool,
    ignored: bool,
) -> bool {
    use iced::keyboard::{Key, key::Named};
    if !ignored
        || app.focus != crate::focus::Focus::Detail
        || !app.clip_view.editor.focused
        || app.pending_field.is_some()
        || !crate::detail_switch::clip_editor_shown(app)
    {
        return false;
    }
    match key.as_ref() {
        Key::Named(named @ (Named::ArrowLeft | Named::ArrowRight))
            if modifiers == iced::keyboard::Modifiers::ALT =>
        {
            super::super::clip_markers::nudge(app, named == Named::ArrowRight)
        }
        Key::Named(named @ (Named::ArrowLeft | Named::ArrowRight | Named::Home | Named::End))
            if modifiers.is_empty() =>
        {
            move_insert(app, named)
        }
        Key::Named(Named::Escape) => {
            clear(&mut app.clip_view.editor);
            true
        }
        Key::Character("a" | "A") if modifiers == iced::keyboard::Modifiers::COMMAND => {
            if repeat {
                return true;
            }
            let Some((track, slot, id)) = app.clip_view.editor.owner else {
                return false;
            };
            let key = ClipKey {
                track,
                slot,
                id,
                epoch: app.clip_view.editor.epoch,
            };
            let Some(clip) = clip_owned(app, key) else {
                return false;
            };
            let lanes = app
                .clip_view
                .editor
                .views
                .choice(app.project(), track, id)
                .visible_lanes(
                    &app.project().definitions,
                    app.project().track(track),
                    &clip,
                );
            apply(
                app,
                Selection::time(
                    key,
                    BeatTime::ZERO
                        ..BeatTime(
                            super::super::clip_markers::extent(&clip, app.project().time_signature)
                                .ticks()
                                .saturating_add(1),
                        ),
                    lanes,
                ),
            );
            true
        }
        _ => false,
    }
}

/// Move only the empty time selection. Item picks, ranges, headers and typed drafts
/// retain their keys. Preserve the clicked lane; with no content, use the current view.
fn move_insert(app: &mut App, named: iced::keyboard::key::Named) -> bool {
    use iced::keyboard::key::Named;
    let editor = &app.clip_view.editor;
    if editor
        .content
        .as_ref()
        .is_some_and(|s| s.insert_mark().is_none())
        || editor.lanes.as_ref().is_some_and(|s| s.headers)
        || editor.selected.is_some()
        || editor.point.is_some()
    {
        return false;
    }
    let Some((track, slot, id)) = editor.owner else {
        return false;
    };
    let key = ClipKey {
        track,
        slot,
        id,
        epoch: editor.epoch,
    };
    let Some(clip) = clip(app.project(), track, slot) else {
        return false;
    };
    let at = editor
        .content
        .as_ref()
        .and_then(Selection::insert_mark)
        .unwrap_or(clip.start);
    let step = editor.grid.ticks();
    let position = match named {
        Named::ArrowLeft => BeatTime(at.ticks().saturating_sub(step)),
        Named::ArrowRight => BeatTime(
            at.ticks()
                .saturating_add(step)
                .min(clip.end.max(clip.loop_end).ticks()),
        ),
        Named::Home => clip.start,
        Named::End => clip.end,
        _ => return false,
    };
    let lanes = editor
        .content
        .as_ref()
        .map(|s| s.lanes.clone())
        .or_else(|| editor.lanes.as_ref().map(|s| s.items.clone()))
        .unwrap_or_else(|| {
            editor
                .views
                .choice(app.project(), track, id)
                .visible_lanes(&app.project().definitions, app.project().track(track), clip)
                .into_iter()
                .take(1)
                .collect()
        });
    apply(app, Selection::time(key, position..position, lanes));
    true
}

/// Shared background drag in both canvases. Lane coverage accumulates every row crossed,
/// including rows crossed before the pointer doubles back.
#[derive(Clone)]
pub(crate) struct Drag {
    pub origin: iced::Point,
    pub pointer: iced::Point,
    pub start: BeatTime,
    pub moved: bool,
    pub selection: Selection,
}
impl Drag {
    pub(crate) fn new(
        key: ClipKey,
        at: iced::Point,
        time: BeatTime,
        lanes: Vec<lanes::Identity>,
    ) -> Self {
        Self {
            origin: at,
            pointer: at,
            start: time,
            moved: false,
            selection: Selection::time(key, time..time, lanes),
        }
    }
    pub(crate) fn update(
        &mut self,
        at: iced::Point,
        time: BeatTime,
        lanes: Vec<lanes::Identity>,
    ) -> Selection {
        self.pointer = at;
        self.moved |= self.origin.distance(at) > super::super::point_gesture::DRAG_THRESHOLD;
        if self.moved {
            self.selection.range = self.start.min(time)..self.start.max(time);
            for lane in lanes {
                if !self.selection.lanes.contains(&lane) {
                    self.selection.lanes.push(lane);
                }
            }
        }
        self.selection.clone()
    }
}

/// Unattended capture: use the selection gesture and the ordinary action handler.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn capture(app: &mut App) {
    reconcile(app);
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
    let lanes = app
        .clip_view
        .editor
        .views
        .choice(app.project(), track, id)
        .visible_lanes(
            &app.project().definitions,
            app.project().track(track),
            &clip,
        );
    let Some(first) = lanes.first().cloned() else {
        return;
    };
    let mut drag = Drag::new(key, iced::Point::ORIGIN, BeatTime(480), vec![first]);
    let selection = drag.update(iced::Point::new(100.0, 80.0), BeatTime(2880), lanes);
    handle(app, Action::Content(selection.clone()));
    crate::detail_switch::focus(app, crate::detail_switch::View::Clip);
    if let Ok(scenario) = std::env::var("QTABLE_CAPTURE_REGION") {
        use crate::clip_shortcuts::Shortcut;
        match scenario.as_str() {
            "delete" => {
                super::shortcut(app, Shortcut::Delete);
                handle(app, Action::Content(selection));
            }
            "paste" => {
                super::shortcut(app, Shortcut::Copy);
                handle(
                    app,
                    Action::Content(Selection::time(
                        key,
                        BeatTime(3840)..BeatTime(3840),
                        selection.lanes,
                    )),
                );
                super::shortcut(app, Shortcut::Paste);
            }
            "duplicate" => super::shortcut(app, Shortcut::Duplicate),
            // range copy sampling at the edges: a 16th inside a ramp, duplicated three times.
            "sawtooth" => {
                handle(
                    app,
                    Action::Content(Selection::time(
                        key,
                        BeatTime(2640)..BeatTime(2880),
                        selection.lanes,
                    )),
                );
                for _ in 0..3 {
                    super::shortcut(app, Shortcut::Duplicate);
                }
            }
            _ => {}
        }
    }
}

/// Capture the three marker states using ordinary content and transport actions. Playing
/// scenarios use gui-capture's existing --show-lanes launch (real scheduler positions).
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn capture_markers(app: &mut App, scenario: &str) {
    if scenario == "stopped-again" {
        std::thread::sleep(std::time::Duration::from_millis(700));
    }
    app.snapshot = app.engine.snapshot();
    reconcile(app);
    if scenario == "stopped-again" {
        let _ = crate::update::update(app, crate::messages::Message::Stop);
    }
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
    let Some(lane) = lanes::displayed(
        &app.project().definitions,
        app.project().track(track),
        &clip,
    )
    .first()
    .cloned() else {
        return;
    };
    let at = if scenario == "stopped-again" {
        BeatTime(2880)
    } else {
        BeatTime(960)
    };
    handle(
        app,
        Action::Content(Selection::time(key, at..at, vec![lane])),
    );
    crate::detail_switch::focus(app, crate::detail_switch::View::Clip);
    if scenario == "playing" {
        // Pressing Play takes keyboard ownership away from the editor, leaving the triangle.
        app.clip_view.editor.focused = false;
    }
}

/// Native capture activation can issue a field-commit event after the startup click.
/// Hold only the scripted editor focus; playback still comes from real snapshots.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn hold_marker_capture(app: &mut App) {
    if let Ok(mode) = std::env::var("QTABLE_CAPTURE_MARKERS") {
        app.clip_view.editor.focused = mode != "playing";
        crate::detail_switch::focus(app, crate::detail_switch::View::Clip);
    }
}

#[cfg(test)]
mod tests;
