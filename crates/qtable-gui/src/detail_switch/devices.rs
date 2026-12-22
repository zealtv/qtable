//! The device thumbnail's drawing: a track's chain in 72 × 18 px, one block per device.
//!
//! Each block is as wide, in proportion, as the real device in the chain, at the scale a device
//! of that height keeps (so one device doesn't stretch across the well). A body lighter than the
//! well sits under a still lighter title edge, which carries an orange dot while the device is on;
//! the whole block fades when it is off, and the edge turns selection blue on a selected device.
//! The body shows what the face is made of: columns for a Surface, rows for a Monitor. An empty
//! chain is a dashed outline.
//!
//! The three tones follow the mockup of 2026-12-02 (well #2b2b2b, body #3e3e3e, title edge #6a6a6a)
//! through the theme's `chain_background`, `detail_view_background` and `device_title_background`,
//! the same three the real chain uses for its ground, device body and title.
use iced::widget::canvas::{Frame, LineDash, Path, Stroke};
use iced::{Color, Point, Size};
use qtable_engine::model::{Definitions, Device, DeviceId, DeviceKind};

use super::DEVICE_SIZE;
use crate::control::Theme;

/// The blocks sit this far in from the well's edge on every side (the mockup's 2 px).
const PAD: f32 = 2.0;
/// The room the blocks share across the well, and their height.
const AREA_WIDTH: f32 = DEVICE_SIZE.width - 2.0 * PAD;
const AREA_HEIGHT: f32 = DEVICE_SIZE.height - 2.0 * PAD;
/// A real device's height in the chain, in logical px, as the mockup measured it (189), and the
/// factor by which the mockup lets a block be taller in proportion than a real device is. Together
/// they cap the scale: one device keeps a device's proportions (`(h - 4) / 189 * 1.6` in the
/// mockup, 14 px tall here) instead of stretching across the well.
const REAL_HEIGHT: f32 = 189.0;
const HEIGHT_STRETCH: f32 = 1.6;
/// The lighter title edge along the top of a block.
const TITLE: f32 = 3.0;
/// The orange dot in the title edge, and the narrowest block that has room for it and for
/// the body's lines.
const DOT: f32 = 2.0;
const DETAILED_WIDTH: f32 = 6.0;
/// A block is never narrower than this, however many devices share the chain.
const MIN_BLOCK: f32 = 3.0;
/// The gap between blocks, at least.
const MIN_GAP: f32 = 1.0;
/// A Monitor's body is drawn as 1 px rows this far apart.
const MONITOR_ROW_PITCH: f32 = 3.0;
/// A device that is off keeps this much of its strength.
const OFF_STRENGTH: f32 = 0.4;
const DASH: [f32; 2] = [3.0, 2.0];

/// What a block's body shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Inside {
    /// A Surface: this many columns of cells.
    Columns(usize),
    /// A Monitor: rows of text.
    Rows,
    /// A face with no cells to show.
    Plain,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Block {
    /// The device's width in the chain, in logical px.
    pub width: f32,
    pub on: bool,
    pub selected: bool,
    pub inside: Inside,
}

/// `shown_on` says whether a device shows as on: Device On as playback has it, as the device's
/// own face shows it, not the stored switch.
pub(crate) fn blocks(
    devices: &[Device],
    definitions: &Definitions,
    selected: &[DeviceId],
    shown_on: impl Fn(&Device) -> bool,
) -> Vec<Block> {
    devices
        .iter()
        .map(|device| Block {
            width: crate::device_chain::device_width(device, definitions),
            on: shown_on(device),
            selected: selected.contains(&device.id),
            inside: match device.kind {
                DeviceKind::Monitor(_) => Inside::Rows,
                _ => match crate::device_chain::device_columns(device, definitions) {
                    0 => Inside::Plain,
                    columns => Inside::Columns(columns),
                },
            },
        })
        .collect()
}

/// The most the real widths may be scaled by, set by the blocks' height.
pub(super) fn scale_cap() -> f32 {
    AREA_HEIGHT / REAL_HEIGHT * HEIGHT_STRETCH
}

