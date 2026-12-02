//! Raster and scope drawn in the meter's box (mockup V5, accepted 2026-12-01): the last 2 s of
//! the strip's sends, newest at the right, one row per address, top to bottom in the order
//! Address bands lists them (sorted by address, then "other").
//!
//! - An **event** draws a tick: a 2 px wide mark across its row.
//! - A **parameter** draws a trace: a 2 px dot at the height its first number stands in the
//!   row, with a dim line holding the value out to the next dot, so a ramp reads as a ramp and a
//!   steady value as a flat line.
//! - **Other**, the addresses past the 16 that get a row of their own, draws in a lighter shade
//!   of the ink, as it does in Address bands: it sums unlike things.
//!
//! The marks sit in the box's drawing area under the fault cell, which keeps its corner. Time
//! maps to the width evenly: a mark's age 0 stands flush against the right edge, and `WINDOW`
//! seconds back against the left, so 2 s across the 94 px of the 96 × 72 box is 47 px a second.
//! Rows share the height in whole pixels and are never under 3 px.
use super::meter::{fault_cell, interior};
use super::meter_bands::CELL_GAP;
use iced::widget::canvas::Frame;
use iced::{Color, Point, Rectangle, Size};
use std::sync::Arc;

/// How far back the raster looks, in seconds: the engine's `RASTER_WINDOW`.
pub(crate) const WINDOW: f32 = 2.0;
/// A mark's width.
const MARK_WIDTH: f32 = 2.0;
/// The dim line that holds a value out to the next dot.
const HOLD_ALPHA: f32 = 0.3;
/// How much of its ink "other" keeps, as in Address bands.
const OTHER_KEEPS: f32 = 0.6;
/// A row this tall or taller draws 2 px dots; shorter rows draw 1 px dots.
const TALL_ROW: f32 = 5.0;

/// What one send looks like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum MarkLook {
    /// An event, or a parameter with no number: a tick across the row.
    Tick,
    /// A parameter's value, from the floor of the row (0) to its top (1).
    Trace(f32),
}

/// One send, as the raster draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RasterMark {
    /// Seconds since it was sent, as of the tick that read it.
    pub age: f32,
    /// Which row: an index into the strip's addresses; the last row is "other" when there is one.
    pub row: usize,
    pub look: MarkLook,
}

/// What a strip's raster draws: its marks, oldest first, over `rows` rows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Raster {
    pub rows: usize,
    /// Whether the last row is "other".
    pub other: bool,
    pub marks: Arc<[RasterMark]>,
}

impl Raster {
    /// A raster of `rows` rows, the last of them "other" if `other`.
    pub(crate) fn new(rows: usize, other: bool, marks: Vec<RasterMark>) -> Self {
        Self {
            rows,
            other,
            marks: marks.into(),
        }
    }

    /// Whether `row` is the folded "other" row.
    fn is_other(&self, row: usize) -> bool {
        self.other && self.rows > 0 && row + 1 == self.rows
    }
}

/// The area the rows share: the drawing area from under the fault cell to the floor.
pub(crate) fn plot(bounds: Rectangle) -> Rectangle {
    let inside = interior(bounds);
    let cell = fault_cell(bounds);
    let floor = inside.y + inside.height;
    let top = (cell.y + cell.height + CELL_GAP).min(floor);
    Rectangle::new(
        Point::new(inside.x, top),
        Size::new(inside.width, floor - top),
    )
}

/// Row `row` of `rows`: its top and height in whole pixels. The rows share the plot's height,
/// so heights differ by at most 1 px.
pub(crate) fn row_span(plot: Rectangle, rows: usize, row: usize) -> (f32, f32) {
    let rows = rows.max(1) as u32;
    let height = plot.height.max(0.0) as u32;
    let edge = |n: u32| plot.y + (height * n / rows) as f32;
    let row = (row as u32).min(rows - 1);
    (edge(row), edge(row + 1) - edge(row))
}

/// Where a mark of `age` seconds stands: its left edge, in whole pixels. Age 0 ends flush with
/// the plot's right edge, `WINDOW` starts at its left; older marks stand further left, to be
/// clipped as they slide off.
pub(crate) fn x_of(plot: Rectangle, age: f32) -> f32 {
    let age = if age.is_finite() { age.max(0.0) } else { 0.0 };
    let span = (plot.width - MARK_WIDTH).max(0.0);
    plot.x + (span * (1.0 - age / WINDOW)).floor()
}

