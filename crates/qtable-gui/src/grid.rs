//! Canvas-backed Session View grid: track and group track columns, clip slots and clicks.
//! Geometry follows Live 12's Session View: ~20 px rows, ~5.2 rows per track column.
use crate::drafts::ControlId;
#[cfg(test)]
use iced::Point;
use iced::mouse;
use iced::widget::canvas::{self, Geometry, Program};
use iced::{Rectangle, Theme};
use qtable_engine::engine::TrackSnapshot;
use qtable_engine::model::{Clip, Scene, SceneId, Track, TrackId};

pub(crate) mod band;
mod cache;
mod clip_drag;
mod context;
mod detail_open;
mod drag_capture;
mod draw;
mod edge_scroll;
mod feedback;
mod group_column;
pub(crate) mod header;
mod info;
pub(crate) mod layout;
pub(crate) mod narrow;
#[cfg(test)]
mod narrow_tests;
mod navigation;
mod resize;
#[cfg(test)]
mod resize_tests;
pub(crate) mod scene_area;
mod scene_drag;
pub(crate) mod scene_follow;
mod script_mark;
mod status_row;
mod view;
pub(crate) mod width;

pub(crate) use band::{CellBuilder, Row};
pub(crate) use cache::LayoutCache;
use cache::{GridState, Layout, MasterState};
use layout::{Column, column_at, hit_test_layout, master_hit_test, x_positions};
#[cfg(test)]
use layout::{hit_test, track_columns};
#[cfg(test)]
pub use view::view;
pub(crate) use view::{Extras, NameEditor, RenameEditor, SCENE_ROWS};
pub use view::{ViewState, view_with_outputs};
pub(crate) use view::{reveal_column, scroll_columns, scroll_scenes};

/// The default Session View width of tracks, group tracks, outputs and Main; each can be
/// resized from its title-bar edge (`width`).
pub(crate) const COLUMN_W: f32 = 104.0;
/// A track at its default width, where tests and the dev hooks place it.
#[cfg(any(test, feature = "dev-hooks"))]
pub(super) const TRACK_W: f32 = COLUMN_W;
pub(crate) const TRACK_H: f32 = 20.0;
/// Top of the first clip row: the title row and a gap.
const HEADER_H: f32 = TRACK_H + GAP;
const CELL_H: f32 = 20.0;
/// Main at its default width, where tests place it.
#[cfg(test)]
const MASTER_W: f32 = width::DEFAULT;
pub(crate) const FOOTER_H: f32 = 20.0;
const GAP: f32 = 1.0;
/// Bright core in a retained Live scene-drag recording (2026-11-06).
const SCENE_DROP_LINE: f32 = 3.0;
/// The fold button at the right end of a group track's title.
const FOLD_W: f32 = 20.0;
/// A clip's name starts this far past its launch area and keeps as much from the slot's right edge.
const CLIP_NAME_INSET: f32 = 4.0;
/// A scene's name starts this far past its launch area, leaving room at the right for its number.
const SCENE_NAME_INSET: f32 = 2.0;
const SCENE_NUMBER_ROOM: f32 = 24.0;
/// The scene number's inset from the Main column's right edge.
const SCENE_NUMBER_INSET: f32 = 5.0;
/// The add-track hint in the gap after the last track: its inset and line spacing.
const HINT_INSET: f32 = 10.0;
const HINT_LINE_H: f32 = 16.0;
/// A playing clip's progress bar along the slot's bottom edge.
const PROGRESS_H: f32 = 2.0;
/// Slot outlines: selected, triggered or an active cell; and a ghost or inactive cell.
const SELECTION_OUTLINE: f32 = 2.0;
const THIN_OUTLINE: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Selection {
    pub track: TrackId,
    pub slot: usize,
}

