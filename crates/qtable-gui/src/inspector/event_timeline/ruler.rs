//! The ruler, grid, playhead and marker gestures, which the All lanes view and the one-lane view
//! draw the same way: x comes from the canvas's `TimeAxis`.
//! The brace and its flags are the control layer's `timeline_brace` element.
use crate::control::pixels::Frame;
use iced::widget::canvas::{Path, Text};
use iced::{Point, Size};
use qtable_engine::model::{BeatTime, TimeSignature};
use std::ops::RangeInclusive;

use super::super::event_timeline_math::RULER_HEIGHT;
use crate::control::time_axis::{TimeAxis, Window};
use crate::control::timeline_brace::Brace;
pub(crate) use crate::control::timeline_brace::Drag;
use crate::style::detail::{
    CLIP_BRACE_TOP, INSERT_MARKER_HALF, INSERT_MARKER_INSET, INSERT_STRIP_TOP, RULER_LABEL_GAP,
    RULER_LABEL_INSET, RULER_LABEL_PAD, RULER_MIN_TICK_GAP, RULER_MINOR_TICK, RULER_TICK_FOOT,
    RULER_TICK_TOP, TIME_BAND_WIDTH,
};

/// What the time axis shows: the window of a clip's content that the canvas lays across its
/// pixels.
pub(crate) struct Axis {
    pub theme: crate::control::Theme,
    pub time: TimeAxis,
    pub signature: TimeSignature,
    /// Grid lines at this many ticks (thinned when they would crowd).
    pub grid: u64,
    pub markers: qtable_engine::model::region::Region,
    pub colour: iced::Color,
    /// A marker drag is previewing `markers`: the brace shows Live's drag fill.
    pub dragging: bool,
}

impl Axis {
    pub(crate) fn x(&self, position: BeatTime) -> f32 {
        self.time.x(position)
    }
    /// The part of the brace or its flags under `p`.
    pub(crate) fn part_at(&self, p: Point) -> Option<crate::control::timeline_brace::Part> {
        self.brace(self.theme.control_foreground).part_at(p)
    }
    /// The brace and flags of `markers`, the timeline element both canvases share.
    pub(crate) fn brace(&self, flag_ink: iced::Color) -> Brace {
        Brace {
            theme: self.theme,
            axis: self.time,
            region: self.markers,
            ink: self.colour,
            flag_ink,
        }
    }
}

fn line(frame: &mut Frame, a: Point, b: Point, colour: iced::Color) {
    frame.rule(a, b, colour, 1.0)
}

/// The multiples of `step` ticks that fall in the axis's window, as indices.
fn lines(time: &TimeAxis, step: u64) -> RangeInclusive<u64> {
    let (first, last) = time.visible_range();
    (first.ceil() as u64).div_ceil(step)..=(last.floor() as u64) / step
}

/// Grid lines, bar lines and numbers, the loop brace, and the rule beside the header column,
/// down to the frame's height.
///
/// On a zoomed axis the time area is clipped, and iced puts a clipped region under every shape
/// the same frame drew itself, whatever the order of the calls. So this belongs in a frame of
/// its own, after the frames that fill the background.
pub(crate) fn paint(frame: &mut Frame, axis: &Axis, size: Size) {
    paint_with_flags(frame, axis, size, axis.theme.control_foreground);
}

