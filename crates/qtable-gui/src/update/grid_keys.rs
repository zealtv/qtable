//! Keyboard navigation of the Session grid: arrows move a cursor between track titles,
//! clip slots and scenes (Live 12 manual, Accessibility and Keyboard Navigation, 2026-10-11).
use super::{edit, grid_actions, scene_actions};
use crate::app::App;
use crate::edit_actions::execute;
use crate::focus::{Direction, Focus, GridKey};
use crate::grid;
use crate::messages::{EditMessage, Message};
use crate::selection::{ColumnOwner, SlotGrid};
use iced::Task;
use qtable_engine::engine::Command;
use qtable_engine::model::{Project, TrackId};

use grid::layout::{Column, ColumnKey};

/// Where the keyboard cursor sits, as a column or row index into the visible grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cursor {
    Header(usize),
    Slot(usize, usize),
    Scene(usize),
}

pub(super) fn update(app: &mut App, key: GridKey) -> Task<Message> {
    // A name's field lets Up and Down by: they are its keys, not the selection's.
    if app.focus != Focus::Grid || crate::typing::naming(app) {
        return Task::none();
    }
    // Return launches what is selected already, so Select on Launch decides only whether the keys and the
    // view come to the grid's cursor.
    let stays = key == GridKey::Launch && !app.remote.select_on_launch();
    if matches!(key, GridKey::Move(_) | GridKey::Extend(_) | GridKey::Launch) && !stays {
        app.control_focus.clear();
    }
    match key {
        GridKey::Move(direction) => step(app, direction),
        GridKey::Extend(direction) => extend(app, direction),
        GridKey::Reorder(direction) => reorder(app, direction),
        GridKey::Launch => launch(app),
    }
    if stays {
        return Task::none();
    }
    match key {
        GridKey::Extend(_) if let Some(id) = title_corner(app) => {
            grid::reveal_column(app.project(), id)
        }
        _ => reveal(app),
    }
}

/// Tab in a clip's name field, as Live 12 took it on 2026-12-27: the name goes to every clip the field was
/// opened over, and the field opens on the next clip along the same scene, whatever was selected, with only
/// that clip selected. Shift+Tab goes the other way, and both wrap. Empty slots are passed over, and so are
/// a group's own slot, which has no name, and tracks a folded group hides (decided 2026-12-27). A clip alone
/// in its scene keeps the field.
pub(super) fn rename_next(app: &mut App, backwards: bool) -> Task<Message> {
    let Some(from) = app.clip_actions.renaming else {
        return Task::none();
    };
    // A step of its own even while Tab is held down.
    if !crate::typing::commit(app, &[crate::typing::Draft::ClipRename]).all_committed() {
        return Task::none();
    }
    let Some(next) = next_clip(app.project(), from, backwards) else {
        return Task::none();
    };
    app.selection.move_clip = false;
    grid_actions::update(app, grid::Action::Select(next.track, next.slot));
    crate::clip_actions::begin_rename(app);
    app.scene_follow.show_again();
    Task::batch([
        grid::reveal_column(app.project(), next.track),
        crate::clip_actions::focus_rename_editor(),
    ])
}

/// The next clip the grid shows in `from`'s scene, round to `from` itself.
fn next_clip(project: &Project, from: grid::Selection, backwards: bool) -> Option<grid::Selection> {
    let grid = SlotGrid::of(project);
    let (column, _) = grid.place(crate::selection::SlotKey::of(project, from)?)?;
    let count = grid.columns();
    (1..=count)
        .map(|step| if backwards { count - step } else { step })
        .filter_map(|step| grid.column((column + step) % count))
        .map(|track| grid::Selection { track, ..from })
        .find(|at| project.clip(at.track, at.slot).is_some())
}

/// Scroll the track columns to show the cursor's column when the tracks overflow the window,
/// so the selection the keys move stays in sight. The scene rows follow on `Tick`
/// (`grid::scene_follow`); scenes sit in Main, which never scrolls sideways.
fn reveal(app: &App) -> Task<Message> {
    let columns = columns(app.project());
    match cursor(app, &columns) {
        Some(Cursor::Slot(column, _) | Cursor::Header(column)) => {
            grid::reveal_column(app.project(), track_id(&columns[column]))
        }
        Some(Cursor::Scene(_)) | None => Task::none(),
    }
}

/// Shift+arrow, from what is selected: clip slots grow or shrink as a rectangle from the anchor
/// (Live 12, 2026-12-16); track titles extend left and right, scenes up and down (decided
/// 2026-12-16). The moving corner stops at the first and last clip track and scene
/// and never steps into the title row or the scene column. A direction a selection has no use
/// for does nothing, and with nothing selected the key starts navigation as an arrow does.
fn extend(app: &mut App, direction: Direction) {
    if app.selection.clip.is_some() {
        extend_slots(app, direction);
    } else if app.selection.scene.is_some() {
        extend_scenes(app, direction);
    } else if app.selection.cell.is_some_and(|cell| cell.active) {
        // A group's slot selects a row of the group, not clips.
    } else if let Some(corner) = title_corner(app) {
        extend_titles(app, corner, direction);
    } else if cursor(app, &columns(app.project())).is_none() {
        step(app, direction);
    }
}

