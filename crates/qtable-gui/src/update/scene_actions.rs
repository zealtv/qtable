//! Scene selection edits shared by the menu and keyboard.
use crate::{
    app::App,
    edit_actions::{execute_structural_edit, run_edit},
    grid,
    selection::ColumnOwner,
};
use qtable_engine::{
    edit::ProjectEdit,
    engine::Command,
    model::{SceneId, TrackId},
};

/// What Insert Scene selects afterwards: the thing that anchored it, one row down.
enum Landing {
    Scene,
    Slot(TrackId),
    Cell(ColumnOwner),
    /// Nothing was selected, so the new scene goes last.
    Append,
}

/// Insert Scene (⌘I and a scene's right-click menu), as Live 12.1 does (observed 2026-12-11):
/// the new scene goes one row below the selected clip slot's scene, or below the lowest selected
/// scene, and takes the place of the selection. With only a track header selected Live does
/// nothing. Live always has a selection; with none at all, qtable appends.
pub(super) fn insert(app: &mut App) {
    let selection = &app.selection;
    let scenes = &app.project().scenes;
    let row_of = |id: SceneId| scenes.iter().position(|s| s.id == id);
    let (row, landing) = if let Some(clip) = selection.clip {
        let slot = selection
            .selected_clips(app.project())
            .iter()
            .map(|c| c.slot)
            .max()
            .unwrap_or(clip.slot);
        (Some(slot), Landing::Slot(clip.track))
    } else if selection.scene.is_some() {
        let lowest = selection
            .scenes
            .members
            .iter()
            .filter_map(|&s| row_of(s))
            .max();
        (lowest, Landing::Scene)
    } else if let Some(cell) = selection.cell.filter(|cell| cell.active) {
        (Some(cell.row), Landing::Cell(cell.owner))
    } else if selection.owner.is_none() && selection.tracks.is_empty() {
        (None, Landing::Append)
    } else {
        return;
    };
    let accepted = match row.filter(|&row| row < scenes.len()) {
        Some(row) => {
            let name = below_name(&scenes[row].name, scenes.len());
            let below = scenes[row].id;
            run_edit(
                app,
                Command::Edit(ProjectEdit::AddSceneBelow { below, name }),
            )
        }
        None if matches!(landing, Landing::Append) => run_edit(
            app,
            Command::Edit(ProjectEdit::AddScene {
                at: scenes.len(),
                name: auto_name(scenes.len()),
            }),
        ),
        None => return,
    };
    if !accepted {
        return;
    }
    let new_row = row.map_or(app.project().scenes.len() - 1, |row| row + 1);
    let new_scene = app.project().scenes[new_row].id;
    super::grid_actions::update(
        app,
        match landing {
            Landing::Scene | Landing::Append => grid::Action::SelectScene(new_scene),
            Landing::Slot(track) => grid::Action::Select(track, new_row),
            Landing::Cell(owner) => grid::Action::SelectColumn(owner, Some(new_row)),
        },
    );
}

fn auto_name(count: usize) -> String {
    format!("Scene {}", count + 1)
}

/// Live copies the scene's name to the new one (observed 2026-12-11), and an unnamed Live scene
/// shows its own row number. qtable's counterpart of "unnamed" is its automatic "Scene N" name,
/// so that gives the new scene a fresh automatic name; a name someone chose is copied.
fn below_name(source: &str, count: usize) -> String {
    let automatic = source
        .strip_prefix("Scene ")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if automatic {
        auto_name(count)
    } else {
        source.to_owned()
    }
}

pub(super) fn delete(app: &mut App, scene: SceneId) {
    let scenes = if app.selection.scenes.members.contains(&scene) {
        app.selection.scenes.members.clone()
    } else {
        vec![scene]
    };
    let Some(row) = app
        .project()
        .scenes
        .iter()
        .position(|s| scenes.contains(&s.id))
    else {
        return;
    };
    if execute_structural_edit(app, Command::Edit(ProjectEdit::RemoveScenes { scenes })) {
        let next = app.project().scenes[row.min(app.project().scenes.len() - 1)].id;
        super::grid_actions::update(app, grid::Action::SelectScene(next));
        app.header_actions.renaming = None;
        crate::clip_actions::cancel_rename(app);
    }
}

/// Programmatic navigation stays a single selection even while modifiers are held.
/// Only a pointer press extends or toggles the scene set.
pub(super) fn click(app: &mut App, scene: SceneId) {
    let (shift, command) = (app.selection.shift_down, app.selection.command_down);
    press(app, scene, shift, command);
}

/// A press on `scene` with the modifiers given: Shift selects the run from the anchor, Command
/// toggles one scene. A Shift+arrow is the same press on the neighbouring scene.
pub(super) fn press(app: &mut App, scene: SceneId, shift: bool, command: bool) {
    let mut selected = app.selection.scenes.clone();
    let order: Vec<SceneId> = app.project().scenes.iter().map(|s| s.id).collect();
    let primary = selected.click(&order, scene, shift, command);
    if !app.project().scenes.iter().any(|s| s.id == scene) {
        return;
    }
    super::grid_actions::update(app, grid::Action::SelectScene(primary.unwrap_or(scene)));
    app.selection.scene = primary;
    app.selection.scenes = selected;
    if primary.is_none() {
        app.selection.clear_cell();
    }
}

pub(super) fn move_scenes(app: &mut App, scenes: Vec<SceneId>, boundary: usize) {
    // The engine owns row/slot movement; GUI selection remains stable-ID based.
    execute_structural_edit(
        app,
        Command::Edit(ProjectEdit::MoveScenes { scenes, boundary }),
    );
}

#[cfg(test)]
mod tests;
