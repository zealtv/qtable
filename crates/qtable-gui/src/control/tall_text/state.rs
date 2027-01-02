//! What the window keeps of a page of text from one view to the next: who has the keys, the blink, and a drag.
use super::draw::Page;
use super::held::Held;
use crate::control::completion;
use iced::Point;
use iced::advanced::text::editor::Position;
use iced::advanced::widget::operation;
use iced::advanced::{input_method, mouse};
use std::ops::Range;
use std::time::{Duration, Instant};

/// How long the caret shows, and then doesn't.
const BLINK: Duration = Duration::from_millis(500);
/// What the window keeps of the widget. Nothing here has to outlast it: that is in the `TallText`.
#[derive(Default)]
pub(super) struct State {
    /// Whose text it is the state of.
    pub(super) of: u64,
    /// Since when the text has had the keyboard.
    pub(super) keys: Option<Keys>,
    pub(super) last_press: Option<mouse::Click>,
    pub(super) drag: Option<Drag>,
    pub(super) shift: bool,
    /// What an input method is making of the keys, not text yet. iced draws it by the caret.
    pub(super) forming: Option<input_method::Preedit>,
    /// The names on offer, while a list of them is open.
    pub(super) names: completion::State,
    /// What was last said to be asked about.
    pub(super) pointed: super::pointed::State,
    /// A part of a row the wheel has turned and the text not yet scrolled.
    pub(super) wheel: f32,
}

impl State {
    /// Turns to the text of another: the keys, a drag and the list of names were the last one's.
    pub(super) fn start_over(&mut self, of: u64) {
        let mut names = std::mem::take(&mut self.names);
        names.close();
        let pointed = self.pointed.of_another();
        *self = Self {
            of,
            shift: self.shift,
            names,
            pointed,
            ..Self::default()
        };
    }
}

/// A selection being made with the pointer.
pub(super) struct Drag {
    pub(super) kind: mouse::click::Kind,
    /// The word or the line it began at.
    pub(super) first: Range<Position>,
    /// Where the pointer is, on the window.
    pub(super) at: Point,
    /// When the page last scrolled, with the pointer outside it.
    pub(super) scrolled: Instant,
}

impl Drag {
    /// The row to scroll by: one up or down, with the pointer above or below the page.
    pub(super) fn rows(&self, page: &Page) -> i32 {
        let view = page.view;
        i32::from(self.at.y >= view.y + view.height) - i32::from(self.at.y < view.y)
    }

    /// Selects as far as the pointer, or as the edge of the page nearest to it.
    pub(super) fn select(&self, held: &mut Held, page: &Page) {
        let view = page.view;
        let inside = Point::new(
            self.at.x,
            self.at.y.clamp(view.y, view.y + view.height - 1.0),
        );
        let at = page.in_text(inside);
        match self.kind {
            mouse::click::Kind::Single => held.drag(at),
            mouse::click::Kind::Double => held.select(&self.first, &held.word_at(at)),
            mouse::click::Kind::Triple => held.select(&self.first, &held.line_at(at)),
        }
    }
}

pub(super) struct Keys {
    /// When the caret last moved: it shows then, and blinks from there.
    since: Instant,
    pub(super) now: Instant,
    pub(super) window_has_them: bool,
}

impl Keys {
    pub(super) fn taken() -> Self {
        let now = Instant::now();
        Self {
            since: now,
            now,
            window_has_them: true,
        }
    }

    pub(super) fn shows_caret(&self) -> bool {
        let halves = self.now.saturating_duration_since(self.since).as_millis() / BLINK.as_millis();
        self.window_has_them && halves.is_multiple_of(2)
    }

    /// When the caret next comes or goes.
    pub(super) fn next(&self) -> Instant {
        let gone = self.now.saturating_duration_since(self.since).as_millis() % BLINK.as_millis();
        self.now + BLINK - Duration::from_millis(gone as u64)
    }
}

impl operation::Focusable for State {
    fn is_focused(&self) -> bool {
        self.keys.is_some()
    }
    fn focus(&mut self) {
        self.keys = Some(Keys::taken());
    }
    fn unfocus(&mut self) {
        self.keys = None;
        self.drag = None;
        self.forming = None;
        // Left open it would take the first keys back here, for the line it opened on.
        self.names.close();
    }
}