/// One slot from the moving corner, in the visible clip-track columns and the scenes, then the
/// rectangle re-formed from the anchor as a Shift-click on that slot would.
fn extend_slots(app: &mut App, direction: Direction) {
    let project = app.project();
    let Some((_, corner)) = app.selection.corner(project) else {
        return;
    };
    let grid = SlotGrid::of(project);
    let Some((column, row)) = grid.place(corner) else {
        return;
    };
    let target = match direction {
        Direction::Left => column.checked_sub(1).map(|c| (c, row)),
        Direction::Up => row.checked_sub(1).map(|r| (column, r)),
        Direction::Right => Some((column + 1, row)),
        Direction::Down => Some((column, row + 1)),
    };
    let Some(key) = target.and_then(|(c, r)| grid.key_at(c, r)) else {
        return;
    };
    let Some(slot) = key.resolve(project) else {
        return;
    };
    // Navigating cancels a pending "Move clip…" instead of dropping the clip on the corner.
    app.selection.move_clip = false;
    grid_actions::click_clip(app, slot.track, slot.slot, true);
}

fn extend_scenes(app: &mut App, direction: Direction) {
    let Some(current) = app.selection.scene else {
        return;
    };
    let scenes = &app.project().scenes;
    let Some(row) = scenes.iter().position(|s| s.id == current) else {
        return;
    };
    let next = match direction {
        Direction::Up => row.checked_sub(1),
        Direction::Down => Some(row + 1),
        Direction::Left | Direction::Right => None,
    };
    let Some(scene) = next.and_then(|r| scenes.get(r)).map(|s| s.id) else {
        return;
    };
    app.selection.move_clip = false;
    scene_actions::press(app, scene, true, false);
}

/// The track or group column the last title press or arrow reached, while titles are what is
/// selected: the moving end of a Shift range of titles. A Main or Output title never counts.
fn title_corner(app: &App) -> Option<TrackId> {
    let selection = &app.selection;
    if selection.clip.is_some() || selection.scene.is_some() {
        return None;
    }
    let Some(ColumnOwner::Track(id) | ColumnOwner::Group(id)) = selection.owner else {
        return None;
    };
    let in_tracks = app
        .project()
        .track_capabilities(id)
        .is_some_and(|caps| caps.region == qtable_engine::model::Region::Tracks);
    (in_tracks && selection.tracks.contains(&id)).then_some(id)
}

fn extend_titles(app: &mut App, corner: TrackId, direction: Direction) {
    let columns = columns(app.project());
    let Some(index) = column_of(&columns, corner) else {
        return;
    };
    let next = match direction {
        Direction::Left => index.checked_sub(1),
        Direction::Right => Some(index + 1),
        Direction::Up | Direction::Down => None,
    };
    let Some(column) = next.and_then(|i| columns.get(i)) else {
        return;
    };
    app.selection.move_clip = false;
    crate::edit_actions::clear_drafts(app);
    let id = track_id(column);
    let action = if column.caps.foldable {
        grid::Action::SelectGroup(id, true)
    } else {
        grid::Action::SelectTrack(id, true)
    };
    grid_actions::update(app, action);
    app.selection.clip = None;
    app.selection.scene = None;
}

fn columns(project: &Project) -> Vec<Column> {
    grid::layout::columns(project, qtable_engine::model::Region::Tracks)
}

fn track_id(column: &Column) -> TrackId {
    let ColumnKey::Track(id) = column.key;
    id
}

fn column_of(columns: &[Column], track: TrackId) -> Option<usize> {
    columns.iter().position(|c| track_id(c) == track)
}

/// The cursor implied by the selection: a clip wins over a scene, a scene over a track title.
fn cursor(app: &App, columns: &[Column]) -> Option<Cursor> {
    let selection = &app.selection;
    if let Some(clip) = selection.clip {
        return Some(Cursor::Slot(column_of(columns, clip.track)?, clip.slot));
    }
    if let Some(scene) = selection.scene {
        return Some(Cursor::Scene(
            app.project().scenes.iter().position(|s| s.id == scene)?,
        ));
    }
    if let Some(cell) = selection.cell
        && cell.active
        && let crate::selection::ColumnOwner::Group(group) = cell.owner
    {
        return Some(Cursor::Slot(column_of(columns, group)?, cell.row));
    }
    if let Some(crate::selection::ColumnOwner::Group(group)) = selection.owner {
        return Some(Cursor::Header(column_of(columns, group)?));
    }
    let track = selection
        .anchor
        .or_else(|| selection.tracks.last().copied())?;
    Some(Cursor::Header(column_of(columns, track)?))
}

