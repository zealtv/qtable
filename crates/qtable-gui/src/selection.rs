//! Selection and editing mode belong to the UI, not the engine project.
use qtable_engine::model::{DeviceId, SceneId, TrackId};

use crate::{grid, inspector_panel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnOwner {
    Track(TrackId),
    Group(TrackId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColumnCell {
    pub owner: ColumnOwner,
    pub row: usize,
    pub active: bool,
}

pub(crate) struct SelectionState {
    pub owner: Option<ColumnOwner>,
    pub cell: Option<ColumnCell>,
    pub ghost_clip: Option<grid::Selection>,
    pub clip: Option<grid::Selection>,
    pub scene: Option<SceneId>,
    pub scenes: SceneSelection,
    /// Read through `selected_clips`, which keeps it subordinate to `clip`.
    pub clips: ClipSelection,
    pub tracks: Vec<TrackId>,
    pub devices: Vec<DeviceId>,
    pub device_anchor: Option<DeviceId>,
    pub anchor: Option<TrackId>,
    pub shift_down: bool,
    /// ⌘ held: a Solo click adds to the solo set instead of replacing it.
    pub command_down: bool,
    pub move_clip: bool,
    pub inspector_tab: inspector_panel::Tab,
    /// The last clip selected, and its id: Clip View keeps showing it after a header click, as
    /// Live keeps its detail clip. Read through `detail_switch::shown_clip`, which checks that
    /// the clip is still there.
    pub detail_clip: Option<(grid::Selection, qtable_engine::model::ClipId)>,
}

impl Default for SelectionState {
    fn default() -> Self {
        Self {
            owner: None,
            cell: None,
            ghost_clip: None,
            clip: None,
            scene: None,
            scenes: SceneSelection::default(),
            clips: ClipSelection::default(),
            tracks: Vec::new(),
            devices: Vec::new(),
            device_anchor: None,
            anchor: None,
            shift_down: false,
            command_down: false,
            move_clip: false,
            inspector_tab: inspector_panel::Tab::Clip,
            detail_clip: None,
        }
    }
}

impl SelectionState {
    /// Shared by highlights and header commands. A range selects a group only when
    /// it includes the header's id; selecting its members alone never selects it.
    pub(crate) fn group_selected(
        selected: &[TrackId],
        models: &[qtable_engine::model::Track],
        group: TrackId,
    ) -> bool {
        selected.contains(&group)
            && models
                .iter()
                .any(|track| track.id == group && track.is_group())
    }

    pub(crate) fn select_column(&mut self, owner: ColumnOwner, row: Option<usize>) {
        self.ghost_clip = if row.is_none() && self.owner == Some(owner) {
            self.clip.or(self.ghost_clip)
        } else {
            None
        };
        self.cell = match row {
            Some(row) => Some(ColumnCell {
                owner,
                row,
                active: true,
            }),
            None => self
                .cell
                .filter(|cell| cell.owner == owner)
                .map(|cell| ColumnCell {
                    active: false,
                    ..cell
                }),
        };
        self.owner = Some(owner);
    }

    /// Select a column body or title through the same capability-driven path.
    /// A cell's row belongs to the grid highlight, independently of the Detail tab.
    pub(crate) fn select_column_cell(
        &mut self,
        project: &qtable_engine::model::Project,
        owner: ColumnOwner,
        row: Option<usize>,
    ) {
        use qtable_engine::model::Region;
        let id = match owner {
            ColumnOwner::Track(id) | ColumnOwner::Group(id) => id,
        };
        let Some(caps) = project.track_capabilities(id) else {
            return;
        };
        self.select_column(owner, row);
        self.clip = None;
        self.scene = None;
        self.move_clip = false;
        self.inspector_tab = match caps.region {
            Region::Tracks => inspector_panel::Tab::Track,
            Region::Outputs => inspector_panel::Tab::Output,
            Region::Main => inspector_panel::Tab::Main,
        };
        self.tracks = if caps.foldable {
            if row.is_some() {
                project.descendant_clip_track_ids(id).unwrap_or_default()
            } else {
                vec![id]
            }
        } else if caps.region == Region::Main {
            Vec::new()
        } else {
            vec![id]
        };
        self.anchor = (caps.region != Region::Main).then_some(id);
    }

    pub(crate) fn clear_cell(&mut self) {
        self.cell = None;
        self.ghost_clip = None;
    }

    /// The track the Detail View's Track tab and name field act on: the selected clip's
    /// track, otherwise the selected track or group header.
    pub(crate) fn track(&self) -> Option<TrackId> {
        self.clip.map(|sel| sel.track).or(match self.owner {
            Some(ColumnOwner::Group(group)) => Some(group),
            _ => self.anchor,
        })
    }
}

/// An ordered multi-selection of stable identities: scenes in project order. The anchor remains
/// fixed while a Shift range grows or shrinks. Scene dragging can carry `members` without
/// reconstructing a selection from row indices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OrderedSelection<T> {
    pub members: Vec<T>,
    pub anchor: Option<T>,
    /// Selection before the current Shift range; keeps disjoint Cmd selections.
    range_base: Option<Vec<T>>,
}

impl<T> Default for OrderedSelection<T> {
    fn default() -> Self {
        Self {
            members: Vec::new(),
            anchor: None,
            range_base: None,
        }
    }
}

pub(crate) type SceneSelection = OrderedSelection<SceneId>;

impl<T: Copy + PartialEq> OrderedSelection<T> {
    /// Replaces the selection, as after the members moved.
    #[cfg(test)]
    pub(crate) fn set(&mut self, members: Vec<T>, anchor: Option<T>) {
        self.members = members;
        self.anchor = anchor;
        self.range_base = None;
    }

    pub(crate) fn single(&mut self, item: T) {
        self.members = vec![item];
        self.anchor = Some(item);
        self.range_base = None;
    }

    /// A pointer press on `item` within `order`, the selectable items in display order: Shift
    /// selects the run from the anchor, Command adds or removes one item, neither selects
    /// just it. Returns the item the Detail View follows, if any is left.
    pub(crate) fn click(&mut self, order: &[T], item: T, shift: bool, command: bool) -> Option<T> {
        let clicked = order.iter().position(|i| *i == item)?;
        if shift {
            let anchor = self
                .anchor
                .and_then(|a| order.iter().position(|i| *i == a))
                .unwrap_or(clicked);
            let range = &order[header_range(anchor, clicked)];
            // Preserve disjoint selections while extending a range; the recording
            // shows additive selection, but not modifiers or post-toggle anchors.
            // Freeze the base so shrinking the range can release its old rows.
            self.members = self
                .range_base
                .get_or_insert_with(|| self.members.clone())
                .clone();
            self.members.extend(range.iter().copied());
            self.anchor.get_or_insert(item);
        } else if command {
            self.range_base = None;
            if self.members.contains(&item) {
                self.members.retain(|i| *i != item);
            } else {
                self.members.push(item);
            }
            self.anchor = Some(item);
        } else {
            self.single(item);
        }
        // Normalize both ordering and duplicates against the current order.
        self.members = order
            .iter()
            .filter(|i| self.members.contains(i))
            .copied()
            .collect();
        self.members
            .contains(&item)
            .then_some(item)
            .or_else(|| self.members.last().copied())
    }
}

impl SelectionState {
    /// The slots the grid shows selected, empty ones included, in track then slot order: the
    /// clip selection while it still holds the selected slot, otherwise that slot alone. Any
    /// other path that moves the selected slot elsewhere so leaves a single selection without
    /// having to clear the set. Commands on clips skip the empty slots.
    pub(crate) fn selected_clips(
        &self,
        project: &qtable_engine::model::Project,
    ) -> Vec<grid::Selection> {
        let Some(clip) = self.clip else {
            return self
                .group_slots(project)
                .map(|(_, _, slots)| slots)
                .unwrap_or_default();
        };
        if !SlotKey::of(project, clip).is_some_and(|key| self.clips.members.contains(&key)) {
            return vec![clip];
        }
        // A member the grid doesn't show (its folded group hides the track) drops out.
        let shown = SlotGrid::of(project);
        let mut slots: Vec<_> = self
            .clips
            .members
            .iter()
            .filter(|key| shown.place(**key).is_some())
            .filter_map(|key| key.resolve(project))
            .collect();
        let order = |sel: &grid::Selection| {
            (
                project.tracks.iter().position(|t| t.id == sel.track),
                sel.slot,
            )
        };
        slots.sort_by_key(order);
        slots
    }

    /// What a selected group slot reaches: the slot of every clip track under the group in that
    /// scene, empty ones included, folded or not, in project order, with the group and the row.
    /// A click on a group's slot selects the clips it refers to (Live's manual; Live 12 showed
    /// them selected, and copied and deleted them, on 2026-12-20, folded too), so the clip
    /// commands reach them while the group's own slot stays the one launched and moved from.
    pub(crate) fn group_slots(
        &self,
        project: &qtable_engine::model::Project,
    ) -> Option<(TrackId, usize, Vec<grid::Selection>)> {
        if self.clip.is_some() || self.scene.is_some() {
            return None;
        }
        let cell = self.cell.filter(|cell| cell.active)?;
        let ColumnOwner::Group(group) = cell.owner else {
            return None;
        };
        if cell.row >= project.scenes.len() {
            return None;
        }
        let mut slots: Vec<_> = project
            .descendant_clip_track_ids(group)?
            .into_iter()
            .filter(|id| {
                project
                    .track(*id)
                    .is_some_and(|track| cell.row < track.slots.len())
            })
            .map(|track| grid::Selection {
                track,
                slot: cell.row,
            })
            .collect();
        slots.sort_by_key(|at| project.tracks.iter().position(|t| t.id == at.track));
        Some((group, cell.row, slots))
    }

    /// The selected slot named by track and scene.
    pub(crate) fn corner(
        &self,
        project: &qtable_engine::model::Project,
    ) -> Option<(grid::Selection, SlotKey)> {
        let clip = self.clip?;
        Some((clip, SlotKey::of(project, clip)?))
    }

    /// The selected slot, a clip track's or a group's, with the scene it stands in: taken before
    /// an edit so `follow` can find it again after one.
    pub(crate) fn held(&self, project: &qtable_engine::model::Project) -> Option<HeldSlot> {
        if let Some((was, key)) = self.corner(project) {
            return Some(HeldSlot::Clip(was, key));
        }
        let (group, row, _) = self.group_slots(project)?;
        Some(HeldSlot::Group(group, row, project.scenes.get(row)?.id))
    }

    /// After an edit that changed the set, the selected slot still names the slot it named
    /// before (`held`), wherever scenes were inserted, removed or reordered, or nothing when
    /// its track or scene went. Never another slot the user didn't pick (decided 2026-12-16).
    /// A path that selected another slot meanwhile is left alone.
    pub(crate) fn follow(
        &mut self,
        held: Option<HeldSlot>,
        project: &qtable_engine::model::Project,
    ) {
        match held {
            Some(HeldSlot::Clip(was, key)) if self.clip == Some(was) => {
                self.follow_clip(was, key, project);
            }
            Some(HeldSlot::Group(group, was, scene)) if self.clip.is_none() => {
                self.follow_group(group, was, scene, project);
            }
            _ => {}
        }
    }

    fn follow_clip(
        &mut self,
        was: grid::Selection,
        key: SlotKey,
        project: &qtable_engine::model::Project,
    ) {
        match key.resolve(project) {
            Some(now) => {
                self.clip = Some(now);
                if let Some(cell) = self
                    .cell
                    .as_mut()
                    .filter(|c| c.owner == ColumnOwner::Track(was.track) && c.row == was.slot)
                {
                    cell.row = now.slot;
                }
            }
            None => {
                self.clip = None;
                self.clips = ClipSelection::default();
                self.leave_slot();
            }
        }
    }

    /// The selected slot's scene, track or group went, so nothing stays selected. The slot's tracks were
    /// selected only for it: left selected, the next Delete would remove the tracks themselves.
    fn leave_slot(&mut self) {
        self.clear_cell();
        self.owner = None;
        self.tracks.clear();
        self.anchor = None;
    }

    fn follow_group(
        &mut self,
        group: TrackId,
        was: usize,
        scene: SceneId,
        project: &qtable_engine::model::Project,
    ) {
        let Some(cell) = self
            .cell
            .as_mut()
            .filter(|c| c.active && c.owner == ColumnOwner::Group(group) && c.row == was)
        else {
            return;
        };
        let now = project.scenes.iter().position(|s| s.id == scene);
        // The group may go and leave its tracks, as when it is undone.
        if let Some(now) = now.filter(|_| project.track(group).is_some()) {
            cell.row = now;
        } else {
            self.leave_slot();
        }
    }
}

/// What `SelectionState::held` found selected before an edit, and the scene it stood in.
#[derive(Debug, Clone, Copy)]
pub(crate) enum HeldSlot {
    Clip(grid::Selection, SlotKey),
    /// A group's slot: the group, its row then, and that row's scene.
    Group(TrackId, usize, SceneId),
}

/// A clip slot named by its track and scene, which stay true when tracks or scenes are
/// inserted, removed or reordered, where a slot index would come to name another slot. An empty
/// slot has no clip id, so this is how a selection names it (decided 2026-12-16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct SlotKey {
    pub track: TrackId,
    pub scene: SceneId,
}

impl SlotKey {
    pub(crate) fn of(project: &qtable_engine::model::Project, at: grid::Selection) -> Option<Self> {
        Some(Self {
            track: at.track,
            scene: project.scenes.get(at.slot)?.id,
        })
    }

    /// Where the slot stands now, if its track still holds clips and its scene is still there.
    pub(crate) fn resolve(
        self,
        project: &qtable_engine::model::Project,
    ) -> Option<grid::Selection> {
        let slot = project.scenes.iter().position(|s| s.id == self.scene)?;
        project
            .tracks
            .iter()
            .find(|t| t.id == self.track)
            .filter(|t| t.capabilities().holds_clips && slot < t.slots.len())?;
        Some(grid::Selection {
            track: self.track,
            slot,
        })
    }
}

/// The slots a clip selection can take, as the grid shows them: the visible clip-track columns
/// left to right, and the scenes top to bottom. A folded group hides its members' columns, so a
/// rectangle across it takes nothing from them: what can't be seen isn't selected (decided
/// 2026-12-16). Group, Output and Main columns hold no clips and never join.
pub(crate) struct SlotGrid {
    columns: Vec<TrackId>,
    scenes: Vec<SceneId>,
}

impl SlotGrid {
    pub(crate) fn of(project: &qtable_engine::model::Project) -> Self {
        use grid::layout::ColumnKey;
        Self {
            columns: grid::layout::columns(project, qtable_engine::model::Region::Tracks)
                .iter()
                .filter(|col| col.track().is_some())
                .map(|col| match col.key {
                    ColumnKey::Track(id) => id,
                })
                .collect(),
            scenes: project.scenes.iter().map(|s| s.id).collect(),
        }
    }

    /// Column and row of `key`, while it is visible.
    pub(crate) fn place(&self, key: SlotKey) -> Option<(usize, usize)> {
        Some((
            self.columns.iter().position(|id| *id == key.track)?,
            self.scenes.iter().position(|id| *id == key.scene)?,
        ))
    }

    /// How many clip-track columns the grid shows.
    pub(crate) fn columns(&self) -> usize {
        self.columns.len()
    }

    /// The track the grid shows in `column`, if any.
    pub(crate) fn column(&self, column: usize) -> Option<TrackId> {
        self.columns.get(column).copied()
    }

    /// The tracks the grid shows from `column` to the right.
    pub(crate) fn from(&self, column: usize) -> &[TrackId] {
        self.columns.get(column..).unwrap_or_default()
    }

    /// The slot in `column` and `row`, if the grid has one there.
    pub(crate) fn key_at(&self, column: usize, row: usize) -> Option<SlotKey> {
        Some(SlotKey {
            track: *self.columns.get(column)?,
            scene: *self.scenes.get(row)?,
        })
    }

    /// Every slot of the rectangle with corners `a` and `b`, both given as column and row.
    fn rectangle(&self, a: (usize, usize), b: (usize, usize)) -> Vec<SlotKey> {
        let columns = &self.columns[header_range(a.0, b.0)];
        let scenes = &self.scenes[header_range(a.1, b.1)];
        columns
            .iter()
            .flat_map(|&track| scenes.iter().map(move |&scene| SlotKey { track, scene }))
            .collect()
    }
}

/// Clip slots selected together, in any clip tracks and scenes, empty slots as well as clips,
/// as Live 12 selected them on 2026-12-16. Members are named
/// by `SlotKey`. The anchor is where a Shift rectangle starts; the slot the Detail View follows
/// (the moving corner) is `SelectionState::clip`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ClipSelection {
    pub members: Vec<SlotKey>,
    pub anchor: Option<SlotKey>,
    /// Selection before the current Shift rectangle, so slots picked earlier with Command stay
    /// selected and a second Shift-click re-forms the rectangle from the same anchor.
    range_base: Option<Vec<SlotKey>>,
}

