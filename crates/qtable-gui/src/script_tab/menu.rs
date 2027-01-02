//! The menu of a right press in a script's text.
use super::{Action, clip_of, said};
use crate::app::App;
use crate::context_menu::{Entry, MenuTarget, OpenMenu, command};
use crate::control::tall_text::Letter;
use crate::info::Id;
use crate::overlay::Overlay;
use iced::Point;
use qtable_engine::model::ClipId;

pub(super) fn open(app: &mut App, clip: ClipId, at: Point, letter: Option<Letter>) {
    app.open_overlay(Overlay::Context(OpenMenu {
        at,
        target: MenuTarget::Script(clip, letter),
    }));
}

/// Whether the clip's text still shows under it.
pub(crate) fn valid(app: &App, clip: ClipId) -> bool {
    clip_of(app.project(), clip).is_some() && super::shown(app) == Some(clip)
}

pub(crate) fn entries(app: &App, clip: ClipId, letter: Option<Letter>) -> Vec<Entry> {
    let page = app.scripts.page(clip);
    let Some((page, (_, _, held))) = page.zip(clip_of(app.project(), clip)) else {
        return vec![];
    };
    let selects = page.text.copy().is_some();
    let holds = page.text.line_count() > 1 || !page.text.line(0).is_empty();
    let row = |label, keys, action, info, enabled| {
        command(label, keys, said(clip, action), info, enabled)
    };
    vec![
        row("Cut", "⌘X", Action::Cut, Id::ScriptCut, selects),
        row("Copy", "⌘C", Action::Copy, Id::ScriptCopy, selects),
        row("Paste", "⌘V", Action::Paste, Id::ScriptPaste, true),
        row(
            "Select All",
            "⌘A",
            Action::SelectAll,
            Id::ScriptSelectAll,
            holds,
        ),
        Entry::Separator,
        row(
            "Revert to Applied",
            "",
            Action::Revert,
            Id::ScriptRevert,
            page.edited(),
        ),
        row(
            "Show in Reference",
            "⌘?",
            Action::Reference(letter),
            Id::ScriptReference,
            true,
        ),
        crate::browser::scripts::save_entry(held, page.edited()),
    ]
}