/// Whatever the one in-place name editor can be open on besides a clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RenameTarget {
    Header(TrackId),
    Scene(SceneId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Info(crate::info::Hover),
    /// A canvas button was clicked; it takes the window's focus outline.
    ControlFocused(ControlId),
    LaunchClip(TrackId, usize),
    LaunchGroupSlot(TrackId, usize),
    LaunchScene(SceneId),
    SelectScene(SceneId),
    /// Pointer selection, using the current Shift/Command modifiers.
    ClickScene(SceneId),
    MoveScenes {
        scenes: Vec<SceneId>,
        boundary: usize,
    },
    SelectColumn(crate::selection::ColumnOwner, Option<usize>),
    SelectBlankColumn(crate::selection::ColumnOwner),
    /// Double-click in the gap after the last track: add a track there.
    AddTrack,
    StopTrack(TrackId),
    StopSlot(TrackId, usize),
    StopAll,
    /// Click on Main's global Follow Actions button.
    ToggleFollowActions,
    Select(TrackId, usize),
    /// A Shift (`range`) or Command press on a slot, clip or empty: the rectangle from the
    /// anchor, or that slot in or out of the clip selection. A plain press is `Select`.
    ClickClip {
        track: TrackId,
        slot: usize,
        range: bool,
    },
    /// Double-click on an empty slot: select it and create a clip there.
    CreateClip(TrackId, usize),
    /// Double-click on an existing clip: select it and open the Detail View on it.
    OpenClip(TrackId, usize),
    /// A pointer gesture selects its target and reveals the matching Detail tab.
    OpenDetail(Box<Action>),
    /// Right-click on a slot: select it and open the clip context menu.
    ContextMenu(TrackId, usize),
    /// Right-click on a group's slot: select it and open the menu for its tracks' slots there.
    GroupSlotMenu(TrackId, usize),
    /// Right-click on a track title or group header: open its menu.
    HeaderMenu(TrackId),
    /// Right-click on a scene in Main: select it and open its menu.
    SceneMenu(SceneId),
    /// Right-click on the empty ground under the clips, right of the tracks or round the outputs: open the menu of
    /// what can be added.
    GroundMenu,
    /// Pointer-only header selection: preserve selected drag sources until release.
    PressHeader(Box<Action>),
    SelectTrack(TrackId, bool),
    /// Click on a group header: select all its tracks (`true` extends the selection, as for tracks).
    SelectGroup(TrackId, bool),
    ToggleGroup(TrackId),
    /// A title-bar edge dragged to another size: give these columns this width.
    ResizeColumns {
        tracks: Vec<TrackId>,
        width: u16,
    },
    StopGroup(TrackId),
    /// A dragged track title dropped: before `before` (last when None), in `group` or none.
    PlaceTrack {
        track: TrackId,
        before: Option<TrackId>,
        group: Option<TrackId>,
    },
    PlaceTracks {
        tracks: Vec<TrackId>,
        before: Option<TrackId>,
        group: Option<TrackId>,
    },
    /// A clip body dragged onto an existing track slot.
    DropClip {
        from: Selection,
        to: Selection,
        copy: bool,
    },
    /// Several selected clips of one track dragged together by `offset` rows; `from` is the
    /// clip the pointer held.
    DropClips {
        from: Selection,
        slots: Vec<usize>,
        offset: isize,
        copy: bool,
    },
    /// Selected clips dragged together across tracks or scenes: each clip's slot and where it
    /// lands; `from` is the clip the pointer held.
    DropBlock {
        from: Selection,
        moves: Vec<(Selection, Selection)>,
        copy: bool,
    },
    /// Horizontal scroll of the clips (`footer: false`) or of the pinned stop row and band.
    ScrollColumns {
        region: qtable_engine::model::Region,
        footer: bool,
        offset: u32,
    },
    /// Vertical scroll of the scene rows, in px below the pinned header row.
    ScrollScenes {
        offset: u32,
    },
    /// Held-edge scene scrolling requests a scroll; ScrollScenes reports it.
    DragScrollScenes {
        offset: u32,
    },
    /// A clip held at an edge of the slots: scroll the track columns, the scene rows or, in a
    /// corner, both.
    DragScrollClips {
        columns: Option<u32>,
        rows: Option<u32>,
    },
}

impl Action {
    /// A press on a launch square: a clip's, a group slot's or a scene's, or the stop square an empty
    /// slot has in its place.
    pub(crate) fn launches(&self) -> bool {
        matches!(
            self,
            Self::LaunchClip(..)
                | Self::LaunchGroupSlot(..)
                | Self::LaunchScene(_)
                | Self::StopSlot(..)
        )
    }

