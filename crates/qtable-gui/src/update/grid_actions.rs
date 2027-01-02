//! Grid launches, selection and group controls.
use crate::app::App;
use crate::edit_actions::{
    clear_drafts, create_clip, execute, execute_edit, execute_structural_edit, move_clip_edit,
};
use crate::selection::{ClipSelection, ColumnOwner, SlotGrid, SlotKey};
use crate::{grid, inspector_panel};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::Command;
use qtable_engine::model::{Region, TrackId};

/// A click on a launch button selects what it launches, as a click on the clip, group slot or
/// scene does, so the arrow keys move on from there. Live selects a scene launched by its button
/// (recorded in Live 12, 2026-11-06). A click on an empty slot's stop square keeps the selection,
/// as it did in the same recording. Like the arrow keys, the click cancels a pending "Move clip…"
/// rather than dropping the clip on the launched slot.
///
/// With Select on Launch off the click selects nothing. It still cancels the pending move: that waits for
/// one click to say where the clip goes, and left waiting it would take a later click, made to select.
fn select_launched(app: &mut App, selection: grid::Action) {
    app.selection.move_clip = false;
    if app.remote.select_on_launch() {
        update(app, selection);
    }
}

pub(crate) fn update(app: &mut App, action: grid::Action) {
    match action {
        grid::Action::ScrollColumns { .. }
        | grid::Action::ScrollScenes { .. }
        | grid::Action::DragScrollScenes { .. }
        | grid::Action::DragScrollClips { .. }
        | grid::Action::Info(_)
        | grid::Action::ControlFocused(_) => {}
        grid::Action::LaunchClip(track, slot) => {
            select_launched(app, grid::Action::Select(track, slot));
            execute(app, Command::LaunchClip { track, slot })
        }
        grid::Action::LaunchGroupSlot(group, slot) => {
            select_launched(
                app,
                grid::Action::SelectColumn(ColumnOwner::Group(group), Some(slot)),
            );
            execute(app, Command::LaunchGroupSlot { group, slot })
        }
        grid::Action::LaunchScene(scene) => {
            select_launched(app, grid::Action::SelectScene(scene));
            execute(app, Command::LaunchScene { scene })
        }
        grid::Action::SelectBlankColumn(owner) => {
            update(app, grid::Action::SelectColumn(owner, None));
            app.selection.clear_cell();
        }
        grid::Action::SelectColumn(owner, row) => {
            if app.selection.clip.is_some()
                || app.selection.scene.is_some()
                || matches!(owner, ColumnOwner::Track(id) if app.project().track_capabilities(id).is_some_and(|c| c.region == Region::Main))
            {
                clear_drafts(app);
            }
            app.close_overlay();
            app.selection
                .select_column_cell(app.engine.project(), owner, row);
        }
        grid::Action::MoveScenes { scenes, boundary } => {
            super::scene_actions::move_scenes(app, scenes, boundary);
        }
        grid::Action::ClickScene(scene) => super::scene_actions::click(app, scene),
        grid::Action::SelectScene(scene) => {
            let row = app.project().scenes.iter().position(|s| s.id == scene);
            let main = app.project().main.id;
            app.selection.select_column(ColumnOwner::Track(main), row);
            app.close_overlay();
            if app.selection.scene != Some(scene) || app.selection.clip.is_some() {
                clear_drafts(app);
            }
            app.selection.tracks.clear();
            app.selection.anchor = None;
            app.selection.scene = Some(scene);
            app.selection.scenes.single(scene);
            app.selection.clip = None;
            app.selection.move_clip = false;
            app.selection.inspector_tab = inspector_panel::Tab::Scene;
        }
        grid::Action::StopSlot(track, slot) => execute(app, Command::LaunchClip { track, slot }),
        grid::Action::StopTrack(track) => execute(app, Command::StopTrack { track }),
        grid::Action::AddTrack => execute_edit(
            app,
            Command::Edit(ProjectEdit::AddTrack {
                name: crate::edit_actions::next_track_name(app),
            }),
        ),
        grid::Action::StopAll => execute(app, Command::StopAll),
        grid::Action::ToggleFollowActions => {
            let enabled = !app.project().follow_actions_enabled;
            execute(app, Command::SetFollowActionsEnabled(enabled))
        }
        grid::Action::Select(track, slot) => {
            app.selection.scene = None;
            app.selection.tracks = vec![track];
            app.selection.anchor = Some(track);
            app.selection
                .select_column(ColumnOwner::Track(track), Some(slot));
            app.selection.inspector_tab = inspector_panel::Tab::Clip;
            let destination = grid::Selection { track, slot };
            match SlotKey::of(app.engine.project(), destination) {
                Some(key) => app.selection.clips.single(key),
                None => app.selection.clips = Default::default(),
            }
            if app.selection.move_clip {
                if let Some(source) = app.selection.clip
                    && let Some(edit) = move_clip_edit(source, destination)
                    && execute_structural_edit(app, Command::Edit(edit))
                {
                    // Live keeps the moved clip selected.
                    app.selection.clip = Some(destination);
                }
                app.selection.move_clip = false;
            } else {
                if app.selection.clip != Some(destination) {
                    clear_drafts(app);
                }
                app.selection.clip = Some(destination)
            }
        }
        grid::Action::ClickClip { track, slot, range } => click_clip(app, track, slot, range),
        grid::Action::OpenDetail(selection) => {
            update(app, *selection);
            app.chrome.detail_open = true;
        }
        grid::Action::OpenClip(track, slot) => {
            update(app, grid::Action::Select(track, slot));
            app.chrome.detail_open = true;
        }
        grid::Action::ContextMenu(track, slot) => {
            // A right-click inside a multi-clip selection keeps it, as in Live 12.1 (checked
            // 2026-12-11), so a colour pick reaches every selected clip.
            let at = grid::Selection { track, slot };
            // A selected group slot's members stay selected too, from then on as a clip selection
            // on the clicked member.
            let kept = Some(app.selection.selected_clips(app.project()))
                .filter(|clips| clips.len() > 1 && clips.contains(&at))
                .map(|clips| match app.selection.clip {
                    Some(_) => app.selection.clips.clone(),
                    None => {
                        let project = app.project();
                        let mut kept = crate::selection::ClipSelection::default();
                        kept.set(
                            clips
                                .iter()
                                .filter_map(|slot| SlotKey::of(project, *slot))
                                .collect(),
                            SlotKey::of(project, at),
                        );
                        kept
                    }
                });
            update(app, grid::Action::Select(track, slot));
            if let Some(clips) = kept {
                app.selection.clips = clips;
            }
            app.open_overlay(crate::overlay::Overlay::Context(
                crate::context_menu::OpenMenu {
                    at: app.cursor,
                    target: crate::context_menu::MenuTarget::Slot,
                },
            ));
        }
        grid::Action::GroupSlotMenu(group, slot) => {
            update(
                app,
                grid::Action::SelectColumn(ColumnOwner::Group(group), Some(slot)),
            );
            app.open_overlay(crate::overlay::Overlay::Context(
                crate::context_menu::OpenMenu {
                    at: app.cursor,
                    target: crate::context_menu::MenuTarget::GroupSlot,
                },
            ));
        }
        grid::Action::HeaderMenu(owner) => {
            let group = app
                .project()
                .track_capabilities(owner)
                .is_some_and(|c| c.foldable);
            let selected = (if group {
                crate::selection::SelectionState::group_selected(
                    &app.selection.tracks,
                    &app.project().tracks,
                    owner,
                )
            } else {
                app.selection.tracks.contains(&owner)
                    || app.selection.owner == Some(ColumnOwner::Track(owner))
            }) && app.selection.clip.is_none()
                && app.selection.scene.is_none();
            if !selected {
                if group {
                    update(app, grid::Action::SelectGroup(owner, false));
                } else {
                    update(
                        app,
                        grid::Action::SelectColumn(ColumnOwner::Track(owner), None),
                    );
                }
            }
            app.open_overlay(crate::overlay::Overlay::Context(
                crate::context_menu::OpenMenu {
                    at: app.cursor,
                    target: crate::context_menu::MenuTarget::Header(owner),
                },
            ));
        }
        grid::Action::GroundMenu => {
            app.open_overlay(crate::overlay::Overlay::Context(
                crate::context_menu::OpenMenu {
                    at: app.cursor,
                    target: crate::context_menu::MenuTarget::Ground,
                },
            ));
        }
        grid::Action::SceneMenu(scene) => {
            if !app.selection.scenes.members.contains(&scene) {
                update(app, grid::Action::SelectScene(scene));
            }
            app.open_overlay(crate::overlay::Overlay::Context(
                crate::context_menu::OpenMenu {
                    at: app.cursor,
                    target: crate::context_menu::MenuTarget::Scene(scene),
                },
            ));
        }
        grid::Action::CreateClip(track, slot) => {
            update(app, grid::Action::Select(track, slot));
            if create_clip(app, track, slot) {
                app.chrome.detail_open = true;
            }
        }
        grid::Action::PressHeader(action) => {
            let (track, extend) = match *action {
                grid::Action::SelectTrack(id, extend) | grid::Action::SelectGroup(id, extend) => {
                    (id, extend)
                }
                grid::Action::SelectColumn(ColumnOwner::Track(id), None) => (id, false),
                action => {
                    update(app, action);
                    return;
                }
            };
            let Some(region) = app.project().track_capabilities(track).map(|c| c.region) else {
                return;
            };
            let previous = app.selection.tracks.clone();
            let additive = app.selection.command_down;
            let preserve = !extend && !additive && previous.contains(&track);
            // Focus, drafts and Detail tab use the ordinary header selection path.
            update(app, *action);
            if preserve {
                app.selection.tracks = previous;
            } else if additive && !extend {
                let mut selected = previous;
                if selected.contains(&track) {
                    selected.retain(|id| *id != track);
                } else {
                    selected.push(track);
                }
                app.selection.tracks = selected;
            }
            // Header selections stay in their own region; hidden selections in it survive.
            let selected = app
                .selection
                .tracks
                .iter()
                .copied()
                .filter(|id| {
                    app.project()
                        .track_capabilities(*id)
                        .is_some_and(|c| c.region == region)
                })
                .collect();
            app.header_gestures
                .select_for_drag(region, selected, preserve);
        }
        // An Output or Main has settings of its own and no Shift range: whoever asks, it is selected as a click on
        // its header does.
        grid::Action::SelectTrack(id, _)
            if app
                .project()
                .track_capabilities(id)
                .is_some_and(|caps| caps.region != Region::Tracks) =>
        {
            update(
                app,
                grid::Action::SelectColumn(ColumnOwner::Track(id), None),
            );
        }
        grid::Action::SelectTrack(track, extend) => {
            app.selection.select_column(ColumnOwner::Track(track), None);
            if app.selection.clip.is_some() || app.selection.scene.is_some() {
                clear_drafts(app);
            }
            app.selection.clip = None;
            app.selection.scene = None;
            app.selection.move_clip = false;
            app.selection.inspector_tab = inspector_panel::Tab::Track;
            if extend {
                let anchor = app.selection.anchor.unwrap_or(track);
                let columns = crate::grid::layout::columns(app.project(), Region::Tracks);
                let ids: Vec<_> = columns
                    .iter()
                    .map(|c| match c.key {
                        crate::grid::layout::ColumnKey::Track(id) => id,
                    })
                    .collect();
                let a = app.project().tracks.iter().position(|t| t.id == anchor);
                let b = app.project().tracks.iter().position(|t| t.id == track);
                if let (Some(a), Some(b)) = (a, b) {
                    app.selection.tracks = app.project().tracks
                        [crate::selection::header_range(a, b)]
                    .iter()
                    .filter(|t| ids.contains(&t.id) || t.id == anchor || t.id == track)
                    .map(|t| t.id)
                    .collect();
                }
            } else {
                app.selection.anchor = Some(track);
                app.selection.tracks = vec![track];
            }
        }
        grid::Action::SelectGroup(group, extend) => {
            let previous_cell = app
                .selection
                .cell
                .filter(|c| c.owner == ColumnOwner::Group(group));
            if !app.project().track(group).is_some_and(|t| t.is_group()) {
                return;
            }
            update(app, grid::Action::SelectTrack(group, extend));
            app.selection.select_column(ColumnOwner::Group(group), None);
            app.selection.cell =
                previous_cell.map(|c| crate::selection::ColumnCell { active: false, ..c });
        }
        grid::Action::ToggleGroup(group) => {
            let folded = !app
                .project()
                .group_tracks()
                .find(|g| g.id == group)
                .is_some_and(|g| g.fold_state);
            execute_edit(
                app,
                Command::Edit(ProjectEdit::SetGroupFolded { group, folded }),
            )
        }
        grid::Action::ResizeColumns { tracks, width } => execute_edit(
            app,
            Command::Edit(ProjectEdit::SetTrackWidths {
                tracks,
                width: grid::width::stored(width),
            }),
        ),
        grid::Action::StopGroup(group) => execute(app, Command::StopGroup { group }),
        grid::Action::DropClip { from, to, copy } => {
            if from == to {
                return;
            }
            let edit = if copy {
                let Some(track) = app.project().track(from.track) else {
                    return;
                };
                let Some(clip) = track.clip(from.slot).cloned() else {
                    return;
                };
                ProjectEdit::PasteClip {
                    track: to.track,
                    slot: to.slot,
                    carried: qtable_engine::edit::Carried::from_clip(
                        &app.project().definitions,
                        track,
                        &clip,
                    ),
                    clip: Box::new(clip),
                }
            } else {
                ProjectEdit::MoveClip {
                    from: (from.track, from.slot),
                    to: (to.track, to.slot),
                }
            };
            if execute_structural_edit(app, Command::Edit(edit)) {
                app.selection.move_clip = false;
                update(app, grid::Action::Select(to.track, to.slot));
            }
        }
        grid::Action::DropClips {
            from,
            slots,
            offset,
            copy,
        } => drop_clips(app, from, slots, offset, copy),
        grid::Action::DropBlock { from, moves, copy } => drop_block(app, from, moves, copy),
        grid::Action::PlaceTracks {
            tracks,
            before,
            group,
        } => execute_edit(
            app,
            Command::Edit(ProjectEdit::PlaceTracks {
                tracks,
                before,
                group,
            }),
        ),
        grid::Action::PlaceTrack {
            track,
            before,
            group,
        } => execute_edit(
            app,
            Command::Edit(ProjectEdit::PlaceTrack {
                track,
                before,
                group,
            }),
        ),
    }
}