/// Where each block sits across the well: its left edge and width, in px from the left edge of
/// the area the blocks share. The real widths and the chain's 8 px gaps are scaled together, to
/// fill the area or to `scale_cap`, whichever is smaller; a block never gets thinner than
/// `MIN_BLOCK`, nor a gap than `MIN_GAP`, unless there are so many devices (over 17) that every
/// block is the same share of the area.
pub(super) fn layout(blocks: &[Block]) -> Vec<(f32, f32)> {
    if blocks.is_empty() {
        return Vec::new();
    }
    let gaps = blocks.len() as f32 - 1.0;
    // So many devices that even the minimums overflow the well: equal blocks, the least gaps.
    if blocks.len() as f32 * MIN_BLOCK + gaps * MIN_GAP > AREA_WIDTH {
        let width = (AREA_WIDTH - gaps * MIN_GAP) / blocks.len() as f32;
        return (0..blocks.len())
            .map(|i| (i as f32 * (width + MIN_GAP), width))
            .collect();
    }
    let real = blocks.iter().map(|block| block.width).sum::<f32>()
        + gaps * crate::style::detail::CHAIN_GAP;
    let scale = (AREA_WIDTH / real.max(1.0)).min(scale_cap());
    let gap = (crate::style::detail::CHAIN_GAP * scale).max(MIN_GAP);
    let mut widths: Vec<f32> = blocks
        .iter()
        .map(|block| (block.width * scale).max(MIN_BLOCK))
        .collect();
    // Minimums and gaps can overshoot the well; give the excess back to the blocks that have it.
    let room = AREA_WIDTH - gaps * gap;
    let total: f32 = widths.iter().sum();
    if total > room {
        let spare: f32 = widths.iter().map(|w| w - MIN_BLOCK).sum();
        let take = ((total - room) / spare.max(f32::EPSILON)).min(1.0);
        for width in &mut widths {
            *width -= (*width - MIN_BLOCK) * take;
        }
    }
    let mut x = 0.0;
    widths
        .into_iter()
        .map(|width| {
            let place = (x, width);
            x += width + gap;
            place
        })
        .collect()
}

fn faded(colour: Color, on: bool) -> Color {
    if on {
        colour
    } else {
        Color {
            a: colour.a * OFF_STRENGTH,
            ..colour
        }
    }
}

/// One filled rectangle of the drawing, in px from the well's top-left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Fill {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub colour: Color,
}

/// The chain's drawing, back to front, over the well's ground: what `paint_chain` fills. Kept apart
/// from the canvas so the tones and the lines can be tested without a renderer.
pub(super) fn fills(blocks: &[Block], theme: &Theme) -> Vec<Fill> {
    let mut out = Vec::new();
    for (block, (x, width)) in blocks.iter().zip(layout(blocks)) {
        let (x, width) = (PAD + x.round(), width.round().max(1.0));
        let mut rect = |dx: f32, y: f32, w: f32, h: f32, colour: Color| {
            out.push(Fill {
                x: x + dx,
                y: PAD + y,
                width: w,
                height: h,
                colour: faded(colour, block.on),
            });
        };
        rect(0.0, 0.0, width, AREA_HEIGHT, theme.detail_view_background);
        let edge = if block.selected {
            theme.selection_background
        } else {
            theme.device_title_background
        };
        rect(0.0, 0.0, width, TITLE, edge);
        if width < DETAILED_WIDTH {
            continue;
        }
        if block.on {
            rect(1.0, 0.5, DOT, DOT, theme.chosen_default);
        }
        let body = AREA_HEIGHT - TITLE;
        match block.inside {
            Inside::Columns(columns) => {
                // A 1 px rule in the well's colour between columns, where a real face's cells part.
                for column in 1..columns {
                    let at = (width * column as f32 / columns as f32).round();
                    rect(at, TITLE, 1.0, body, theme.chain_background);
                }
            }
            Inside::Rows => {
                // Light 1 px rows every 3 px, as a Monitor's lines of text.
                let mut at = TITLE + 1.0;
                while at < AREA_HEIGHT - 1.0 {
                    rect(2.0, at, width - 4.0, 1.0, theme.text_disabled);
                    at += MONITOR_ROW_PITCH;
                }
            }
            Inside::Plain => {}
        }
    }
    out
}

pub(super) fn paint_chain(frame: &mut Frame, blocks: &[Block], theme: &Theme) {
    paint_ground(frame, theme);
    for fill in fills(blocks, theme) {
        frame.fill_rectangle(
            Point::new(fill.x, fill.y),
            Size::new(fill.width, fill.height),
            fill.colour,
        );
    }
}

/// The well the blocks stand on: the chain's own ground, a step lighter than the thumbnail's
/// bare well.
fn paint_ground(frame: &mut Frame, theme: &Theme) {
    frame.fill_rectangle(Point::ORIGIN, frame.size(), theme.chain_background);
}

/// An empty chain: a dashed outline inside the frame.
pub(super) fn paint_empty(frame: &mut Frame, theme: &Theme) {
    paint_ground(frame, theme);
    frame.stroke(
        &Path::rectangle(
            Point::new(2.5, 2.5),
            Size::new(DEVICE_SIZE.width - 5.0, DEVICE_SIZE.height - 5.0),
        ),
        Stroke {
            line_dash: LineDash {
                segments: &DASH,
                offset: 0,
            },
            ..Stroke::default()
                .with_color(theme.surface_highlight)
                .with_width(1.0)
        },
    );
}