    /// The press of a button as the canvas answers it. The pane round the grid takes the keyboard for the
    /// grid on any press the canvas has not captured, so a launch that is to leave it alone is captured.
    fn pressed(self, select_on_launch: bool) -> canvas::Action<Self> {
        let keeps_keys = self.launches() && !select_on_launch;
        let action = canvas::Action::publish(self);
        if keeps_keys {
            action.and_capture()
        } else {
            action
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    ClipLaunch(usize, usize),
    ClipName(usize, usize),
    TrackStop(usize),
    /// A group track's slot: its launch (or stop) square, by group index and row.
    GroupLaunch(usize, usize),
    /// The rest of a group track's slot.
    GroupName(usize, usize),
    /// A group track's stop square in the status row, by group index.
    GroupStop(usize),
    SceneLaunch(usize),
    SceneSelect(usize),
    StopAll,
    FollowToggle,
}

/// Triggered and follow-queued blink: 5 ticks of 33 ms each way, a 0.33 s period.
/// Measured in Live 12.1 on 2026-10-11 (window captures sampled every 33 ms): the
/// follow-queued play icon pulsed every 0.39 s at 120 BPM and 0.33 s at 90 BPM, so
/// Live's pulse is a fixed timer of about 0.33-0.39 s, not tempo-locked.
pub fn blink_phase(tick_count: u64) -> bool {
    (tick_count / 5).is_multiple_of(2)
}
#[derive(Clone)]
struct Cell<'a> {
    clip: Option<&'a Clip>,
    /// How its clip's script is marked.
    script: Option<script_mark::Mark>,
    stop_button: bool,
    status: CellStatus,
    /// A pending follow action will launch this slot: its play icon pulses.
    follow_queued: bool,
    selected: bool,
    ghost: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum CellStatus {
    Stopped,
    Playing(f32),
    Triggered,
}

fn cell_status(state: Option<&TrackSnapshot>, slot: usize) -> CellStatus {
    let Some(state) = state else {
        return CellStatus::Stopped;
    };
    if state.triggered.as_ref().is_some_and(|v| v.slot == slot) {
        return CellStatus::Triggered;
    }
    if state.playing_slot == Some(slot) {
        let progress = state.pass_progress.unwrap_or(0.0) as f32;
        return CellStatus::Playing(progress.clamp(0.0, 1.0));
    }
    CellStatus::Stopped
}

/// Live pulses the play icon of the clip a pending follow action will launch
/// (2026-10-11), the playing clip included. A manual trigger keeps its
/// own whole-cell blink instead.
fn follow_queued(state: Option<&TrackSnapshot>, slot: usize, status: CellStatus) -> bool {
    status != CellStatus::Triggered
        && state.is_some_and(|state| state.queued_follow_slot == Some(slot))
}

/// What the grid's canvases show, in whole points: the region's size, the slot rows' visible
/// height and the track columns' visible width, and the header row's height. The slot rows and
/// track columns can grow while the region's size stays put (a strip row unchecked, Map Mode
/// left, the output columns narrowed), so each is part of the key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Shown {
    size: (u32, u32),
    body_h: u32,
    track_viewport: u32,
    header_h: u32,
}

impl Shown {
    fn new(size: iced::Size, body_h: f32, track_viewport: f32, header_h: f32) -> Self {
        let whole = |v: f32| v.round() as u32;
        Self {
            size: (whole(size.width), whole(size.height)),
            body_h: whole(body_h),
            track_viewport: whole(track_viewport),
            header_h: whole(header_h),
        }
    }
}

#[derive(Clone)]
struct Master<'a> {
    theme: crate::control::Theme,
    header_h: f32,
    /// Main's width (`width::of`): its canvas's, its column's and a gap.
    width: f32,
    /// Reported by the window's root widget, as for the track grid.
    pointer: crate::control::pointer::Pointer,
    /// What the canvases show on screen, as [`Grid`]'s.
    shown: Shown,
    status_row: bool,
    main: &'a Track,
    clip: Option<Selection>,
    scenes: &'a [Scene],
    selected_scene: Option<SceneId>,
    selected_scenes: &'a [SceneId],
    owner: Option<crate::selection::ColumnOwner>,
    cell: Option<crate::selection::ColumnCell>,
    last_triggered_scene: Option<SceneId>,
    queued_follow_scene: Option<SceneId>,
    /// The scene whose follow action is pending, and how far it has run (0.0 to 1.0).
    scene_follow: Option<(SceneId, f32)>,
    follow_enabled: bool,
    blink_on: bool,
    moved: header::Moved,
    revision: u64,
    focused: Option<ControlId>,
    /// Whether a launch takes the selection and the keys (Settings, Launch).
    select_on_launch: bool,
}