pub(crate) fn paint_with_flags(frame: &mut Frame, axis: &Axis, size: Size, flag_ink: iced::Color) {
    let bar = axis.signature.bar_length().ticks();
    let time = &axis.time;
    let marks = marks(axis);
    time.within(frame, |frame| {
        // Bound line count even for very long clips; grid choice still sets precise snapping.
        // The count thins by the ticks the window shows, so a zoomed window gets its own lines.
        let step = axis.grid;
        let stride = ((time.visible / step as f64) / (time.span / 8.0).max(1.0) as f64)
            .ceil()
            .max(1.0) as u64;
        let visible_step = step.saturating_mul(stride).max(1);
        for i in lines(time, visible_step) {
            let x = axis.x(BeatTime(i * visible_step));
            line(
                frame,
                Point::new(x, RULER_HEIGHT),
                Point::new(x, size.height),
                axis.theme.lane_grid,
            );
        }
        // Bar lines down the lanes, at the numbered bars once the numbers step over bars.
        let bar_step = bar.max(marks.label);
        for i in lines(time, bar_step) {
            let x = axis.x(BeatTime(i * bar_step));
            line(
                frame,
                Point::new(x, RULER_HEIGHT),
                Point::new(x, size.height),
                axis.theme.lane_rule,
            );
        }
        let rule = |frame: &mut Frame, x: f32, top: f32, colour| {
            frame.fill_rectangle(
                Point::new(frame.pixels().tick(x), top),
                Size::new(1.0, CLIP_BRACE_TOP - top),
                colour,
            );
        };
        // Live's short ticks one level under the numbers, standing on the brace.
        if let Some(tick) = marks.tick {
            for i in lines(time, tick).filter(|i| (i * tick) % marks.label != 0) {
                let x = axis.x(BeatTime(i * tick));
                rule(
                    frame,
                    x,
                    CLIP_BRACE_TOP - RULER_MINOR_TICK,
                    axis.theme.label_ink,
                );
            }
        }
        // Each number just right of its tick, which has a foot at its top, as in Live.
        for (ticks, content) in labels(axis, marks.label) {
            let x = axis.x(BeatTime(ticks));
            rule(frame, x, RULER_TICK_TOP, axis.theme.path_parent);
            frame.fill_rectangle(
                Point::new(frame.pixels().tick(x), RULER_TICK_TOP),
                Size::new(RULER_TICK_FOOT, 1.0),
                axis.theme.path_parent,
            );
            if x + 20.0 <= size.width {
                frame.fill_text(Text {
                    content,
                    position: Point::new(frame.pixels().tick(x) + RULER_LABEL_INSET, 1.0),
                    color: axis.theme.control_foreground,
                    size: iced::Pixels(crate::style::detail::TEXT_SIZE as f32),
                    ..Default::default()
                });
            }
        }
        frame.fill_rectangle(
            Point::new(time.left, INSERT_STRIP_TOP),
            Size::new(time.span, RULER_HEIGHT - INSERT_STRIP_TOP),
            axis.theme.control_background,
        );
        axis.brace(flag_ink).draw(frame, axis.dragging);
    });
    line(
        frame,
        Point::new(time.left, 0.0),
        Point::new(time.left, size.height),
        axis.theme.lane_rule,
    );
}

/// Where the ruler is labelled across the window, and with what.
fn labels(axis: &Axis, unit: u64) -> Vec<(u64, String)> {
    lines(&axis.time, unit)
        .map(|i| (i * unit, label(i * unit, axis.signature)))
        .collect()
}

/// The text of each ruler label, for tests.
#[cfg(test)]
pub(crate) fn label_texts(axis: &Axis) -> Vec<String> {
    labels(axis, marks(axis).label)
        .into_iter()
        .map(|(_, text)| text)
        .collect()
}

/// What the ruler marks, in ticks: a number every `label`, and a short tick every `tick`
/// between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Marks {
    pub label: u64,
    pub tick: Option<u64>,
}