/// What a rectangle is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Tick,
    Dot,
    /// The dim line that carries a value on to the next dot.
    Hold,
}

/// One rectangle to fill, and the row it belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Piece {
    pub rect: Rectangle,
    pub row: usize,
    pub role: Role,
}

/// The part of `rect` inside `clip`, if any is.
fn clipped(rect: Rectangle, clip: Rectangle) -> Option<Rectangle> {
    let left = rect.x.max(clip.x);
    let right = (rect.x + rect.width).min(clip.x + clip.width);
    let top = rect.y.max(clip.y);
    let bottom = (rect.y + rect.height).min(clip.y + clip.height);
    (right > left && bottom > top)
        .then(|| Rectangle::new(Point::new(left, top), Size::new(right - left, bottom - top)))
}

/// Every rectangle the raster draws in `bounds`, all inside the plot. Marks are read newest
/// first, so each dot knows where the next one stands and can hold its value out to it.
pub(crate) fn pieces(bounds: Rectangle, raster: &Raster) -> Vec<Piece> {
    let plot = plot(bounds);
    let rows = raster.rows;
    if rows == 0 || plot.width <= 0.0 || plot.height <= 0.0 {
        return Vec::new();
    }
    let mut pieces = Vec::with_capacity(raster.marks.len().min(rows * 256));
    // The left edge of the next dot to the right, per row.
    let mut next_dot: Vec<Option<f32>> = vec![None; rows];
    // The last tick or dot drawn in each row. Marks run newest first, so a row's marks that
    // land on the same pixels are neighbours: a dense strip draws each of them once.
    let mut last: Vec<Option<(Role, Rectangle)>> = vec![None; rows];
    for mark in raster.marks.iter().rev() {
        if mark.row >= rows {
            continue;
        }
        let (top, height) = row_span(plot, rows, mark.row);
        let x = x_of(plot, mark.age);
        let mut push = |rect: Rectangle, role: Role| {
            if role != Role::Hold {
                if last[mark.row] == Some((role, rect)) {
                    return;
                }
                last[mark.row] = Some((role, rect));
            }
            if let Some(rect) = clipped(rect, plot) {
                pieces.push(Piece {
                    rect,
                    row: mark.row,
                    role,
                });
            }
        };
        match mark.look {
            MarkLook::Tick => push(
                Rectangle::new(
                    Point::new(x, top),
                    Size::new(MARK_WIDTH, (height - 1.0).max(1.0)),
                ),
                Role::Tick,
            ),
            MarkLook::Trace(value) => {
                let value = if value.is_finite() {
                    value.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let dot = if height >= TALL_ROW { 2.0 } else { 1.0 };
                let travel = (height - 1.0 - dot).max(0.0);
                let y = top + ((1.0 - value) * travel).round();
                if let Some(next) = next_dot[mark.row]
                    && next > x + MARK_WIDTH
                {
                    push(
                        Rectangle::new(
                            Point::new(x + MARK_WIDTH, y),
                            Size::new(next - x - MARK_WIDTH, 1.0),
                        ),
                        Role::Hold,
                    );
                }
                push(
                    Rectangle::new(Point::new(x, y), Size::new(MARK_WIDTH, dot)),
                    Role::Dot,
                );
                next_dot[mark.row] = Some(x);
            }
        }
    }
    pieces
}

/// Paint the raster in `ink`.
pub(crate) fn paint(frame: &mut Frame, bounds: Rectangle, raster: &Raster, ink: Color) {
    for piece in pieces(bounds, raster) {
        let keeps = if raster.is_other(piece.row) {
            OTHER_KEEPS
        } else {
            1.0
        };
        let alpha = match piece.role {
            Role::Hold => HOLD_ALPHA,
            Role::Tick | Role::Dot => 1.0,
        };
        frame.fill_rectangle(
            piece.rect.position(),
            piece.rect.size(),
            Color {
                a: ink.a * alpha * keeps,
                ..ink
            },
        );
    }
}

#[cfg(test)]
mod tests;
