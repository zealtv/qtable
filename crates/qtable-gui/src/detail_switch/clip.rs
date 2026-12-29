//! The clip thumbnail's drawing: what a clip looks like in 96 × 18 px.
//!
//! A [`ClipPicture`] holds the clip's hits and envelopes already reduced to the thumbnail's
//! columns, so painting is a handful of rectangles and polylines. It is built once per project
//! revision (see [`super::Memo`]), never on an idle frame.
use std::rc::Rc;

use crate::control::pixels::Frame;
use iced::widget::canvas::{Path, Stroke};
use iced::{Color, Point, Rectangle, Size};
use qtable_engine::model::{BeatTime, Clip, Project, SceneId, TrackId};

use super::{CLIP_EDGE, CLIP_SIZE, Drawing};
use crate::control::Theme;
use crate::control::theme::faded;
use crate::inspector::lane_model::{LaneModel, RowKind};

/// The columns between the 1 px frame's inner edges.
const COLUMNS: usize = CLIP_SIZE.width as usize - 2;
#[cfg(test)]
pub(super) const COLUMNS_FOR_TESTS: usize = COLUMNS;
/// The event lanes drawn as tick rows, at most.
const MAX_TICK_ROWS: usize = 2;
/// A tick is this many px square; rows sit this far apart (a 1 px gap between them).
const TICK: f32 = 2.0;
const ROW_PITCH: f32 = 3.0;
/// The top of the first tick row, under the clip's coloured edge.
const FIRST_ROW_TOP: f32 = CLIP_EDGE + 1.0;
/// The envelopes stop 1 px above the frame's lower edge.
const LOWER_LIMIT: f32 = CLIP_SIZE.height - 2.0;
/// Every envelope after the first draws at this strength; the first draws in full.
const LATER_ENVELOPE_ALPHA: f32 = 0.55;
/// The bar lines of an empty clip.
const QUARTER_ALPHA: f32 = 0.5;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ClipPicture {
    /// Each hit's place along the clip (0 to 1) and the tick row of its event lane.
    pub(super) hits: Vec<(f32, u8)>,
    /// How many tick rows the hits use: one per event lane, two at most; none without hits.
    pub(super) tick_rows: u8,
    /// Each envelope's value at every column, 0 (bottom) to 1 (top), in stored order; a lane of
    /// several numbers has one of these for each.
    pub(super) envelopes: Vec<Vec<f32>>,
    /// The clip's start and end in content ticks: the playhead's scale.
    span: (u64, u64),
}

impl ClipPicture {
    pub(crate) fn build(project: &Project, track: TrackId, clip: &Clip) -> Self {
        let span = (clip.start.ticks(), clip.end.ticks());
        let length = span.1.saturating_sub(span.0);
        let along = |ticks: u64| {
            if length == 0 {
                0.0
            } else {
                (ticks.saturating_sub(span.0) as f64 / length as f64).clamp(0.0, 1.0) as f32
            }
        };
        // Event lanes in the clip's order, then its message lanes, as the editor lists them.
        let lanes: Vec<qtable_engine::model::HitRef> = clip
            .lane_refs()
            .into_iter()
            .map(Into::into)
            .chain(
                clip.lanes
                    .iter()
                    .filter_map(|l| l.message())
                    .map(|m| qtable_engine::model::HitRef::Message(m.key.clone())),
            )
            .collect();
        let hits: Vec<(f32, u8)> = clip
            .events
            .iter()
            .filter(|event| (span.0..=span.1).contains(&event.position.ticks()))
            .map(|event| {
                let lane = lanes
                    .iter()
                    .position(|d| *d == event.definition)
                    .unwrap_or(0);
                (
                    along(event.position.ticks()),
                    lane.min(MAX_TICK_ROWS - 1) as u8,
                )
            })
            .collect();
        let tick_rows = if hits.is_empty() {
            0
        } else {
            lanes.len().clamp(1, MAX_TICK_ROWS) as u8
        };
        let model = LaneModel::build(project, track, clip);
        let envelopes = model
            .rows
            .iter()
            .filter_map(|row| match &row.kind {
                RowKind::Envelope(envelope) if !envelope.points.is_empty() => Some(envelope),
                _ => None,
            })
            // A lane of several numbers has a line for each.
            .flat_map(|lane| (0..lane.row.lane.numbers.len()).map(|number| lane.on(number)))
            .map(|row| {
                // An unlinked envelope runs on its own region, which it fills the width with.
                let (start, end) = row
                    .region
                    .map_or(span, |region| (region.start.ticks(), region.end.ticks()));
                let reader = row.row.reader(&row.points, row.axis);
                (0..COLUMNS)
                    .map(|column| {
                        let ticks = start as f64
                            + (column as f64 + 0.5) / COLUMNS as f64
                                * end.saturating_sub(start) as f64;
                        let value = reader
                            .read(&row.points, ticks)
                            .map_or(row.min, |values| values[row.row.number]);
                        if row.max > row.min {
                            ((value - row.min) / (row.max - row.min)).clamp(0.0, 1.0) as f32
                        } else {
                            0.5
                        }
                    })
                    .collect()
            })
            .collect();
        Self {
            hits,
            tick_rows,
            envelopes,
            span,
        }
    }