impl ClipSelection {
    /// Replaces the selection, as after the members moved.
    pub(crate) fn set(&mut self, members: Vec<SlotKey>, anchor: Option<SlotKey>) {
        self.members = members;
        self.anchor = anchor;
        self.range_base = None;
    }

    pub(crate) fn single(&mut self, item: SlotKey) {
        self.set(vec![item], Some(item));
    }

    /// A pointer press on slot `item` of `grid`: Shift selects the rectangle from the anchor to
    /// it, Command adds or removes that one slot and moves the anchor there, neither selects just
    /// it. Returns the slot the Detail View follows, if any is left.
    pub(crate) fn click(
        &mut self,
        grid: &SlotGrid,
        item: SlotKey,
        shift: bool,
        command: bool,
    ) -> Option<SlotKey> {
        let clicked = grid.place(item)?;
        if shift {
            let anchor = self
                .anchor
                .and_then(|a| Some((a, grid.place(a)?)))
                .unwrap_or((item, clicked));
            let mut members = self
                .range_base
                .get_or_insert_with(|| self.members.clone())
                .clone();
            members.extend(grid.rectangle(anchor.1, clicked));
            self.members = members;
            self.anchor = Some(anchor.0);
        } else if command {
            self.range_base = None;
            if self.members.contains(&item) {
                self.members.retain(|i| *i != item);
            } else {
                self.members.push(item);
            }
            self.anchor = Some(item);
        } else {
            self.single(item);
        }
        self.tidy(grid);
        self.members
            .contains(&item)
            .then_some(item)
            .or_else(|| self.members.last().copied())
    }