/// Live's ruler, one rule whether the clip shows whole or zoomed (Live 12, 2026-12-16): number
/// the finest of sixteenths, beats, bars, then every 2, 4, 8 … bars whose spacing reaches both
/// `RULER_LABEL_GAP` and the widest number at that level with `RULER_LABEL_PAD` to spare. The
/// numbers follow the zoom, never the Grid. The short ticks go one level under: beats under
/// bars, sixteenths under beats, thirty-seconds under sixteenths, and under a bar step the
/// finest of bar, 2 bars … at least `RULER_MIN_TICK_GAP` apart.
pub(crate) fn marks(axis: &Axis) -> Marks {
    let time = &axis.time;
    let (bar, beat) = (
        axis.signature.bar_length().ticks(),
        beat_length(axis.signature),
    );
    let px = |unit: u64| unit as f64 / time.visible * f64::from(time.span);
    let extent = time.extent.ticks().max(1);
    let face = crate::control::measure::Face::canvas(crate::style::detail::TEXT_SIZE as f32);
    // A level fits once its numbers keep the least spacing and the widest of them its room;
    // the last number at a level is its widest (the most digits, in the last bar).
    let fits = |unit: u64| {
        px(unit) >= f64::from(RULER_LABEL_GAP) && {
            let widest = label((extent - 1) / unit * unit, axis.signature);
            px(unit) >= f64::from(crate::control::measure::width(&widest, face) + RULER_LABEL_PAD)
        }
    };
    let label = first_fitting(levels(axis, [SIXTEENTH, beat]), fits);
    let tick = if label > bar {
        std::iter::successors(Some(bar), |unit| Some(unit * 2))
            .find(|unit| *unit >= label || px(*unit) >= f64::from(RULER_MIN_TICK_GAP))
            .filter(|unit| *unit < label)
    } else if label == bar && beat < bar {
        Some(beat)
    } else if label >= beat && SIXTEENTH < beat {
        Some(SIXTEENTH)
    } else {
        Some(SIXTEENTH / 2)
    }
    .filter(|unit| px(*unit) >= f64::from(RULER_MIN_TICK_GAP));
    Marks { label, tick }
}

/// The units a ruler level can take, finest first: `finer` (those under a bar), the bar, then
/// 2, 4, 8 … bars until one covers the whole clip.
fn levels(axis: &Axis, finer: [u64; 2]) -> impl Iterator<Item = u64> {
    let bar = axis.signature.bar_length().ticks();
    let extent = axis.time.extent.ticks().max(1);
    let mut under: Vec<u64> = finer.into_iter().filter(|unit| *unit < bar).collect();
    under.sort_unstable();
    under.dedup();
    let steps = std::iter::successors(Some(bar.saturating_mul(2)), move |unit| {
        (*unit < extent).then(|| unit.saturating_mul(2))
    });
    under.into_iter().chain(std::iter::once(bar)).chain(steps)
}

/// The first of `levels` that `fits`, else the coarsest.
fn first_fitting(levels: impl Iterator<Item = u64>, fits: impl Fn(u64) -> bool) -> u64 {
    let mut chosen = 1;
    for unit in levels {
        chosen = unit;
        if fits(unit) {
            break;
        }
    }
    chosen
}

/// The ticks one time band spans: the finest of a beat, a bar, 2, 4, 8 … bars at least
/// `TIME_BAND_WIDTH` px wide, so the bands follow the zoom as Live's do.
fn band_unit(axis: &Axis) -> u64 {
    let time = &axis.time;
    let beat = beat_length(axis.signature);
    first_fitting(levels(axis, [beat, beat]), |unit| {
        unit as f64 / time.visible * f64::from(time.span) >= f64::from(TIME_BAND_WIDTH)
    })
}

/// The x extents of the shaded time bands, every other one counted from the clip's start, held
/// to the time area and to the clip's end.
pub(crate) fn band_spans(axis: &Axis) -> Vec<(f32, f32)> {
    let time = &axis.time;
    let unit = band_unit(axis);
    let extent = time.extent.ticks();
    let (lo, hi) = (time.left, time.left + time.span);
    let (first, last) = time.visible_range();
    let first = (first / unit as f64).floor() as u64;
    let last = (last.min(extent as f64) / unit as f64).ceil() as u64;
    (first..last)
        .filter(|k| k % 2 == 1)
        .map(|k| {
            let end = ((k + 1) * unit).min(extent);
            (
                axis.x(BeatTime(k * unit)).clamp(lo, hi),
                axis.x(BeatTime(end)).clamp(lo, hi),
            )
        })
        .filter(|(a, b)| b > a)
        .collect()
}

/// Live's subdivision shading: every other time band washed darker, from `top` down
/// `height` px, over the lanes' own alternating shades.
pub(crate) fn bands(frame: &mut Frame, axis: &Axis, top: f32, height: f32) {
    for (a, b) in band_spans(axis) {
        frame.fill_rectangle(
            Point::new(a, top),
            Size::new(b - a, height.max(0.0)),
            axis.theme.time_band(),
        );
    }
}

