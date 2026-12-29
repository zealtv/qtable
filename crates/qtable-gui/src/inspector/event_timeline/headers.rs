//! Lane headers and envelope curves. The curves come from `EnvelopeRow::samples`, the
//! engine's own evaluation; nothing here knows curve maths.
use super::*;
use crate::control::theme::ink_on;
use crate::control::{Theme, measure};
use crate::inspector::lane_kind;
use crate::inspector::lane_row::{paint, strip};
use qtable_engine::model::Breakpoint;

/// Where a header's automation dot sits, and how far from it a click still counts.
const DOT_X: f32 = 14.0;
const DOT_RADIUS: f32 = 3.5;
const DOT_HIT: f32 = 8.0;
const POINT_RADIUS: f32 = 2.75;
/// The selected point's ring, and the grabbed point's growth while dragging.
const RING_RADIUS: f32 = 5.0;
/// Where an event lane's label, and an envelope lane's device and name, start.
const EVENT_LABEL_X: f32 = 8.0;
const ENVELOPE_LABEL_X: f32 = 24.0;
/// The most of an envelope header's run its device may take; the name keeps the rest.
const DEVICE_SHARE: f32 = 0.5;

fn text(frame: &mut Frame, content: String, at: Point, color: iced::Color) {
    frame.fill_text(Text {
        content,
        position: at,
        color,
        size: iced::Pixels(crate::style::detail::TEXT_SIZE as f32),
        ..Default::default()
    });
}

/// The canvas face lane headers draw in: the default font at the shared text size.
fn face() -> measure::Face {
    measure::Face::canvas(crate::style::detail::TEXT_SIZE as f32)
}

/// An envelope's ink: the lane's red while it follows the clip, grey once overridden.
fn ink(theme: &Theme, live: Option<Effective>) -> iced::Color {
    if live.is_some_and(|l| l.overridden()) {
        theme.automation_disabled
    } else {
        theme.automation_color
    }
}

fn is_message(lane: &crate::inspector::lane_model::LaneRow) -> bool {
    matches!(
        lane.kind,
        RowKind::Event {
            reference: qtable_engine::model::HitRef::Message(_),
            ..
        }
    )
}

/// A message lane reads as its message: the address in text ink, an expression in it and the
/// arguments after it in parent ink (`lane_model::header_runs`). One that doesn't fit the column
/// loses its middle, not its end (`measure::fit_message`, design of 2026-12-16), so lanes that
/// differ only at the end still read apart; the Message field and the Info View show it whole.
fn message_label(
    theme: &Theme,
    frame: &mut Frame,
    lane: &crate::inspector::lane_model::LaneRow,
    width: f32,
    y: f32,
    ink: iced::Color,
) {
    use crate::inspector::lane_model::HeaderInk;
    for (x, shown, run_ink) in message_runs(lane, width) {
        let colour = match run_ink {
            // A lane whose reference names nothing on its track reads in the notice ink.
            _ if lane.dangling => theme.search_indication,
            HeaderInk::Text => ink,
            HeaderInk::Parent => theme.path_parent,
        };
        text(frame, shown, Point::new(x, y + 5.0), colour);
    }
}

/// What a message lane's header draws in a column `width` px wide, less its inset: each run's x,
/// its text and its ink.
pub(super) fn message_runs(
    lane: &crate::inspector::lane_model::LaneRow,
    width: f32,
) -> Vec<(f32, String, crate::inspector::lane_model::HeaderInk)> {
    runs_from(&lane.name, &lane.device, EVENT_LABEL_X, width)
}

/// `message_runs` for a message `address` and its `arguments`, starting at `x`.
fn runs_from(
    address: &str,
    arguments: &str,
    mut x: f32,
    width: f32,
) -> Vec<(f32, String, crate::inspector::lane_model::HeaderInk)> {
    // The runs are measured one by one below, which can come out a fraction wider than the
    // line measured whole; a point of slack keeps the run-by-run cut from adding a second `…`.
    let (address, arguments) = measure::fit_message(address, arguments, width - x - 1.0, face());
    let mut runs = Vec::new();
    for (run, run_ink) in crate::inspector::lane_model::header_runs(&address, &arguments) {
        if x >= width {
            break;
        }
        let shown = measure::fit_ellipsis(&run, width - x, face());
        let cut = shown != run;
        runs.push((x, shown, run_ink));
        if cut {
            break;
        }
        x += measure::width(&run, face());
    }
    runs
}

