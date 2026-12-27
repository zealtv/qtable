//! The Settings pane: machine-wide settings in tabs,
//! opened by the Settings button that ends the New / Open / Save / Save As run. MIDI (v3.6) and
//! Display (the meter kind) are built; OSC input and theming each add a `Tab` variant, its label
//! and its body.
use crate::control::{Button, Face, ViewTab};
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{Control, ControlId};
use crate::info::Id;
use crate::meter_setting::{self, MeterChoice};
use crate::overlay::Overlay;
use crate::theme_setting::{self, ThemeChoice};
use crate::zoom::{self, Zoom};
use crate::{App, Message};
use iced::widget::{Space, column, container, mouse_area, opaque, row, stack};
use iced::{Alignment, Element, Length, Task};

/// One tab of the pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tab {
    Midi,
    Display,
}

impl Tab {
    pub(crate) const ALL: [Tab; 2] = [Tab::Midi, Tab::Display];

    fn label(self) -> &'static str {
        match self {
            Tab::Midi => "MIDI",
            Tab::Display => "Display",
        }
    }

    /// The stable control name, so each tab keeps its own focus.
    fn name(self) -> &'static str {
        match self {
            Tab::Midi => "settings-tab-midi",
            Tab::Display => "settings-tab-display",
        }
    }

    fn help(self) -> Id {
        match self {
            Tab::Midi => Id::SettingsMidi,
            Tab::Display => Id::SettingsDisplay,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Action {
    /// The Settings button: open the pane, or close it when it is open.
    Toggle,
    ChooseTab(Tab),
    /// The Display tab's Meter dropdown.
    SetMeter(MeterChoice),
    /// The Display tab's Zoom dropdown.
    SetZoom(Zoom),
    /// The Display tab's Theme dropdown.
    SetTheme(ThemeChoice),
}

pub(crate) fn update(app: &mut App, action: Action) -> Task<Message> {
    match action {
        Action::Toggle => {
            if matches!(app.overlay, Some(Overlay::Settings(_))) {
                app.close_overlay();
            } else {
                app.open_overlay(Overlay::Settings(Tab::Midi));
            }
        }
        Action::ChooseTab(tab) => app.open_overlay(Overlay::Settings(tab)),
        Action::SetMeter(choice) => {
            if let Err(error) = app.remote.set_meter(choice) {
                app.status.show_error(error);
            }
            apply_meter(app);
        }
        Action::SetZoom(zoom) => return zoom::choose(app, zoom),
        Action::SetTheme(theme) => theme_setting::choose(app, theme),
    }
    Task::none()
}

/// Make every meter follow the saved choice: the engine gathers what that kind draws. Called at
/// start and on each change. The project is untouched, so it stays clean.
pub(crate) fn apply_meter(app: &App) {
    app.engine.set_meter_kind(app.remote.meter().kind());
}

/// One option of a tab, on a row of its own: its label in the left column, its dropdown in the right. The
/// columns are of one width on every row, so the controls of a tab start at one x and are as wide (decided
/// 2026-12-27, as Live 12's Settings window does).
fn option<'a, T>(
    app: &'a App,
    (label, name, help): (&'static str, &'static str, Id),
    offered: &'static [T],
    chosen: T,
    set: impl Fn(T) -> Action + 'a,
) -> Element<'a, Message>
where
    T: Copy + PartialEq + std::fmt::Display + 'static,
{
    let controls = app.controls();
    let label = controls.readout(label, crate::control::State::default());
    let dropdown = controls.dropdown(
        Control::new(
            ControlId::action(View::Settings, name, ControlOwner::Song),
            help,
            crate::control::Dropdown,
        )
        .role(crate::control::SizeRole::Fill),
        offered,
        Some(chosen),
        move |chosen| Message::Settings(set(chosen)),
    );
    let label = container(label.wrapping(iced::widget::text::Wrapping::None))
        .width(Length::Fill)
        .clip(true);
    crate::style::detail::pair(label, dropdown)
        .align_y(Alignment::Center)
        .into()
}

/// The Display tab: the Zoom, the Theme and the Meter, one to a row.
fn display_tab(app: &App) -> Element<'_, Message> {
    column![
        option(
            app,
            ("Zoom", "settings-zoom", Id::SettingsZoom),
            zoom::OFFERED,
            app.remote.zoom(),
            Action::SetZoom,
        ),
        option(
            app,
            ("Theme", "settings-theme", Id::SettingsTheme),
            theme_setting::OFFERED,
            app.remote.theme(),
            Action::SetTheme,
        ),
        option(
            app,
            ("Meter", "settings-meter", Id::SettingsMeter),
            meter_setting::OFFERED,
            meter_setting::offered(app.remote.meter()),
            |entry| Action::SetMeter(entry.choice),
        ),
    ]
    .spacing(crate::style::detail::CONTROL_GAP)
    .into()
}

