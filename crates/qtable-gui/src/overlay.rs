//! The one overlay slot: the app
//! holds at most one popover. Opening one replaces the other, and after every update the open
//! one is checked against the model and closed when its target has gone.
use crate::app::App;
use crate::context_menu::{MenuTarget, OpenMenu};
use crate::control::double_click::Press;
use crate::control::menu::{self, Anchor};
use crate::messages::Message;
use iced::widget::{container, stack};
use iced::{Element, Size};
use qtable_engine::model::TrackId;

pub(crate) mod round;

/// Width of a dropdown list, frame included.
const DROPDOWN_W: f32 = 192.0;

/// The popover that is open. GUI session state, not part of the project.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Overlay {
    Context(OpenMenu),
    /// The output band's menu: `Some(None)` from the empty area, `Some(Some(id))` from a column.
    SectionsMenu,
    /// The Settings pane, on the tab it shows.
    Settings(crate::settings_pane::Tab),
    Dropdown(OpenDropdown),
    /// The clip editor's Device or Control chooser list.
    Chooser(crate::inspector::lane_view::chooser::OpenChooser),
    /// A strip's meter popup, from a right-click on the meter.
    MeterPopup(crate::meter_popup::Open),
    /// The picker of a colour's swatch.
    Picker(crate::device_chain::surface_face::colour::Open),
    /// The picker of a colour's lane, from the bar that stands beside a low one.
    LanePicker(crate::inspector::lane_view::picker::Open),
    /// The picker of a hit's colour.
    HitPicker(crate::inspector::hit_colour::Open),
    /// A frozen copy of one Monitor message.
    MonitorMessage(crate::device_chain::monitor_face::inspection::Open),
}

impl Overlay {
    /// A list to choose from, which a press on a row or beside it closes.
    fn is_menu(&self) -> bool {
        match self {
            Self::Context(_) | Self::SectionsMenu | Self::Dropdown(_) | Self::Chooser(_) => true,
            Self::Settings(_)
            | Self::MeterPopup(_)
            | Self::Picker(_)
            | Self::LanePicker(_)
            | Self::HitPicker(_)
            | Self::MonitorMessage(_) => false,
        }
    }
}

/// A multi-select list: where it opens and whose choices it edits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct OpenDropdown {
    /// The click, or the face once anchored from the keyboard.
    pub at: Anchor,
    pub owner: DropdownOwner,
    pub highlight: Option<usize>,
    pub anchor_pending: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum DropdownOwner {
    /// The outputs a track or group sends to; inputs will join as a variant.
    Route(TrackId),
}

impl App {
    /// Open `overlay`, closing whichever popover was open.
    pub(crate) fn open_overlay(&mut self, overlay: Overlay) {
        self.menu_highlight = None;
        if matches!(overlay, Overlay::Context(_)) {
            // The menu has the keyboard now, and what was clicked before it no longer does.
            self.control_focus.clear();
        }
        if let Overlay::Settings(tab) = &overlay {
            // The pane has controls of its own: its shown tab is the selected one now, not what was
            // clicked behind it, and Tab goes on from there.
            self.control_focus.claim(tab.id());
        }
        self.overlay = Some(overlay);
    }

    pub(crate) fn close_overlay(&mut self) {
        self.menu_highlight = None;
        let closed = self.overlay.take();
        if let Some(Overlay::Picker(open)) = &closed {
            crate::device_chain::surface_face::colour::closed(self, open);
        }
        if let Some(Overlay::LanePicker(open)) = &closed {
            crate::inspector::lane_view::picker::closed(self, open);
        }
        if let Some(Overlay::HitPicker(open)) = &closed {
            crate::inspector::hit_colour::closed(self, open);
        }
        // Asked of the pointer and not of who closes it: a menu row that deletes what its menu stands on
        // has the menu closed by `validate_overlay`.
        if closed.is_some_and(|overlay| overlay.is_menu())
            && let Some(press) = self.header_gestures.pointer.acting()
        {
            // A row acts as the button comes up, and a press soon after that is still the second.
            self.menu_pressed_shut = Some(Press::now(press.at));
        }
    }

    /// Whether the press acting now makes a double click with one that closed a menu or a dropdown's list: then it
    /// was meant for the list and not for what stood under it. A press anywhere else is a hit of its own,
    /// however soon it comes, and so is one after a key closed the menu or after a pane or popup that is no list.
    pub(crate) fn press_doubles_one_on_a_menu(&self) -> bool {
        let pressed = self.header_gestures.pointer.acting();
        let shut = [
            self.menu_pressed_shut,
            crate::control::picker::pressed_shut(),
        ];
        pressed.is_some_and(|press| shut.into_iter().flatten().any(|first| press.doubles(first)))
    }

    /// Lets the press that closed a menu be long ago.
    #[cfg(test)]
    pub(crate) fn forget_closed_menu(&mut self) {
        self.menu_pressed_shut = None;
        crate::control::picker::forget_press();
    }

    #[cfg(test)]
    pub(crate) fn menu_target(&self) -> Option<MenuTarget> {
        self.context_menu().map(|menu| menu.target)
    }

    #[cfg(test)]
    pub(crate) fn context_menu(&self) -> Option<OpenMenu> {
        match &self.overlay {
            Some(Overlay::Context(menu)) => Some(menu.clone()),
            _ => None,
        }
    }

    /// Close the open overlay when what it points at no longer exists.
    pub(crate) fn validate_overlay(&mut self) {
        if self
            .overlay
            .as_ref()
            .is_some_and(|overlay| !still_valid(self, overlay))
        {
            self.close_overlay();
        }
    }
}