/// A message row's header text as it draws in a column `label` px wide.
#[cfg(test)]
pub(super) fn message_header(lane: &crate::inspector::lane_model::LaneRow, label: f32) -> String {
    // The header's clip leaves 6 px of the column (`header`).
    message_runs(lane, label - 6.0)
        .into_iter()
        .map(|(_, shown, _)| shown)
        .collect()
}

/// How wide the column must be for row `row`'s header to show whole, less the margin right of
/// its text: where its text starts, the text, and an unlinked envelope's glyph.
pub(super) fn needed(timeline: &Timeline, row: usize) -> f32 {
    let lane = &timeline.model.rows[row];
    if let Some(group) = lane.kind.group() {
        return GROUP_NAME_X
            + measure::width(&group.name, face())
            + 8.0
            + measure::width(&group_count(group), face());
    }
    if let Some(entry) = &lane.nested {
        let shown = if entry.name.is_empty() {
            header_runs_text(&entry.address, &entry.arguments)
        } else {
            entry.name.clone()
        };
        return NESTED_LABEL_X + measure::width(&shown, face());
    }
    match timeline.envelope(row) {
        None if is_message(lane) => {
            let line = header_runs_text(&lane.name, &lane.device);
            EVENT_LABEL_X + measure::width(&line, face())
        }
        None => EVENT_LABEL_X + measure::width(&lane.name, face()),
        Some(envelope) => {
            let device = if lane.device.is_empty() {
                0.0
            } else {
                measure::width(&format!("{} · ", lane.device), face())
            };
            let glyph = if envelope.region.is_some() { 18.0 } else { 0.0 };
            ENVELOPE_LABEL_X + device + measure::width(&lane.name, face()) + glyph
        }
    }
}

/// A message lane's header text whole, as its runs draw it.
fn header_runs_text(address: &str, arguments: &str) -> String {
    crate::inspector::lane_model::header_runs(address, arguments)
        .into_iter()
        .map(|(run, _)| run)
        .collect()
}