/// Selected clips dragged across tracks or scenes, as one edit: each lands on its own slot,
/// replacing what is there, and a clip that changes track brings what it plays (decided
/// 2026-12-16). Afterwards the clips are selected where they landed, the Detail View stays on
/// the clip it showed, and the status bar says what the move replaced and adopted.
fn drop_block(
    app: &mut App,
    from: grid::Selection,
    moves: Vec<(grid::Selection, grid::Selection)>,
    copy: bool,
) {
    let project = app.project();
    let landing = |at: grid::Selection| moves.iter().find(|(f, _)| *f == at).map(|(_, to)| *to);
    let corner = app
        .selection
        .clip
        .filter(|c| landing(*c).is_some())
        .unwrap_or(from);
    let anchor = app
        .selection
        .clips
        .anchor
        .and_then(|a| a.resolve(project))
        .filter(|a| landing(*a).is_some())
        .unwrap_or(corner);
    // A moved clip's old slot empties first, so landing there replaces nothing.
    let replaced = moves
        .iter()
        .filter(|(_, to)| project.clip(to.track, to.slot).is_some())
        .filter(|(_, to)| copy || landing(*to).is_none())
        .count();
    let edit = ProjectEdit::MoveClipsAcross {
        moves: moves
            .iter()
            .map(|(f, to)| ((f.track, f.slot), (to.track, to.slot)))
            .collect(),
        copy,
    };
    crate::clip_actions::cancel_rename(app);
    let Some(report) = crate::edit_actions::run_edit_report(app, Command::Edit(edit), None) else {
        return;
    };
    app.drafts.clear_inspector();
    app.selection.move_clip = false;
    let (Some(shown), Some(anchor)) = (landing(corner), landing(anchor)) else {
        return;
    };
    update(app, grid::Action::Select(shown.track, shown.slot));
    let key = |sel: grid::Selection| SlotKey::of(app.project(), sel);
    let members = moves.iter().filter_map(|(_, to)| key(*to)).collect();
    let anchor = key(anchor);
    app.selection.clips.set(members, anchor);
    let verb = if copy { "Copied" } else { "Moved" };
    let line = crate::clip_actions::block_line(verb, moves.len(), replaced, 0, &report);
    app.status.show(line, crate::status::Severity::Notice);
}