    /// ⌘A: every slot of the visible clip tracks. The anchor goes to the top-left slot, so a
    /// later Shift-click re-forms the rectangle from there.
    pub(crate) fn all(&mut self, grid: &SlotGrid) {
        let (Some(&track), Some(&scene)) = (grid.columns.first(), grid.scenes.first()) else {
            return;
        };
        let last = (grid.columns.len() - 1, grid.scenes.len() - 1);
        let top_left = SlotKey { track, scene };
        self.members = grid.rectangle((0, 0), last);
        self.anchor = Some(top_left);
        self.range_base = Some(vec![top_left]);
    }

    /// Drops what the grid doesn't show and any repeat, and orders the rest column by column,
    /// top to bottom.
    fn tidy(&mut self, grid: &SlotGrid) {
        let mut placed: Vec<_> = self
            .members
            .iter()
            .filter_map(|&key| Some((grid.place(key)?, key)))
            .collect();
        placed.sort_by_key(|(place, _)| *place);
        placed.dedup_by_key(|(place, _)| *place);
        self.members = placed.into_iter().map(|(_, key)| key).collect();
    }
}

impl SelectionState {
    /// Reconcile external structural edits and routes that leave scene selection.
    pub(crate) fn reconcile_scenes(&mut self, scenes: &[qtable_engine::model::Scene]) {
        let Some(primary) = self.scene else {
            self.scenes = SceneSelection::default();
            return;
        };
        self.scenes.members = scenes
            .iter()
            .filter(|s| self.scenes.members.contains(&s.id))
            .map(|s| s.id)
            .collect();
        if !scenes.iter().any(|s| s.id == primary) {
            self.scene = self.scenes.members.first().copied();
            self.clear_cell();
        } else if !self.scenes.members.contains(&primary) {
            self.scenes.single(primary);
        }
        if let Some(row) = self
            .scene
            .and_then(|id| scenes.iter().position(|s| s.id == id))
            && let Some(cell) = self.cell.as_mut()
        {
            cell.row = row;
        }
        if !self
            .scenes
            .anchor
            .is_some_and(|id| scenes.iter().any(|s| s.id == id))
        {
            self.scenes.anchor = self.scene;
        }
    }
}