/// A sixteenth note, the finest label.
const SIXTEENTH: u64 = qtable_engine::model::TICKS_PER_BEAT / 4;

/// The ticks in one beat of `signature`: a quarter in x/4, an eighth in x/8.
fn beat_length(signature: TimeSignature) -> u64 {
    4 * qtable_engine::model::TICKS_PER_BEAT / u64::from(signature.denominator())
}

/// A ruler label for `ticks`: the bar alone ("3") on a bar line, "3.2" on a beat, "3.2.3" on
/// a sixteenth.
fn label(ticks: u64, signature: TimeSignature) -> String {
    let (bar, beat) = (signature.bar_length().ticks(), beat_length(signature));
    let (bars, rest) = (ticks / bar + 1, ticks % bar);
    if rest == 0 {
        bars.to_string()
    } else if rest % beat == 0 {
        format!("{bars}.{}", rest / beat + 1)
    } else {
        let sixteenths = (rest % beat) / SIXTEENTH + 1;
        format!("{bars}.{}.{sixteenths}", rest / beat + 1)
    }
}

/// Live's zero-width time selection: triangle in its own strip, with a line while
/// the editor owns focus. ChosenAlternative is the retained theme's cyan role;
/// that .ask has no separately named insert-marker colour.
pub(crate) fn insert(
    frame: &mut Frame,
    axis: &Axis,
    position: BeatTime,
    height: f32,
    focused: bool,
) {
    let x = axis.x(position);
    let ink = axis.theme.chosen_alternative;
    let triangle = Path::new(|p| {
        p.move_to(Point::new(
            x - INSERT_MARKER_HALF,
            INSERT_STRIP_TOP + INSERT_MARKER_INSET,
        ));
        p.line_to(Point::new(
            x + INSERT_MARKER_HALF,
            INSERT_STRIP_TOP + INSERT_MARKER_INSET,
        ));
        p.line_to(Point::new(x, RULER_HEIGHT));
        p.close();
    });
    frame.fill(&triangle, ink);
    if focused {
        line(
            frame,
            Point::new(x, RULER_HEIGHT),
            Point::new(x, height),
            ink,
        );
    }
}

/// The playhead: a line down from its marker on the ruler.
pub(crate) fn playhead(frame: &mut Frame, axis: &Axis, position: BeatTime, height: f32) {
    playhead_line(frame, axis, position, RULER_HEIGHT, height);
    playhead_marker(frame, axis, position);
}

/// The playhead's line between `top` and `bottom` only: an unlinked row's own playhead, or
/// the clip's playhead around unlinked rows.
pub(crate) fn playhead_line(
    frame: &mut Frame,
    axis: &Axis,
    position: BeatTime,
    top: f32,
    bottom: f32,
) {
    let x = axis.x(position);
    line(
        frame,
        Point::new(x, top),
        Point::new(x, bottom),
        axis.theme.control_foreground,
    );
}

/// The playhead's marker on the ruler.
pub(crate) fn playhead_marker(frame: &mut Frame, axis: &Axis, position: BeatTime) {
    let x = axis.x(position);
    let marker = Path::new(|p| {
        p.move_to(Point::new(x - 4.0, RULER_HEIGHT - 5.0));
        p.line_to(Point::new(x + 4.0, RULER_HEIGHT - 5.0));
        p.line_to(Point::new(x, RULER_HEIGHT));
        p.close();
    });
    frame.fill(&marker, axis.theme.control_foreground);
}

/// The x extent a time selection's shading covers. A zoomed window shows part of the range: the
/// shading stays in the time area, off the header column and the gutter. A fitted axis already
/// lies inside it.
pub(crate) fn selection_span(axis: &Axis, range: &std::ops::Range<BeatTime>) -> (f32, f32) {
    let (left, right) = (
        axis.x(range.start.min(axis.time.extent)),
        axis.x(range.end.min(axis.time.extent)),
    );
    if axis.time.is_windowed() {
        let (lo, hi) = (axis.time.left, axis.time.left + axis.time.span);
        (left.clamp(lo, hi), right.clamp(lo, hi))
    } else {
        (left, right)
    }
}

