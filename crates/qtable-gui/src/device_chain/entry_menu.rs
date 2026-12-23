//! The right-click menu of an entry of a device, a Surface's event or parameter or a row of Triggers:
//! Rename and Delete, from anywhere on it that has no menu of its own, with the device open or closed
//! (decided 2026-12-23).
use crate::app::App;
use crate::context_menu::{self, MenuTarget, OpenMenu};
use crate::info::Id;
use crate::messages::Message;
use iced::{Element, widget::mouse_area};

/// `entry`, whose right click sends `open` wherever nothing in it has a menu of its own. While Map Mode
/// picks, an entry opens no menu.
pub(super) fn on<'a>(
    app: &App,
    entry: Element<'a, Message>,
    open: Message,
) -> Element<'a, Message> {
    // The area stays in Map Mode too, so what is under it keeps its state.
    let area = mouse_area(entry);
    if app.map_mode.on {
        return area.into();
    }
    area.on_right_press(open).into()
}

pub(super) fn open(app: &mut App, target: MenuTarget) {
    let at = app.cursor;
    app.open_overlay(crate::overlay::Overlay::Context(OpenMenu { at, target }));
}

/// The two rows, each with its message and what the Info View says of it.
pub(super) fn rows(rename: (Message, Id), delete: (Message, Id)) -> Vec<context_menu::Entry> {
    let row = |label, (message, info)| context_menu::command(label, "", message, info, true);
    vec![row("Rename", rename), row("Delete", delete)]
}