/// The header column of one row. Event lanes keep their label; envelope lanes add the
/// automation dot, the device in parent ink beside the argument name, and the live value.
pub(super) fn header(frame: &mut Frame, timeline: &Timeline, row: usize, chosen: bool, label: f32) {
    let lane = &timeline.model.rows[row];
    let y = RULER_HEIGHT + lane.top;
    let ink_text = if chosen {
        ink_on(&timeline.theme, timeline.theme.surface_highlight)
    } else {
        timeline.theme.control_foreground
    };
    // Lane labels stay within their own column; the full address is in the event strip.
    let clip = Rectangle::new(
        Point::new(0.0, y),
        Size::new(
            label
                - if timeline.envelope(row).is_some_and(|e| e.region.is_some()) {
                    24.0
                } else {
                    6.0
                },
            lane.height,
        ),
    );
    if let Some(group) = lane.kind.group() {
        // Closed it points right, at the name; open it points down, at the rows' lanes.
        let open = timeline.model.is_open(row);
        frame.fill(
            &Path::new(|p| {
                if open {
                    p.move_to(Point::new(EVENT_LABEL_X - 1.0, y + 7.0));
                    p.line_to(Point::new(EVENT_LABEL_X + 7.0, y + 7.0));
                    p.line_to(Point::new(EVENT_LABEL_X + 3.0, y + 13.0));
                } else {
                    p.move_to(Point::new(EVENT_LABEL_X, y + 6.0));
                    p.line_to(Point::new(EVENT_LABEL_X, y + 14.0));
                    p.line_to(Point::new(EVENT_LABEL_X + 6.0, y + 10.0));
                }
                p.close();
            }),
            ink_text,
        );
        frame.with_clip(clip, |frame| {
            group_header(frame, timeline, group, (y, clip.width), ink_text);
        });
        return;
    }
    if let Some(entry) = &lane.nested {
        frame.with_clip(clip, |frame| {
            nested_header(&timeline.theme, frame, entry, (y, clip.width), ink_text);
        });
        return;
    }
    let Some(envelope) = timeline.envelope(row) else {
        frame.with_clip(clip, |frame| {
            if is_message(lane) {
                message_label(&timeline.theme, frame, lane, clip.width, y, ink_text);
                return;
            }
            text(
                frame,
                measure::fit_ellipsis(&lane.name, clip.width - EVENT_LABEL_X, face()),
                Point::new(EVENT_LABEL_X, y + 5.0),
                ink_text,
            );
        });
        return;
    };
    if envelope.region.is_some() {
        crate::control::Glyph::Unlinked.paint(
            frame,
            Rectangle::new(Point::new(label - 20.0, y + 5.0), Size::new(12.0, 12.0)),
            timeline.theme.chosen_alternative,
        );
    }
    let live = timeline.live.get(row).copied().flatten();
    frame.fill(
        &Path::circle(Point::new(DOT_X, y + 11.0), DOT_RADIUS),
        ink(&timeline.theme, live),
    );
    frame.with_clip(clip, |frame| {
        // Device and name read as one run: the device takes at most half of it, and the name
        // starts where the measured device text ends and fills the rest, each clipped by width.
        let room = clip.width - ENVELOPE_LABEL_X;
        let device = if lane.device.is_empty() {
            String::new()
        } else {
            let shown = measure::fit_ellipsis(&lane.device, room * DEVICE_SHARE, face());
            format!("{shown} · ")
        };
        let name_x = ENVELOPE_LABEL_X + measure::width(&device, face());
        text(
            frame,
            device,
            Point::new(ENVELOPE_LABEL_X, y + 5.0),
            timeline.theme.path_parent,
        );
        text(
            frame,
            measure::fit_ellipsis(&lane.name, clip.width - name_x, face()),
            Point::new(name_x, y + 5.0),
            ink_text,
        );
    });
    if let Some(live) = live {
        let held = timeline
            .context
            .held
            .get(row)
            .map_or(&[][..], |held| &held[..]);
        let content = match held {
            [] => envelope.value_text(live.value),
            _ => envelope.values_text(held),
        };
        let height = 18.0;
        let foot = y + lane.height - 6.0;
        let room = label - 24.0 - 8.0;
        if envelope.row.painted() && held.len() == envelope.row.lane.numbers.len() {
            // The colour now, where another lane has its value.
            let width = label - 24.0 - 8.0;
            let area = Rectangle::new(
                Point::new(label - 8.0 - width, foot - height),
                Size::new(width, height),
            );
            let numbers = std::array::from_fn(|number| held[number]);
            let bar = crate::control::colour::Bar {
                colour: qtable_engine::model::colour_of(numbers),
                clip: None,
            };
            bar.draw(frame, area, &timeline.theme, Default::default());
            return;
        }
        let thumbnail = envelope.row.lane.kind.map(lane_kind::of).filter(|kind| {
            let least = measure::width(&content, face()) + 2.0 * 6.0;
            !kind.banded()
                && !envelope.points.is_empty()
                && room - THUMBNAIL - THUMBNAIL_GAP >= least
        });
        if let Some(kind) = thumbnail {
            let at = Point::new(label - 8.0 - THUMBNAIL, foot + 3.0 - THUMBNAIL);
            let bounds = Rectangle::new(at, Size::new(THUMBNAIL, THUMBNAIL));
            let extent = crate::inspector::clip_markers::extent(&timeline.clip, timeline.signature);
            let runs = envelope.row.runs(&envelope.points, extent);
            let ink = ink(&timeline.theme, Some(live));
            kind.thumbnail(frame, &timeline.theme, bounds, &runs, ink);
        }
        let beside = thumbnail.map_or(0.0, |_| THUMBNAIL + THUMBNAIL_GAP);
        let width = room - beside;
        let origin = Point::new(label - 8.0 - beside - width, foot - height);
        frame.fill(
            &Path::rounded_rectangle(
                origin,
                Size::new(width, height),
                crate::style::detail::CORNER_CONTROL.into(),
            ),
            timeline.theme.field_background,
        );
        frame.with_clip(Rectangle::new(origin, Size::new(width, height)), |frame| {
            frame.fill_text(Text {
                content,
                position: Point::new(origin.x + width - 6.0, origin.y + 3.0),
                color: timeline.theme.control_foreground,
                size: iced::Pixels(crate::style::detail::TEXT_SIZE as f32),
                align_x: iced::alignment::Horizontal::Right.into(),
                ..Default::default()
            });
        });
    }
}

/// The picture of a control's lane in its header, and the room between it and the value.
const THUMBNAIL: f32 = 26.0;
const THUMBNAIL_GAP: f32 = 6.0;
/// Where a group header's name starts, right of its triangle.
const GROUP_NAME_X: f32 = 20.0;
/// How far a group header's triangle takes a press, from the column's left and the lane's top:
/// the triangle, with room either side (the mockup's 22 by 24 px).
pub(super) const TRIANGLE_HIT: Size = Size::new(22.0, 24.0);
/// An opened group's row lanes: where the row's number ends (it is right-aligned), and where
/// its name or message starts, indented under the group's name.
const NESTED_NUMBER_X: f32 = 38.0;
const NESTED_LABEL_X: f32 = 44.0;

