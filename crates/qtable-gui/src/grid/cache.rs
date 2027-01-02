//! Layout and geometry live across views; playback only redraws the overlay.
use super::{CellStatus, Column, Grid, Master, Selection, x_positions};

use super::{draw, feedback, status_row};
use iced::widget::canvas::Geometry;
use iced::{Point, Rectangle};
use qtable_engine::model::{Project, SceneId, TrackId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub(super) struct Layout {
    pub header_h: f32,
    pub columns: Vec<Column>,
    pub xs: Vec<f32>,
}

impl Layout {
    /// Where the last column ends: the start of the gap that holds the add-track hint.
    pub(super) fn end(&self) -> f32 {
        match (self.xs.last(), self.columns.last()) {
            (Some(x), Some(col)) => x + col.width,
            _ => super::GAP,
        }
    }
}

#[derive(Default)]
pub(crate) struct LayoutCache {
    current: RefCell<Option<(LayoutKey, Rc<Layout>)>>,
    pub(super) scripts: super::script_mark::Marks,
}

/// The engine revision plus the shape the layout indexes into. The shape is a
/// backstop: if a revision is ever missed, a changed track or group count
/// still forces a rebuild instead of out-of-bounds indexing at draw time.
#[derive(PartialEq, Eq)]
struct LayoutKey {
    revision: u64,
    tracks: usize,
}

impl LayoutCache {
    pub(super) fn get(&self, project: &Project, revision: u64) -> Rc<Layout> {
        let key = LayoutKey {
            revision,
            tracks: project.tracks.len(),
        };
        let mut current = self.current.borrow_mut();
        if let Some((cached, layout)) = current.as_ref()
            && *cached == key
        {
            return Rc::clone(layout);
        }
        self.scripts.keep(project);
        let columns = super::layout::columns(project, qtable_engine::model::Region::Tracks);
        let layout = Rc::new(Layout {
            header_h: super::layout::header_height(&columns),
            xs: x_positions(&columns),
            columns,
        });
        *current = Some((key, Rc::clone(&layout)));
        layout
    }
}

/// The fitted-name map starts over once it holds this many times the labels
/// the last frame drew. Entries never go stale, since the key holds everything
/// `draw::fit` reads, so the bound only limits memory from names edited away.
const FITTED_PER_DRAWN_LABEL: usize = 4;
/// Floor for the bound, so a near-empty frame does not make it thrash.
const MIN_FITTED_NAMES: usize = 256;

#[derive(Default)]
pub(super) struct Names {
    fitted: RefCell<Fitted>,
}

#[derive(Default)]
struct Fitted {
    by_text: HashMap<String, HashMap<u32, String>>,
    entries: usize,
    /// `fit` calls so far in the frame being drawn, and in the one before it.
    drawn: usize,
    last_drawn: usize,
}

impl Fitted {
    fn limit(&self) -> usize {
        (self.last_drawn * FITTED_PER_DRAWN_LABEL).max(MIN_FITTED_NAMES)
    }
}

impl Names {
    /// Call once before each draw, so the bound follows the visible label count.
    pub fn begin_frame(&self) {
        let mut fitted = self.fitted.borrow_mut();
        fitted.last_drawn = std::mem::take(&mut fitted.drawn);
    }

    pub fn fit(&self, text: &str, width: f32) -> String {
        let mut fitted = self.fitted.borrow_mut();
        fitted.drawn += 1;
        if fitted.entries >= fitted.limit() {
            fitted.by_text.clear();
            fitted.entries = 0;
        }
        let Fitted {
            by_text, entries, ..
        } = &mut *fitted;
        let widths = by_text.entry(text.to_owned()).or_default();
        widths
            .entry(width.to_bits())
            .or_insert_with(|| {
                *entries += 1;
                draw::fit(text, width)
            })
            .clone()
    }
}

#[derive(Default)]
pub(super) struct GridState {
    pub feedback: feedback::Feedback,
    base: crate::control::pixels::Cache,
    key: RefCell<Option<BaseKey>>,
    overlay: crate::control::pixels::Cache,
    overlay_key: RefCell<Option<OverlayKey>>,
    names: Names,
    clicks: Clicks,
    /// A clip body held down, which becomes a drag once the cursor travels.
    pub clip_drag: Option<super::clip_drag::ClipDrag>,
    pub modifiers: iced::keyboard::Modifiers,
    /// A title-bar edge held down.
    pub resize: Option<super::resize::Drag>,
}

/// Presses closer than this many logical pixels, and within [`DOUBLE_CLICK_WINDOW`], chain.
const DOUBLE_CLICK_RADIUS: f32 = 6.0;
const DOUBLE_CLICK_WINDOW: Duration = Duration::from_millis(300);

/// The last left press; `presses` counts the chain (1 single, 2 double, 3 triple, then 2 again,
/// as iced's own click detector counts).
#[derive(Clone, Copy)]
struct Click {
    /// In the window, which a scroll never changes.
    position: Point,
    /// Where the chain's first press landed in the canvas.
    first: Point,
    time: Instant,
    presses: u8,
}

#[derive(Default)]
pub(super) struct Clicks(Option<Click>);

impl GridState {
    pub fn reset_click(&mut self) {
        self.clicks.0 = None;
    }

    /// `Clicks::register`.
    pub fn register_click(&mut self, window: Point, at: Point, time: Instant) -> (bool, Point) {
        self.clicks.register(window, at, time)
    }
}

impl Clicks {
    /// Records a left press at `position` in the window and `at` in the canvas, and says whether it
    /// completes a double-click and where in the canvas it counts. The first press may show another
    /// Detail View, which changes the grid's height and so its scroll: a press that follows it in the
    /// same place belongs to what the first one took, not to what has moved under the pointer.
    /// The caller passes the time so tests can use fixed instants.
    pub fn register(&mut self, position: Point, at: Point, time: Instant) -> (bool, Point) {
        let (presses, first) = match self.0 {
            Some(last)
                if last.position.distance(position) < DOUBLE_CLICK_RADIUS
                    && time > last.time
                    && time - last.time <= DOUBLE_CLICK_WINDOW =>
            {
                (if last.presses == 2 { 3 } else { 2 }, last.first)
            }
            _ => (1, at),
        };
        self.0 = Some(Click {
            position,
            first,
            time,
            presses,
        });
        (presses == 2, first)
    }
}

struct BaseKey {
    theme: crate::control::Theme,
    moved: super::header::Moved,
    revision: u64,
    shown: super::Shown,
    selected_tracks: Vec<TrackId>,
    selected: Option<Selection>,
    selected_clips: Vec<Selection>,
    selected_scene: Option<SceneId>,
    owner: Option<crate::selection::ColumnOwner>,
    cell: Option<crate::selection::ColumnCell>,
}

#[derive(Debug, PartialEq)]
struct OverlayKey {
    theme: crate::control::Theme,
    drag: Option<super::header::ColumnDrag>,
    revision: u64,
    shown: super::Shown,
    selected: Option<Selection>,
    selected_tracks: Vec<TrackId>,
    ghost_cells: Vec<(usize, usize)>,
    owner: Option<crate::selection::ColumnOwner>,
    cell: Option<crate::selection::ColumnCell>,
    active_cells: Vec<(usize, usize, CellStatus, bool)>,
    pending_stop: Vec<Option<usize>>,
    scene_stop: Vec<crate::scene_stop_feedback::Row>,
    blink_on: bool,
    focused: Option<crate::drafts::ControlId>,
}

#[cfg(test)]
mod tests;

impl OverlayKey {
    fn new(grid: &Grid<'_>) -> Self {
        let active_cells: Vec<_> = grid
            .cells
            .iter()
            .enumerate()
            .flat_map(|(track, cells)| {
                cells.iter().enumerate().filter_map(move |(slot, cell)| {
                    (cell.status != CellStatus::Stopped || cell.follow_queued).then_some((
                        track,
                        slot,
                        cell.status,
                        cell.follow_queued,
                    ))
                })
            })
            .collect();
        let blinking = grid.pending_stop.iter().any(Option::is_some)
            || active_cells.iter().any(|(_, _, status, follow_queued)| {
                *status == CellStatus::Triggered || *follow_queued
            });
        Self {
            theme: grid.theme,
            drag: grid.drag.get(),
            revision: grid.revision,
            shown: grid.shown,
            selected: grid.selected,
            selected_tracks: grid.selected_tracks.to_vec(),
            ghost_cells: grid
                .cells
                .iter()
                .enumerate()
                .flat_map(|(t, cells)| {
                    cells
                        .iter()
                        .enumerate()
                        .filter_map(move |(s, c)| c.ghost.then_some((t, s)))
                })
                .collect(),
            owner: grid.owner,
            cell: grid.cell,
            active_cells,
            pending_stop: grid.pending_stop.clone(),
            scene_stop: grid.scene_stop.clone(),
            blink_on: blinking && grid.blink_on,
            focused: grid.focused,
        }
    }
}

impl GridState {
    pub fn clear_feedback(&self) {
        self.overlay.clear();
    }

    /// Note what this frame draws and say whether the base layer must redraw.
    fn invalidate_base(&self, grid: &Grid<'_>) -> bool {
        let mut key = self.key.borrow_mut();
        let changed = key.as_ref().is_none_or(|key| {
            key.theme != grid.theme
                || key.moved != grid.moved
                || key.revision != grid.revision
                || key.shown != grid.shown
                || key.selected_tracks != grid.selected_tracks
                || key.selected != grid.selected
                || key.selected_clips != grid.selected_clips
                || key.selected_scene != grid.selected_scene
                || key.owner != grid.owner
                || key.cell != grid.cell
        });
        if changed {
            *key = Some(BaseKey {
                theme: grid.theme,
                moved: grid.moved.clone(),
                revision: grid.revision,
                shown: grid.shown,
                selected_tracks: grid.selected_tracks.to_vec(),
                selected: grid.selected,
                selected_clips: grid.selected_clips.clone(),
                selected_scene: grid.selected_scene,
                owner: grid.owner,
                cell: grid.cell,
            });
        }
        changed
    }

    pub fn draw(
        &self,
        grid: &Grid<'_>,
        renderer: &iced::Renderer,
        bounds: Rectangle,
    ) -> Vec<Geometry> {
        if self.invalidate_base(grid) {
            self.base.clear();
        }
        let next_overlay = OverlayKey::new(grid);
        let mut overlay_key = self.overlay_key.borrow_mut();
        if overlay_key.as_ref() != Some(&next_overlay) {
            self.overlay.clear();
            *overlay_key = Some(next_overlay);
        }
        vec![
            self.base
                .draw(renderer, grid.theme.pixels, bounds.size(), |frame| {
                    self.names.begin_frame();
                    if !grid.status_row {
                        draw::grid_base(grid, frame, &self.names);
                    }
                }),
            self.overlay
                .draw(renderer, grid.theme.pixels, bounds.size(), |frame| {
                    if grid.status_row {
                        status_row::tracks(grid, frame);
                    } else {
                        draw::grid_overlay(grid, frame);
                    }
                    feedback::grid(grid, self.feedback, frame);
                    grid.draw_focus(frame);
                    if let Some(drag) = self.clip_drag.as_ref()
                        && let Some(to) = grid.clip_drop(drag, drag.cursor)
                    {
                        super::clip_drag::draw(
                            frame,
                            grid,
                            drag,
                            to,
                            super::clip_drag::copy_modifier(self.modifiers),
                        );
                    }
                    if !grid.status_row
                        && let Some(drop) =
                            grid.drag.get().and_then(|drag| grid.pending_drop(&drag))
                    {
                        super::header::draw_drop(
                            &grid.theme,
                            frame,
                            &grid.layout.columns,
                            &grid.layout.xs,
                            &drop,
                        );
                    }
                }),
        ]
    }
}

#[derive(Default)]
pub(super) struct MasterState {
    pub clicks: Clicks,
    pub feedback: feedback::Feedback,
    overlay: crate::control::pixels::Cache,
    geometry: crate::control::pixels::Cache,
    key: RefCell<Option<MasterKey>>,
    /// Focus only touches the overlay, so it is keyed apart from the geometry.
    focused: std::cell::Cell<Option<crate::drafts::ControlId>>,
    /// The scene follow bar's row and width in whole px: it lives on the overlay, so the text
    /// layer never redraws for it, and the overlay redraws once a pixel.
    scene_bar: std::cell::Cell<Option<(usize, u32)>>,
    names: Names,
    /// Main's title-bar edge held down.
    pub resize: Option<super::resize::Drag>,
}

#[derive(Debug, PartialEq)]
struct MasterKey {
    theme: crate::control::Theme,
    moved: super::header::Moved,
    revision: u64,
    shown: super::Shown,
    selected_scene: Option<SceneId>,
    selected_scenes: Vec<SceneId>,
    owner: Option<crate::selection::ColumnOwner>,
    cell: Option<crate::selection::ColumnCell>,
    last_triggered_scene: Option<SceneId>,
    queued_follow_scene: Option<SceneId>,
    follow_enabled: bool,
    blink_on: bool,
}

impl MasterKey {
    fn new(master: &Master<'_>) -> Self {
        Self {
            theme: master.theme,
            moved: master.moved.clone(),
            revision: master.revision,
            shown: master.shown,
            selected_scene: master.selected_scene,
            selected_scenes: master.selected_scenes.to_vec(),
            owner: master.owner,
            cell: master.cell,
            last_triggered_scene: master.last_triggered_scene,
            queued_follow_scene: master.queued_follow_scene,
            follow_enabled: master.follow_enabled,
            blink_on: master.queued_follow_scene.is_some() && master.blink_on,
        }
    }
}

impl MasterState {
    pub fn clear_feedback(&self) {
        self.overlay.clear();
    }

    /// Note what this frame draws and say which layers must redraw: (geometry, overlay).
    fn invalidate(&self, master: &Master<'_>, bar: Option<draw::SceneBar>) -> (bool, bool) {
        let next = MasterKey::new(master);
        let mut key = self.key.borrow_mut();
        let geometry = key.as_ref() != Some(&next);
        if geometry {
            *key = Some(next);
        }
        let focus = self.focused.replace(master.focused) != master.focused;
        let bar = bar.map(|bar| (bar.row, bar.width));
        let progressed = self.scene_bar.replace(bar) != bar;
        (geometry, geometry || focus || progressed)
    }

    pub fn draw(
        &self,
        master: &Master<'_>,
        renderer: &iced::Renderer,
        bounds: Rectangle,
    ) -> Vec<Geometry> {
        let bar = draw::SceneBar::of(master);
        let (geometry, overlay) = self.invalidate(master, bar);
        if geometry {
            self.geometry.clear();
        }
        if overlay {
            self.overlay.clear();
        }
        vec![
            self.geometry
                .draw(renderer, master.theme.pixels, bounds.size(), |frame| {
                    self.names.begin_frame();
                    if master.status_row {
                        status_row::master(frame, master);
                    } else {
                        draw::master(master, frame, &self.names);
                    }
                }),
            self.overlay
                .draw(renderer, master.theme.pixels, bounds.size(), |frame| {
                    feedback::master(master, self.feedback, frame);
                    if let Some(bar) = bar {
                        bar.draw(master, frame);
                    }
                    master.draw_focus(frame);
                }),
        ]
    }
}
