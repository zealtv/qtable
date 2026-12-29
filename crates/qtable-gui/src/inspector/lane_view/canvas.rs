//! One argument's lane at full height and the editor's full width. The curve, the points and the
//! gestures are the overview's: `point_gesture` is driven unchanged, this view giving it a `Plot`
//! that fills the editor body but for the value scale at its left (`VALUE_SCALE_WIDTH`), the only
//! thing beside the lane, as in Live's Envelopes editor. The ruler starts where the lane does. Nothing here knows curve maths (`EnvelopeRow::samples` is the engine's own
//! evaluation) or edits the project (a release publishes one `Action`).
//!
//! Ghosts (decision B5): the clip's other envelopes at half alpha, each on its own range, plus a
//! tick on the floor for every hit. They take no clicks. The Control chooser's *Show other
//! envelopes* hides the ghosts (decided 2026-12-16; on by default, as they were drawn before);
//! the floor ticks stay either way.
use super::picker::{Desk, Picker};
use crate::control::colour_path::Course;
use crate::control::pixels::Frame;
use crate::control::theme::faded;
use crate::control::time_axis::TimeAxis;
use crate::control::xy_path::Kept;
use crate::info::Id;
use crate::inspector::Message;
use crate::inspector::draw::{Outcome, Painting};
use crate::inspector::event_editor::{Action, ClipKey, Draw, PointTarget, content, lanes, menu};
use crate::inspector::event_timeline::{Context, ruler};
use crate::inspector::event_timeline_math::{Grid, RULER_HEIGHT};
use crate::inspector::lane_kind;
use crate::inspector::lane_model::{EnvelopeRow, LaneModel, RowKind};
use crate::inspector::lane_row::{paint, strip};
use crate::inspector::point_gesture::{Gesture, Hit, Keys, Lane, Plot, Readout};
use crate::parameter_gesture::Effective;
use crate::style::detail;
use iced::keyboard::{Key, key::Named};
use iced::widget::canvas::{self, Geometry, Path, Stroke, Text};
use iced::{Color, Element, Length, Point, Rectangle, Renderer, Size, Theme, mouse};
use qtable_engine::model::{ArgumentRef, Axis, BeatTime, Breakpoint, Clip, TimeSignature};
use rows::Layout;
use std::cell::RefCell;
use std::time::{Duration, Instant};

mod pad;
mod rows;

/// Space between the ruler and the lane's ceiling (room for the top value label, centred on
/// it), and below its floor (room for the hits' ticks), and the gutter at the right edge.
const PAD_TOP: f32 = 14.0;
const PAD_BOTTOM: f32 = 18.0;
const GUTTER: f32 = 10.0;
/// A point's dot, and the ring on the selected or grabbed one.
const POINT_RADIUS: f32 = 3.5;
const RING_RADIUS: f32 = 6.0;
const CURVE_WIDTH: f32 = 2.0;
/// Levels closer than this stack their labels on each other, so only the ends are labelled.
const MIN_LEVEL_GAP: f32 = 14.0;
/// The width of the wheel's colours up the edge of a hue's row.
const HUE_EDGE: f32 = 4.0;
/// The dashed line of a lane with no points, a little stronger than what is only dimmed.
const INVITATION_ALPHA: f32 = detail::DIM_ALPHA + 0.25;
/// The floor ticks of the clip's hits.
const TICK: Size = Size::new(3.0, 8.0);

/// A scale label as it shows in the room left of the lane: whole, or a long level name with its
/// middle cut (decided 2026-12-20), since the label is right-aligned and would lose its start.
fn scale_label(content: &str) -> String {
    crate::control::measure::fit_middle(
        content,
        detail::VALUE_SCALE_WIDTH - detail::VALUE_SCALE_INSET,
        crate::control::measure::Face::canvas(detail::TEXT_SIZE as f32),
    )
}

pub(in crate::inspector) struct Input<'a> {
    pub theme: crate::control::Theme,
    pub clip: std::rc::Rc<Clip>,
    /// Every lane of the clip, for the ghosts; `live` has one entry per row.
    pub model: std::rc::Rc<LaneModel>,
    pub live: &'a [Option<Effective>],
    pub chosen: std::rc::Rc<EnvelopeRow>,
    pub live_chosen: Option<Effective>,
    /// What each number of the chosen lane holds now.
    pub held: Vec<f64>,
    pub laned: bool,
    pub key: ClipKey,
    pub point: Option<usize>,
    pub grid: Grid,
    pub signature: TimeSignature,
    pub playhead: Option<BeatTime>,
    pub context: Context,
    pub hover: Option<String>,
    /// *Show other envelopes*: draw the ghosts.
    pub others: bool,
    pub desk: Desk,
}

