//! Typing in the tab, through the whole window: its widgets, its key filter, and the app.
use super::view::{ADD, APPLY, TEXT};
use super::{Action, State, clip_of, said};
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::typing_tests::Window;
use crate::drafts::ControlId;
use crate::inspector::Message as Inspector;
use crate::inspector::lane_view::EditorTab;
use crate::messages::{EditMessage, Message};
use crate::number_box_tests::{load, send};
use iced::advanced::widget::{Id, operation};
use iced::keyboard::{Key, Modifiers, key::Named};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::Command;
use qtable_engine::model::{ClipId, TrackId};

mod controls;
mod keep;
mod lights;
mod mistakes;
mod names;
mod reference;
mod shown;
mod told;
mod typing;
mod unapplied;

const SET: &str = "tests/fixtures/lanes.ron";

/// A window on one clip's Script tab, whose text has the keyboard.
struct Tab {
    window: Window,
    clip: ClipId,
}

impl Tab {
    /// The set's first clip, holding `script`.
    fn open(script: &str) -> Self {
        let mut app = load(SET);
        let (track, slot, clip) = first(&app);
        let script = script.to_owned();
        let edit = ProjectEdit::SetClipScript {
            track,
            slot,
            script,
        };
        app.engine.execute(Command::Edit(edit)).unwrap();
        let mut tab = Self {
            window: Window::new(app),
            clip,
        };
        tab.show(clip);
        tab.focus();
        tab
    }

    fn send(&mut self, message: Message) {
        send(&mut self.window.app, message);
    }

    fn edit(&mut self, edit: ProjectEdit) {
        // A step of its own, as a key or a click makes it.
        crate::gesture_steps::boundary(&mut self.window.app);
        crate::edit_actions::run_edit(&mut self.window.app, Command::Edit(edit));
        self.send(Message::Tick);
    }

    /// Selects `clip` and shows its Script tab.
    fn show(&mut self, clip: ClipId) {
        let (track, slot) = self.place(clip);
        self.send(Message::Grid(crate::grid::Action::OpenClip(track, slot)));
        let choose = Inspector::ChooseTab(track, slot, EditorTab::Script);
        self.send(Message::Inspector(choose));
    }

    fn focus(&mut self) {
        self.window
            .operate(&mut operation::focusable::focus::<()>(Id::new(TEXT)));
    }

    fn place(&self, clip: ClipId) -> (TrackId, usize) {
        let (track, slot, _) = clip_of(self.window.app.project(), clip).expect("the clip is there");
        (track, slot)
    }

    /// The set's text for `clip`.
    fn applied(&self, clip: ClipId) -> String {
        let (_, _, held) = clip_of(self.window.app.project(), clip).expect("the clip is there");
        held.script.clone()
    }

    /// What the page of `clip` shows.
    fn typed(&self, clip: ClipId) -> String {
        let page = self.pages().page(clip).expect("the clip has a page");
        page.text.text()
    }

    fn pages(&self) -> &State {
        &self.window.app.scripts
    }

    fn edited(&self, clip: ClipId) -> bool {
        self.pages().page(clip).is_some_and(super::Page::edited)
    }

    fn act(&mut self, action: Action) {
        self.send(said(self.clip, action));
    }

    fn command(&mut self, letter: &str) {
        self.window
            .chord(Key::Character(letter.into()), Modifiers::COMMAND);
    }

    fn command_shift_z(&mut self) {
        self.window.chord(
            Key::Character("z".into()),
            Modifiers::COMMAND | Modifiers::SHIFT,
        );
    }

    fn apply(&mut self) {
        self.window
            .chord(Key::Named(Named::Enter), Modifiers::COMMAND);
    }

    fn button(&self, name: &'static str) -> ControlId {
        let (track, slot) = self.place(self.clip);
        ControlId::action(View::Clip, name, ControlOwner::ClipSlot(track, slot))
    }

    fn click(&mut self, name: &'static str) {
        let at = self.window.bounds(self.button(name)).center();
        self.window.click(at);
    }

    fn status(&self) -> Option<&str> {
        self.window.app.status.message()
    }

    fn undo_app(&mut self) {
        let _ = crate::undo::update(&mut self.window.app, crate::undo::Step::Undo);
        self.send(Message::Tick);
    }

    fn redo_app(&mut self) {
        let _ = crate::undo::update(&mut self.window.app, crate::undo::Step::Redo);
        self.send(Message::Tick);
    }
}

fn first(app: &crate::app::App) -> (TrackId, usize, ClipId) {
    let tracks = app.project().tracks.iter();
    let clips = tracks.flat_map(|track| {
        let slots = track.slots.iter().enumerate();
        slots.filter_map(|(slot, held)| Some((track.id, slot, held.clip.as_ref()?.id)))
    });
    clips.into_iter().next().expect("the set has a clip")
}
