//! The lane-name column's right edge: a drag sets the set's one width, and a double-click fits
//! the longest name of the clip showing (design of 2026-12-16). The edge is an 8 pt line over
//! the ruler's corner and every lane. A hit or an envelope point drawn on it keeps its press, so
//! a hit at the clip's start still selects and drags, and so does the brace right of it.
use super::*;
use crate::inspector::label_width;

/// How far either side of the column's edge a press grabs it.
const EDGE_HALF: f32 = 4.0;
/// Presses this close in time on the edge make a double-click, as on the timeline's lanes.
const DOUBLE_CLICK: Duration = Duration::from_millis(500);
/// Right of a name, what a fitted column keeps before its edge: the header's clip inset (6) and
/// 2 more, as the mockup of 2026-12-16 fits.
const FIT_MARGIN: f32 = 8.0;

/// A drag of the edge: where it began, the width it last published, and whether the cursor moved
/// it at all, so a plain click publishes nothing (the width it drew may be a stored width held
/// to the editor's range, which a click must not write back).
#[derive(Clone, Copy, Debug)]
pub(super) struct Resize {
    origin_x: f32,
    start: f32,
    last: f32,
    moved: bool,
}

impl Timeline {
    /// Whether a press at `point` (canvas coordinates) grabs the column's edge.
    pub(super) fn on_label_edge(&self, point: Point, layout: &Layout) -> bool {
        if (point.x - layout.label).abs() > EDGE_HALF {
            return false;
        }
        match self.part {
            // The ruler's corner owns the edge's left half; right of it, the brace's start
            // flag and loop start keep their press.
            Part::Header => {
                point.y < RULER_HEIGHT
                    && (point.x < layout.label
                        || self
                            .axis(layout, style::TEXT)
                            .brace(style::TEXT)
                            .part_at(point)
                            .is_none())
            }
            Part::Lanes => {
                point.y >= RULER_HEIGHT
                    && layout.hit(point, &self.clip.events, &self.model).is_none()
                    && !layout.lane_at(point, &self.model).is_some_and(|row| {
                        self.lane(row, layout).is_some_and(|lane| {
                            matches!(
                                lane.hit(point),
                                crate::inspector::point_gesture::Hit::Point(_)
                            )
                        })
                    })
            }
        }
    }

    /// The edge's own gesture, ahead of every other: a press on it, and while it is held, each
    /// move and the release. `None` leaves the event to the rest of the canvas.
    pub(super) fn label_edge(
        &self,
        state: &mut State,
        layout: &Layout,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let publish = |action| canvas::Action::publish(Message::Timeline(action)).and_capture();
        match event {
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if cursor.is_over(bounds) =>
            {
                let point = cursor.position_in(bounds)?;
                if !self.on_label_edge(point, layout) {
                    state.last_edge = None;
                    return None;
                }
                let now = crate::gesture_clock::now();
                if state
                    .last_edge
                    .is_some_and(|then| now.duration_since(then) <= DOUBLE_CLICK)
                {
                    state.last_edge = None;
                    state.resize = None;
                    return Some(publish(Action::LabelWidth(self.fitted_label(bounds.width))));
                }
                state.last_edge = Some(now);
                state.resize = Some(Resize {
                    origin_x: cursor.position()?.x,
                    start: layout.label,
                    last: layout.label,
                    moved: false,
                });
                Some(canvas::Action::request_redraw().and_capture())
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let resize = state.resize.as_mut()?;
                let x = interaction::moved_to(cursor, *position).x;
                let width =
                    label_width::shown(Some(resize.start + x - resize.origin_x), bounds.width);
                if width == resize.last {
                    return Some(canvas::Action::capture());
                }
                resize.last = width;
                resize.moved = true;
                Some(publish(Action::LabelDrag(width)))
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let resize = state.resize.take()?;
                if !resize.moved {
                    return Some(canvas::Action::capture());
                }
                Some(publish(Action::LabelWidth(resize.last)))
            }
            _ => None,
        }
    }

    /// The width that shows every name of the clip whole, up to `label_width::FIT_MAX` and the
    /// range an editor `canvas` px wide allows.
    pub(super) fn fitted_label(&self, canvas: f32) -> f32 {
        let widest = (0..self.model.rows.len())
            .map(|row| headers::needed(self, row))
            .fold(0.0_f32, f32::max);
        if widest <= 0.0 {
            return label_width::DEFAULT;
        }
        let fitted = (widest + FIT_MARGIN).ceil().min(label_width::FIT_MAX);
        label_width::shown(Some(fitted), canvas)
    }
}
