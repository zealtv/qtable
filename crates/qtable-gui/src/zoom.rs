//! The interface's zoom: one factor over everything qtable draws, chosen in Settings, Display
//! (decided 2026-12-27: 75, 100, 125 and 150 %).
//!
//! The whole app lays itself out in its own points, and iced draws one of them as `factor` points of
//! the screen. The window keeps its size on the screen when the zoom changes, so what changes is its
//! size in qtable's points, and iced sends no `Resized` for that: `choose` tells the app itself. The
//! choice is kept in the machine's settings file (`remote/settings.rs`), never in a project.
use crate::app::App;
use crate::control::pixels::Pixels;
use crate::messages::Message;
use crate::status::Severity;
use iced::{Size, Task};

/// The window's least size, in qtable's points.
const MIN_WINDOW: Size = Size::new(
    crate::dividers::MIN_WINDOW_WIDTH,
    crate::dividers::MIN_WINDOW_HEIGHT,
);

/// Pixels to a point of the screen, until the window says: a Retina screen's.
pub(crate) const SCREEN_SCALE: f32 = 2.0;

/// One of the sizes offered, as a whole percent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Zoom(u32);

impl Default for Zoom {
    fn default() -> Self {
        Self(100)
    }
}

/// As the dropdown lists it.
impl std::fmt::Display for Zoom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} %", self.0)
    }
}

/// The sizes in the order the dropdown lists them.
pub(crate) const OFFERED: &[Zoom] = &[Zoom(75), Zoom(100), Zoom(125), Zoom(150)];

impl Zoom {
    /// The size a settings file names, if it is one of those offered.
    pub(crate) fn of_percent(percent: u32) -> Option<Self> {
        OFFERED.iter().copied().find(|zoom| zoom.0 == percent)
    }

    pub(crate) fn percent(self) -> u32 {
        self.0
    }

    /// Points of the screen to one of qtable's.
    pub(crate) fn factor(self) -> f32 {
        self.0 as f32 / 100.0
    }

    /// The least size of the window in points of the screen, which is how iced takes it at opening.
    pub(crate) fn least_on_screen(self) -> Size {
        MIN_WINDOW * self.factor()
    }

    /// The size to ask iced to open the window at, in qtable's points, so that it takes `on_screen`
    /// points of the screen whatever the zoom, or the least size where that is larger.
    pub(crate) fn opening(self, on_screen: Size) -> Size {
        let size = on_screen * (1.0 / self.factor());
        Size::new(
            size.width.max(MIN_WINDOW.width),
            size.height.max(MIN_WINDOW.height),
        )
    }
}

/// Lines come out whole at the zoom chosen, on the screen the window is on (`control::pixels`).
pub(crate) fn fit(app: &mut App) {
    app.theme.pixels = Pixels::of(app.screen_scale, app.remote.zoom().factor());
}

/// The window is on a screen of `scale` pixels to its own point.
pub(crate) fn on_screen(app: &mut App, scale: f32) {
    app.screen_scale = scale;
    fit(app);
}

/// At start: says so when the file holds a size that isn't offered. The window then opens at 100 %.
pub(crate) fn start(app: &mut App) {
    if let Some(percent) = app.remote.zoom_not_offered() {
        let text = format!("Zoom {percent} % in the settings file isn't offered; using 100 %.");
        app.status.show(text, Severity::Notice);
    }
    fit(app);
}

/// Draw everything at `zoom` and save the choice for this computer.
pub(crate) fn choose(app: &mut App, zoom: Zoom) -> Task<Message> {
    // The pointer and the window stay where they are on the screen.
    let before = app.remote.zoom().factor();
    if let Err(error) = app.remote.set_zoom(zoom) {
        app.status.show_error(error);
    }
    fit(app);
    let scale = before / zoom.factor();
    app.cursor = iced::Point::new(app.cursor.x * scale, app.cursor.y * scale);
    app.dividers.resize_window(app.dividers.window() * scale);
    // iced multiplies this one by the zoom, and has the new one by the time it runs the task.
    iced::window::latest().and_then(|id| iced::window::set_min_size(id, Some(MIN_WINDOW)))
}

/// The window is open: take the size it got, and ask how large its screen is and how fine.
pub(crate) fn opened(app: &mut App, size: Size) -> Task<Message> {
    app.dividers.resize_window(size);
    let measured = iced::window::latest()
        .and_then(iced::window::monitor_size)
        .and_then(|screen| Task::done(Message::ScreenMeasured(screen)));
    let scale = iced::window::latest()
        .and_then(iced::window::scale_factor)
        .map(Message::ScreenScale);
    Task::batch([scale, measured])
}

/// Says once, at start, when the screen can't hold the window's least size at this zoom. The zoom
/// stays as it was chosen. iced gives the screen in qtable's points.
pub(crate) fn screen_measured(app: &mut App, screen: Size) {
    if screen.width >= MIN_WINDOW.width && screen.height >= MIN_WINDOW.height {
        return;
    }
    let zoom = app.remote.zoom();
    let Size { width, height } = zoom.least_on_screen();
    let text = format!(
        "Zoom {zoom} needs {width:.0} x {height:.0} pt; this screen has less. Command-comma opens Settings."
    );
    app.status.show(text, Severity::Notice);
}

#[cfg(test)]
mod tests;
