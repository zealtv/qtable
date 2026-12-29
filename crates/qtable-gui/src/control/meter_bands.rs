//! Address bands drawn in the meter's box (mockup V4, accepted 2026-12-01): a small spectrum, one
//! band per address left to right, in the order Score reads top to bottom (`Form::order`), then
//! "other". Each band stands on a foot, a 2 px mark at the floor, and rises from it by the rate,
//! on the log scale Peak and flow uses (`position`).
//!
//! - **Events** are segmented: 2 px segments with a 1 px gap, so a hit reads as a stack of
//!   ticks. Their height is the rate of the latest hit (the dim column of Peak and flow).
//! - **Parameters** are solid: the dim column over a bright bar, the two marks Peak and flow
//!   draws.
//! - **Other**, the addresses past the 16 that get a band of their own, is a solid band in a
//!   lighter shade of the ink: it sums unlike things, so it claims neither look.
//! - The **foot** is lit for a few seconds after a send and faint after, so an address that
//!   rarely sends still shows. An address that carries a colour stands on the colour it sent last,
//!   under a grey rule, fading less far (decided 2026-12-29); everything above stays in the ink.
//!
//! The bands share the box's width, centred, with the widest pitch that fits (a band is a pitch
//! less 1 px wide, at most `MAX_PITCH`). Their height leaves the fault cell its corner: bands
//! never rise into the rows the cell takes, whichever band stands below it.
use super::meter::{fault_cell, interior};
use super::meter_score::Inks;
use crate::control::pixels::Frame;
use iced::{Color, Point, Rectangle, Size};

/// A band's look, which follows what its address sends (`Other` folds both).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BandKind {
    Event,
    Parameter,
    Other,
}

/// What one band draws: positions on the scale (0 to 1) and how lit its foot is (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BandMark {
    pub kind: BandKind,
    /// The bright bar: the average rate. Solid bands only.
    pub flow: f32,
    /// The latest hit's rate, falling back slowly: the whole segmented stack of an event, the
    /// dim column of a parameter.
    pub column: f32,
    /// 1 right after a send, falling to 0.
    pub foot: f32,
    /// The colour an address that carries one sent last: red, green and blue, each 0 to 1.
    pub sent: Option<[f32; 3]>,
}

/// The widest pitch (a band and its 1 px gap): a lone band is as wide as Peak and flow's column.
pub(crate) const MAX_PITCH: u32 = 12;
/// The foot's height, and the gap between it and the bar above.
pub(crate) const FOOT_HEIGHT: f32 = 2.0;
const FOOT_GAP: f32 = 1.0;
/// An event's segments: this tall, this far apart.
const SEGMENT_HEIGHT: f32 = 2.0;
const SEGMENT_PITCH: f32 = 3.0;
/// Between the fault cell's bottom edge and the highest a band reaches.
pub(crate) const CELL_GAP: f32 = 1.0;
/// The dim column's opacity, as Peak and flow's.
const COLUMN_ALPHA: f32 = 0.36;
/// The foot's opacity, faint and lit.
const FOOT_FAINT: f32 = 0.16;
const FOOT_LIT: f32 = 0.76;
/// The same where the foot is the colour that was sent, so it can still be told when it is old.
const COLOUR_FAINT: f32 = 0.45;
const COLOUR_LIT: f32 = 1.0;
/// The grey rule over a colour's foot.
const RULE_HEIGHT: f32 = 1.0;
const RULE_ALPHA: f32 = 0.9;
/// How much of its ink "other" keeps.
const OTHER_KEEPS: f32 = 0.6;

/// Where the bands stand: how many fit, how wide each is, and where the first begins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Layout {
    /// Left edges are `left + index * pitch`.
    pub left: f32,
    pub pitch: f32,
    /// Each band is `pitch - 1` wide.
    pub width: f32,
}

/// The widest pitch that fits `count` bands in `available` px, no wider than `MAX_PITCH`.
/// `count` bands take `count * pitch - 1` px (no gap after the last).
pub(crate) fn pitch_for(count: usize, available: f32) -> u32 {
    let count = count.max(1) as u32;
    let fits = ((available.max(0.0) as u32) + 1) / count;
    fits.clamp(2, MAX_PITCH)
}

/// The bands' places in `bounds` for `count` of them: centred in the drawing area.
pub(crate) fn layout(bounds: Rectangle, count: usize) -> Layout {
    let inside = interior(bounds);
    let pitch = pitch_for(count, inside.width);
    let used = (count as u32 * pitch).saturating_sub(1) as f32;
    let spare = (inside.width - used).max(0.0);
    Layout {
        left: inside.x + (spare / 2.0).floor(),
        pitch: pitch as f32,
        width: (pitch - 1) as f32,
    }
}

/// The band at `point` (in `bounds`' own coordinates) among `count`, by its column: from the
/// well's floor to its top, the band's width and the gap to its right, so a press that misses a
/// narrow band by a pixel still finds it. `None` outside the drawing area, or beside the bands.
pub(crate) fn band_at(bounds: Rectangle, count: usize, point: Point) -> Option<usize> {
    if count == 0 || !interior(bounds).contains(point) {
        return None;
    }
    let layout = layout(bounds, count);
    let column = ((point.x - layout.left) / layout.pitch).floor();
    (column >= 0.0 && (column as usize) < count).then_some(column as usize)
}