/// A Shift or Command press on a slot, clip or empty: a rectangle from the anchor or a toggle of
/// that slot, across the visible clip tracks and scenes, as Live 12 selected on 2026-12-16.
pub(super) fn click_clip(app: &mut App, track: TrackId, slot: usize, range: bool) {
    let at = grid::Selection { track, slot };
    let Some(key) = SlotKey::of(app.project(), at) else {
        return;
    };
    if app.selection.move_clip {
        return update(app, grid::Action::Select(track, slot));
    }
    // Extend the current selection while it stands; otherwise start from the selected slot.
    let mut clips = ClipSelection::default();
    if let Some(corner) = app.selection.corner(app.project()) {
        if app.selection.clips.members.contains(&corner.1) {
            clips = app.selection.clips.clone();
        } else {
            clips.single(corner.1);
        }
    }
    let primary = clips.click(&SlotGrid::of(app.project()), key, range, !range);
    let Some(shown) = primary.unwrap_or(key).resolve(app.project()) else {
        return;
    };
    update(app, grid::Action::Select(shown.track, shown.slot));
    app.selection.clips = clips;
    if primary.is_none() {
        // Command took the last slot out: nothing stays selected, as for scenes.
        app.selection.clip = None;
        app.selection.clear_cell();
    }
}