/// The Settings button, lit while the pane is open.
pub(crate) fn button(app: &App) -> Element<'_, Message> {
    app.controls().button(
        Control::new(
            ControlId::action(View::ControlBar, "settings", ControlOwner::Song),
            Id::Settings,
            Button {
                face: Face::Text("Settings".into()),
                latched: true,
            },
        )
        .lit(matches!(app.overlay, Some(Overlay::Settings(_)))),
        Message::Settings(Action::Toggle),
    )
}

/// The pane over a click-away layer: tabs across the top, the shown tab's body below.
pub(crate) fn view(app: &App, shown: Tab) -> Element<'_, Message> {
    let controls = app.controls();
    let tabs = controls.view_tabs(Tab::ALL.map(|tab| {
        (
            Control::new(
                ControlId::action(View::Settings, tab.name(), ControlOwner::Song),
                tab.help(),
                ViewTab {
                    label: tab.label().into(),
                },
            )
            .lit(tab == shown),
            Message::Settings(Action::ChooseTab(tab)),
        )
    }));
    let close = controls.button(
        Control::new(
            ControlId::action(View::Settings, "settings-close", ControlOwner::Song),
            Id::SettingsClose,
            Button {
                face: Face::Text("Close".into()),
                latched: false,
            },
        ),
        Message::CloseOverlay,
    );
    let body = match shown {
        Tab::Midi => crate::remote::tab(app),
        Tab::Display => display_tab(app),
    };
    let theme = app.theme;
    // The title strip: "Settings" and Close on one 22 pt strip. Its top corners follow the
    // frame's curve, so the strip never crosses it.
    let strip = container(
        row![
            crate::style::detail::heading("Settings").width(Length::Fill),
            close
        ]
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .height(crate::style::detail::HEADER_HEIGHT)
    .padding([1.0, f32::from(crate::style::detail::PANEL_INSET)])
    .align_y(iced::alignment::Vertical::Center)
    .style(move |_| title_strip_style(&theme));
    // Tabs under the strip, then the shown tab's body, all inside the 8 pt inset.
    let content = column![
        strip,
        container(
            column![tabs, body]
                .spacing(crate::style::detail::CONTROL_GAP)
                .height(Length::Fill)
        )
        .padding(crate::style::detail::PANEL_INSET)
        .height(Length::Fill),
    ];
    // A framed theme draws the frame over the title strip too, which would otherwise hide it there.
    let edge = container(Space::new())
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            border: iced::Border {
                color: theme.mark_frame,
                ..pane_style(&theme).border
            },
            ..Default::default()
        });
    let pane = container(stack![content, edge])
        .width(Length::Fill)
        .max_width(crate::style::detail::SETTINGS_PANE_WIDTH)
        .height(crate::style::detail::SETTINGS_PANE_HEIGHT)
        .style(move |_| pane_style(&theme));
    stack![
        mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
            .on_press(Message::CloseOverlay),
        container(opaque(pane)).center(Length::Fill),
    ]
    .into()
}