impl Program<Action> for Master<'_> {
    type State = MasterState;

    fn update(
        &self,
        state: &mut MasterState,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Action>> {
        if let Some(action) = resize::update(&mut state.resize, event) {
            return Some(action);
        }
        let hit = cursor.position_in(bounds).and_then(|p| self.button_hit(p));
        let changed = state.feedback.update(event, hit, self.revision);
        if changed {
            state.clear_feedback();
        }
        if let canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) = event
            && !self.status_row
            && let Some(p) = cursor.position_in(bounds)
        {
            if p.y < self.header_h && p.x < self.width {
                return Some(canvas::Action::publish(header::menu(&self.column())));
            }
            if let Some(Hit::SceneLaunch(slot) | Hit::SceneSelect(slot)) =
                master_hit_test(p, self.scenes.len(), self.header_h, self.width)
            {
                return Some(canvas::Action::publish(Action::SceneMenu(
                    self.scenes.get(slot)?.id,
                )));
            }
            if p.x < self.width && p.y >= self.header_h + self.scenes.len() as f32 * (CELL_H + GAP)
            {
                return Some(canvas::Action::publish(Action::GroundMenu));
            }
        }
        if !matches!(
            event,
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
        ) {
            return changed.then(canvas::Action::request_redraw);
        }
        let p = cursor.position_in(bounds)?;
        if !self.status_row && resize::on_edge(&self.column(), 0.0, p) {
            state.resize = Some(resize::Drag::new(
                &self.column(),
                self.main.kind,
                vec![self.main.id],
                self.width,
                self.pointer.at(cursor)?.x,
            ));
            return Some(canvas::Action::request_redraw().and_capture());
        }
        let window = self.pointer.at(cursor)?;
        let (double_click, p) = state
            .clicks
            .register(window, p, crate::gesture_clock::now());
        if p.x < 0.0 || p.x >= self.width {
            return None;
        }
        if !self.status_row
            && (p.y < self.header_h
                || p.y >= self.header_h + self.scenes.len() as f32 * (CELL_H + GAP))
        {
            return Some(canvas::Action::publish(if p.y < self.header_h {
                detail_open::click(
                    header::press(&self.column(), p, 0.0, false, self.revision).0,
                    crate::inspector_panel::Tab::Main,
                    double_click,
                )
            } else {
                Action::SelectBlankColumn(crate::selection::ColumnOwner::Track(self.main.id))
            }));
        }
        let hit = if self.status_row {
            status_row::master_hit(p, self.width)
        } else {
            master_hit_test(p, self.scenes.len(), self.header_h, self.width)
        }?;
        let action = match hit {
            Hit::SceneLaunch(slot) => Action::LaunchScene(self.scenes.get(slot)?.id),
            Hit::SceneSelect(slot) => detail_open::click(
                Action::ClickScene(self.scenes.get(slot)?.id),
                crate::inspector_panel::Tab::Scene,
                double_click,
            ),
            Hit::StopAll => Action::StopAll,
            Hit::FollowToggle => Action::ToggleFollowActions,
            _ => return None,
        };
        Some(action.pressed(self.select_on_launch))
    }
    fn mouse_interaction(
        &self,
        state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        let edge = cursor
            .position_in(bounds)
            .is_some_and(|p| !self.status_row && resize::on_edge(&self.column(), 0.0, p));
        if state.resize.is_some() || edge {
            return resize::INTERACTION;
        }
        feedback::interaction(cursor.position_in(bounds).and_then(|p| self.button_hit(p)))
    }

    fn draw(
        &self,
        state: &MasterState,
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        state.draw(self, renderer, bounds)
    }
}

impl Master<'_> {
    /// Main's column, as the grid lays it out.
    fn column(&self) -> Column {
        let mut col = Column::main(self.main.id, self.width);
        col.header_h = self.header_h;
        col
    }
}

