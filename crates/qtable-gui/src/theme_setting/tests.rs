use super::*;
use crate::control::pixels::Pixels;
use crate::control::{LIVE_DARK, LIVE_LIGHT, Theme};
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::typing_tests::Window;
use crate::drafts::ControlId;
use crate::number_box_tests::load;
use crate::overlay::Overlay;
use crate::settings_pane::Tab;

const EMPTY: &str = "tests/fixtures/hit-arguments.ron";

/// A settings file of the test's own, removed on drop.
struct File(std::path::PathBuf);

impl File {
    fn new(name: &str) -> Self {
        let id = (std::process::id(), std::thread::current().id());
        let folder = std::env::temp_dir().join(format!("qtable-theme-{name}-{}-{:?}", id.0, id.1));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder.join("config.ron"))
    }

    /// The app as it starts with this file.
    fn started(&self) -> App {
        let mut app = load(EMPTY);
        app.remote.use_settings_file(self.0.clone()).unwrap();
        start(&mut app);
        app
    }

    fn text(&self) -> String {
        std::fs::read_to_string(&self.0).unwrap()
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

/// `theme` as the app draws it at 100 %, on the screen it starts on.
fn shown(theme: Theme) -> Theme {
    let pixels = Pixels::of(crate::zoom::SCREEN_SCALE, 1.0);
    Theme { pixels, ..theme }
}

#[test]
fn a_theme_chosen_in_the_pane_shows_at_once_and_survives_a_restart() {
    let file = File::new("chosen");
    let mut app = file.started();
    assert_eq!(app.theme, shown(LIVE_DARK), "no file yet");
    app.open_overlay(Overlay::Settings(Tab::Display));
    let mut window = Window::new(app);
    let dropdown = ControlId::action(View::Settings, "settings-theme", ControlOwner::Song);
    for (choice, colours) in [
        (ThemeChoice::Light, LIVE_LIGHT),
        (ThemeChoice::Dark, LIVE_DARK),
        (ThemeChoice::Light, LIVE_LIGHT),
    ] {
        window.rest();
        let face = window.bounds(dropdown);
        window.click(face.center());
        assert!(window.covered(), "the list is open");
        let row = crate::style::detail::TEXT_SIZE as f32 * 1.3 + 4.0;
        let at = OFFERED.iter().position(|offered| *offered == choice);
        let below = face.y + face.height + row * (at.unwrap() as f32 + 0.5);
        window.click(iced::Point::new(face.center_x(), below));
        assert_eq!(window.app.theme, shown(colours), "{choice}");
        assert!(window.app.overlay.is_some(), "the pane stays open");
    }
    assert!(!window.app.is_dirty(), "it is no part of the set");
    let app = file.started();
    assert_eq!(
        (app.theme, app.remote.theme()),
        (shown(LIVE_LIGHT), ThemeChoice::Light)
    );
    assert_eq!(app.status.message(), None);
}

#[test]
fn a_theme_not_offered_opens_dark_says_so_and_stays_in_the_file() {
    let file = File::new("unknown");
    std::fs::write(&file.0, "(version: 4, display: (theme: \"Solar\"))").unwrap();
    let mut app = file.started();
    assert_eq!(
        (app.theme, app.remote.theme()),
        (shown(LIVE_DARK), ThemeChoice::Dark)
    );
    let said = "Theme Solar in the settings file isn't offered; using Dark.";
    assert_eq!(app.status.message(), Some(said));
    // Saving another setting leaves the name for whoever wrote it.
    app.remote.set_show_other_envelopes(false).unwrap();
    assert!(file.text().contains("\"Solar\""), "{}", file.text());
    // Dark chosen from the list replaces it.
    choose(&mut app, ThemeChoice::Dark);
    assert!(!file.text().contains("theme"), "{}", file.text());
}