/// How a run of an opened group's row header is inked.
#[derive(Clone, Copy, Debug, PartialEq)]
enum NestedInk {
    /// The row's number: dim, right-aligned at its x.
    Number,
    Text,
    Parent,
}

/// What the header of a row's lane inside an opened group draws in a column `width` px wide:
/// the row's number dim and right-aligned, then its name, else its message inked as a message
/// lane's is (the address in text ink, the arguments in parent ink). Each run's x and text.
fn nested_runs(
    entry: &crate::inspector::lane_model::GroupEntry,
    width: f32,
) -> Vec<(f32, String, NestedInk)> {
    use crate::inspector::lane_model::HeaderInk;
    let mut runs = vec![(NESTED_NUMBER_X, entry.number.to_string(), NestedInk::Number)];
    if entry.name.is_empty() {
        runs.extend(
            runs_from(&entry.address, &entry.arguments, NESTED_LABEL_X, width)
                .into_iter()
                .map(|(x, shown, ink)| {
                    let ink = match ink {
                        HeaderInk::Text => NestedInk::Text,
                        HeaderInk::Parent => NestedInk::Parent,
                    };
                    (x, shown, ink)
                }),
        );
    } else {
        runs.push((
            NESTED_LABEL_X,
            measure::fit_ellipsis(&entry.name, width - NESTED_LABEL_X, face()),
            NestedInk::Text,
        ));
    }
    runs
}

fn nested_header(
    theme: &Theme,
    frame: &mut Frame,
    entry: &crate::inspector::lane_model::GroupEntry,
    (y, width): (f32, f32),
    ink: iced::Color,
) {
    for (x, content, run_ink) in nested_runs(entry, width) {
        let (color, align_x) = match run_ink {
            NestedInk::Number => (theme.label_ink, iced::alignment::Horizontal::Right),
            NestedInk::Text => (ink, iced::alignment::Horizontal::Left),
            NestedInk::Parent => (theme.path_parent, iced::alignment::Horizontal::Left),
        };
        frame.fill_text(Text {
            content,
            position: Point::new(x, y + 5.0),
            color,
            size: iced::Pixels(crate::style::detail::TEXT_SIZE as f32),
            align_x: align_x.into(),
            ..Default::default()
        });
    }
}

/// What an opened group's row lane header reads in a column `label` px wide, its runs joined
/// by spaces.
#[cfg(test)]
pub(super) fn nested_text(entry: &crate::inspector::lane_model::GroupEntry, label: f32) -> String {
    // The header's clip leaves 6 px of the column (`header`).
    let runs: Vec<String> = nested_runs(entry, label - 6.0)
        .into_iter()
        .map(|(_, shown, _)| shown)
        .collect();
    let (number, rest) = runs.split_first().expect("a number first");
    format!("{number} {}", rest.concat())
}

/// A Triggers group's header text, in a column `width` px wide from `y` (its closed triangle is
/// drawn outside the clip): the device's name and how many of its rows the clip uses ("3 of 55", cut first when room runs
/// out), and under them the selected hit's row: its number and name, then its message dimmer.
fn group_header(
    frame: &mut Frame,
    timeline: &Timeline,
    group: &crate::inspector::lane_model::GroupRow,
    (y, width): (f32, f32),
    ink: iced::Color,
) {
    let room = width - GROUP_NAME_X;
    let name = measure::fit_ellipsis(&group.name, room, face());
    let cut = name != group.name;
    let after = GROUP_NAME_X + measure::width(&name, face()) + 8.0;
    text(frame, name, Point::new(GROUP_NAME_X, y + 4.0), ink);
    let count = group_count(group);
    if !cut && after + measure::width(&count, face()) <= width {
        text(
            frame,
            count,
            Point::new(after, y + 4.0),
            timeline.theme.path_parent,
        );
    }
    let Some(entry) = timeline
        .selected
        .and_then(|index| timeline.clip.events.get(index))
        .and_then(|event| group.entry(&event.definition))
    else {
        return;
    };
    let mut x = GROUP_NAME_X;
    let mut runs = vec![(format!("{}  ", entry.number), ink)];
    if !entry.name.is_empty() {
        runs.push((format!("{}  ", entry.name), ink));
    }
    runs.push((entry.text.clone(), timeline.theme.path_parent));
    for (run, colour) in runs {
        if x >= width {
            break;
        }
        let shown = measure::fit_ellipsis(&run, width - x, face());
        let cut = shown != run;
        let advance = measure::width(&run, face());
        text(frame, shown, Point::new(x, y + 19.0), colour);
        if cut {
            break;
        }
        x += advance;
    }
}