#[derive(Clone)]
struct Grid<'a> {
    theme: crate::control::Theme,
    drag: header::Gesture,
    pointer: crate::control::pointer::Pointer,
    drag_viewport: crate::control::viewport::Viewport,
    /// The part of the scene rows on screen, the pinned header over its top. `drag_viewport` is
    /// the columns' own scrollable's, which stands inside the rows and is as tall as all of them.
    rows_viewport: crate::control::viewport::Viewport,
    drag_h: f32,
    /// What the canvases show on screen. The cached layers key on it: iced's wgpu renderer clips a
    /// cached layer's text to the area visible when it uploads that text, and uploads it again
    /// only when the drawing or its position changes, so text in rows or columns newly shown
    /// would stay missing until something else redrew the layer.
    shown: Shown,
    status_row: bool,
    tracks: &'a [Track],
    scenes: &'a [Scene],
    cells: Vec<Vec<Cell<'a>>>,
    pending_stop: Vec<Option<usize>>,
    scene_stop: Vec<crate::scene_stop_feedback::Row>,
    blink_on: bool,
    selected_tracks: &'a [TrackId],
    moved: header::Moved,
    revision: u64,
    layout: std::rc::Rc<Layout>,
    shift_down: bool,
    selected: Option<Selection>,
    /// Every selected clip, `selected` among them; a drag on one of them carries them all.
    selected_clips: Vec<Selection>,
    selected_scene: Option<SceneId>,
    owner: Option<crate::selection::ColumnOwner>,
    cell: Option<crate::selection::ColumnCell>,
    /// The window's focused control, outlined when it is one of this canvas's buttons.
    focused: Option<ControlId>,
    /// Whether a launch takes the selection and the keys (Settings, Launch).
    select_on_launch: bool,
}

/// A group slot's launch or stop square acts on the whole group's row, never one member's clip.
fn group_slot_action(
    group: TrackId,
    tracks: &[Track],
    members: &[usize],
    row: usize,
) -> Option<Action> {
    let mut active = false;
    for &member in members {
        let slot = tracks.get(member)?.slots.get(row)?;
        active |= slot.clip.is_some() || slot.has_stop_button;
    }
    if active {
        Some(Action::LaunchGroupSlot(group, row))
    } else {
        Some(Action::SelectColumn(
            crate::selection::ColumnOwner::Group(group),
            Some(row),
        ))
    }
}

impl Grid<'_> {
    /// The group track column of group `gi`.
    fn group_column(&self, gi: usize) -> Option<&Column> {
        self.layout
            .columns
            .iter()
            .find(|c| c.group_track() == Some(gi))
    }
}

impl Grid<'_> {
    pub(super) fn selection_view(&self) -> crate::selection::SelectionView<'_> {
        crate::selection::SelectionView {
            models: self.tracks,
            tracks: self.selected_tracks,
            owner: self.owner,
            cell: self.cell,
            clip: self.selected,
            scene: self.selected_scene,
        }
    }

    pub(super) fn column_selected(&self, col: &Column) -> bool {
        self.selection_view().column_selected(col)
    }

    /// A press on `col`'s title-bar edge: the resize it starts, over every track and group
    /// with `every` (Option held).
    fn press_edge(&self, col: &Column, every: bool, cursor: mouse::Cursor) -> Option<resize::Drag> {
        let layout::ColumnKey::Track(pressed) = col.key;
        let selected = self
            .layout
            .columns
            .iter()
            .filter(|c| self.column_selected(c))
            .map(|c| {
                let layout::ColumnKey::Track(id) = c.key;
                id
            });
        let tracks = resize::targets(pressed, selected, self.tracks.iter().map(|t| t.id), every);
        let kind = self.tracks.get(col.index?)?.kind;
        Some(resize::Drag::new(
            col,
            kind,
            tracks,
            col.width,
            self.pointer.at(cursor)?.x,
        ))
    }
}

