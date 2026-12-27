//! The theme as a machine-wide choice, made in Settings, Display (decided 2026-12-27: Dark or Light, and
//! no following of the desktop's). It is kept in the machine's settings file (`remote/settings.rs`),
//! never in a project. Every view reads its colours from `App::theme`, so a change shows in the next frame.
use crate::app::App;
use crate::control::Theme;
use crate::status::Severity;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ThemeChoice {
    #[default]
    Dark,
    Light,
}

/// The themes in the order the dropdown lists them.
pub(crate) const OFFERED: &[ThemeChoice] = &[ThemeChoice::Dark, ThemeChoice::Light];

/// As the dropdown lists it.
impl std::fmt::Display for ThemeChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl ThemeChoice {
    /// The settings file's word for it, so changing one breaks files already written.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }

    /// The theme a settings file names, if it is one of those offered.
    pub(crate) fn of_name(name: &str) -> Option<Self> {
        OFFERED.iter().copied().find(|theme| theme.name() == name)
    }

    pub(crate) fn colours(self) -> Theme {
        match self {
            Self::Dark => crate::control::LIVE_DARK,
            Self::Light => crate::control::LIVE_LIGHT,
        }
    }
}

/// At start: takes the stored theme, and says so when the file names one that isn't offered. The app is
/// then Dark.
pub(crate) fn start(app: &mut App) {
    app.theme = app.remote.theme().colours();
    crate::zoom::fit(app);
    if let Some(name) = app.remote.theme_not_offered() {
        let text = format!("Theme {name} in the settings file isn't offered; using Dark.");
        app.status.show(text, Severity::Notice);
    }
}

/// Draw everything in `theme` and save the choice for this computer.
pub(crate) fn choose(app: &mut App, theme: ThemeChoice) {
    if let Err(error) = app.remote.set_theme(theme) {
        app.status.show_error(error);
    }
    app.theme = theme.colours();
    crate::zoom::fit(app);
}

#[cfg(test)]
mod tests;
