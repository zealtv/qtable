//! The pointer in window coordinates, which scrolling never changes.
//!
//! A scrollable hands its children a cursor translated into content coordinates, so a
//! wheel or trackpad scroll under a held press moves that cursor although the pointer
//! itself stays still. Drag thresholds compare these window points instead; drop targets
//! keep using the content cursor, so a real drag still follows its autoscroll.
use super::double_click::{Press, WINDOW};
use crate::gesture_clock;
use iced::{Event, Point, keyboard, mouse, touch};
use std::time::Instant;
use std::{cell::Cell, rc::Rc};

/// Written by the root widget for every event, before any child sees it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Pointer {
    at: Rc<Cell<Option<Point>>>,
    /// When a button last went down or up; None once a key was pressed since.
    acted: Rc<Cell<Option<Instant>>>,
    /// The last press on the window, and not on an open dropdown's list over it.
    pressed: Rc<Cell<Option<Press>>>,
}

impl Pointer {
    pub(crate) fn report(&self, event: &Event, cursor: mouse::Cursor) {
        self.at.set(cursor.position());
        if let Event::Mouse(mouse::Event::ButtonPressed(_))
        | Event::Touch(touch::Event::FingerPressed { .. }) = event
        {
            self.pressed.set(cursor.position().map(Press::now));
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(_) | mouse::Event::ButtonReleased(_))
            | Event::Touch(
                touch::Event::FingerPressed { .. } | touch::Event::FingerLifted { .. },
            ) => self.acted.set(Some(gesture_clock::now())),
            Event::Keyboard(keyboard::Event::KeyPressed { .. }) => self.acted.set(None),
            _ => {}
        }
    }

    /// The press what the app does now comes of: its button went down or up a moment ago, with no key since.
    pub(crate) fn acting(&self) -> Option<Press> {
        let acted = self.acted.get()?;
        (gesture_clock::now() - acted <= WINDOW).then_some(self.pressed.get()?)
    }

    /// The pointer's window position. A canvas driven without the root widget (a unit
    /// test of one program) has nothing reported, and falls back to its own cursor.
    pub(crate) fn at(&self, cursor: mouse::Cursor) -> Option<Point> {
        self.at.get().or_else(|| cursor.land().position())
    }
}