impl Program<Action> for Grid<'_> {
    type State = GridState;
    fn update(
        &self,
        state: &mut GridState,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Action>> {
        if let Some(action) = resize::update(&mut state.resize, event) {
            return Some(action);
        }
        let hit = cursor.position_in(bounds).and_then(|p| self.button_hit(p));
        let changed = state.feedback.update(event, hit, self.revision);
        if changed {
            state.clear_feedback();
        }
        if let Some(action) = self.clip_drag_update(state, event, cursor, bounds) {
            return Some(action);
        }
        if !self.status_row
            && let Some(action) = header::shared_drag_update(
                (self.tracks, self.revision),
                &self.layout.columns,
                &self.layout.xs,
                &self.drag,
                event,
                cursor,
                header::Surface {
                    bounds: Rectangle {
                        height: self.drag_h.max(bounds.height),
                        ..bounds
                    },
                    visible: self.drag_viewport.get(),
                    pinned: bounds.height <= self.layout.header_h,
                    window: self.pointer.at(cursor),
                },
            )
        {
            state.clear_feedback();
            return Some(action);
        }
        if let canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) = event {
            let p = cursor.position_in(bounds)?;
            return self.context_action(p).map(canvas::Action::publish);
        }
        if !matches!(
            event,
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
        ) {
            return changed.then(canvas::Action::request_redraw);
        }
        let p = cursor.position_in(bounds)?;
        let cols = &self.layout.columns;
        if !self.status_row
            && let Some(ci) = resize::edge_at(cols, &self.layout.xs, p)
        {
            state.resize = Some(self.press_edge(&cols[ci], state.modifiers.alt(), cursor)?);
            return Some(canvas::Action::request_redraw().and_capture());
        }
        let window = self.pointer.at(cursor)?;
        let (double_click, p) = state.register_click(window, p, crate::gesture_clock::now());
        if !self.status_row && double_click && p.x >= self.layout.end() {
            return Some(canvas::Action::publish(Action::AddTrack));
        }
        if !self.status_row && p.y < self.layout.header_h {
            let (ci, col) = column_at(cols, &self.layout.xs, p.x)?;
            let (action, mut drag) =
                header::press(col, p, self.layout.xs[ci], self.shift_down, self.revision);
            if let Some(drag) = drag.as_mut() {
                drag.origin = self.pointer.at(cursor)?;
            }
            self.drag.set(drag);
            return Some(canvas::Action::publish(
                if matches!(action, Action::ToggleGroup(_)) {
                    action
                } else {
                    detail_open::click(
                        Action::PressHeader(Box::new(action)),
                        crate::inspector_panel::Tab::Track,
                        double_click,
                    )
                },
            ));
        }
        if !self.status_row
            && p.y >= self.layout.header_h + self.scenes.len() as f32 * (CELL_H + GAP)
            && let Some((_, col)) = column_at(cols, &self.layout.xs, p.x)
        {
            let owner = if let Some(gi) = col.group_track() {
                crate::selection::ColumnOwner::Group(self.tracks.get(gi)?.id)
            } else {
                crate::selection::ColumnOwner::Track(self.tracks.get(col.track()?)?.id)
            };
            return Some(canvas::Action::publish(Action::SelectBlankColumn(owner)));
        }
        let hit = if self.status_row {
            status_row::track_hit(p, cols)
        } else {
            hit_test_layout(p, cols, self.scenes.len())
        }?;
        // As for scenes, a modified press on a slot only changes the selection; it drags nothing.
        let modified = state.modifiers.shift() || state.modifiers.command();
        let action = match hit {
            Hit::ClipLaunch(t, s) => {
                let track = self.tracks.get(t)?.id;
                let cell = self.cells.get(t)?.get(s)?;
                if cell.clip.is_some() {
                    Action::LaunchClip(track, s)
                } else if cell.stop_button {
                    Action::StopSlot(track, s)
                } else if modified {
                    Action::ClickClip {
                        track,
                        slot: s,
                        range: state.modifiers.shift(),
                    }
                } else if double_click {
                    Action::CreateClip(track, s)
                } else {
                    Action::Select(track, s)
                }
            }
            Hit::ClipName(t, s) => {
                let track = self.tracks.get(t)?.id;
                let has_clip = self.cells.get(t)?.get(s)?.clip.is_some();
                if modified {
                    state.clip_drag = None;
                    Action::ClickClip {
                        track,
                        slot: s,
                        range: state.modifiers.shift(),
                    }
                } else if has_clip {
                    let window = self.pointer.at(cursor)?;
                    let drag = self.press_clip(t, s, (p, window), double_click)?;
                    let deferred = drag.deferred;
                    state.clip_drag = Some(drag);
                    if deferred {
                        // Selecting just this clip waits for the release, so a drag carries the set.
                        return Some(canvas::Action::request_redraw());
                    }
                    detail_open::click(
                        Action::Select(track, s),
                        crate::inspector_panel::Tab::Clip,
                        double_click,
                    )
                } else if double_click {
                    // Live: a double click on an empty slot's body creates a clip, stop
                    // button or not; only the stop square itself (ClipLaunch) stops.
                    Action::CreateClip(track, s)
                } else {
                    Action::Select(track, s)
                }
            }
            Hit::GroupLaunch(gi, s) => {
                let members = &self.group_column(gi)?.leaves;
                group_slot_action(self.tracks.get(gi)?.id, self.tracks, members, s)?
            }
            Hit::GroupName(gi, s) => Action::SelectColumn(
                crate::selection::ColumnOwner::Group(self.tracks.get(gi)?.id),
                Some(s),
            ),
            Hit::TrackStop(t) => Action::StopTrack(self.tracks.get(t)?.id),
            Hit::GroupStop(gi) => Action::StopGroup(self.tracks.get(gi)?.id),
            Hit::SceneLaunch(s) => Action::LaunchScene(self.scenes.get(s)?.id),
            Hit::SceneSelect(s) => Action::SelectScene(self.scenes.get(s)?.id),
            Hit::StopAll => Action::StopAll,
            Hit::FollowToggle => return None,
        };
        Some(action.pressed(self.select_on_launch))
    }

    fn mouse_interaction(
        &self,
        state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        let edge = cursor.position_in(bounds).is_some_and(|p| {
            !self.status_row && resize::edge_at(&self.layout.columns, &self.layout.xs, p).is_some()
        });
        if state.resize.is_some() || edge {
            return resize::INTERACTION;
        }
        feedback::interaction(cursor.position_in(bounds).and_then(|p| self.button_hit(p)))
    }

    fn draw(
        &self,
        state: &GridState,
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        state.draw(self, renderer, bounds)
    }
}