/// A content selection uses Live's selection ink in the ruler and each selected lane.
/// Both canvases call this with their own axis and vertical extent.
pub(crate) fn selection(
    frame: &mut Frame,
    axis: &Axis,
    range: &std::ops::Range<BeatTime>,
    top: f32,
    height: f32,
) {
    if range.is_empty() {
        return;
    }
    let (left, right) = selection_span(axis, range);
    frame.fill_rectangle(
        Point::new(left, top),
        Size::new((right - left).max(0.0), height),
        crate::control::theme::faded(
            axis.theme.selection_background,
            crate::style::detail::DIM_ALPHA,
        ),
    );
}

/// Content outside the played interval stays editable under a subdued layer.
/// Called after the content but before the independent insert marker and playhead.
pub(crate) fn dim(frame: &mut Frame, axis: &Axis, height: f32) {
    let end = if axis.markers.looping {
        axis.markers.loop_end
    } else {
        axis.markers.end
    };
    // With Start inside the loop, the earlier part still plays on later passes.
    let start = if axis.markers.looping {
        axis.markers.start.min(axis.markers.loop_start)
    } else {
        axis.markers.start
    };
    let ink = crate::control::theme::faded(
        axis.theme.surface_background,
        crate::style::detail::DIM_ALPHA,
    );
    for (a, b) in [
        (axis.time.left, axis.x(start)),
        (axis.x(end), axis.time.left + axis.time.span),
    ] {
        frame.fill_rectangle(
            Point::new(a, RULER_HEIGHT),
            Size::new((b - a).max(0.0), (height - RULER_HEIGHT).max(0.0)),
            ink,
        );
    }
}

/// Shared marker gesture, run before Draw Mode and content selection in both views.
/// The host resets this state on identity/revision changes. Only release publishes an edit.
pub(crate) fn interact(
    drag: &mut Option<Drag>,
    axis: &Axis,
    (key, revision, lane): (
        super::ClipKey,
        u64,
        Option<super::super::event_editor::PointTarget>,
    ),
    event: &iced::widget::canvas::Event,
    bounds: iced::Rectangle,
    cursor: iced::mouse::Cursor,
    off_grid: bool,
) -> Option<iced::widget::canvas::Action<super::Message>> {
    use iced::{
        keyboard::{Key, key::Named},
        mouse,
        widget::canvas::{Action, Event},
    };
    let redraw = || Action::request_redraw().and_capture();
    match event {
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
            let at = cursor.position_in(bounds)?;
            let part = axis.part_at(at)?;
            *drag = Some(Drag::new(part, at.x, axis.markers));
            Some(Action::publish(super::Message::Timeline(super::Action::Focus(key))).and_capture())
        }
        Event::Mouse(mouse::Event::CursorMoved { position }) if drag.is_some() => {
            drag.as_mut()?
                .follow(&axis.time, position.x - bounds.x, step(axis, off_grid));
            Some(redraw())
        }
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if drag.is_some() => {
            let mut d = drag.take()?;
            if let Some(p) = cursor.position() {
                d.follow(&axis.time, p.x - bounds.x, step(axis, off_grid));
            }
            Some(if let Some(region) = d.changed() {
                Action::publish(super::Message::Timeline(match lane {
                    Some(target) => super::Action::LaneRegion(target, Some(region)),
                    None => super::Action::Markers(key, revision, region),
                }))
                .and_capture()
            } else {
                redraw()
            })
        }
        Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: Key::Named(Named::Escape),
            ..
        })
        | Event::Window(iced::window::Event::Unfocused)
        | Event::Mouse(mouse::Event::CursorLeft)
            if drag.is_some() =>
        {
            *drag = None;
            Some(redraw())
        }
        _ => None,
    }
}

/// A ruler zoom drag in progress: Live's magnifying glass. The window it began from is kept,
/// so every move works out its window from the press, not from the one before.
pub(crate) struct ZoomDrag {
    grab: crate::control::time_axis::Grab,
    from: Option<Window>,
    origin: Point,
    shown: Option<Window>,
}