/// The rows bands may use: from the floor of the drawing area up to under the fault cell.
/// Returns the floor's y and the whole pixels of travel above the foot.
fn travel(bounds: Rectangle) -> (f32, f32) {
    let inside = interior(bounds);
    let cell = fault_cell(bounds);
    let floor = inside.y + inside.height;
    let top = cell.y + cell.height + CELL_GAP;
    let height = (floor - FOOT_HEIGHT - FOOT_GAP - top).max(0.0);
    (floor, height)
}

/// The pixels a position stands above the foot, in whole pixels.
fn rise(travel: f32, position: f32) -> f32 {
    (travel * position.clamp(0.0, 1.0)).round()
}

/// One band's rectangles, in the order they paint: the dim column, the bar, the segments; and
/// its foot. Left to right by `index` of `count`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BandRects {
    pub foot: Rectangle,
    /// The grey line over a foot that is a colour that was sent.
    pub rule: Option<Rectangle>,
    /// Parameters and other: the dim column and the bright bar behind it.
    pub column: Option<Rectangle>,
    pub bar: Option<Rectangle>,
    /// Events: the stack of segments from the bottom.
    pub segments: Vec<Rectangle>,
}

pub(crate) fn rects(bounds: Rectangle, index: usize, count: usize, mark: BandMark) -> BandRects {
    let layout = layout(bounds, count);
    let (floor, travel) = travel(bounds);
    let x = layout.left + index as f32 * layout.pitch;
    // The rule lifts what stands over it by a pixel. At the very top of the scale that is a pixel
    // shorter, to stay clear of the fault cell; every other height is its neighbours'.
    let rule = mark.sent.map(|_| RULE_HEIGHT);
    let base = floor - FOOT_HEIGHT - FOOT_GAP - rule.unwrap_or(0.0);
    let most = travel - rule.unwrap_or(0.0);
    let finite = |value: f32| if value.is_finite() { value } else { 0.0 };
    let rise = |position: f32| rise(travel, finite(position)).min(most);
    let bar = |position: f32| {
        let height = rise(position);
        (height > 0.0).then(|| {
            Rectangle::new(
                Point::new(x, base - height),
                Size::new(layout.width, height),
            )
        })
    };
    let (mut column, mut solid, mut segments) = (None, None, Vec::new());
    match mark.kind {
        BandKind::Event => {
            let height = rise(mark.column);
            if height > 0.0 {
                // Whole segments within the height, and always one for a hit that shows.
                let count = (((height + 1.0) / SEGMENT_PITCH).floor() as usize).max(1);
                segments = (0..count)
                    .map(|segment| {
                        Rectangle::new(
                            Point::new(x, base - segment as f32 * SEGMENT_PITCH - SEGMENT_HEIGHT),
                            Size::new(layout.width, SEGMENT_HEIGHT),
                        )
                    })
                    .collect();
            }
        }
        BandKind::Parameter | BandKind::Other => {
            column = bar(mark.column);
            solid = bar(mark.flow);
        }
    }
    BandRects {
        foot: Rectangle::new(
            Point::new(x, floor - FOOT_HEIGHT),
            Size::new(layout.width, FOOT_HEIGHT),
        ),
        rule: rule.map(|height| {
            Rectangle::new(
                Point::new(x, floor - FOOT_HEIGHT - height),
                Size::new(layout.width, height),
            )
        }),
        column,
        bar: solid,
        segments,
    }
}

/// The foot's opacity: faint at rest, lit by `foot` (0 to 1).
pub(crate) fn foot_alpha(foot: f32, sent: bool) -> f32 {
    let foot = if foot.is_finite() {
        foot.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (faint, lit) = if sent {
        (COLOUR_FAINT, COLOUR_LIT)
    } else {
        (FOOT_FAINT, FOOT_LIT)
    };
    faint + (lit - faint) * foot
}

/// Paint the bands in `ink`; `nowhere` where the strip's sends go nowhere, which veils the colours
/// that were sent.
pub(crate) fn paint(
    frame: &mut Frame,
    bounds: Rectangle,
    bands: &[BandMark],
    inks: &Inks,
    ink: Color,
    nowhere: bool,
) {
    let count = bands.len();
    for (index, mark) in bands.iter().enumerate() {
        let keeps = if mark.kind == BandKind::Other {
            OTHER_KEEPS
        } else {
            1.0
        };
        let shade = |alpha: f32| super::theme::faded(ink, alpha * keeps);
        let rects = rects(bounds, index, count, *mark);
        let lit = foot_alpha(mark.foot, mark.sent.is_some());
        let foot = match mark.sent {
            Some(sent) => super::theme::faded(inks.sent(sent, nowhere), lit),
            None => shade(lit),
        };
        frame.fill_rectangle(rects.foot.position(), rects.foot.size(), foot);
        if let Some(rule) = rects.rule {
            let grey = super::theme::faded(inks.rule(), RULE_ALPHA);
            frame.fill_rectangle(rule.position(), rule.size(), grey);
        }
        if let Some(column) = rects.column {
            frame.fill_rectangle(column.position(), column.size(), shade(COLUMN_ALPHA));
        }
        if let Some(bar) = rects.bar {
            frame.fill_rectangle(bar.position(), bar.size(), shade(1.0));
        }
        for segment in rects.segments {
            frame.fill_rectangle(segment.position(), segment.size(), shade(1.0));
        }
    }
}

/// The highest a band may reach, for tests and for checking nothing climbs into the fault cell.
#[cfg(test)]
pub(crate) fn ceiling(bounds: Rectangle) -> f32 {
    let (floor, travel) = travel(bounds);
    floor - FOOT_HEIGHT - FOOT_GAP - travel
}

#[cfg(test)]
mod tests;
