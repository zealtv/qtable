//! Where everything on the LFO stands (designed 2026-12-31, and 2027-01-01 with Sync and Phase on it), in px from
//! the top left of its face. The view draws these places and the tests check them.
use crate::control::device_layout;
use crate::style::detail;
use iced::{Rectangle, Size};

const fn at(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
    Rectangle {
        x,
        y,
        width,
        height,
    }
}

const INSET: f32 = detail::DEVICE_BODY_INSET;
const LABEL: f32 = detail::DEVICE_LABEL_ROW;
const FIELD: f32 = detail::CONTROL_HEIGHT;
const NUMBER: f32 = detail::DEVICE_NUMBER_WIDTH;
pub(super) const HEIGHT: f32 = detail::DEVICE_BODY_HEIGHT;

/// The device's width.
pub(crate) const FACE: f32 = 370.0;
/// The left column: the wave, which wave it is, what it keeps time with and where it starts, and how fast it goes.
const COLUMN: f32 = 118.0;
pub(super) const WAVE: Rectangle = at(INSET, INSET, COLUMN, 38.0);
pub(super) const CHOOSER: Rectangle = at(INSET, 46.0, COLUMN, FIELD);
pub(super) const SYNC: [Rectangle; 2] = under(INSET, 69.0, 57.0);
pub(super) const PHASE: [Rectangle; 2] = under(65.0, 69.0, NUMBER);
pub(super) const RATE: [Rectangle; 2] = under(INSET, 108.0, COLUMN);

/// A label at `x`, `y`, and its control under it.
const fn under(x: f32, y: f32, width: f32) -> [Rectangle; 2] {
    [at(x, y, width, LABEL), at(x, y + 16.0, width, FIELD)]
}

/// The rows, under their heading: five of them, and more scroll.
const ACROSS: f32 = 240.0;
const TOP: f32 = 19.0;
const ROOM: f32 = 126.0;
pub(super) const HEADING: Rectangle = at(126.0, INSET, ACROSS, device_layout::HEADING_HEIGHT);
pub(super) const ROWS: Rectangle = at(126.0, TOP, ACROSS, ROOM);
pub(super) const FOOT: Rectangle = at(
    INSET,
    HEIGHT - INSET - device_layout::FOOT_HEIGHT,
    FACE - 2.0 * INSET,
    device_layout::FOOT_HEIGHT,
);

/// From the top of one row to the next.
pub(super) const PITCH: f32 = 23.0;
/// How many rows show whole. With more, a scroll bar takes `detail::SCROLLBAR_GUTTER` of their width.
pub(super) const SHOWN: usize = 5;

/// What a row of the face holds, from its left end.
pub(super) struct Row {
    pub size: Size,
    pub name: Rectangle,
    pub bar: Rectangle,
    pub depth: Rectangle,
}

/// A row among `rows`. Beside a scroll bar its bar is the shorter for it.
pub(super) fn row(rows: usize) -> Row {
    let bar = if rows > SHOWN {
        detail::SCROLLBAR_GUTTER
    } else {
        0.0
    };
    let across = ACROSS - bar;
    let depth = across - NUMBER;
    Row {
        size: Size::new(across, FIELD),
        name: at(4.0, 0.0, 80.0, FIELD),
        bar: at(88.0, 0.0, depth - 4.0 - 88.0, FIELD),
        depth: at(depth, 0.0, NUMBER, FIELD),
    }
}