fn still_valid(app: &App, overlay: &Overlay) -> bool {
    let project = app.project();
    match overlay {
        Overlay::Context(menu) => match &menu.target {
            MenuTarget::Lane(target) => crate::inspector::event_editor::lanes::valid(app, *target),
            MenuTarget::Content(target) => {
                crate::inspector::event_editor::menu::valid_content(app, target)
            }
            MenuTarget::Slot => app.selection.clip.is_some_and(|sel| {
                project
                    .track(sel.track)
                    .is_some_and(|track| sel.slot < track.slots.len())
            }),
            MenuTarget::GroupSlot => app.selection.group_slots(project).is_some(),
            MenuTarget::Argument { subject, revision } => {
                *revision == app.engine.project_revision()
                    && crate::parameter_gesture::subject_field(app, subject).is_some()
            }
            MenuTarget::Chip { key, revision, .. } => {
                *revision == app.engine.project_revision()
                    && crate::device_chain::surface_face::colour::has_chips(app, key)
            }
            MenuTarget::SurfaceEntry(id, key) => {
                !crate::device_chain::surface_face::entry_menu::rows(app, *id, key).is_empty()
            }
            MenuTarget::TriggerRow(id, key) => {
                !crate::device_chain::triggers_face::menu_rows(app, *id, key).is_empty()
            }
            MenuTarget::RemapRow(id, argument) => {
                !crate::device_chain::remap_face::menu_rows(app, *id, *argument).is_empty()
            }
            MenuTarget::LfoRow(id, row) => {
                !crate::device_chain::lfo_face::menu_rows(app, *id, *row).is_empty()
            }
            MenuTarget::Device(id) => project.device(*id).is_some(),
            MenuTarget::UseDefinition(id) => {
                project.device(*id).is_some_and(|(_, d)| d.is_surface())
            }
            MenuTarget::Script(clip, _) => crate::script_tab::menu::valid(app, *clip),
            MenuTarget::Header(owner) => project.track_capabilities(*owner).is_some(),
            MenuTarget::Scene(id) => project.scenes.iter().any(|s| s.id == *id),
            MenuTarget::Receiver(node) => app.receivers.offers_for(node).is_some(),
            MenuTarget::ReceiverApp(id) => app.receivers.app(id).is_some(),
            MenuTarget::Preset(item) => app.presets.holds(item),
            MenuTarget::Ground | MenuTarget::Reference(_) => true,
        },
        Overlay::SectionsMenu | Overlay::Settings(_) | Overlay::MonitorMessage(_) => true,
        Overlay::Dropdown(dropdown) => dropdown.owner.still_valid(app),
        Overlay::Chooser(chooser) => chooser.still_valid(app),
        Overlay::MeterPopup(popup) => crate::meter_popup::still_valid(app, popup),
        Overlay::Picker(open) => crate::device_chain::surface_face::colour::still_valid(app, open),
        Overlay::LanePicker(open) => crate::inspector::lane_view::picker::still_valid(app, open),
        Overlay::HitPicker(open) => crate::inspector::hit_colour::still_valid(app, open),
    }
}

/// The window with the open overlay stacked over it.
///
/// The window is always the first child of one `stack!`, open overlay or not. iced diffs the
/// widget tree frame to frame by widget kind, and a window that moved from being the root to
/// being a stack's child would lose all its state (a scrolled list's offset, say) on the frame a
/// menu opens.
pub(crate) fn view<'a>(app: &'a App, window: Element<'a, Message>) -> Element<'a, Message> {
    let layer: Option<Element<'a, Message>> = match &app.overlay {
        Some(Overlay::Context(menu)) => Some(crate::context_menu::view(app, menu.clone())),
        Some(Overlay::Settings(tab)) => Some(crate::settings_pane::view(app, *tab)),
        Some(Overlay::SectionsMenu) => Some(crate::sections_menu::view(app)),
        Some(Overlay::Chooser(open)) if !open.pending => {
            Some(crate::inspector::lane_view::chooser::view(app, *open))
        }
        Some(Overlay::MeterPopup(open)) => Some(crate::meter_popup::view(app, open.clone())),
        Some(Overlay::Picker(open)) => crate::device_chain::surface_face::colour::popup(app, open),
        Some(Overlay::LanePicker(open)) => crate::inspector::lane_view::picker::popup(app, open),
        Some(Overlay::HitPicker(open)) => crate::inspector::hit_colour::popup(app, open),
        Some(Overlay::MonitorMessage(open)) => Some(
            crate::device_chain::monitor_face::inspection::view(app, open.clone()),
        ),
        Some(Overlay::Dropdown(dropdown)) if !dropdown.anchor_pending => {
            Some(dropdown_layer(app, *dropdown))
        }
        Some(Overlay::Dropdown(_) | Overlay::Chooser(_)) | None => None,
    };
    match layer {
        Some(layer) => stack![window, container(layer).id(round::LAYER)].into(),
        None => stack![window].into(),
    }
}

/// The open list over a click-away layer, on the side of its anchor with room.
fn dropdown_layer<'a>(app: &'a App, dropdown: OpenDropdown) -> Element<'a, Message> {
    menu::layer(dropdown.at, Message::CloseOverlay, move || {
        let (list, height) = dropdown.owner.list(app, dropdown.highlight);
        let size = Size::new(DROPDOWN_W, menu::panel_height(app.theme.pixels, height));
        (menu::panel(list, size.width, &app.theme).into(), size)
    })
}

#[cfg(test)]
mod tests;
