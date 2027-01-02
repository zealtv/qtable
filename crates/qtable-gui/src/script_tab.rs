//! The Script tab: a clip's script as a page of text, and what was typed there and isn't applied yet.
//!
//! The set holds the text last applied (`Clip::script`). What is typed lives here, one page for each clip whose tab
//! was shown, until the app quits or opens another set. Three rules keep it from being lost:
//!
//! - **An edit belongs to its clip, by its id.** It goes along when the clip moves, in its track or to another. A
//!   copy of the clip (Duplicate, Copy and Paste, a duplicated track) has the text last applied, and the edit stays
//!   with the one it was made on.
//! - **A clip that goes leaves its edit in waiting** (`left.rs`), and has it again when undo or redo brings the clip
//!   back. The status bar says so as it goes. The next clip made may take the same id, and doesn't get the edit.
//! - **A script loaded from the Browser leaves the edit in waiting too** (`dropped.rs`), for the undo of the load.
//! - **Undo of the set never writes over typing**, the steps the text can redo included. A page with neither follows
//!   the set's text; another keeps its own, and only what it is compared with changes.
//!
//! In the page, undo takes back typing as far as the text last applied, and is the set's from there
//! (`control/tall_text.rs`). Each Apply is one step of the set's. Redo is the text's first too: one undo too many leaves
//! the text as it stands, so that redo still has its steps, and then the set's.
use crate::app::App;
use crate::control::tall_text::{Letter, TallText, plain_ends};
use crate::messages::Message;
use crate::status::Severity;
use iced::{Point, Task};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::Command;
use qtable_engine::model::{Clip, ClipId, Project, TrackId};
use std::collections::HashMap;

mod changed;
mod colour;
mod comment;
mod controls;
mod dropped;
pub(crate) mod heard;
mod insert;
mod left;
mod lights;
pub(crate) mod menu;
mod mistakes;
mod names;
mod say;
#[cfg(test)]
mod tests;
mod told;
mod unapplied;
mod view;

use mistakes::Refused;

#[cfg(test)]
pub(crate) use dropped::holds_edit;
pub(crate) use dropped::{about, called, replace, said_of, show};
pub(crate) use heard::brought;
pub(crate) use insert::{can_insert, insert, takes};
#[cfg(test)]
pub(crate) use lights::pretend;
pub(crate) use say::opened;
pub(crate) use told::{Told, told};
pub(crate) use unapplied::unapplied;
#[cfg(test)]
pub(crate) use view::TEXT;
pub(crate) use view::{Shown, body, tools};

/// What is done in the tab, to the script of the clip it names.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Action {
    /// Something was typed.
    Changed,
    /// A press gave the text the keyboard.
    Taken,
    Apply,
    /// Makes the controls that the text declares and the track lacks.
    AddControls,
    /// ⌘/: turn the caret's lines into comments, or back.
    Comment,
    /// A right press in the text, and the letter under it.
    Menu(Point, Option<Letter>),
    /// ⌘?: show the word at the caret in the Browser's Reference, or the one at this letter.
    Reference(Option<Letter>),
    Cut,
    Copy,
    Paste,
    /// What the clipboard held.
    Pasted(Option<String>),
    SelectAll,
    Revert,
    /// Lights every clip's text as it plays, or no longer does.
    Highlight,
}

/// The pages of this session; no part of the set.
#[derive(Default)]
pub(crate) struct State {
    pages: HashMap<ClipId, Page>,
    left: left::Left,
    lights: lights::Lights,
    /// The content of the set the pages were last held against (`Engine::content_id`).
    content: Option<u64>,
}

/// One clip's text, as it is typed.
pub(crate) struct Page {
    pub(crate) text: TallText,
    /// The set's text, word for word.
    applied: String,
    /// The same as the page holds it, its line ends made one kind.
    plain: String,
    /// The text that still sounds, word for word, while the one applied waits for its bar.
    sounding: Option<String>,
    /// Why the set's text doesn't play, where it doesn't.
    unplayable: Option<Refused>,
    /// The text that was refused last, here or as the set brought it. A revert leaves it, for the undo that brings
    /// that text back.
    refused: Option<Refused>,
    changed: changed::Memo,
    pointed: told::Memo,
}

impl Page {
    fn new(script: &str) -> Self {
        let text = TallText::new(script);
        let plain = text.text();
        let unplayable = Refused::read(&plain);
        Self {
            refused: unplayable.clone(),
            unplayable,
            plain,
            text,
            applied: script.to_owned(),
            sounding: None,
            changed: Default::default(),
            pointed: Default::default(),
        }
    }