/// How many of a group's rows its clip uses, as its header reads it.
pub(super) fn group_count(group: &crate::inspector::lane_model::GroupRow) -> String {
    format!("{} of {}", group.used, group.entries.len())
}

/// The dot's click target in header coordinates, for row `row`.
pub(super) fn dot_hit(timeline: &Timeline, row: usize, point: Point) -> bool {
    let Some(lane) = timeline.model.rows.get(row) else {
        return false;
    };
    let centre = Point::new(DOT_X, RULER_HEIGHT + lane.top + 11.0);
    (point.x - centre.x).abs() <= DOT_HIT && (point.y - centre.y).abs() <= DOT_HIT
}

/// One envelope lane's curve and breakpoints from `points`, which are the committed ones or a
/// gesture's preview.
fn curve(
    frame: &mut Frame,
    timeline: &Timeline,
    layout: &Layout,
    row: usize,
    points: &[Breakpoint],
) {
    let (Some(envelope), Some(lane)) = (timeline.envelope(row), timeline.lane(row, layout)) else {
        return;
    };
    if points.is_empty() {
        return;
    }
    let colour = ink(&timeline.theme, timeline.live.get(row).copied().flatten());
    if lane.is_strip() {
        let (theme, numbers) = (&timeline.theme, &envelope.row.lane);
        let start = timeline.clip.start;
        let at = |ticks| envelope.overview_position(start, ticks);
        strip::paint(frame, theme, numbers, points, &lane, at);
        if envelope.region.is_none() {
            strip::stems(frame, theme, &lane, points, &[]);
        }
        return;
    }
    if envelope.region.is_some() {
        let start = timeline.clip.start;
        let colour = crate::control::theme::faded(colour, crate::style::detail::NON_EDITABLE_ALPHA);
        let stroke = Stroke::default().with_color(colour).with_width(1.5);
        frame.stroke(&envelope.overview_polyline(start, &lane), stroke);
        if envelope.row.banded() {
            let high = envelope.on(1).overview_polyline(start, &lane);
            frame.stroke(&high, stroke);
            paint::band(frame, &envelope.overview_band(start, &lane), colour);
        }
        return;
    }
    if envelope.row.lane.kind.is_some() {
        let lanes = timeline.number_lanes(row, layout);
        let top = RULER_HEIGHT + timeline.model.rows[row].top;
        let foot = top + timeline.model.rows[row].height;
        let theme = &timeline.theme;
        if envelope.row.banded() {
            // Its dots are always drawn, one over the other, so that a stem would only fill the band.
            paint::shared(frame, theme, envelope, &lanes, points, (colour, 1.5));
            let seen = points
                .iter()
                .filter(|p| lane.time.shows(p.time, POINT_RADIUS));
            for point in seen {
                for lane in &lanes {
                    let at = Point::new(lane.x(point.time), lane.y(lane.number(point)));
                    frame.fill(&Path::circle(at, POINT_RADIUS), colour);
                }
            }
            return;
        }
        paint::stems(
            frame,
            theme,
            &lane,
            points,
            (colour, &[]),
            (top, foot),
            false,
        );
        paint::shared(frame, theme, envelope, &lanes, points, (colour, 1.5));
        return;
    }
    let path = envelope.polyline(
        points,
        &lane,
        None,
        (
            0.0,
            crate::inspector::clip_markers::extent(&timeline.clip, timeline.signature).ticks()
                as f64,
        ),
    );
    frame.stroke(&path, Stroke::default().with_color(colour).with_width(1.5));
    for point in points
        .iter()
        .filter(|p| lane.time.shows(p.time, POINT_RADIUS))
    {
        frame.fill(
            &Path::circle(
                Point::new(lane.x(point.time), lane.y(lane.number(point))),
                POINT_RADIUS,
            ),
            colour,
        );
    }
}

/// Each envelope lane's committed curve and breakpoints, except the lane `previewing` stands
/// in for with its gesture's list.
pub(super) fn curves(
    frame: &mut Frame,
    timeline: &Timeline,
    layout: &Layout,
    previewing: Option<usize>,
) {
    for row in 0..timeline.model.rows.len() {
        if previewing == Some(row) {
            continue;
        }
        if let Some(envelope) = timeline.envelope(row) {
            curve(frame, timeline, layout, row, &envelope.points);
        }
    }
}

