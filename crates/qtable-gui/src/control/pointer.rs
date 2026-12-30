//! The pointer in window coordinates, which scrolling never changes.
//!
//! A scrollable hands its children a cursor translated into content coordinates, so a
//! wheel or trackpad scroll under a held press moves that cursor although the pointer
//! itself stays still. Drag thresholds compare these window points instead; drop targets
//! keep using the content cursor, so a real drag still follows its autoscroll.
use super::double_click::{Press, WINDOW};
use crate::gesture_clock;
use iced::{Event, Point, Rectangle, keyboard, mouse, touch};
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
    /// The last left press on an area that a press may shrink, and where that area showed then.
    kept: Rc<Cell<Option<(Press, Rectangle)>>>,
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

    /// Whether the left press just reported was meant for an area which is no longer under it: it makes a double
    /// click of one on that area, and the area, which now shows at `area`, has since shrunk away from the
    /// pointer. What it uncovered was not there to aim at, so the press is no one's (2026-12-30).
    ///
    /// A third press as quick as the second is no one's either.
    pub(crate) fn fell_through(&self, area: Option<Rectangle>) -> bool {
        let Some(press) = self.pressed.get() else {
            return false;
        };
        let on = |area: &Rectangle| area.contains(press.at);
        let now = area.filter(on);
        let before = self.kept.take().filter(|_| now.is_none());
        let before = before.filter(|(first, was)| press.doubles(*first) && on(was));
        let fell = before.is_some();
        self.kept
            .set(now.or(before.map(|(_, was)| was)).map(|area| (press, area)));
        fell
    }

    /// The pointer's window position. A canvas driven without the root widget (a unit
    /// test of one program) has nothing reported, and falls back to its own cursor.
    pub(crate) fn at(&self, cursor: mouse::Cursor) -> Option<Point> {
        self.at.get().or_else(|| cursor.land().position())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gesture_clock::test::Clock;
    use std::time::Duration;

    const TALL: Rectangle = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 100.0,
    };
    const SHORT: Rectangle = Rectangle {
        height: 50.0,
        ..TALL
    };

    /// A left press at `x`, `y`, `after` the last, while the area shows at `area`: whether it fell through.
    fn press(pointer: &Pointer, clock: &Clock, after: u64, at: [f32; 2], area: Rectangle) -> bool {
        clock.advance(Duration::from_millis(after));
        let event = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        pointer.report(&event, mouse::Cursor::Available(at.into()));
        pointer.fell_through(Some(area))
    }

    #[test]
    fn only_a_quick_repeat_where_the_area_has_gone_from_under_the_pointer_falls_through() {
        let clock = Clock::new();
        // Where the first press was, how long until the second, where that is, and the area by then.
        for (first, after, second, area, fell) in [
            ([10.0, 80.0], 100, [10.0, 80.0], SHORT, true),
            ([10.0, 80.0], 100, [12.0, 82.0], SHORT, true),
            // Too late, or aimed elsewhere.
            ([10.0, 80.0], 400, [10.0, 80.0], SHORT, false),
            ([10.0, 80.0], 100, [30.0, 80.0], SHORT, false),
            // Still on the area, moved or not.
            ([10.0, 40.0], 100, [10.0, 40.0], SHORT, false),
            ([10.0, 80.0], 100, [10.0, 80.0], TALL, false),
            // The first on the area's edge, the second on what stood beside it all along.
            ([10.0, 98.0], 100, [10.0, 101.0], TALL, false),
            ([10.0, 98.0], 100, [10.0, 101.0], SHORT, false),
            // Neither on the area.
            ([10.0, 120.0], 100, [10.0, 120.0], TALL, false),
            ([10.0, 120.0], 100, [10.0, 120.0], SHORT, false),
        ] {
            let pointer = Pointer::default();
            assert!(!press(&pointer, &clock, 1000, first, TALL));
            let case = format!("{first:?} then {second:?} after {after}");
            assert_eq!(press(&pointer, &clock, after, second, area), fell, "{case}");
        }
    }

    #[test]
    fn quick_presses_go_on_falling_through_until_there_is_a_pause() {
        let clock = Clock::new();
        let pointer = Pointer::default();
        let at = [10.0, 80.0];
        assert!(!press(&pointer, &clock, 1000, at, TALL));
        assert!(press(&pointer, &clock, 200, at, SHORT));
        assert!(press(&pointer, &clock, 200, at, SHORT));
        assert!(!press(&pointer, &clock, 400, at, SHORT));
        assert!(!press(&pointer, &clock, 100, at, SHORT), "a real one");
    }
}
