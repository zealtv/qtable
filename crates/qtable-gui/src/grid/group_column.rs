//! A group track's column, after Live 12 (screenshots, 2026-10-12): a title in the group's colour with a fold
//! button, and group slots that summarise the members' clips in each row.
use super::draw::{colour, launch_square, outline, rect, slot, stop_button, triangle};
use super::{CELL_H, CellStatus, Column, Grid, SELECTION_OUTLINE, THIN_OUTLINE};
use crate::control::pixels::Frame;
use iced::widget::canvas::{Path, Stroke};
use iced::{Color, Point, Rectangle, Size};

/// The expanded group slot's striped tile, at the slot's right end.
const TILE_W: f32 = 14.0;
const STRIPE_PITCH: f32 = 5.0;
const STRIPE_W: f32 = 2.5;
/// The narrowest tile whose stripes still read as stripes.
const STRIPED_FROM: f32 = 7.0;
/// The plain bar in a narrower one's place, at the slot's right end, with a point round it for a frame.
const BAR_W: f32 = 4.0;

/// Where the stripes stand in a slot `width` wide: (from the slot's left, how wide). They take what the
/// launch square leaves them, and nothing where that is too narrow for them (decided 2026-12-27).
pub(super) fn striped(width: f32, folded: bool) -> Option<(f32, f32)> {
    let right = width - 2.0;
    let left = match right - TILE_W {
        _ if folded => CELL_H + 2.0,
        left if left >= CELL_H => left,
        // The ends of the stripes stand out of their tile by nearly a point.
        _ => CELL_H + 1.0,
    };
    (right - left >= STRIPED_FROM).then_some((left, right - left))
}

/// What one group slot summarises from its members' slots in that row.
pub(super) struct Summary {
    /// The colour the stripes take: a playing member clip's, else the first member clip's.
    pub stripes: Option<Color>,
    pub playing: bool,
    pub triggered: bool,
    pub stop_button: bool,
    pub follow_pulse: Option<Color>,
    pub selected: bool,
}

pub(super) fn summary(g: &Grid<'_>, col: &Column, row: usize) -> Summary {
    let cells = || {
        col.leaves
            .iter()
            .filter_map(|&ti| g.cells.get(ti)?.get(row))
    };
    let playing_clip = cells()
        .find(|c| matches!(c.status, CellStatus::Playing(_)))
        .and_then(|c| c.clip);
    let first_clip = cells().find_map(|c| c.clip);
    Summary {
        stripes: playing_clip.or(first_clip).map(|clip| colour(clip.colour)),
        playing: playing_clip.is_some(),
        triggered: cells().any(|c| c.status == CellStatus::Triggered),
        stop_button: cells().any(|c| c.stop_button),
        follow_pulse: cells().find_map(|c| super::draw::pulsing_icon(&g.theme, c, g.blink_on)),
        selected: cells().any(|c| c.selected),
    }
}

/// The group slots, redrawn with playback: their launch icons and stripes follow the members.
pub(super) fn slots(frame: &mut Frame, g: &Grid<'_>, col: &Column, x: f32, folded: bool) {
    let selected_row =
        super::scene_area::selected_row(g.selected, g.selected_scene, g.cell, g.scenes);
    let column_selected = g.column_selected(col);
    for row in 0..g.scenes.len() {
        let y = g.layout.header_h + row as f32 * (CELL_H + super::GAP);
        let area = slot(frame, Point::new(x, y), col.width);
        let launch = launch_square(area);
        let s = summary(g, col, row);
        rect(frame, area, g.theme.slot_background);
        if let Some(stripe) = s.stripes {
            let tile = striped(col.width, folded).map(|(left, width)| {
                let tile = Point::new(x + left, y + 2.0);
                let tile = Rectangle::new(tile, Size::new(width, CELL_H - 4.0));
                frame.pixels().area(tile)
            });
            let bar = bar(frame, area, launch);
            // On a light slot many clip colours come close to it, so the stripes stand on the dark of a mark's
            // frame, and the bar in one.
            if let Some(ground) = g.theme.mark() {
                rect(frame, tile.unwrap_or(bar), ground);
            }
            match tile {
                Some(tile) => stripes(frame, tile, stripe),
                None => {
                    let bar = frame.pixels().inside(bar, 1.0);
                    rect(frame, bar, stripe);
                }
            }
            let icon = match (s.follow_pulse, s.playing, s.triggered) {
                (Some(pulse), _, _) => Some(pulse),
                (None, true, _) => Some(g.theme.chosen_play),
                (None, false, true) => Some(if g.blink_on {
                    g.theme.chosen_play
                } else {
                    g.theme.clip_text
                }),
                (None, false, false) => None,
            };
            if let Some(icon) = icon {
                rect(frame, launch, g.theme.launch_active);
                triangle(frame, launch, icon);
            } else {
                triangle(frame, launch, g.theme.clip_text);
            }
        } else if s.stop_button {
            stop_button(frame, launch, g.theme.slot_well, g.theme.label_ink);
        }
        if selected_row == Some(row) {
            rect(frame, area, g.theme.row_tint());
        }
        if column_selected {
            rect(frame, area, g.theme.column_tint());
        }
        if let Some(cell) = g.cell
            && cell.owner == col.owner()
            && cell.row == row
        {
            let colour = if cell.active {
                g.theme.selection_background
            } else {
                g.theme.selection_inactive
            };
            outline(
                frame,
                area,
                colour,
                if cell.active {
                    SELECTION_OUTLINE
                } else {
                    THIN_OUTLINE
                },
            );
        }
        if s.stripes.is_none()
            && s.stop_button
            && let Some(on) = g.stop_feedback(&col.leaves, row)
        {
            stop_button(
                frame,
                launch,
                g.theme.slot_well,
                if on {
                    g.theme.chosen_play
                } else {
                    g.theme.clip_text
                },
            );
        }
        // Folded groups also show selected member clips.
        if s.selected && folded {
            outline(frame, area, g.theme.selection_background, SELECTION_OUTLINE);
        }
    }
}

/// The bar's place, its frame's point included: at the right end of `slot`, and clear of `launch`.
fn bar(frame: &Frame, slot: Rectangle, launch: Rectangle) -> Rectangle {
    let right = slot.x + slot.width;
    let left = (right - frame.pixels().line(BAR_W)).max(launch.x + launch.width);
    let height = Rectangle::new(
        Point::new(left, slot.y + 1.0),
        Size::new(right - left, CELL_H - 2.0),
    );
    frame.pixels().area(height)
}

/// Diagonal stripes in `color` filling `area`, as Live marks a group slot over member clips.
/// Each 45° stripe is cut to the area by hand: a canvas `with_clip` draft is not moved with
/// a scrolled canvas, so its clip lands in the wrong place.
fn stripes(frame: &mut Frame, area: Rectangle, color: Color) {
    let bottom = area.y + area.height;
    let path = Path::new(|b| {
        let mut offset = -area.height;
        while offset < area.width {
            // The stripe rises from (area.x + offset, bottom) by t for t in 0..height.
            let from = (-offset).max(0.0);
            let to = area.height.min(area.width - offset);
            // A stripe cut to less than a point is a stray dot in the corner.
            if to - from >= 1.0 {
                b.move_to(Point::new(area.x + offset + from, bottom - from));
                b.line_to(Point::new(area.x + offset + to, bottom - to));
            }
            offset += STRIPE_PITCH;
        }
    });
    frame.stroke(
        &path,
        Stroke::default().with_color(color).with_width(STRIPE_W),
    );
}