/// Moves (or copies) several clips of one track by whole rows as one edit, then selects them
/// where they landed, keeping the Detail View on the clip it showed.
fn drop_clips(app: &mut App, from: grid::Selection, slots: Vec<usize>, offset: isize, copy: bool) {
    let track = from.track;
    let shifted = |slot: usize| {
        slot.checked_add_signed(offset)
            .map(|slot| grid::Selection { track, slot })
    };
    let edit = ProjectEdit::MoveClips {
        track,
        slots: slots.clone(),
        offset,
        copy,
    };
    let primary = app
        .selection
        .clip
        .filter(|c| c.track == track && slots.contains(&c.slot))
        .unwrap_or(from);
    let anchor = app
        .selection
        .clips
        .anchor
        .and_then(|a| a.resolve(app.project()))
        .filter(|a| a.track == track && slots.contains(&a.slot))
        .unwrap_or(primary);
    if !execute_structural_edit(app, Command::Edit(edit)) {
        return;
    }
    app.selection.move_clip = false;
    let Some(shown) = shifted(primary.slot) else {
        return;
    };
    update(app, grid::Action::Select(track, shown.slot));
    let key = |sel: grid::Selection| SlotKey::of(app.project(), sel);
    let members = slots
        .into_iter()
        .filter_map(|slot| key(shifted(slot)?))
        .collect();
    let anchor = shifted(anchor.slot).and_then(key);
    app.selection.clips.set(members, anchor);
}