/// The lane, filling its space; the value being dragged or hovered reads out beside the pointer.
pub(in crate::inspector) fn view(input: Input<'_>) -> Element<'static, Message> {
    let hover = input.hover.clone();
    let lane = OneLane {
        theme: input.theme,
        clip: input.clip,
        model: input.model,
        live: input.live.to_vec(),
        chosen: input.chosen,
        live_chosen: input.live_chosen,
        held: input.held,
        laned: input.laned,
        key: input.key,
        point: input.point,
        grid: input.grid,
        signature: input.signature,
        playhead: input.playhead,
        context: input.context,
        others: input.others,
    };
    if !lane.chosen.row.painted() {
        return lane.view(hover);
    }
    // Its picker is made of controls, which take a size of their own.
    let picker = lane.picker(input.desk);
    iced::widget::responsive(move |size| {
        let beside = rows::beside(size).map(|area| {
            let top = iced::Padding::ZERO.top(area.y);
            iced::widget::container(picker.view(area.size())).padding(top)
        });
        let lane = lane.clone().view(hover.clone());
        iced::widget::Row::new().push(beside).push(lane).into()
    })
    .into()
}

#[derive(Clone)]
struct OneLane {
    theme: crate::control::Theme,
    clip: std::rc::Rc<Clip>,
    model: std::rc::Rc<LaneModel>,
    live: Vec<Option<Effective>>,
    chosen: std::rc::Rc<EnvelopeRow>,
    live_chosen: Option<Effective>,
    held: Vec<f64>,
    laned: bool,
    key: ClipKey,
    point: Option<usize>,
    grid: Grid,
    signature: TimeSignature,
    playhead: Option<BeatTime>,
    context: Context,
    others: bool,
}

/// A point gesture in progress, and what it was started against.
struct PointDrag {
    gesture: Gesture,
    lane: PointTarget,
}

/// What the static layer depends on: the theme, the clip, its revision, which lanes are overridden (their
/// ghosts grey), the grid (its lines), the lane the labels describe, the zoom window, and whether
/// the ghosts show.
type StaticKey = (
    crate::control::Theme,
    ClipKey,
    u64,
    Vec<bool>,
    u64,
    ArgumentRef,
    Option<crate::control::time_axis::Window>,
    bool,
);

#[derive(Default)]
struct StaticLayer {
    key: Option<StaticKey>,
    /// One cache for each frame `paint_static` fills.
    caches: [crate::control::pixels::Cache; 4],
}

#[derive(Default)]
struct State {
    /// The clip, revision and lane this state was made for; any other and it starts afresh, so
    /// a gesture never outlives its lane, as it never outlives its clip.
    stamp: Option<(ClipKey, u64, ArgumentRef)>,
    drag: Option<PointDrag>,
    /// The row the gesture or stroke in progress was pressed in, by its number.
    pressed: usize,
    marker: Option<ruler::Drag>,
    /// The ruler's zoom gesture.
    zoom: ruler::Zoom,
    paint: Option<Painting>,
    range: Option<content::Drag>,
    region: Option<content::Move>,
    last_alt: Option<(Instant, Point)>,
    /// The readout last published, so a still pointer publishes nothing.
    hover: Option<String>,
    /// What the pointer rests on and in which row, for the hovered segment's ink.
    hovered: Option<(usize, Hit)>,
    layer: RefCell<StaticLayer>,
    /// A hand on the control at its left, and the lane's path over it.
    hand: pad::Hand,
    path: Kept,
    strip: strip::Kept,
}

impl OneLane {
    fn view(self, hover: Option<String>) -> Element<'static, Message> {
        let (theme, probe) = (self.theme, self.clone());
        let canvas = crate::info::region(
            crate::control::pixels::Canvas::new(theme.pixels, self)
                .width(Length::Fill)
                .height(Length::Fill),
            move |at, size| Some(probe.info_at(at, size)),
            Message::Info,
        );
        let follow = iced::widget::tooltip::Position::FollowCursor;
        crate::control::tooltip_if(&theme, canvas, hover, follow)
    }

    /// The picker of a colour's lane.
    fn picker(&self, desk: Desk) -> Picker {
        let extent = crate::inspector::clip_markers::extent(&self.clip, self.signature);
        Picker {
            theme: self.theme,
            desk,
            target: self.target(),
            chosen: self.lit(None),
            held: self.held.clone(),
            course: std::rc::Rc::new(Course {
                lane: self.chosen.row.lane.clone(),
                points: self.chosen.points.clone(),
                over: BeatTime(0)..extent,
            }),
        }
    }

    /// How many rows the lane has. A colour's strip and the band of a span go by the number after the last.
    fn numbers(&self) -> usize {
        self.chosen.row.rows()
    }

    fn layout(&self, size: Size) -> Layout {
        if self.chosen.row.painted() {
            Layout::painted(size, self.numbers())
        } else if self.chosen.row.banded() {
            Layout::banded(size, self.numbers())
        } else {
            Layout::new(size, self.numbers())
        }
    }

    /// The time area, from the first row's top to the last one's foot.
    fn plot(&self, size: Size) -> Plot {
        self.layout(size).plot
    }

    /// The first row's lane, whose times are every row's.
    fn lane(&self, size: Size) -> Lane {
        self.row_lane(size, 0)
    }

    /// The lane as `number`'s row shows it.
    fn row_lane(&self, size: Size, number: usize) -> Lane {
        let layout = self.layout(size);
        if let Some(strip) = layout.strip.filter(|_| number == self.numbers()) {
            return self.lane_in(strip, 0).on_strip();
        }
        if self.chosen.row.banded() && number == self.numbers() {
            return self.lane_in(layout.row(0), 0).on_band();
        }
        self.lane_in(layout.row(number), number)
    }

    fn lane_in(&self, plot: Plot, number: usize) -> Lane {
        self.chosen
            .on(number)
            .lane(
                plot,
                crate::inspector::clip_markers::extent(&self.clip, self.signature),
                self.grid.ticks(),
            )
            .with_time(self.time(&plot))
            .with_default(self.held.iter().copied())
    }

    fn row_lanes(&self, size: Size) -> Vec<Lane> {
        (0..self.numbers())
            .map(|n| self.row_lane(size, n))
            .collect()
    }

    /// The row under `at`, by its number, and what is there.
    fn under(&self, size: Size, at: Point) -> (usize, Hit) {
        let layout = self.layout(size);
        if layout.shared() {
            return paint::nearest(&self.row_lanes(size), at);
        }
        let number = layout.row_at(at.y).unwrap_or(self.numbers());
        (number, self.row_lane(size, number).hit(at))
    }

    /// The point whose cap is under `at`: of two at one time the selected one, else the later.
    fn cap_at(&self, size: Size, at: Point) -> Option<usize> {
        let top = self.plot(size).top;
        if self.numbers() == 1 || !(top - paint::CAP.height - 2.0..top).contains(&at.y) {
            return None;
        }
        self.lane(size).stem_at(at, self.point)
    }

    /// `action`, saying which row of a lane of several numbers it was asked in.
    fn on_row(&self, number: usize, action: Action) -> Action {
        match self.numbers() {
            1 => action,
            rows => Action::OnRow(if number < rows { number } else { 0 }, Box::new(action)),
        }
    }

    /// Where time sits across the plot: the clip's zoom window, or all of it.
    fn time(&self, plot: &Plot) -> TimeAxis {
        TimeAxis::zoomed(
            plot.left,
            plot.width,
            crate::inspector::clip_markers::extent(&self.clip, self.signature),
            self.context.window,
        )
    }

    fn axis(&self, plot: &Plot) -> ruler::Axis {
        ruler::Axis {
            theme: self.theme,
            time: self.time(plot),
            signature: self.signature,
            grid: self.grid.ticks(),
            markers: self.chosen.region.unwrap_or_else(|| self.clip.region()),
            colour: if self.chosen.region.is_some() {
                self.theme.automation_color
            } else {
                crate::outputs::to_colour(self.clip.colour)
            },
            dragging: false,
        }
    }

    fn paint_ruler(&self, frame: &mut Frame, axis: &ruler::Axis, size: Size) {
        ruler::paint_with_flags(
            frame,
            axis,
            size,
            if self.chosen.region.is_some() {
                self.theme.automation_color
            } else {
                self.theme.control_foreground
            },
        );
    }

    fn keys(&self) -> Keys {
        Keys {
            alt: self.context.alt_down,
            shift: self.context.shift_down,
            command: self.context.command_down,
        }
    }

    fn target(&self) -> PointTarget {
        PointTarget {
            key: self.key,
            revision: self.context.revision,
            target: self.chosen.target.clone(),
        }
    }

    /// The gesture still describing this clip, revision and lane. A stale one never previews.
    fn drag<'s>(&self, state: &'s State) -> Option<&'s PointDrag> {
        state.drag.as_ref().filter(|d| d.lane == self.target())
    }

    fn readout(&self, number: usize, readout: Readout) -> String {
        match readout {
            Readout::Value(value) => self.chosen.on(number).value_text(value),
            Readout::Ends(ends) => self.chosen.values_text(&ends),
            Readout::Curve(curve) => format!("Curve {curve:.2}"),
            Readout::Time(time) => {
                crate::inspector::musical_time::format_position(time, self.signature)
            }
        }
    }

    /// The lane's ink: red while it follows the clip, grey once overridden.
    fn ink(theme: &crate::control::Theme, live: Option<Effective>) -> Color {
        if live.is_some_and(|l| l.overridden()) {
            theme.automation_disabled
        } else {
            theme.automation_color
        }
    }

    fn static_key(&self) -> StaticKey {
        (
            self.theme,
            self.key,
            self.context.revision,
            self.live
                .iter()
                .map(|live| live.is_some_and(|l| l.overridden()))
                .collect(),
            self.grid.ticks(),
            self.chosen.target.clone(),
            self.context.window,
            self.others,
        )
    }

    /// The lane's room, the ruler, the value labels and the ghosts: nothing a pointer moves.
    /// Four layers, each its own frame, drawn from the first up.
    fn paint_static(&self, layer: usize, frame: &mut Frame, size: Size) {
        let plot = self.plot(size);
        let axis = self.axis(&plot);
        match layer {
            0 => {
                frame.fill_rectangle(Point::ORIGIN, size, self.theme.detail_view_background);
                frame.fill_rectangle(
                    Point::new(plot.left, RULER_HEIGHT),
                    Size::new(plot.width, size.height - RULER_HEIGHT),
                    self.theme.lane_alternate,
                );
                ruler::bands(frame, &axis, RULER_HEIGHT, size.height - RULER_HEIGHT);
            }
            1 => {
                self.paint_ruler(frame, &axis, size);
                if self.chosen.region.is_some() {
                    axis.time.within(frame, |frame| {
                        ruler::reference_brace(frame, &axis, self.clip.region())
                    });
                }
            }
            2 => {
                self.paint_ground(frame, size);
                self.paint_scales(frame, size);
            }
            _ => axis.time.within(frame, |frame| {
                for row in &self.layout(size).rows {
                    self.paint_ghosts(frame, row);
                }
                let floor = plot.top + plot.height;
                let clip = crate::outputs::to_colour(self.clip.colour);
                let tick = faded(self.theme.framed(clip), detail::NON_EDITABLE_ALPHA);
                for event in &self.clip.events {
                    frame.fill_rectangle(
                        Point::new(axis.x(event.position) - TICK.width / 2.0, floor + 2.0),
                        TICK,
                        tick,
                    );
                }
            }),
        }
    }

    /// The value scale's labels and where each sits: right-aligned against the lane's left rule,
    /// centred on its level, as Live's. The minimum and maximum, or each level of a Discrete
    /// argument by name.
    fn scale(&self, row: &EnvelopeRow, plot: &Plot) -> Vec<(String, Point)> {
        let lane = row.lane(
            *plot,
            crate::inspector::clip_markers::extent(&self.clip, self.signature),
            self.grid.ticks(),
        );
        let values: Vec<f64> = match row.axis {
            Axis::Discrete => {
                let levels = (row.max - row.min).round().max(0.0) as usize + 1;
                let room = plot.height / levels.saturating_sub(1).max(1) as f32;
                if room >= MIN_LEVEL_GAP {
                    (0..levels).map(|i| row.min + i as f64).collect()
                } else {
                    vec![row.min, row.max]
                }
            }
            Axis::Continuous | Axis::Stepped => vec![row.min, row.max],
        };
        values
            .into_iter()
            .map(|value| {
                let at = Point::new(plot.left - detail::VALUE_SCALE_INSET, lane.y(value));
                (row.value_text(value), at)
            })
            .collect()
    }

    /// Each row's value scale. Where there are several, a rule parts them and each has its name
    /// between its ends; numbers that share a row have no one scale.
    fn paint_scales(&self, frame: &mut Frame, size: Size) {
        let layout = self.layout(size);
        let Some(kind) = self.chosen.row.lane.kind.map(lane_kind::of) else {
            return self.paint_labels(frame, &self.chosen, &layout.plot);
        };
        if self.chosen.row.banded() {
            // The two share a range, and so one scale.
            return self.paint_labels(frame, &self.chosen.on(0), &layout.rows[0]);
        }
        if layout.shared() {
            return;
        }
        for (row, (plot, number)) in layout.rows.iter().zip(layout.shown()).enumerate() {
            let name = kind.rows()[number];
            self.paint_labels(frame, &self.chosen.on(number), plot);
            frame.fill_text(Text {
                content: name.into(),
                position: Point::new(
                    plot.left - detail::VALUE_SCALE_INSET,
                    plot.top + plot.height / 2.0,
                ),
                color: self.theme.control_foreground,
                size: iced::Pixels(detail::HEADER_SIZE as f32),
                font: crate::style::VALUE_FONT,
                align_x: iced::alignment::Horizontal::Right.into(),
                align_y: iced::alignment::Vertical::Center,
                ..Default::default()
            });
            if self.chosen.on(number).row.goes_round() {
                let edge = Point::new(plot.left, plot.top);
                let edge = Rectangle::new(edge, Size::new(HUE_EDGE, plot.height));
                crate::control::colour::wheel(frame, edge);
            }
            if let Some(next) = layout.rows.get(row + 1) {
                let y = (plot.top + plot.height + next.top) / 2.0;
                frame.rule(
                    Point::new(plot.left, y),
                    Point::new(plot.left + plot.width, y),
                    self.theme.lane_rule,
                    1.0,
                );
            }
        }
    }

    /// The value scale, with a faint line at each labelled level across the lane.
    fn paint_labels(&self, frame: &mut Frame, row: &EnvelopeRow, plot: &Plot) {
        for (content, at) in self.scale(row, plot) {
            let y = at.y;
            let content = scale_label(&content);
            frame.rule(
                Point::new(plot.left, y),
                Point::new(plot.left + plot.width, y),
                self.theme.lane_grid,
                1.0,
            );
            frame.fill_text(Text {
                content,
                position: at,
                color: self.theme.label_ink,
                size: iced::Pixels(detail::TEXT_SIZE as f32),
                align_x: iced::alignment::Horizontal::Right.into(),
                align_y: iced::alignment::Vertical::Center,
                ..Default::default()
            });
        }
    }

    /// The rows drawn as ghosts, with their index in `model.rows` (and `live`): the clip's other
    /// envelopes that have points, or none while *Show other envelopes* is off.
    fn ghosts(&self) -> impl Iterator<Item = (usize, &EnvelopeRow)> {
        self.model
            .rows
            .iter()
            .enumerate()
            .filter(|_| self.others)
            .filter_map(|(index, lane)| match &lane.kind {
                RowKind::Envelope(other)
                    if other.target != self.chosen.target && !other.points.is_empty() =>
                {
                    Some((index, &**other))
                }
                _ => None,
            })
    }

    /// The clip's other envelopes at half alpha, each scaled to its own range.
    fn paint_ghosts(&self, frame: &mut Frame, plot: &Plot) {
        for (index, other) in self.ghosts().flat_map(|(index, other)| {
            let numbers = 0..other.row.rows();
            numbers.map(move |number| (index, other.on(number)))
        }) {
            let ink = Self::ink(&self.theme, self.live.get(index).copied().flatten());
            let colour = faded(ink, detail::NON_EDITABLE_ALPHA);
            let ghost = other
                .lane(
                    *plot,
                    crate::inspector::clip_markers::extent(&self.clip, self.signature),
                    self.grid.ticks(),
                )
                .with_time(self.time(plot));
            let path = other.polyline(
                &other.points,
                &ghost,
                None,
                (
                    0.0,
                    crate::inspector::clip_markers::extent(&self.clip, self.signature).ticks()
                        as f64,
                ),
            );
            frame.stroke(&path, Stroke::default().with_color(colour).with_width(1.0));
        }
    }

    /// The lane's curve, points, selection, hover and the playhead; redrawn with the pointer.
    /// `at` is the pointer in the canvas's own coordinates.
    fn paint_live(&self, state: &State, frame: &mut Frame, size: Size, at: Option<Point>) {
        let plot = self.plot(size);
        let lane = self.lane(size);
        if let Some(selection) = self.context.content.as_ref().filter(|s| s.picks.is_none())
            && selection
                .lanes
                .contains(&lanes::Identity::Envelope(self.chosen.target.clone()))
        {
            ruler::selection(frame, &self.axis(&plot), &selection.range, 0.0, 19.0);
            ruler::selection(
                frame,
                &self.axis(&plot),
                &selection.range,
                RULER_HEIGHT,
                size.height - RULER_HEIGHT,
            );
        }
        let drag = self.drag(state);
        let painted = state.paint.as_ref().and_then(Painting::preview);
        let points = painted.as_deref().unwrap_or(self.shown(state));
        let ink = Self::ink(&self.theme, self.live_chosen);
        let hovered = match (drag, at) {
            (None, Some(at)) => match self.cap_at(size, at) {
                Some(index) => Some((self.numbers(), Hit::Point(index))),
                None => Some(self.under(size, at)),
            },
            _ => None,
        };
        let lit = self.ringed(state);
        if self.numbers() > 1 {
            let foot = plot.top + plot.height;
            let inks = (ink, &lit[..]);
            paint::stems(
                frame,
                &self.theme,
                &lane,
                points,
                inks,
                (plot.top, foot),
                true,
            );
        }
        if self.chosen.row.painted() {
            let strip = self.row_lane(size, self.numbers());
            strip::stems(frame, &self.theme, &strip, points, &lit);
        }
        let layout = self.layout(size);
        let shared = layout.shared();
        let banded = self.chosen.row.banded();
        if points.is_empty() {
            self.paint_invitation(frame, size);
        } else if shared {
            let lanes = self.row_lanes(size);
            paint::shared(
                frame,
                &self.theme,
                &self.chosen,
                &lanes,
                points,
                (ink, CURVE_WIDTH),
            );
        }
        for number in layout.shown() {
            let (row, lane) = (self.chosen.on(number), self.row_lane(size, number));
            if !points.is_empty() && !shared {
                self.paint_line(frame, (&row, &lane), points, ink);
            }
            // Of a span's two lines only what a drag would move lights up.
            let own = |on: usize| !banded || on == number || on == self.numbers();
            let hovered = hovered.filter(|(on, _)| own(*on)).map(|(_, hit)| hit);
            let quiet = shared && !banded;
            self.paint_points(frame, (&row, &lane), points, (ink, quiet), hovered, &lit);
        }
        ruler::dim(frame, &self.axis(&plot), size.height);
        if let Some(position) = self
            .context
            .content
            .as_ref()
            .and_then(content::Selection::insert_mark)
        {
            ruler::insert(
                frame,
                &self.axis(&plot),
                position,
                size.height,
                self.context.focused,
            );
        }
        if let Some(position) = self.playhead {
            ruler::playhead(frame, &self.axis(&plot), position, size.height);
        }
    }

    /// The points to ring: none under a stroke on the pad, which draws others in their place.
    fn ringed(&self, state: &State) -> Vec<usize> {
        if state.hand.drawing() {
            return Vec::new();
        }
        self.lit(self.drag(state))
    }

    /// The points drawn as chosen: the grabbed one while dragging, else those selected.
    fn lit(&self, drag: Option<&PointDrag>) -> Vec<usize> {
        if let Some(selection) = &self.context.content {
            let points = selection.points.iter();
            return points
                .filter(|(target, _)| *target == self.chosen.target)
                .map(|(_, index)| *index)
                .collect();
        }
        match drag {
            Some(drag) => drag.gesture.grabbed(),
            None => self.point,
        }
        .into_iter()
        .collect()
    }

    /// One row's line.
    fn paint_line(
        &self,
        frame: &mut Frame,
        (row, lane): (&EnvelopeRow, &Lane),
        points: &[Breakpoint],
        ink: Color,
    ) {
        let whole = (0.0, lane.length().ticks() as f64);
        if row.axis == Axis::Stepped {
            // The rounded staircase the engine sends, faintly behind the line.
            frame.stroke(
                &row.polyline(points, lane, Some(Axis::Stepped), whole),
                Stroke::default()
                    .with_color(faded(ink, detail::DIM_ALPHA))
                    .with_width(1.0),
            );
        }
        frame.stroke(
            &row.polyline(points, lane, None, whole),
            Stroke::default().with_color(ink).with_width(CURVE_WIDTH),
        );
    }

    /// One row's dots, ringed where chosen, and the stretch under the pointer with its two, in
    /// AutomationMouseOver. Where the lane is `quiet`, its rows sharing one, only the chosen and the hovered
    /// have dots.
    fn paint_points(
        &self,
        frame: &mut Frame,
        (row, lane): (&EnvelopeRow, &Lane),
        points: &[Breakpoint],
        (ink, quiet): (Color, bool),
        hovered: Option<Hit>,
        lit: &[usize],
    ) {
        let stretch = hovered.and_then(|hit| lane.stretch(hit));
        if let Some((_, span)) = &stretch {
            frame.stroke(
                &row.polyline(points, lane, None, *span),
                Stroke::default()
                    .with_color(self.theme.automation_mouse_over)
                    .with_width(CURVE_WIDTH),
            );
        }
        let centre =
            |point: &Breakpoint| Point::new(lane.x(point.time), lane.y(lane.number(point)));
        for (index, point) in points.iter().enumerate() {
            let over = match hovered {
                Some(Hit::Point(at)) => index == at,
                _ => (stretch.as_ref()).is_some_and(|(points, _)| points.contains(&index)),
            };
            if quiet && !over && !lit.contains(&index) {
                continue;
            }
            let colour = if over {
                self.theme.automation_mouse_over
            } else {
                ink
            };
            frame.fill(&Path::circle(centre(point), POINT_RADIUS), colour);
        }
        for point in lit.iter().filter_map(|index| points.get(*index)) {
            frame.stroke(
                &Path::circle(centre(point), RING_RADIUS),
                Stroke::default()
                    .with_color(self.theme.control_foreground)
                    .with_width(1.5),
            );
        }
    }

    /// An argument with no points shows its current value dotted, and says how to begin.
    fn paint_invitation(&self, frame: &mut Frame, size: Size) {
        let Some(live) = self.live_chosen else {
            return;
        };
        let plot = self.plot(size);
        let level = |number: usize| {
            let lane = self.row_lane(size, number);
            self.held.get(number).map(|value| lane.y(*value))
        };
        let shown = self.layout(size).shown();
        for y in shown.clone().filter_map(level) {
            frame.rule_dashed(
                Point::new(plot.left, y),
                Point::new(plot.left + plot.width, y),
                faded(Self::ink(&self.theme, Some(live)), INVITATION_ALPHA),
                1.5,
                &[2.0, 4.0],
            );
        }
        // A strip alone has no line, but its middle.
        let middle = (shown.is_empty()).then_some(plot.top + plot.height / 2.0);
        let Some(y) = middle.or_else(|| level(shown.start)) else {
            return;
        };
        frame.fill_text(Text {
            content: if self.laned {
                "Click the line to add a point"
            } else {
                "Click the line to start an envelope"
            }
            .into(),
            position: Point::new(
                plot.left + plot.width / 2.0,
                // Above the line, or below it when the line is near the ceiling.
                if y - plot.top > 24.0 {
                    y - 22.0
                } else {
                    y + 10.0
                },
            ),
            color: self.theme.control_foreground,
            size: iced::Pixels(detail::HEADER_SIZE as f32),
            align_x: iced::alignment::Horizontal::Center.into(),
            ..Default::default()
        });
    }
}