/// The pane's frame: a panel on the Detail View's ground, framed and rounded at `CORNER_VIEW`
/// as a view is, in place of the popup menu's look.
fn pane_style(theme: &crate::control::Theme) -> container::Style {
    container::Style {
        background: Some(theme.detail_view_background.into()),
        text_color: Some(theme.control_foreground),
        border: iced::Border {
            color: theme.framed(theme.surface_highlight),
            width: theme.pixels.line(1.0),
            radius: crate::style::detail::CORNER_VIEW.into(),
        },
        ..Default::default()
    }
}

/// The title strip: the title ink on `pane_title_background`, its top corners the frame's curve
/// less the frame's own width.
fn title_strip_style(theme: &crate::control::Theme) -> container::Style {
    container::Style {
        background: Some(theme.pane_title_background.into()),
        text_color: Some(crate::control::theme::ink_on(
            theme,
            theme.pane_title_background,
        )),
        border: iced::Border {
            radius: iced::border::top((crate::style::detail::CORNER_VIEW - 1.0).max(0.0)),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qtable_engine::engine::Engine;
    use qtable_engine::meter::MeterKind;

    fn app() -> App {
        App::new(
            Engine::new(crate::files::new_project()).unwrap(),
            "120".into(),
            None,
        )
    }

    #[test]
    fn the_pane_frame_rounds_at_the_view_radius_on_the_detail_ground_and_its_strip_follows_it() {
        let theme = crate::control::LIVE_DARK;
        let pane = pane_style(&theme);
        assert_eq!(pane.border.radius, 4.0.into());
        assert_eq!(pane.background, Some(theme.detail_view_background.into()));
        // The strip rounds its top corners only, one frame width inside the curve.
        let strip = title_strip_style(&theme).border.radius;
        assert_eq!(strip, iced::border::top(3.0));
    }

    /// Every node in a laid-out tree, with its absolute bounds.
    fn nodes(node: &iced::advanced::layout::Node, at: iced::Point, out: &mut Vec<iced::Rectangle>) {
        let bounds = node.bounds();
        let origin = iced::Point::new(at.x + bounds.x, at.y + bounds.y);
        out.push(iced::Rectangle::new(origin, bounds.size()));
        for child in node.children() {
            nodes(child, origin, out);
        }
    }

    fn laid_out(element: &mut Element<'_, Message>, size: iced::Size) -> Vec<iced::Rectangle> {
        let renderer = crate::grid::test_renderer();
        let mut tree = iced::advanced::widget::Tree::new(&*element);
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &iced::advanced::layout::Limits::new(iced::Size::ZERO, size),
        );
        let mut out = Vec::new();
        nodes(&node, iced::Point::ORIGIN, &mut out);
        out
    }

    #[test]
    fn the_pane_has_a_22_pt_title_strip_and_a_port_row_ends_at_the_8_pt_inset() {
        let mut app = app();
        // A saved port that is not connected still gets its row and its Remote switch.
        let _ = app.remote.set_remote("Keys".into(), true);
        let mut pane = view(&app, Tab::Midi);
        let boxes = laid_out(&mut pane, iced::Size::new(1000.0, 700.0));
        let width = crate::style::detail::SETTINGS_PANE_WIDTH;
        let inset = f32::from(crate::style::detail::PANEL_INSET);
        let strip = boxes
            .iter()
            .find(|b| b.width == width && b.height == crate::style::detail::HEADER_HEIGHT)
            .expect("a 22 pt strip as wide as the pane");
        let pane_box = boxes
            .iter()
            .find(|b| b.width == width && b.height == crate::style::detail::SETTINGS_PANE_HEIGHT)
            .expect("the pane");
        assert_eq!((strip.x, strip.y), (pane_box.x, pane_box.y));
        // The Remote switch: 44 wide, 20 tall, its right edge 8 pt in from the pane's.
        let switch = boxes
            .iter()
            .find(|b| {
                b.width == crate::style::detail::SETTINGS_REMOTE_WIDTH
                    && b.height == crate::style::detail::CONTROL_HEIGHT
            })
            .expect("the Remote switch");
        assert_eq!(switch.x + switch.width, pane_box.x + pane_box.width - inset);
        // Tabs and body start 8 pt in from the pane's left edge, below the strip.
        assert!(
            boxes
                .iter()
                .any(|b| b.x == pane_box.x + inset && b.y >= strip.y + strip.height)
        );
    }

    #[test]
    fn an_off_remote_switch_shows_its_plate_on_the_pane_and_a_disconnected_lit_one_goes_grey() {
        let theme = crate::control::LIVE_DARK;
        let look =
            |lit, connected| crate::remote::switch_looks(&theme, "On", lit, connected).idle_look();
        let ground = pane_style(&theme).background;
        assert_ne!(
            Some(look(false, true).fill.into()),
            ground,
            "the off plate differs from the pane's ground"
        );
        let live = look(true, true);
        let gone = look(true, false);
        assert_eq!(live.accent, theme.chosen_default, "on and live: orange");
        assert_ne!(gone.fill, live.fill, "on, but not live: another fill");
        assert_eq!(gone.fill, theme.control_on_inactive, "grey");
    }

    #[test]
    fn the_settings_button_opens_the_midi_tab_and_a_second_press_closes_it() {
        let mut app = app();
        let _ = crate::update::update(&mut app, Message::Settings(Action::Toggle));
        assert_eq!(app.overlay, Some(Overlay::Settings(Tab::Midi)));
        let _ = crate::update::update(&mut app, Message::Settings(Action::Toggle));
        assert_eq!(app.overlay, None);
    }

    #[test]
    fn choosing_a_tab_keeps_the_pane_open_on_that_tab() {
        let mut app = app();
        let _ = crate::update::update(&mut app, Message::Settings(Action::ChooseTab(Tab::Midi)));
        assert_eq!(app.overlay, Some(Overlay::Settings(Tab::Midi)));
    }

    /// A settings file of its own for one test, removed on drop.
    struct File(std::path::PathBuf);
    impl File {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "qtable-settings-pane-{name}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir.join("config.ron"))
        }
    }
    impl Drop for File {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    fn choose(app: &mut App, choice: MeterChoice) {
        let _ = crate::update::update(app, Message::Settings(Action::SetMeter(choice)));
    }

    #[test]
    fn the_display_tab_follows_midi_and_offers_all_three_kinds() {
        assert_eq!(Tab::ALL, [Tab::Midi, Tab::Display]);
        assert_eq!(Tab::Display.label(), "Display");
        let mut app = app();
        let _ = crate::update::update(&mut app, Message::Settings(Action::ChooseTab(Tab::Display)));
        assert_eq!(app.overlay, Some(Overlay::Settings(Tab::Display)));
        // It draws, with the default selected.
        let _ = view(&app, Tab::Display);
        assert_eq!(
            meter_setting::offered(app.remote.meter()).label,
            "Peak and flow"
        );
        assert_eq!(
            meter_setting::OFFERED
                .iter()
                .map(|entry| entry.label)
                .collect::<Vec<_>>(),
            ["Peak and flow", "Address bands", "Raster and scope"]
        );
    }

    #[test]
    fn the_engine_follows_the_choice_at_start_and_on_change() {
        let mut app = app();
        assert_eq!(app.engine.meter_kind(), MeterKind::PeakFlow);
        choose(&mut app, MeterChoice::AddressBands);
        assert_eq!(app.engine.meter_kind(), MeterKind::AddressBands);
        choose(&mut app, MeterChoice::RasterScope);
        assert_eq!(app.engine.meter_kind(), MeterKind::RasterScope);
        choose(&mut app, MeterChoice::PeakFlow);
        assert_eq!(app.engine.meter_kind(), MeterKind::PeakFlow);
    }

    #[test]
    fn a_new_set_keeps_the_engine_on_the_saved_choice() {
        let mut app = app();
        choose(&mut app, MeterChoice::AddressBands);
        let _ = crate::files::continue_intent(&mut app, crate::files::Intent::New);
        assert_eq!(
            app.engine.meter_kind(),
            MeterKind::AddressBands,
            "the engine's new scheduler gathers what the meters draw"
        );
        assert_eq!(app.remote.meter(), MeterChoice::AddressBands);
    }

    #[test]
    fn the_tick_keeps_address_bands_only_while_they_are_the_choice() {
        let mut app = app();
        let _ = crate::update::update(&mut app, Message::Tick);
        assert!(!app.meter_bands.tracking(), "Peak and flow draws no bands");
        choose(&mut app, MeterChoice::AddressBands);
        let _ = crate::update::update(&mut app, Message::Tick);
        assert!(app.meter_bands.tracking());
        choose(&mut app, MeterChoice::PeakFlow);
        let _ = crate::update::update(&mut app, Message::Tick);
        assert!(
            !app.meter_bands.tracking(),
            "nobody draws them: nothing held"
        );
    }

    #[test]
    fn a_new_session_starts_the_engine_on_the_saved_choice() {
        let file = File::new("restart");
        let mut first = app();
        first.remote.use_settings_file(file.0.clone()).unwrap();
        choose(&mut first, MeterChoice::AddressBands);

        // A restart: a fresh app and engine read the same file, and boot applies it.
        let mut second = app();
        assert_eq!(second.engine.meter_kind(), MeterKind::PeakFlow);
        second.remote.use_settings_file(file.0.clone()).unwrap();
        apply_meter(&second);
        assert_eq!(second.remote.meter(), MeterChoice::AddressBands);
        assert_eq!(second.engine.meter_kind(), MeterKind::AddressBands);
    }

    #[test]
    fn choosing_a_meter_leaves_the_project_clean_and_unchanged() {
        let file = File::new("clean");
        let mut app = app();
        app.remote.use_settings_file(file.0.clone()).unwrap();
        assert!(!app.is_dirty());
        let (revision, content, project) = (
            app.project_revision(),
            app.engine.content_id(),
            app.project().clone(),
        );
        choose(&mut app, MeterChoice::RasterScope);
        assert!(!app.is_dirty(), "the title shows no unsaved mark");
        assert_eq!(app.project_revision(), revision);
        assert_eq!(app.engine.content_id(), content);
        assert_eq!(app.project(), &project);
        // Nothing of it is in the project the file stores.
        let saved_to = file.0.with_file_name("project.qtable");
        qtable_engine::file::save(&saved_to, app.project()).unwrap();
        let saved = std::fs::read_to_string(&saved_to).unwrap();
        assert!(!saved.contains("RasterScope"), "{saved}");
        assert!(!saved.to_lowercase().contains("meter"), "{saved}");
    }

    #[test]
    fn a_choice_that_cannot_be_saved_still_holds_for_the_session_and_says_so() {
        let mut app = app();
        // No settings file was loaded, as when the file is unreadable.
        choose(&mut app, MeterChoice::AddressBands);
        assert_eq!(app.engine.meter_kind(), MeterKind::AddressBands);
        assert_eq!(app.status.errors_reported(), 1, "the status bar reports it");
        assert!(!app.is_dirty());
    }

    #[test]
    fn the_settings_button_adds_no_mappable_control_to_the_bar() {
        let app = app();
        let mut bar = crate::transport::view(&app);
        let declared =
            crate::control_focus::test_registry::declared(&mut bar, iced::Size::new(1600.0, 40.0));
        // The Settings button drives no model control, so the bar still declares its five.
        assert_eq!(declared.len(), 5, "{declared:?}");
    }
}
