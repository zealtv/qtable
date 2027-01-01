//! The events a hand's tests send: what iced hands a control inside a scrolled chain.
use iced::keyboard::{self, Event::ModifiersChanged, Key, Modifiers, key::Named};
use iced::widget::canvas;
use iced::{Vector, mouse};
use std::time::Duration;

/// From one event to the next.
pub(crate) const EVENT: Duration = Duration::from_millis(20);

pub(crate) const NONE: Modifiers = Modifiers::NONE;
pub(crate) const SHIFT: Modifiers = Modifiers::SHIFT;
pub(crate) const NOWHERE: mouse::Cursor = mouse::Cursor::Unavailable;

const LEFT: mouse::Button = mouse::Button::Left;
pub(crate) const PRESS: canvas::Event = canvas::Event::Mouse(mouse::Event::ButtonPressed(LEFT));
pub(crate) const LIFT: canvas::Event = canvas::Event::Mouse(mouse::Event::ButtonReleased(LEFT));
pub(crate) const BLUR: canvas::Event = canvas::Event::Window(iced::window::Event::Unfocused);

/// The pointer has come to `cursor`. The event itself says where that is in the window, which a scrolled chain
/// has moved away from the control.
pub(crate) fn moved(cursor: mouse::Cursor) -> canvas::Event {
    let scrolled = Vector::new(37.0, 90.0);
    let position = cursor.land().position().unwrap() + scrolled;
    canvas::Event::Mouse(mouse::Event::CursorMoved { position })
}

pub(crate) fn modifiers(modifiers: Modifiers) -> canvas::Event {
    canvas::Event::Keyboard(ModifiersChanged(modifiers))
}

const PLACE: keyboard::key::Physical =
    keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified);

pub(crate) fn key(key: Named, modifiers: Modifiers, repeat: bool) -> canvas::Event {
    canvas::Event::Keyboard(keyboard::Event::KeyPressed {
        key: Key::Named(key),
        modified_key: Key::Named(key),
        physical_key: PLACE,
        location: keyboard::Location::Standard,
        modifiers,
        text: None,
        repeat,
    })
}

pub(crate) fn key_up(key: Named) -> canvas::Event {
    canvas::Event::Keyboard(keyboard::Event::KeyReleased {
        key: Key::Named(key),
        modified_key: Key::Named(key),
        physical_key: PLACE,
        location: keyboard::Location::Standard,
        modifiers: NONE,
    })
}