impl canvas::Program<Message> for OneLane {
    type State = State;

    fn update(
        &self,
        state: &mut State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let stamp = (self.key, self.context.revision, self.chosen.target.clone());
        if state.stamp.as_ref() != Some(&stamp) {
            *state = State {
                stamp: Some(stamp),
                ..Default::default()
            };
        }
        let size = bounds.size();
        if let Some(action) = self.pad_update(state, event, bounds, cursor) {
            return Some(action);
        }
        if let Some(action) = ruler::interact(
            &mut state.marker,
            &self.axis(&self.plot(size)),
            (
                self.key,
                self.context.revision,
                self.chosen.region.map(|_| self.target()),
            ),
            event,
            bounds,
            cursor,
            self.context.command_down,
        ) {
            return Some(action);
        }
        let axis = self.axis(&self.plot(size));
        if let Some(action) = ruler::zoom(
            &mut state.zoom,
            &axis,
            (self.key, self.context.window),
            event,
            bounds,
            cursor,
        ) {
            return Some(action);
        }
        let busy = state.drag.is_some()
            || state.paint.is_some()
            || state.range.is_some()
            || state.region.is_some()
            || state.hand.down()
            || state.marker.is_some()
            || state.zoom.dragging();
        if let Some(action) = ruler::wheel(
            &axis,
            (self.key, self.context.window),
            ruler::WheelKeys {
                command: self.context.command_down,
                shift: self.context.shift_down,
            },
            busy,
            event,
            bounds,
            cursor,
        ) {
            return Some(action);
        }
        let publish = |action| canvas::Action::publish(Message::Timeline(action)).and_capture();
        if matches!(event, canvas::Event::Mouse(mouse::Event::ButtonPressed(_))) {
            state.range = None;
            state.region = None;
        }
        if state.range.is_some() {
            match event {
                canvas::Event::Mouse(mouse::Event::CursorMoved { .. })
                | canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    let drag = state.range.as_mut()?;
                    let at = cursor
                        .position()
                        .map(|p| Point::new(p.x - bounds.x, p.y - bounds.y))
                        .unwrap_or(drag.pointer);
                    let time = self.lane(size).time_at(at.x, self.keys());
                    let selection = drag.update(at, time, vec![]);
                    if matches!(event, canvas::Event::Mouse(mouse::Event::ButtonReleased(_))) {
                        state.range = None;
                    }
                    return Some(publish(Action::Content(selection)));
                }
                _ => {}
            }
        }
        if let Some(region) = &mut state.region {
            region.follow(event, bounds, cursor);
            if matches!(
                event,
                canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            ) {
                let region = state.region.take()?;
                if region.moved {
                    state.drag = None;
                    return Some(publish(Action::RegionMove(region)));
                }
            } else if matches!(
                event,
                canvas::Event::Mouse(mouse::Event::CursorMoved { .. })
            ) && region.moved
            {
                return Some(canvas::Action::request_redraw().and_capture());
            }
        }
        match event {
            // A right-click settles the selection as a left click would, then opens the menu
            // of what was clicked. The value scale and the ruler take none.
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))
                if cursor.is_over(bounds) =>
            {
                let at = cursor.position_in(bounds)?;
                let plot = self.plot(size);
                state.drag = None;
                state.paint = None;
                state.last_alt = None;
                if at.x < plot.left || at.x > plot.left + plot.width || at.y < RULER_HEIGHT {
                    return None;
                }
                let lane = self.lane(size);
                let (number, hit) = self.under(size, at);
                let under = match (self.cap_at(size, at), hit) {
                    (Some(index), _) | (None, Hit::Point(index)) => menu::Under::Point(index),
                    _ => menu::Under::Space(lane.time_at(at.x, self.keys())),
                };
                let menu = Action::ContentMenu(menu::Click {
                    key: self.key,
                    revision: self.context.revision,
                    lane: lanes::Identity::Envelope(self.chosen.target.clone()),
                    under,
                });
                Some(publish(self.on_row(number, menu)))
            }
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if cursor.is_over(bounds) =>
            {
                let at = cursor.position_in(bounds)?;
                let plot = self.plot(size);
                // The value scale takes no clicks, as Live's.
                if at.x < plot.left {
                    return None;
                }
                if (crate::inspector::event_timeline_math::INSERT_STRIP_TOP..RULER_HEIGHT)
                    .contains(&at.y)
                    && at.x <= plot.left + plot.width
                {
                    let time = self.lane(size).time_at(at.x, self.keys());
                    return Some(publish(Action::Content(content::Selection::time(
                        self.key,
                        time..time,
                        vec![lanes::Identity::Envelope(self.chosen.target.clone())],
                    ))));
                }
                if at.y < RULER_HEIGHT || at.x > plot.left + plot.width {
                    return None;
                }
                if self.context.draw {
                    state.last_alt = None;
                    state.pressed = self.under(size, at).0;
                    if self.chosen.row.banded() {
                        state.pressed = paint::drawn(&self.row_lanes(size), at, state.pressed);
                    }
                    if self.row_lane(size, state.pressed).is_strip() {
                        // A strip has no height to draw a value at.
                        return Some(canvas::Action::capture());
                    }
                    state.paint = Some(Painting::envelope(
                        &self.row_lane(size, state.pressed),
                        self.chosen.on(state.pressed).threshold,
                        self.keys(),
                        at,
                    ));
                    return Some(canvas::Action::request_redraw().and_capture());
                }
                self.press(state, at, size)
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { position })
                if state.paint.is_some() =>
            {
                let at = Point::new(position.x - bounds.x, position.y - bounds.y);
                let (lane, keys) = (self.row_lane(size, state.pressed), self.keys());
                let paint = state.paint.as_mut()?;
                paint.push(Some(&lane), at, lane.ticks_at(at.x), keys);
                Some(canvas::Action::request_redraw().and_capture())
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.paint.is_some() =>
            {
                let (lane, keys) = (self.row_lane(size, state.pressed), self.keys());
                let mut paint = state.paint.take()?;
                if let Some(p) = cursor.position() {
                    let at = Point::new(p.x - bounds.x, p.y - bounds.y);
                    paint.push(Some(&lane), at, lane.ticks_at(at.x), keys);
                }
                Some(match paint.finish() {
                    Some(Outcome::Points(replacement)) => publish(self.on_row(
                        state.pressed,
                        Action::Draw(Draw::Points {
                            lane: self.target(),
                            replacement,
                        }),
                    )),
                    _ => canvas::Action::request_redraw().and_capture(),
                })
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { position })
                if state.drag.is_some() =>
            {
                let local = Point::new(position.x - bounds.x, position.y - bounds.y);
                let (keys, number) = (self.keys(), state.pressed);
                let lane = self.row_lane(size, number);
                let drag = state.drag.as_mut()?;
                drag.gesture.drag(&lane, local, keys);
                let text = drag.gesture.readout(&lane);
                let text = text.map(|r| self.readout(number, r));
                if drag.gesture.previewing() {
                    state.last_alt = None;
                }
                Some(self.hover_action(state, text))
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) if self.context.draw => {
                // The pencil follows the pointer.
                Some(canvas::Action::request_redraw())
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let at = cursor.position_in(bounds);
                let cap = at.and_then(|p| self.cap_at(size, p));
                let over = at.map(|p| (p, self.under(size, p)));
                let text = over.filter(|_| cap.is_none()).and_then(|(p, (number, _))| {
                    let read = self.row_lane(size, number).hover(p)?;
                    Some(self.readout(number, read))
                });
                let hit = cap.map(|index| (self.numbers(), Hit::Point(index)));
                let hit = hit.or(over.map(|(_, hit)| hit));
                if text != state.hover {
                    state.hover = text.clone();
                    state.hovered = hit;
                    return Some(canvas::Action::publish(Message::Timeline(Action::Hover(
                        text,
                    ))));
                }
                // The hovered segment changes ink without a message.
                (hit != state.hovered).then(|| {
                    state.hovered = hit;
                    canvas::Action::request_redraw()
                })
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.drag.is_some() =>
            {
                let drag = state.drag.take()?;
                let at = cursor.position().map_or(drag.gesture.pointer(), |p| {
                    Point::new(p.x - bounds.x, p.y - bounds.y)
                });
                let marker = drag.gesture.marker_click(at);
                let lane = self.row_lane(size, state.pressed);
                let commit = drag.gesture.release(&lane, at, self.keys());
                Some(match commit {
                    Some(commit) => {
                        state.hover = None;
                        // The lane appears with its first point; until then there is none to set.
                        publish(if self.laned {
                            Action::SetPoints(drag.lane, commit.points, commit.select)
                        } else {
                            Action::StartEnvelope(drag.lane, commit.points, commit.select)
                        })
                    }
                    None if marker => {
                        let time = self.lane(size).time_at(at.x, self.keys());
                        publish(Action::Content(content::Selection::time(
                            self.key,
                            time..time,
                            vec![lanes::Identity::Envelope(self.chosen.target.clone())],
                        )))
                    }
                    // A release that changed nothing still ends the readout and the preview.
                    None => self.hover_action(state, None).and_capture(),
                })
            }
            canvas::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: Key::Named(Named::Escape),
                ..
            }) if state.drag.is_some()
                || state.paint.is_some()
                || state.range.is_some()
                || state.region.is_some() =>
            {
                state.paint = None;
                state.range = None;
                state.region = None;
                state.drag = None;
                Some(publish(Action::ClearContent))
            }
            canvas::Event::Window(iced::window::Event::Unfocused)
            | canvas::Event::Mouse(mouse::Event::CursorLeft) => {
                state.paint = None;
                state.range = None;
                state.region = None;
                state.drag = None;
                state.hovered = None;
                Some(self.hover_action(state, None))
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &State,
        renderer: &Renderer,
        _iced: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        if let Some(gesture) = state
            .region
            .as_ref()
            .filter(|g| g.moved && g.key == self.key && g.revision == self.context.revision)
            && let Some(selection) = &self.context.content
        {
            let (clip, model, next) = crate::inspector::event_editor::regions::preview(
                &self.model,
                &self.clip,
                selection,
                gesture,
                self.grid,
                self.context.command_down,
            );
            let mut preview = self.clone();
            preview.clip = std::rc::Rc::new(clip);
            preview.model = std::rc::Rc::new(model);
            preview.context.content = Some(next);
            if let Some(e) = preview.model.rows.iter().find_map(|r| match &r.kind {
                RowKind::Envelope(e) if e.target == self.chosen.target => Some(e.clone()),
                _ => None,
            }) {
                preview.chosen = e;
            }
            return preview.draw(&State::default(), renderer, _iced, bounds, cursor);
        }

        let key = self.static_key();
        let mut layer = state.layer.borrow_mut();
        if layer.key.as_ref() != Some(&key) {
            layer
                .caches
                .iter()
                .for_each(crate::control::pixels::Cache::clear);
            layer.key = Some(key);
        }
        let mut base: Vec<Geometry> = layer
            .caches
            .iter()
            .enumerate()
            .map(|(which, cache)| {
                cache.draw(renderer, self.theme.pixels, bounds.size(), |frame| {
                    self.paint_static(which, frame, bounds.size())
                })
            })
            .collect();
        base.extend(self.paint_path(state, renderer, bounds.size()));
        base.extend(self.paint_strip(state, renderer, bounds.size()));
        let mut top = Frame::new(renderer, self.theme.pixels, bounds.size());
        // The pointer relative to the canvas; a capture may place it (QTABLE_CAPTURE_HOVER).
        let at = self
            .lane(bounds.size())
            .capture_hover()
            .or_else(|| cursor.position_in(bounds));
        self.time(&self.plot(bounds.size()))
            .within(&mut top, |top| {
                self.paint_live(state, top, bounds.size(), at)
            });
        self.paint_picture(state, &mut top, bounds.size());
        if (self.context.draw || state.hand.drawing())
            && let Some(at) = cursor.position_in(bounds).filter(|p| {
                let size = bounds.size();
                (p.y >= RULER_HEIGHT && p.x >= self.plot(size).left)
                    || self.over_pad(size, *p)
                    || state.hand.drawing()
            })
        {
            crate::control::Glyph::Pencil.paint_cursor(&mut top, at, self.theme.control_foreground);
        }
        // Capture-only (`capture::brace_drag`): the brace body dragged a beat right.
        let scripted = crate::capture::brace_drag().then(|| {
            let axis = self.axis(&self.plot(bounds.size()));
            let from = axis.x(axis.markers.loop_start) + 20.0;
            let mut drag = ruler::Drag::new(
                crate::control::timeline_brace::Part::Body,
                from,
                axis.markers,
            );
            drag.follow(&axis.time, from + axis.x(BeatTime(960)) - axis.time.left, 1);
            drag
        });
        if let Some(drag) = state.marker.as_ref().or(scripted.as_ref()) {
            let mut axis = self.axis(&self.plot(bounds.size()));
            axis.markers = drag.preview;
            axis.dragging = true;
            let mut cover = Frame::new(renderer, self.theme.pixels, bounds.size());
            cover.fill_rectangle(
                Point::ORIGIN,
                Size::new(bounds.width, RULER_HEIGHT),
                self.theme.detail_view_background,
            );
            let mut preview = Frame::new(renderer, self.theme.pixels, bounds.size());
            self.paint_ruler(&mut preview, &axis, Size::new(bounds.width, RULER_HEIGHT));
            if self.chosen.region.is_some() {
                axis.time.within(&mut preview, |preview| {
                    ruler::reference_brace(preview, &axis, self.clip.region())
                });
            }
            base.extend([
                top.into_geometry(),
                cover.into_geometry(),
                preview.into_geometry(),
            ]);
            return base;
        }
        base.push(top.into_geometry());
        base
    }

    fn mouse_interaction(
        &self,
        state: &State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        let part = cursor
            .position_in(bounds)
            .and_then(|p| self.axis(&self.plot(bounds.size())).part_at(p));
        let in_zone = cursor
            .position_in(bounds)
            .is_some_and(|p| ruler::zoom_zone(&self.axis(&self.plot(bounds.size())), p));
        if let Some(on_pad) = self.pad_interaction(state, bounds.size(), cursor.position_in(bounds))
        {
            on_pad
        } else if let Some(drag) = &state.marker {
            drag.part().interaction()
        } else if let Some(part) = part {
            part.interaction()
        } else if in_zone || state.zoom.dragging() {
            mouse::Interaction::ZoomIn
        } else if self.drag(state).is_none()
            && state.paint.is_none()
            && cursor
                .position_in(bounds)
                .is_some_and(|p| p.x < self.plot(bounds.size()).left)
        {
            mouse::Interaction::default()
        } else if self.context.draw
            && cursor
                .position_in(bounds)
                .is_some_and(|p| p.y >= RULER_HEIGHT)
        {
            mouse::Interaction::Hidden
        } else if self.drag(state).is_some_and(|d| d.gesture.previewing()) {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(bounds) {
            mouse::Interaction::Crosshair
        } else {
            mouse::Interaction::default()
        }
    }
}