impl SelectionState {
    /// Keeps what still resolves in `project` and drops the rest, after the set changed under
    /// the selection (an undo or redo). Scenes and devices reconcile separately.
    pub(crate) fn reconcile_tracks(&mut self, project: &qtable_engine::model::Project) {
        let exists = |id: &TrackId| project.track(*id).is_some();
        self.tracks.retain(exists);
        if self.anchor.as_ref().is_some_and(|id| !exists(id)) {
            self.anchor = None;
        }
        let slot_exists = |sel: &grid::Selection| {
            project
                .track(sel.track)
                .is_some_and(|track| sel.slot < track.slots.len())
        };
        if self.clip.as_ref().is_some_and(|sel| !slot_exists(sel)) {
            self.clip = None;
        }
        if self
            .ghost_clip
            .as_ref()
            .is_some_and(|sel| !slot_exists(sel))
        {
            self.ghost_clip = None;
        }
        // The clip selection names slots, not clips, so after an undo or redo the clips standing
        // there may be others that were never selected: the set collapses to the primary slot.
        match self.clip.and_then(|primary| SlotKey::of(project, primary)) {
            Some(primary) => self.clips.single(primary),
            None => self.clips = ClipSelection::default(),
        }
        let gone = |owner: ColumnOwner| match owner {
            ColumnOwner::Track(id) | ColumnOwner::Group(id) => !exists(&id),
        };
        if self.owner.is_some_and(gone) {
            self.owner = None;
            self.clear_cell();
        }
        if self.cell.is_some_and(|cell| gone(cell.owner)) {
            self.clear_cell();
        }
    }
}