    /// The playhead's place along the clip, 0 to 1, if `position` lies within it.
    pub(crate) fn playhead(&self, position: BeatTime) -> Option<f32> {
        let (start, end) = self.span;
        let ticks = position.ticks();
        (end > start && (start..=end).contains(&ticks))
            .then(|| ((ticks - start) as f64 / (end - start) as f64) as f32)
    }

    /// Everything except the playhead.
    pub(crate) fn paint(&self, frame: &mut Frame, colour: Color, theme: &Theme) {
        frame.fill_rectangle(
            Point::new(1.0, 0.0),
            Size::new(CLIP_SIZE.width - 2.0, CLIP_EDGE),
            colour,
        );
        for &(place, row) in &self.hits {
            let x = (1.0 + place * (CLIP_SIZE.width - 2.0) - TICK / 2.0)
                .clamp(1.0, CLIP_SIZE.width - 1.0 - TICK)
                .round();
            frame.fill_rectangle(
                Point::new(x, FIRST_ROW_TOP + f32::from(row) * ROW_PITCH),
                Size::new(TICK, TICK),
                colour,
            );
        }
        let top = envelope_top(self.tick_rows);
        let height = envelope_height(self.tick_rows);
        for (index, values) in self.envelopes.iter().enumerate() {
            let alpha = envelope_alpha(index);
            let line = Path::new(|path| {
                for (column, value) in values.iter().enumerate() {
                    let point = Point::new(1.5 + column as f32, top + (1.0 - value) * height);
                    if column == 0 {
                        path.move_to(point);
                    } else {
                        path.line_to(point);
                    }
                }
            });
            frame.stroke(
                &line,
                Stroke::default()
                    .with_color(faded(theme.automation_color, alpha))
                    .with_width(1.0),
            );
        }
    }
}

/// The top of the envelope area: under the edge, or under the tick rows when there are any.
pub(super) fn envelope_top(tick_rows: u8) -> f32 {
    if tick_rows == 0 {
        FIRST_ROW_TOP
    } else {
        FIRST_ROW_TOP + f32::from(tick_rows) * ROW_PITCH + 1.0
    }
}

pub(super) fn envelope_height(tick_rows: u8) -> f32 {
    LOWER_LIMIT - envelope_top(tick_rows)
}

/// The first envelope draws in full strength, the others fainter.
pub(super) fn envelope_alpha(index: usize) -> f32 {
    if index == 0 {
        1.0
    } else {
        LATER_ENVELOPE_ALPHA
    }
}

/// The playhead, a 1 px line the full height of the well.
pub(crate) fn paint_playhead(frame: &mut Frame, place: f32, theme: &Theme) {
    let x = (1.0 + place * (CLIP_SIZE.width - 2.0))
        .round()
        .min(CLIP_SIZE.width - 2.0);
    frame.fill_rectangle(
        Point::new(x, 1.0),
        Size::new(1.0, CLIP_SIZE.height - 2.0),
        theme.control_foreground,
    );
}