impl OneLane {
    /// The strip of a colour's lane, as the points leave it that a hand or a stroke is moving.
    fn paint_strip(&self, state: &State, renderer: &Renderer, size: Size) -> Option<Geometry> {
        if !self.chosen.row.painted() {
            return None;
        }
        let painted = state.paint.as_ref().and_then(Painting::preview);
        let points = painted.as_deref().unwrap_or(self.shown(state));
        let lane = self.row_lane(size, self.numbers());
        let (looks, numbers) = ((&self.theme, size), &self.chosen.row.lane);
        Some((state.strip).draw(renderer, looks, numbers, points, &lane))
    }

    /// The Info View entry under `at`: a brace part or flag, the envelope's line and points, or
    /// the view's own entry.
    pub(super) fn info_at(&self, at: Point, size: Size) -> Id {
        if let Some(part) = self.axis(&self.plot(size)).part_at(at) {
            return ruler::info(part);
        }
        if ruler::zoom_zone(&self.axis(&self.plot(size)), at) {
            return Id::RulerZoom;
        }
        if self.over_pad(size, at) {
            return Id::LanePad;
        }
        if self.cap_at(size, at).is_some() {
            return Id::EnvelopeLine;
        }
        let strip = self.layout(size).strip;
        if strip.is_some_and(|s| at.x >= s.left && (s.top..s.top + s.height).contains(&at.y)) {
            return Id::ColourStrip;
        }
        match (at.y >= RULER_HEIGHT).then(|| self.under(size, at).1) {
            None | Some(Hit::Empty) => Id::OneLane,
            Some(_) => Id::EnvelopeLine,
        }
    }