/// The point being dragged, over the cached curves: its lane drawn from the gesture's list
/// (the list a release would commit), and a ring on the dragged or selected point.
pub(super) fn points(frame: &mut Frame, timeline: &Timeline, state: &State, layout: &Layout) {
    let ring = |frame: &mut Frame, row: usize, point: &Breakpoint| {
        let colour = ink(&timeline.theme, timeline.live.get(row).copied().flatten());
        let lanes = timeline.number_lanes(row, layout);
        if let [lane] = &lanes[..]
            && lane.is_strip()
        {
            let point = std::slice::from_ref(point);
            strip::stems(frame, &timeline.theme, lane, point, &[0]);
            return;
        }
        if let ([lane, _, ..], Some(shown)) = (&lanes[..], timeline.model.rows.get(row)) {
            let top = RULER_HEIGHT + shown.top;
            let ends = (top, top + shown.height);
            let point = std::slice::from_ref(point);
            paint::stems(
                frame,
                &timeline.theme,
                lane,
                point,
                (colour, &[0]),
                ends,
                false,
            );
        }
        for lane in &lanes {
            let at = Point::new(lane.x(point.time), lane.y(lane.number(point)));
            frame.stroke(
                &Path::circle(at, RING_RADIUS),
                Stroke::default()
                    .with_color(timeline.theme.control_foreground)
                    .with_width(1.5),
            );
            frame.fill(&Path::circle(at, POINT_RADIUS), colour);
        }
    };
    if let Some(paint) = &state.paint
        && let Some(preview) = paint.painting.preview()
    {
        curve(frame, timeline, layout, paint.row, &preview);
        return;
    }
    if let Some(drag) = timeline.point_drag(state)
        && let Some(preview) = drag.gesture.preview()
    {
        curve(frame, timeline, layout, drag.row, preview);
        if let Some(grabbed) = drag.gesture.grabbed().and_then(|i| preview.get(i)) {
            ring(frame, drag.row, grabbed);
        }
        return;
    }
    if let Some(selection) = &timeline.context.content {
        for (target, index) in &selection.points {
            if let Some(row) = timeline
                .model
                .rows
                .iter()
                .position(|r| matches!(&r.kind, RowKind::Envelope(e) if e.target == *target))
                && let Some(envelope) = timeline.envelope(row)
                && let Some(point) = envelope.points.get(*index)
            {
                ring(frame, row, point);
            }
        }
        return;
    }
    // The selected point of the selected envelope lane.
    if let Some(index) = timeline.point
        && let Some(row) = timeline
            .model
            .rows
            .iter()
            .position(|r| matches!(&r.kind, RowKind::Envelope(e) if Some(&e.target) == timeline.envelope.as_ref()))
        && let Some(envelope) = timeline.envelope(row)
        && let Some(point) = envelope.points.get(index)
    {
        ring(frame, row, point);
    }
}

/// A hovered segment's two points, in the hover ink.
pub(super) fn hovered_points(
    frame: &mut Frame,
    lane: &crate::inspector::point_gesture::Lane,
    points: &[Breakpoint],
    colour: iced::Color,
) {
    for point in points {
        let at = Point::new(lane.x(point.time), lane.y(lane.number(point)));
        frame.fill(&Path::circle(at, POINT_RADIUS), colour);
    }
}

/// An envelope lane with no points yet shows its argument's value as a faint dotted guide.
pub(super) fn guides(frame: &mut Frame, timeline: &Timeline, layout: &Layout) {
    for row in 0..timeline.model.rows.len() {
        let Some(envelope) = timeline.envelope(row) else {
            continue;
        };
        let Some(live) = timeline.live.get(row).copied().flatten() else {
            continue;
        };
        if !envelope.points.is_empty() {
            continue;
        }
        for lane in timeline.number_lanes(row, layout) {
            let y = match lane.is_strip() {
                true => lane.plot.top + lane.plot.height / 2.0,
                false => lane.y(lane.line_at(0.0).unwrap_or(live.value)),
            };
            frame.rule_dashed(
                Point::new(layout.label, y),
                Point::new(layout.label + layout.span(), y),
                crate::control::theme::faded(
                    ink(&timeline.theme, Some(live)),
                    crate::style::detail::DIM_ALPHA,
                ),
                1.0,
                &[2.0, 4.0],
            );
        }
    }
}
