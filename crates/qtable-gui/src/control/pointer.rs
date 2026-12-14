//! The pointer in window coordinates, which scrolling never changes.
//!
//! A scrollable hands its children a cursor translated into content coordinates, so a
//! wheel or trackpad scroll under a held press moves that cursor although the pointer
//! itself stays still. Drag thresholds compare these window points instead; drop targets
//! keep using the content cursor, so a real drag still follows its autoscroll.
use iced::{Point, mouse};
use std::{cell::Cell, rc::Rc};

/// Written by the root widget for every event, before any child sees it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Pointer(Rc<Cell<Option<Point>>>);

impl Pointer {
    pub(crate) fn report(&self, cursor: mouse::Cursor) {
        self.0.set(cursor.position());
    }

    /// The pointer's window position. A canvas driven without the root widget (a unit
    /// test of one program) has nothing reported, and falls back to its own cursor.
    pub(crate) fn at(&self, cursor: mouse::Cursor) -> Option<Point> {
        self.0.get().or_else(|| cursor.land().position())
    }
}