/// What the ruler's zoom zone remembers between events: the drag, and the last press for a
/// double-click.
#[derive(Default)]
pub(crate) struct Zoom {
    drag: Option<ZoomDrag>,
    last_press: Option<(std::time::Instant, Point)>,
}

impl Zoom {
    pub(crate) fn dragging(&self) -> bool {
        self.drag.is_some()
    }
}

/// Whether `at` (canvas coordinates) is in the zoom zone: the ruler above the brace row, across
/// the time area, except a Start or End flag, which keeps its own drag.
pub(crate) fn zoom_zone(axis: &Axis, at: Point) -> bool {
    let time = &axis.time;
    at.x >= time.left
        && at.x <= time.left + time.span
        && (0.0..crate::style::detail::CLIP_BRACE_TOP).contains(&at.y)
        && axis.part_at(at).is_none()
}

/// The ruler's zoom gesture, run after the marker gesture in both canvases. A press in the zone
/// starts a drag that zooms about the pressed time (down zooms in) and scrolls sideways;
/// a second press within 500 ms and 5 px zooms to the time selection, or out to the whole clip.
/// Nothing here reaches the engine: it publishes the clip's window, nothing else.
pub(crate) fn zoom(
    state: &mut Zoom,
    axis: &Axis,
    (key, window): (super::ClipKey, Option<Window>),
    event: &iced::widget::canvas::Event,
    bounds: iced::Rectangle,
    cursor: iced::mouse::Cursor,
) -> Option<iced::widget::canvas::Action<super::Message>> {
    use iced::{
        keyboard::{Key, key::Named},
        mouse,
        widget::canvas::{Action, Event},
    };
    let time = &axis.time;
    let moved = |drag: &mut ZoomDrag, at: Point| {
        let next = drag.grab.at(
            time.extent,
            time.span,
            at.x - drag.origin.x,
            at.y - drag.origin.y,
        );
        let changed = next != drag.shown;
        drag.shown = next;
        changed.then(|| {
            Action::publish(super::Message::Timeline(super::Action::Zoom(key, next))).and_capture()
        })
    };
    match event {
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
            let at = cursor.position_in(bounds)?;
            if !zoom_zone(axis, at) {
                return None;
            }
            let now = crate::gesture_clock::now();
            let double = state.last_press.take().is_some_and(|(then, previous)| {
                now.duration_since(then) <= std::time::Duration::from_millis(500)
                    && previous.distance(at) <= 5.0
            });
            if double {
                state.drag = None;
                return Some(
                    Action::publish(super::Message::Timeline(super::Action::ZoomTo(key)))
                        .and_capture(),
                );
            }
            state.last_press = Some((now, at));
            let fraction = f64::from(at.x - time.left) / f64::from(time.span.max(1.0));
            state.drag = Some(ZoomDrag {
                grab: crate::control::time_axis::Grab::new(window, time.extent, fraction),
                from: window,
                origin: at,
                shown: window,
            });
            Some(Action::request_redraw().and_capture())
        }
        Event::Mouse(mouse::Event::CursorMoved { position }) if state.drag.is_some() => {
            let at = Point::new(position.x - bounds.x, position.y - bounds.y);
            let drag = state.drag.as_mut()?;
            // A press that wanders is a drag, not the first half of a double-click.
            if at.distance(drag.origin) > 5.0 {
                state.last_press = None;
            }
            Some(moved(drag, at).unwrap_or_else(|| Action::request_redraw().and_capture()))
        }
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.drag.is_some() => {
            let mut drag = state.drag.take()?;
            let last = cursor
                .position()
                .map(|p| Point::new(p.x - bounds.x, p.y - bounds.y));
            Some(
                last.and_then(|at| moved(&mut drag, at))
                    .unwrap_or_else(|| Action::request_redraw().and_capture()),
            )
        }
        // Escape puts the window back as the press found it.
        Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: Key::Named(Named::Escape),
            ..
        }) if state.drag.is_some() => {
            let drag = state.drag.take()?;
            state.last_press = None;
            Some(
                Action::publish(super::Message::Timeline(super::Action::Zoom(
                    key, drag.from,
                )))
                .and_capture(),
            )
        }
        // A right-press ends the drag where it is: unlike Escape, the window stays as the last
        // move left it. It is captured, so it opens no menu; a later right-press does.
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) if state.drag.is_some() => {
            state.drag = None;
            state.last_press = None;
            Some(Action::request_redraw().and_capture())
        }
        Event::Window(iced::window::Event::Unfocused) | Event::Mouse(mouse::Event::CursorLeft)
            if state.drag.is_some() =>
        {
            state.drag = None;
            state.last_press = None;
            Some(Action::request_redraw().and_capture())
        }
        _ => None,
    }
}