/// Borrowed selection used by all regions' headers and column bodies.
pub(crate) struct SelectionView<'a> {
    pub models: &'a [qtable_engine::model::Track],
    pub tracks: &'a [TrackId],
    pub owner: Option<ColumnOwner>,
    pub cell: Option<ColumnCell>,
    pub clip: Option<grid::Selection>,
    pub scene: Option<SceneId>,
}

impl SelectionView<'_> {
    pub(crate) fn column_selected(&self, col: &grid::layout::Column) -> bool {
        use grid::layout::ColumnKey;
        match col.key {
            // Main's column also holds the scene rows, so a selected scene or clip
            // moves the highlight off its header.
            ColumnKey::Track(id) if col.caps.region == qtable_engine::model::Region::Main => {
                self.owner == Some(ColumnOwner::Track(id))
                    && self.scene.is_none()
                    && self.clip.is_none()
            }
            ColumnKey::Track(id) if col.caps.foldable => {
                SelectionState::group_selected(self.tracks, self.models, id)
            }
            ColumnKey::Track(id) => self.tracks.contains(&id),
        }
    }

    pub(crate) fn active_column(&self, col: &grid::layout::Column) -> bool {
        self.active_owner(col.owner())
    }

    pub(crate) fn active_owner(&self, owner: ColumnOwner) -> bool {
        self.cell
            .is_some_and(|cell| cell.active && cell.owner == owner)
    }
}

#[cfg(test)]
impl SelectionState {
    pub(crate) fn view<'a>(
        &'a self,
        models: &'a [qtable_engine::model::Track],
    ) -> SelectionView<'a> {
        SelectionView {
            models,
            tracks: &self.tracks,
            owner: self.owner,
            cell: self.cell,
            clip: self.clip,
            scene: self.scene,
        }
    }
}

/// Inclusive header selection, shared by Session tracks and clip lanes.
pub(crate) fn header_range(anchor: usize, clicked: usize) -> std::ops::Range<usize> {
    anchor.min(clicked)..anchor.max(clicked) + 1
}

/// Header drag threshold, independent of the orientation of the strip.
pub(crate) fn header_dragging(origin: iced::Point, cursor: iced::Point) -> bool {
    origin.distance(cursor) >= 4.0
}

/// Which side of a header receives an insertion marker.
pub(crate) fn header_boundary(index: usize, position: f32, start: f32, size: f32) -> usize {
    index + usize::from(position >= start + size / 2.0)
}