    /// A press in the lane starts a point gesture, or with Alt held twice straightens the
    /// segment there. Nothing publishes until the release decides.
    fn press(&self, state: &mut State, at: Point, size: Size) -> Option<canvas::Action<Message>> {
        let keys = self.keys();
        let (number, hit) = self.under(size, at);
        let lane = self.row_lane(size, number);
        state.pressed = number;
        let cap = self.cap_at(size, at);
        let hit = cap.map_or(hit, Hit::Point);
        if keys.shift
            && let Hit::Point(index) = hit
        {
            return Some(
                canvas::Action::publish(Message::Timeline(Action::PickPoint(self.target(), index)))
                    .and_capture(),
            );
        }
        if hit == Hit::Empty {
            let drag = content::Drag::new(
                self.key,
                at,
                lane.time_at(at.x, keys),
                vec![lanes::Identity::Envelope(self.chosen.target.clone())],
            );
            let selection = drag.selection.clone();
            state.range = Some(drag);
            return Some(
                canvas::Action::publish(Message::Timeline(
                    self.on_row(number, Action::Content(selection)),
                ))
                .and_capture(),
            );
        }
        let region = self.context.content.as_ref().is_some_and(|s| {
            s.contains(
                &lanes::Identity::Envelope(self.chosen.target.clone()),
                lane.time_at(at.x, keys),
            ) || matches!(hit, Hit::Point(i) if s.points.contains(&(self.chosen.target.clone(),i)))
        });
        if region {
            state.region = Some(content::Move {
                key: self.key,
                revision: self.context.revision,
                from: at,
                to: at,
                copy: keys.alt,
                moved: false,
                time_scale: lane.time.ticks_per_px(),
                value_scale: if lane.is_strip() {
                    0.0
                } else {
                    1.0 / f64::from(lane.plot.height)
                },
                row: number,
            });
        }
        if keys.alt && !region {
            let now = Instant::now();
            let double = state.last_alt.take().is_some_and(|(time, previous)| {
                now.duration_since(time) <= Duration::from_millis(500)
                    && previous.distance(at) <= 5.0
            });
            if double {
                return Some(match lane.straighten(at) {
                    Some(commit) => canvas::Action::publish(Message::Timeline(Action::SetPoints(
                        self.target(),
                        commit.points,
                        None,
                    )))
                    .and_capture(),
                    None => canvas::Action::request_redraw().and_capture(),
                });
            }
            state.last_alt = Some((now, at));
        } else {
            state.last_alt = None;
        }
        let gesture = match cap {
            Some(index) => Some(Gesture::press_cap(&lane, at, index, self.point)),
            None => Gesture::press(&lane, at, keys, self.point),
        };
        state.drag = gesture.map(|gesture| PointDrag {
            gesture,
            lane: self.target(),
        });
        Some(canvas::Action::request_redraw().and_capture())
    }

    /// Publishes the readout when it changed; otherwise only asks for the redraw a preview needs.
    fn hover_action(&self, state: &mut State, text: Option<String>) -> canvas::Action<Message> {
        if state.hover == text {
            return canvas::Action::request_redraw();
        }
        state.hover = text.clone();
        canvas::Action::publish(Message::Timeline(Action::Hover(text)))
    }
}

#[cfg(test)]
mod tests;