/// Which wheel gestures reach the window: held ⌘ (Ctrl off the Mac) zooms about the time under
/// the pointer, and a sideways scroll, or Shift with a vertical one, moves the window. A plain
/// vertical scroll is left alone for the Overview's lane list.
#[derive(Clone, Copy)]
pub(crate) struct WheelKeys {
    pub command: bool,
    pub shift: bool,
}

/// A wheel event over the time area. It is captured only when it changes the window, and is
/// ignored while any other gesture runs (`busy`).
pub(crate) fn wheel(
    axis: &Axis,
    (key, window): (super::ClipKey, Option<Window>),
    keys: WheelKeys,
    busy: bool,
    event: &iced::widget::canvas::Event,
    bounds: iced::Rectangle,
    cursor: iced::mouse::Cursor,
) -> Option<iced::widget::canvas::Action<super::Message>> {
    use crate::control::time_axis::{WHEEL_LINE_PX, WHEEL_OCTAVE_PX};
    use iced::{mouse, widget::canvas::Event};
    let Event::Mouse(mouse::Event::WheelScrolled { delta }) = event else {
        return None;
    };
    let time = &axis.time;
    let at = cursor.position_in(bounds)?;
    if busy || at.x < time.left || at.x > time.left + time.span {
        return None;
    }
    let (dx, dy) = match *delta {
        mouse::ScrollDelta::Lines { x, y } => {
            (f64::from(x) * WHEEL_LINE_PX, f64::from(y) * WHEEL_LINE_PX)
        }
        mouse::ScrollDelta::Pixels { x, y } => (f64::from(x), f64::from(y)),
    };
    let next = if keys.command {
        let travel = if dy != 0.0 { dy } else { dx };
        let fraction = f64::from(at.x - time.left) / f64::from(time.span.max(1.0));
        Window::zoom_about(
            window,
            time.extent,
            fraction,
            (travel / WHEEL_OCTAVE_PX).exp2(),
        )
    } else if keys.shift || dx.abs() > dy.abs() {
        let travel = if dx.abs() >= dy.abs() { dx } else { dy };
        // Positive travel moves the content right, the window left.
        Window::scroll(window, time.extent, -travel * time.ticks_per_px())
    } else {
        return None;
    };
    (next != window.and_then(|w| w.normalised(time.extent))).then(|| {
        iced::widget::canvas::Action::publish(super::Message::Timeline(super::Action::Zoom(
            key, next,
        )))
        .and_capture()
    })
}

/// The Info View entry for a brace part.
pub(crate) fn info(part: crate::control::timeline_brace::Part) -> crate::info::Id {
    use crate::control::timeline_brace::Part;
    use crate::info::Id;
    match part {
        Part::Start => Id::StartMarker,
        Part::End => Id::EndMarker,
        Part::LoopStart => Id::LoopStart,
        Part::LoopEnd => Id::LoopEnd,
        Part::Body => Id::LoopBrace,
    }
}

fn step(axis: &Axis, off_grid: bool) -> u64 {
    if off_grid { 1 } else { axis.grid }
}

/// The clip's original brace, above the active envelope brace; it takes no gestures.
pub(crate) fn reference_brace(
    frame: &mut Frame,
    axis: &Axis,
    region: qtable_engine::model::region::Region,
) {
    crate::control::timeline_brace::reference(&axis.theme, frame, &axis.time, region);
}

#[cfg(test)]
mod tests;
