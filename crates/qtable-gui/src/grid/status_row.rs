//! Fixed status canvases share their local geometry with drawing and hit testing.
use super::draw::{COLUMN_GAP, colour, rect, stop_button};
use super::{CELL_H, CellStatus, Column, FOOTER_H, GAP, Grid, Hit, Layout, Master, x_positions};
use crate::control::pixels::Frame;
use crate::control::{self, ControlKind, FollowToggle, Theme};
use crate::selection::SelectionView;
use iced::widget::canvas::{Geometry, Program};
use iced::{Color, Point, Rectangle, Renderer, Size, mouse};
use std::rc::Rc;

pub(super) fn area(x: f32, width: f32) -> Rectangle {
    Rectangle::new(Point::new(x, GAP), Size::new(width, FOOTER_H - GAP))
}

pub(super) fn cell_background(theme: &Theme, selection: &SelectionView<'_>, col: &Column) -> Color {
    if selection.column_selected(col) {
        theme.surface_highlight
    } else {
        theme.status_row_background
    }
}

fn background(theme: &Theme, frame: &mut Frame, x: f32, width: f32, fill: Color) {
    let pixels = frame.pixels();
    rect(frame, pixels.cell(area(x, width), COLUMN_GAP), fill);
    let border = pixels.cell(
        Rectangle::new(Point::new(x, 0.0), Size::new(width, GAP)),
        COLUMN_GAP,
    );
    rect(frame, border, theme.status_row_border);
}

pub(super) fn track_hit(point: Point, cols: &[Column]) -> Option<Hit> {
    let xs = x_positions(cols);
    cols.iter().enumerate().find_map(|(i, col)| {
        // Only the stop square is a control; the position display is not a slot.
        area(xs[i], CELL_H)
            .contains(point)
            .then(|| match col.group_track() {
                Some(gi) => Some(Hit::GroupStop(gi)),
                None => col.track().map(Hit::TrackStop),
            })?
    })
}

/// Live 12 puts the global Follow Actions button at the right end of Main's status row
/// (screenshot, 2026-10-11), here in a Main column `width` wide.
pub(super) fn follow_area(width: f32) -> Rectangle {
    area(width - GAP - CELL_H, CELL_H)
}

pub(super) fn master_hit(point: Point, width: f32) -> Option<Hit> {
    if area(0.0, CELL_H).contains(point) {
        Some(Hit::StopAll)
    } else {
        follow_area(width)
            .contains(point)
            .then_some(Hit::FollowToggle)
    }
}

pub(super) fn master(frame: &mut Frame, master: &Master<'_>) {
    let selection = SelectionView {
        models: &[],
        tracks: &[],
        owner: master.owner,
        cell: master.cell,
        clip: master.clip,
        scene: master.selected_scene,
    };
    let fill = cell_background(&master.theme, &selection, &master.column());
    background(&master.theme, frame, 0.0, master.width - GAP, fill);
    stop_button(frame, area(0.0, CELL_H), fill, master.theme.label_ink);
    let state = control::State {
        lit: if master.follow_enabled {
            control::Lit::On
        } else {
            control::Lit::Off
        },
        ..control::State::default()
    };
    let look = FollowToggle.look(&master.theme, state, control::Interaction::Idle);
    FollowToggle.paint(frame, follow_area(master.width), &look);
}

pub(super) fn tracks(grid: &Grid<'_>, frame: &mut Frame) {
    for (ci, col) in grid.layout.columns.iter().enumerate() {
        let x = grid.layout.xs[ci];
        let idle = cell_background(&grid.theme, &grid.selection_view(), col);
        background(&grid.theme, frame, x, col.width, idle);
        let playing = col.leaves.iter().find_map(|ti| {
            grid.cells[*ti]
                .iter()
                .find_map(|cell| match (cell.status, cell.clip) {
                    (CellStatus::Playing(p), Some(clip)) => Some((p, clip.colour)),
                    _ => None,
                })
        });
        let (bg, fg) = if playing.is_some() {
            (grid.theme.surface_highlight, grid.theme.control_foreground)
        } else {
            (idle, grid.theme.label_ink)
        };
        stop_button(frame, area(x, CELL_H), bg, fg);
        // A column too narrow for the line keeps the stop button alone.
        if let Some((progress, clip_colour)) = playing
            .filter(|_| super::narrow::Fit::at(col.width).shows(super::narrow::Part::Progress))
        {
            let bar = (col.width - CELL_H - 4.0).max(0.0);
            let line = Rectangle::new(
                Point::new(x + CELL_H + 2.0, FOOTER_H / 2.0),
                Size::new(bar * progress, 2.0),
            );
            if let Some(edge) = grid.theme.mark().filter(|_| line.width > 0.0) {
                let line = frame.pixels().area(line).expand(frame.pixels().line(1.0));
                rect(frame, line, edge);
            }
            rect(frame, line, colour(clip_colour));
        }
    }
}

/// Outputs have no stop control, but their pinned status cell follows column selection.
pub(super) struct Outputs<'a> {
    pub theme: Theme,
    pub layout: Rc<Layout>,
    pub selection: SelectionView<'a>,
}
impl<M> Program<M> for Outputs<'_> {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, self.theme.pixels, bounds.size());
        for (ci, col) in self.layout.columns.iter().enumerate() {
            background(
                &self.theme,
                &mut frame,
                self.layout.xs[ci],
                col.width,
                cell_background(&self.theme, &self.selection, col),
            );
        }
        vec![frame.into_geometry()]
    }
}
