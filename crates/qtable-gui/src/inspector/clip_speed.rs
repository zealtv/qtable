//! The clip box's Half Speed and Double Speed, and what the editor does when a clip's times move
//! under it: by a press, an undo or a redo.
use crate::app::App;
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::Command;
use qtable_engine::model::{BeatTime, ClipId, Project, SpeedChange, TrackId};
use std::collections::HashMap;

/// Changes the whole clip's speed, whatever is selected in it. A refusal leads with the button's
/// name and leaves drafts, selection and zoom as they were.
pub(super) fn press(app: &mut App, track: TrackId, slot: usize, change: SpeedChange) {
    let ends = Ends::of(app.project());
    let edit = ProjectEdit::ChangeClipSpeed {
        track,
        slot,
        change,
    };
    if crate::edit_actions::run_edit_said(app, Command::Edit(edit), change.name()) {
        // A hit's draft is keyed by its index, and rounding may put the hits in another order.
        app.drafts.clear_inspector();
        ends.follow(app);
    }
}

/// Where each clip ended before its times moved. A speed change scales every time in a clip, its
/// markers exactly, so its End says by how much, forwards and back.
pub(crate) struct Ends(HashMap<(TrackId, ClipId), BeatTime>);

impl Ends {
    fn of(project: &Project) -> Self {
        Self(ends(project).collect())
    }

    /// The ends before the history step called `label`, if that step changes a clip's speed.
    pub(crate) fn before_step(project: &Project, label: Option<&str>) -> Option<Self> {
        let speeds = [SpeedChange::Half, SpeedChange::Double].map(SpeedChange::name);
        label
            .is_some_and(|label| speeds.contains(&label))
            .then(|| Self::of(project))
    }

    /// Scales the zoom window of each clip whose end moved, so that it shows the same content.
    /// Drops the editor's selection in such a clip: it is kept as times, where other hits and
    /// points may stand now.
    pub(crate) fn follow(self, app: &mut App) {
        let editor = &mut app.clip_view.editor;
        for (clip, end) in ends(app.engine.project()) {
            let Some(before) = self.0.get(&clip).filter(|before| **before != end) else {
                continue;
            };
            let factor = end.ticks() as f64 / before.ticks() as f64;
            editor.zooms.scale(clip, factor);
            if editor
                .owner
                .is_some_and(|(track, _, id)| (track, id) == clip)
            {
                super::event_editor::content::clear(editor);
            }
        }
    }
}

fn ends(project: &Project) -> impl Iterator<Item = ((TrackId, ClipId), BeatTime)> + '_ {
    project.tracks.iter().flat_map(|track| {
        let clips = track.slots.iter().filter_map(|slot| slot.clip.as_ref());
        clips.map(|clip| ((track.id, clip.id), clip.end))
    })
}

#[cfg(test)]
mod tests;
