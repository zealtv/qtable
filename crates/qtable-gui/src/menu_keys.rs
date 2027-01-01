//! The keyboard while anything is open over the window. **What is open holds it**: no plain key reaches the
//! window behind, whether or not the open thing has a use for it. For a pop-up menu or chooser list this is
//! after Live (2026-11-15, tour step 14 and L1): a pop-up takes the keyboard. Up and Down move through the rows, Enter
//! chooses, Escape closes, and every other plain key is swallowed so nothing behind the menu
//! reacts, Space included (it never starts the transport).
//!
//! It serves the three popovers that list pressable rows: a context menu, the Sections menu
//! and a clip-editor chooser. Each supplies `Rows` (the message of every row the keyboard can
//! reach, top to bottom) and draws `App::menu_highlight` through `menu::Item::highlighted`.
//! Choosing sends the very message a click on that row sends, so a click and the Enter key
//! cannot drift apart. The route list has its own keys (`output_band/dropdown.rs`) because it
//! is a checklist that stays open, and so has the Settings pane (`settings_pane::keyboard`), a pane and not
//! a menu: Tab goes round its controls, and Space plays, as it does after Cmd-, (decided 2026-11-15).
use crate::app::App;
use crate::control::menu::step;
use crate::messages::Message;
use crate::overlay::Overlay;
use iced::Task;
use iced::keyboard::{Key, Modifiers, key::Named};

/// The rows the keyboard can reach in the open menu.
pub(crate) struct Rows {
    /// Each enabled row's message, in display order. Disabled rows and separators are left out.
    pub presses: Vec<Message>,
    /// The row that is current when the menu opens (a chooser's chosen entry): the first Up or
    /// Down steps from it.
    pub current: Option<usize>,
}

/// Whether something open over the window holds the keyboard: a menu, a list, a popup or a pane.
pub(crate) fn is_open(app: &App) -> bool {
    app.overlay.is_some()
}

fn rows(app: &App) -> Option<Rows> {
    match &app.overlay {
        Some(Overlay::Context(open)) => Some(crate::context_menu::rows(app, open)),
        Some(Overlay::SectionsMenu) => Some(crate::sections_menu::rows()),
        // No row to reach, but it still holds the keyboard until Escape: a popup of readings, or a
        // colour's picker, whose parts have taken the keys they use.
        Some(
            Overlay::MeterPopup(_)
            | Overlay::Picker(_)
            | Overlay::LanePicker(_)
            | Overlay::HitPicker(_),
        ) => Some(Rows {
            presses: Vec::new(),
            current: None,
        }),
        Some(Overlay::MonitorMessage(_)) => Some(Rows {
            presses: vec![Message::Device(crate::device_chain::Action::Monitor(
                crate::device_chain::monitor_face::Action::CopyInspection,
            ))],
            current: None,
        }),
        Some(Overlay::Chooser(open)) => {
            Some(crate::inspector::lane_view::chooser::key_rows(app, *open))
        }
        // These have keys of their own.
        Some(Overlay::Dropdown(_) | Overlay::Settings(_)) | None => None,
    }
}

/// One key press while a menu may be open. `Some` means the menu took it. Cmd, Ctrl and Alt
/// chords fall through to the shortcuts; a key a text field already took is left to the field,
/// except Escape, which always closes the menu.
pub(crate) fn keyboard(
    app: &mut App,
    key: &Key,
    modifiers: Modifiers,
    repeat: bool,
    ignored: bool,
) -> Option<Task<Message>> {
    if !is_open(app) || modifiers.control() || modifiers.alt() || modifiers.logo() {
        return None;
    }
    if matches!(key.as_ref(), Key::Named(Named::Escape)) {
        app.close_overlay();
        return Some(Task::none());
    }
    if matches!(key.as_ref(), Key::Named(Named::Tab))
        && let Some(figure) =
            crate::device_chain::surface_face::colour::next_figure(app, modifiers.shift())
    {
        return Some(figure);
    }
    if !ignored {
        return None;
    }
    if let Some(Overlay::Settings(shown)) = app.overlay {
        if crate::shortcuts::transport_key(app, key, modifiers, repeat, ignored) {
            return Some(crate::shortcuts::toggle_transport(app));
        }
        return Some(crate::settings_pane::keyboard(app, shown, key, modifiers));
    }
    let Some(rows) = rows(app) else {
        let routed = crate::output_band::keyboard(app, key, modifiers, ignored);
        return Some(routed.unwrap_or_else(Task::none));
    };
    match key.as_ref() {
        Key::Named(named @ (Named::ArrowUp | Named::ArrowDown)) => {
            let from = app.menu_highlight.or(rows.current);
            app.menu_highlight = step(rows.presses.len(), from, named == Named::ArrowDown);
            return Some(crate::context_menu::reveal(app));
        }
        Key::Named(Named::Enter) => {
            if let Some(message) = app
                .menu_highlight
                .and_then(|index| rows.presses.get(index).cloned())
            {
                return Some(crate::update::update(app, message));
            }
        }
        // Space, letters, Tab and the rest: the menu holds the keyboard, so none reaches the
        // grid, the transport or a shortcut behind it.
        _ => {}
    }
    Some(Task::none())
}

/// The highlight to draw on the `index`th pressable row: the keyboard's row once it has moved,
/// otherwise `fallback` (a chooser's current entry).
pub(crate) fn highlighted(app: &App, index: usize, fallback: bool) -> bool {
    match app.menu_highlight {
        Some(highlight) => highlight == index,
        None => fallback,
    }
}

#[cfg(test)]
mod tests;