    /// Whether it holds typing that isn't applied.
    pub(crate) fn edited(&self) -> bool {
        self.changed.of(self).edited
    }

    /// Whether following the set would lose typing: an edit, or what was taken back and can be redone.
    fn holds_typing(&self) -> bool {
        self.edited() || self.text.can_redo()
    }

    /// The older text that still sounds, while the one applied last waits for its bar.
    pub(crate) fn sounding(&self) -> Option<&str> {
        self.sounding.as_deref()
    }

    /// Whether Apply has anything to do: an edit to apply, or a text that doesn't play to say so of.
    fn applies(&self) -> bool {
        self.edited() || self.unplayable.is_some() || mistakes::is_lua(&self.plain)
    }

    /// What was wrong with the text that shows, as far as it has been told: an edit's mistakes go with the edit.
    fn refusal(&self) -> Option<&Refused> {
        match self.edited() {
            true => self.refused.as_ref(),
            false => self.unplayable.as_ref(),
        }
    }

    /// Takes the set's text, `script`, which undo or redo brought, say. What is typed stays as it is. `waits` says
    /// whether the clip plays, so that the text before it still sounds.
    fn follow(&mut self, script: &str, waits: impl FnOnce() -> bool) {
        if self.applied == script {
            return;
        }
        let sounds = self.take_sounding();
        let stays = self.holds_typing();
        if !stays {
            self.text.set_text(script);
        }
        self.take(script);
        if !stays {
            self.refused = self.unplayable.clone();
        }
        self.sound(sounds, waits());
    }

    /// The text that sounds: an older one that the page's waits behind, or the page's own.
    fn take_sounding(&mut self) -> String {
        let older = self.sounding.take();
        older.unwrap_or_else(|| self.applied.clone())
    }

    /// Notes that `text` sounds still, if the page's own waits. Where the two are the same, nothing waits.
    fn sound(&mut self, text: String, waits: bool) {
        self.sounding = (waits && plain_ends(&text) != self.plain).then_some(text);
        self.changed = Default::default();
    }

    /// Notes that the set holds `script`, and that it sounds.
    fn take(&mut self, script: &str) {
        self.applied = script.to_owned();
        self.plain = plain_ends(script);
        self.unplayable = Refused::read(&self.plain);
        self.sounding = None;
        self.changed = Default::default();
    }
}

impl State {
    pub(crate) fn page(&self, clip: ClipId) -> Option<&Page> {
        self.pages.get(&clip)
    }
}

/// Where the clip is, and what it holds.
pub(crate) fn clip_of(project: &Project, clip: ClipId) -> Option<(TrackId, usize, &Clip)> {
    project.tracks.iter().find_map(|track| {
        let mut slots = track.slots.iter().enumerate();
        slots.find_map(|(slot, held)| {
            let held = held.clip.as_ref().filter(|held| held.id == clip)?;
            Some((track.id, slot, held))
        })
    })
}

/// The clip whose Script tab shows.
fn shown(app: &App) -> Option<ClipId> {
    let at = crate::detail_switch::shown_clip(app)?;
    let clip = app.project().clip(at.track, at.slot)?;
    let views = &app.clip_view.editor.views;
    let choice = views.choice(app.project(), at.track, clip.id);
    (choice.tab == crate::inspector::lane_view::EditorTab::Script).then_some(clip.id)
}

/// The same, where it is on screen.
fn in_sight(app: &App) -> Option<ClipId> {
    crate::detail_switch::clip_editor_shown(app)
        .then(|| shown(app))
        .flatten()
}

/// On each Tick: which applied texts sound by now, and what is lit.
pub(crate) fn poll(app: &mut App) {
    heard::poll(app);
    lights::poll(app);
}

/// Holds the pages against the set after a message's own work, and makes the page of a tab just opened.
pub(crate) fn follow(app: &mut App) {
    let content = app.engine.content_id();
    let was = app.scripts.content.replace(content);
    if was != Some(content) {
        let went = left::follow(&mut app.scripts, &app.engine, was, content);
        if let Some(said) = went {
            app.status.show(said, Severity::Notice);
        }
    }
    if let Some(clip) = shown(app)
        && !app.scripts.pages.contains_key(&clip)
        && let Some((_, _, held)) = clip_of(app.engine.project(), clip)
    {
        app.scripts.pages.insert(clip, Page::new(&held.script));
    }
}

