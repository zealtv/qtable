//! Inspector edits: translate clip and scene inspector messages into project edits.
use crate::app::App;
use crate::drafts::{ClipField, DraftKey, SceneField};
use crate::edit_actions::execute_edit;
use crate::inspector;
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::Command;

pub(crate) fn execute_inspector_edit(app: &mut App, key: DraftKey, edit: ProjectEdit) {
    crate::edit_actions::run_edit_report(app, Command::Edit(edit), Some(key));
}

pub(crate) fn handle_inspector(app: &mut App, message: inspector::Message) {
    let Some(message) = inspector::clip_panel_update::handle(app, message)
        .and_then(|message| inspector::follow_edit::handle(app, message))
        .and_then(|message| inspector::lane_update::handle(app, message))
    else {
        return;
    };
    use inspector::Message as M;
    match message {
        M::CommitNumber => crate::field_focus::commit(app),
        M::Info(_)
        | M::ToggleSection(..)
        | M::TogglePalette
        | M::ClipName(..)
        | M::FollowEnabled(..)
        | M::FollowPick(..)
        | M::FollowTime(..)
        | M::FollowChance(..)
        | M::FollowPercent(..)
        | M::FollowSplit(..)
        | M::Multiplier(..)
        | M::FollowLinked(..) => unreachable!("panel and follow-action messages are handled above"),
        M::Timeline(action) => inspector::event_editor::handle(app, action),
        M::SceneName(scene, name) => execute_inspector_edit(
            app,
            inspector::scene_key(scene, SceneField::Name),
            ProjectEdit::RenameScene { scene, name },
        ),
        M::SceneTempo(scene, text) => inspector::scene_update::submit_tempo(app, scene, &text),
        M::SceneSignature(scene, text) => {
            inspector::scene_update::submit_signature(app, scene, &text)
        }

        M::Draft(key, value) | M::SceneDraft(key, value) => {
            app.drafts.errors.remove(&key);
            app.drafts.values.insert(key, value);
        }
        M::Length(track, slot, s) => {
            inspector::clip_markers::text(app, track, slot, ClipField::Length, s)
        }
        M::ToggleLoop(track, slot) => inspector::clip_markers::toggle(app, track, slot),
        M::ToggleLegato(track, slot) => {
            let legato = app.project().clip(track, slot).is_some_and(|c| !c.legato);
            execute_edit(
                app,
                Command::Edit(ProjectEdit::SetClipLegato {
                    track,
                    slot,
                    legato,
                }),
            );
        }
        M::ToggleActive(track, slot) => {
            crate::clip_actions::toggle_active(app, crate::grid::Selection { track, slot })
        }
        M::Quantisation(track, slot, q) => execute_edit(
            app,
            Command::Edit(ProjectEdit::SetClipQuantisation {
                track,
                slot,
                quantisation: q.value(),
            }),
        ),
        M::Colour(track, slot, colour) => {
            crate::clip_actions::recolour_clip(app, crate::grid::Selection { track, slot }, colour)
        }
        // Panel, lane and hit messages were handled above.
        _ => {}
    }
}
