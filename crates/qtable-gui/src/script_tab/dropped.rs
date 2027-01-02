//! A script from the library, put in a clip or made into one.
//!
//! The clip's tab may hold typing that isn't applied, or that was taken back and can be redone. The new text takes its
//! place all the same, and the typing waits as that of a deleted clip does (`left.rs`): undoing the load brings back the
//! old script and the typing together.
//!
//! In a clip that plays, the new text waits for the clip's launch quantisation as one applied does, and the tab shows
//! that until the player says it has come in (`heard.rs`).
use super::{Page, clip_of, controls, heard, mistakes, say};
use crate::app::App;
use crate::inspector::lane_view::{EditorTab, choose_tab};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::Command;
use qtable_engine::model::{Clip, ClipId, Project, TrackId};
use qtable_engine::script::{self, Kind};

pub(crate) struct Replaced {
    /// Whether the clip's tab held typing, which now waits for an undo.
    pub(crate) edit_waits: bool,
}

/// Puts `script` in place of the clip's own, another one, as one undo step. None if the set refused it, which the status bar says.
pub(crate) fn replace(app: &mut App, clip: ClipId, script: &str) -> Option<Replaced> {
    let (track, slot, held) = clip_of(app.engine.project(), clip)?;
    let old = held.script.clone();
    let before = app.engine.content_id();
    let edit = ProjectEdit::SetClipScript {
        track,
        slot,
        script: script.to_owned(),
    };
    let taken = crate::gesture_steps::isolated(app, |app| {
        crate::edit_actions::run_edit_said(app, Command::Edit(edit), "Script")
    });
    if !taken {
        return None;
    }
    let waits = heard::waits(&app.engine, clip);
    // A tab never shown has no page yet, and needs one that knows what still sounds.
    let pages = &mut app.scripts.pages;
    let page = pages.entry(clip).or_insert_with(|| Page::new(&old));
    let sounds = page.take_sounding();
    let edit_waits = page.edited();
    if page.holds_typing() {
        let typed = std::mem::replace(page, Page::new(script));
        app.scripts.left.put_by(clip, before, typed);
    } else {
        page.follow(script, || waits);
    }
    if let Some(page) = app.scripts.pages.get_mut(&clip) {
        page.sound(sounds, waits);
    }
    Some(Replaced { edit_waits })
}

/// Whether the clip's tab holds typing that isn't applied.
#[cfg(test)]
pub(crate) fn holds_edit(app: &App, clip: ClipId) -> bool {
    app.scripts.page(clip).is_some_and(Page::edited)
}

/// Selects the slot and opens its clip's Script tab, where Add controls is.
pub(crate) fn show(app: &mut App, track: TrackId, slot: usize) {
    crate::update::grid_actions::update(app, crate::grid::Action::OpenClip(track, slot));
    choose_tab(app, track, slot, EditorTab::Script);
    crate::detail_switch::focus(app, crate::detail_switch::View::Clip);
    app.control_focus.clear();
}

/// The clip's name in a sentence.
pub(crate) fn called(clip: &Clip) -> &str {
    say::name(clip)
}

/// What to say of `script`, just put in a clip of `track`: that it doesn't play and why, or the controls the track
/// lacks.
pub(crate) fn said_of(project: &Project, track: TrackId, script: &str) -> Vec<String> {
    if let Some(silent) = silent(script) {
        return vec![silent];
    }
    let Ok(read) = script::read(script) else {
        return vec![];
    };
    let controls = controls::said(project, track, &*read);
    let notice = read.notices().first().map(mistakes::placed);
    controls.into_iter().chain(notice).collect()
}

fn silent(script: &str) -> Option<String> {
    if mistakes::is_lua(script) {
        return Some("Lua doesn't play yet".to_owned());
    }
    let mistake = qtable_engine::clip_script::unplayable(script)?;
    Some(format!("it doesn't play. {}", mistakes::placed(&mistake)))
}

/// The most lines of the note at a script's head that are told.
const NOTE: usize = 4;

/// What the Info View says of a script that is in no clip: the note it opens with, its controls, and why it doesn't
/// play.
pub(crate) fn about(script: &str) -> Vec<String> {
    let lines = script.lines().map(str::trim);
    let note = lines
        .skip_while(|line| line.is_empty())
        .map_while(|line| line.strip_prefix("--"))
        .map(|line| line.trim_start_matches('-').trim())
        .filter(|line| !line.is_empty() && !line.eq_ignore_ascii_case("lua"));
    let mut said: Vec<_> = note.take(NOTE).map(str::to_owned).collect();
    if let Some(silent) = silent(script) {
        said.push(say::opened(&silent));
        return said;
    }
    let declared = controls::declared(script);
    if !declared.is_empty() {
        let each = declared.iter().map(|line| match &line.kind {
            Kind::Number { range, .. } | Kind::Pad { range, .. } if *range != (0.0, 1.0) => {
                format!("{} {} to {}", line.name, range.0, range.1)
            }
            _ => line.name.to_string(),
        });
        let each: Vec<_> = each.collect();
        said.push(format!("Controls: {}", each.join(", ")));
    }
    said
}