pub(crate) fn update(app: &mut App, clip: ClipId, action: Action) -> Task<Message> {
    if matches!(
        action,
        Action::Cut | Action::Copy | Action::Paste | Action::SelectAll | Action::Revert
    ) {
        // A row of the text's menu.
        app.close_overlay();
    }
    let Some(page) = app.scripts.pages.get(&clip) else {
        return Task::none();
    };
    let text = &page.text;
    match action {
        // The page has changed already: only what stands round it is drawn again.
        Action::Changed => {}
        // No other control is the one the next key goes to.
        Action::Taken => app.control_focus.clear(),
        Action::Apply => return apply(app, clip),
        Action::AddControls => controls::add(app, clip),
        Action::Highlight => lights::switch(app),
        Action::Comment => comment::toggle(text),
        Action::Menu(at, letter) => menu::open(app, clip, at, letter),
        Action::Reference(letter) => {
            let entry = told::entry(page, letter);
            return crate::browser::reference::show(app, entry);
        }
        Action::Cut => return write(text.cut()),
        Action::Copy => return write(text.copy()),
        Action::Paste => {
            return iced::clipboard::read().map(move |held| said(clip, Action::Pasted(held)));
        }
        Action::Pasted(held) => {
            if let Some(held) = held {
                text.paste(&held);
            }
        }
        Action::SelectAll => text.select_all(),
        // One step of the text's own, so that undo brings the edit back.
        Action::Revert => text.replace_lines(0..text.line_count(), &page.plain),
    }
    unsay(app, clip);
    Task::none()
}

/// Takes what the status bar says of a refused edit away once the edit is gone from the text, however it went.
fn unsay(app: &mut App, clip: ClipId) {
    let page = app.scripts.pages.get(&clip).filter(|page| !page.edited());
    let refused = page.and_then(|page| page.refused.as_ref().filter(|it| !it.is_of(&page.plain)));
    if refused.is_some_and(|refused| app.status.message() == Some(&refused.said())) {
        app.status.clear_transient();
    }
}

fn focus_text() -> Task<Message> {
    iced::widget::operation::focus(iced::advanced::widget::Id::new(view::TEXT))
}

/// Gives the keys to the text that shows; None with no script in sight.
pub(crate) fn take_keys(app: &mut App) -> Option<Task<Message>> {
    in_sight(app)?;
    app.control_focus.clear();
    crate::detail_switch::focus(app, crate::detail_switch::View::Clip);
    Some(focus_text())
}

fn said(clip: ClipId, action: Action) -> Message {
    Message::Inspector(crate::inspector::Message::Script(clip, action))
}

fn write(text: Option<String>) -> Task<Message> {
    text.map_or_else(Task::none, iced::clipboard::write)
}

/// Puts the page's text in the set, as one step of the set's undo, or says why it can't play.
fn apply(app: &mut App, clip: ClipId) -> Task<Message> {
    let Some(page) = app
        .scripts
        .pages
        .get_mut(&clip)
        .filter(|page| page.applies())
    else {
        return Task::none();
    };
    let script = page.text.text();
    page.refused = Refused::read(&script);
    if let Some(refused) = &page.refused {
        let (line, word) = refused.first();
        page.text.select(line, word);
        app.status.show_error(refused.said());
        // The button may have taken the keys.
        app.control_focus.clear();
        return focus_text();
    }
    if page.edited() && !put(app, clip, &script) {
        return Task::none();
    }
    if mistakes::is_lua(&script) {
        let said = "Script: Lua doesn't play yet. The text is kept.";
        app.status.show(said, Severity::Notice);
    } else if let Ok(read) = qtable_engine::script::read(&script) {
        let project = app.engine.project();
        let track = clip_of(project, clip).map(|(track, ..)| track);
        let controls = track.and_then(|track| controls::said(project, track, &*read));
        let notice = read.notices().first().map(mistakes::placed);
        let said: Vec<_> = controls.into_iter().chain(notice).collect();
        if !said.is_empty() {
            let said = format!("Script: {}", said.join("; "));
            app.status.show(said, Severity::Notice);
        }
    }
    Task::none()
}

/// Whether the set took `script`.
fn put(app: &mut App, clip: ClipId, script: &str) -> bool {
    let Some((track, slot, _)) = clip_of(app.engine.project(), clip) else {
        return false;
    };
    let edit = ProjectEdit::SetClipScript {
        track,
        slot,
        script: script.to_owned(),
    };
    let taken = crate::gesture_steps::isolated(app, |app| {
        crate::edit_actions::run_edit_said(app, Command::Edit(edit), "Script")
    });
    let waits = taken && heard::waits(&app.engine, clip);
    if taken && let Some(page) = app.scripts.pages.get_mut(&clip) {
        let sounds = page.take_sounding();
        page.take(script);
        page.sound(sounds, waits);
        page.text.settle();
    }
    taken
}