fn moved(cursor: Cursor, direction: Direction, columns: usize, scenes: usize) -> Cursor {
    use Direction::*;
    match (cursor, direction) {
        (Cursor::Header(c), Left) => Cursor::Header(c.saturating_sub(1)),
        (Cursor::Header(c), Right) => Cursor::Header((c + 1).min(columns - 1)),
        (Cursor::Header(c), Down) if scenes > 0 => Cursor::Slot(c, 0),
        (Cursor::Slot(c, r), Left) => Cursor::Slot(c.saturating_sub(1), r),
        (Cursor::Slot(c, r), Right) if c + 1 < columns => Cursor::Slot(c + 1, r),
        (Cursor::Slot(_, r), Right) => Cursor::Scene(r),
        (Cursor::Slot(c, 0), Up) => Cursor::Header(c),
        (Cursor::Slot(c, r), Up) => Cursor::Slot(c, r - 1),
        (Cursor::Slot(c, r), Down) => Cursor::Slot(c, (r + 1).min(scenes - 1)),
        (Cursor::Scene(r), Left) => Cursor::Slot(columns - 1, r),
        (Cursor::Scene(r), Up) => Cursor::Scene(r.saturating_sub(1)),
        (Cursor::Scene(r), Down) => Cursor::Scene((r + 1).min(scenes - 1)),
        (cursor, _) => cursor,
    }
}

fn step(app: &mut App, direction: Direction) {
    let columns = columns(app.project());
    let scenes = app.project().scenes.len();
    if columns.is_empty() {
        return;
    }
    // Slot-bearing moves need at least one scene; an empty grid only has title bars.
    let target = match cursor(app, &columns) {
        Some(current) => moved(current, direction, columns.len(), scenes),
        None if scenes > 0 => Cursor::Slot(0, 0),
        None => Cursor::Header(0),
    };
    // Navigating cancels a pending "Move clip…" instead of dropping the clip on the cursor.
    app.selection.move_clip = false;
    match target {
        Cursor::Slot(c, r) => {
            let action = if columns[c].caps.foldable {
                grid::Action::SelectColumn(
                    crate::selection::ColumnOwner::Group(track_id(&columns[c])),
                    Some(r),
                )
            } else {
                grid::Action::Select(track_id(&columns[c]), r)
            };
            grid_actions::update(app, action);
            app.selection.scene = None;
        }
        Cursor::Scene(r) => {
            grid_actions::update(app, grid::Action::SelectScene(app.project().scenes[r].id));
        }
        Cursor::Header(c) => {
            crate::edit_actions::clear_drafts(app);
            let action = if columns[c].caps.foldable {
                grid::Action::SelectGroup(track_id(&columns[c]), false)
            } else {
                grid::Action::SelectTrack(track_id(&columns[c]), false)
            };
            grid_actions::update(app, action);
            app.selection.clip = None;
            app.selection.scene = None;
        }
    }
}

/// Move the selected track left/right or the selected scene up/down, as the removed
/// Track and Scene buttons did.
fn reorder(app: &mut App, direction: Direction) {
    // Tracks move sideways from a slot or title, scenes vertically from a slot or scene.
    let columns = columns(app.project());
    let sideways = matches!(direction, Direction::Left | Direction::Right);
    let applies = match cursor(app, &columns) {
        Some(Cursor::Slot(..)) => true,
        Some(Cursor::Header(_)) => sideways,
        Some(Cursor::Scene(_)) => !sideways,
        None => false,
    };
    if !applies {
        return;
    }
    let delta = match direction {
        Direction::Left | Direction::Up => -1,
        Direction::Right | Direction::Down => 1,
    };
    let message = match direction {
        Direction::Left | Direction::Right => EditMessage::ReorderTrack(delta),
        Direction::Up | Direction::Down => EditMessage::ReorderScene(delta),
    };
    let _ = edit::update(app, message);
}

fn launch(app: &mut App) {
    // A fold changes visibility, not the identity/scope of a retained selection.
    if let Some(selected) = app.selection.clip {
        let track = selected.track;
        let slot = selected.slot;
        let cell = app.project().clip_slot(track, slot);
        // Match a click on the launch button: clips launch, stop-button slots stop.
        if cell.is_some_and(|s| s.clip.is_some() || s.has_stop_button) {
            execute(app, Command::LaunchClip { track, slot });
        }
    } else if let Some(scene) = app.selection.scene {
        execute(app, Command::LaunchScene { scene });
    } else if let Some(cell) = app.selection.cell.filter(|cell| cell.active)
        && let crate::selection::ColumnOwner::Group(group) = cell.owner
    {
        execute(
            app,
            Command::LaunchGroupSlot {
                group,
                slot: cell.row,
            },
        );
    }
}