mod focus;

#[cfg(test)]
mod test_support;

#[cfg(test)]
mod still_there_tests;

#[cfg(test)]
mod label_tests;
#[cfg(test)]
mod stopping_tests;

#[cfg(test)]
mod group_slot_tests;

#[cfg(test)]
mod group_width_tests;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod last_row_tests;
#[cfg(test)]
pub(crate) mod map_tints_tests;

#[cfg(test)]
mod status_row_tests;

#[cfg(test)]
mod scene_scroll_tests;

#[cfg(test)]
mod double_click_tests;

#[cfg(test)]
mod context_tests;

#[cfg(test)]
mod ground_menu_tests;

#[cfg(test)]
mod selection_tests;

#[cfg(test)]
mod block_selection_tests;

#[cfg(test)]
mod block_clipboard_tests;

#[cfg(test)]
mod block_paste_tests;

#[cfg(test)]
mod block_duplicate_tests;

#[cfg(test)]
mod rename_tab_tests;
#[cfg(test)]
mod slot_set_tests;

#[cfg(test)]
mod group_slot_selection_tests;

#[cfg(test)]
mod block_drag_tests;

#[cfg(test)]
mod shift_arrow_tests;

#[cfg(test)]
pub(crate) use last_row_tests::renderer as test_renderer;

#[cfg(test)]
mod scene_selection_tests;

#[cfg(test)]
mod detail_open_tests;

#[cfg(test)]
mod nested_header_tests;

#[cfg(test)]
mod nested_selection_tests;

#[cfg(test)]
mod autoscroll_tests;
impl Grid<'_> {
    /// None leaves the usual stop square; Some draws the shared feedback phase.
    fn stop_feedback(&self, tracks: &[usize], row: usize) -> Option<bool> {
        let pending = tracks.iter().any(|&ti| self.pending_stop[ti] == Some(row));
        if let Some(phase) = self.scene_stop.iter().find(|phase| phase.slot == row) {
            if phase.burst {
                return Some(true);
            }
            if pending {
                return Some(phase.pending_on);
            }
        }
        pending.then_some(self.blink_on)
    }
}