/// The bare well: faint bar lines at the quarters, as Live shows an empty clip.
pub(crate) fn paint_well(frame: &mut Frame, theme: &Theme) {
    let colour = faded(theme.surface_highlight, QUARTER_ALPHA);
    for quarter in 1..4 {
        let x = (CLIP_SIZE.width * quarter as f32 / 4.0).round();
        frame.fill_rectangle(
            Point::new(x, 1.0),
            Size::new(1.0, CLIP_SIZE.height - 2.0),
            colour,
        );
    }
}

/// A scene's row of clips: one tile per clip track, in the clip's colour or dark for an empty slot.
pub(crate) fn scene_row(project: &Project, scene: SceneId) -> Vec<Option<Color>> {
    let Some(row) = project.scenes.iter().position(|s| s.id == scene) else {
        return Vec::new();
    };
    project
        .clip_tracks()
        .map(|track| {
            track
                .slots
                .get(row)
                .and_then(|slot| slot.clip.as_ref())
                .map(|clip| crate::outputs::to_colour(clip.colour))
        })
        .collect()
}

pub(crate) fn paint_scene(frame: &mut Frame, tiles: &[Option<Color>], theme: &Theme) {
    if tiles.is_empty() {
        return;
    }
    let inner = CLIP_SIZE.width - 2.0;
    let gap = if tiles.len() > 1 { 1.0 } else { 0.0 };
    let width = (inner - gap * (tiles.len() - 1) as f32) / tiles.len() as f32;
    for (index, tile) in tiles.iter().enumerate() {
        let x = 1.0 + index as f32 * (width + gap);
        let area = Rectangle::new(
            Point::new(x.round(), 1.0),
            Size::new(width.round().max(1.0), CLIP_SIZE.height - 2.0),
        );
        let area = frame.pixels().cell(area, Size::new(gap, 0.0));
        frame.fill_rectangle(
            area.position(),
            area.size(),
            tile.unwrap_or(theme.slot_well),
        );
    }
}

/// Held by the status bar: the pictures last built and what they were built for, so an idle
/// frame builds nothing.
#[derive(Default)]
pub(crate) struct Memo {
    clip: std::cell::RefCell<Option<Built<(TrackId, usize), ClipPicture>>>,
    scene: std::cell::RefCell<Option<Built<SceneId, Vec<Option<Color>>>>>,
    built: std::cell::Cell<u64>,
}

/// What a picture was built for: the project (by load and revision) and the thing it shows.
type Key<T> = (u64, u64, T);

/// A drawing and what it was built for.
type Built<T, D> = (Key<T>, Rc<Drawing<D>>);

impl Memo {
    pub(crate) fn clip(
        &self,
        stamp: (u64, u64),
        project: &Project,
        track: TrackId,
        slot: usize,
        clip: &Clip,
    ) -> Rc<Drawing<ClipPicture>> {
        let key = (stamp.0, stamp.1, (track, slot));
        let mut held = self.clip.borrow_mut();
        if let Some((made_for, drawing)) = held.as_ref()
            && *made_for == key
        {
            return drawing.clone();
        }
        let drawing = Rc::new(Drawing::new(
            self.next_id(),
            ClipPicture::build(project, track, clip),
        ));
        *held = Some((key, drawing.clone()));
        drawing
    }

    pub(crate) fn scene(
        &self,
        stamp: (u64, u64),
        project: &Project,
        scene: SceneId,
    ) -> Rc<Drawing<Vec<Option<Color>>>> {
        let key = (stamp.0, stamp.1, scene);
        let mut held = self.scene.borrow_mut();
        if let Some((made_for, drawing)) = held.as_ref()
            && *made_for == key
        {
            return drawing.clone();
        }
        let drawing = Rc::new(Drawing::new(self.next_id(), scene_row(project, scene)));
        *held = Some((key, drawing.clone()));
        drawing
    }

    /// How many pictures have been built, for the tests.
    #[cfg(test)]
    pub(crate) fn built(&self) -> u64 {
        self.built.get()
    }

    fn next_id(&self) -> u64 {
        self.built.set(self.built.get() + 1);
        self.built.get()
    }
}
