//! What the player has to say of a clip's script: the one place where the tab hears of it.
//!
//! A text applied while its clip plays waits for the clip's launch quantisation, and the engine says when it has come
//! in (`Engine::scripts_begun`). A launch that plays no rows, since its script can't be read, is the engine's to tell of,
//! among its warnings, so that every client says it and none says it twice.
use super::{State, say};
use crate::app::App;
use crate::status::Severity;
use qtable_engine::clip_script::unplayable;
use qtable_engine::engine::Engine;
use qtable_engine::model::{ClipId, Project};

/// Whether a text applied to `clip` now, or brought by undo or redo, waits before it sounds. While it does, its lines keep their bars and the
/// Apply button blinks. One that can't be played doesn't wait: what sounds goes on until the next launch.
pub(super) fn waits(engine: &Engine, clip: ClipId) -> bool {
    let Some((track, slot, held)) = super::clip_of(engine.project(), clip) else {
        return false;
    };
    let tracks = engine.snapshot().tracks;
    let plays = tracks
        .iter()
        .any(|at| at.id == track && at.playing_slot == Some(slot));
    plays && unplayable(&held.script).is_none()
}

/// Hears which applied texts sound by now. The pages follow the set first: one that hasn't yet got a text would not know
/// it here, and would wait for it for good.
pub(super) fn poll(app: &mut App) {
    super::follow(app);
    for (clip, text) in app.engine.scripts_begun() {
        began(&mut app.scripts, clip, &text);
    }
}

/// `text` sounds from now in `clip`. Another may have been applied since, which still waits.
fn began(state: &mut State, clip: ClipId, text: &str) {
    let page = state.pages.get_mut(&clip);
    if let Some(page) = page.filter(|page| page.applied == text) {
        page.sounding = None;
        page.changed = Default::default();
    }
}

/// What to say of a set just opened whose clips hold scripts that don't play.
pub(crate) fn brought(project: &Project) -> Option<String> {
    let silent = |clip: &&qtable_engine::model::Clip| unplayable(&clip.script).is_some();
    let clips: Vec<_> = say::clips(project).filter(silent).collect();
    if let [clip] = clips[..] {
        let (said, _) = silent_script(&clip.script)?;
        return Some(format!("{}: {said}", say::opened(say::name(clip))));
    }
    let names: Vec<_> = clips.iter().map(|clip| say::name(clip)).collect();
    let listed = say::opened(&say::listed(&names));
    (!names.is_empty()).then(|| format!("{listed} have scripts that don't play"))
}

/// Why `script` doesn't play, as the status bar says it.
fn silent_script(script: &str) -> Option<(String, Severity)> {
    if super::mistakes::is_lua(script) {
        let said = "Script: Lua doesn't play yet. The clip's hits and lanes do.";
        return Some((said.into(), Severity::Notice));
    }
    let mistake = unplayable(script)?;
    let said = format!("Script: {}", super::mistakes::placed(&mistake));
    Some((said, Severity::Error))
}
