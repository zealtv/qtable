//! What the left column keeps between launches: whether it is open, which view it shows and each
//! view's width (decided 2026-12-23). It is the app's own state, neither the set's nor a setting,
//! so it has its own file, `layout.ron` beside the settings. Losing it costs nothing: a missing or
//! damaged file means the defaults, and nothing is said about it or about a failed write.
use super::ColumnView;
use crate::app::App;
use crate::messages::Message;
use crate::style::detail::DEFAULT_BROWSER_WIDTH;
use iced::Task;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{fs, io};

/// Fields a file lacks take their defaults, and ones this build doesn't know are passed over, so
/// builds of different ages can share the file.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Column {
    open: bool,
    view: ColumnView,
    browser_width: f32,
    monitor_width: f32,
    modulation_width: f32,
}

impl Default for Column {
    fn default() -> Self {
        Self {
            open: false,
            view: ColumnView::default(),
            browser_width: DEFAULT_BROWSER_WIDTH,
            monitor_width: DEFAULT_BROWSER_WIDTH,
            modulation_width: DEFAULT_BROWSER_WIDTH,
        }
    }
}

impl Column {
    fn of(app: &App) -> Self {
        let [browser_width, monitor_width, modulation_width] = app.dividers.column_widths();
        Self {
            open: app.chrome.browser_open,
            view: app.sidebar.view,
            browser_width,
            monitor_width,
            modulation_width,
        }
    }

    fn apply(self, app: &mut App) {
        app.chrome.browser_open = self.open;
        app.sidebar.view = self.view;
        app.dividers.set_column_widths(self.widths());
    }

    fn widths(self) -> [f32; ColumnView::COUNT] {
        [
            self.browser_width,
            self.monitor_width,
            self.modulation_width,
        ]
    }

    fn read(path: &Path) -> Self {
        let text = fs::read_to_string(path).unwrap_or_default();
        let column: Self = ron::from_str(&text).unwrap_or_default();
        // A width too small or too large is held to the window's limits where it is used.
        if column.widths().iter().all(|width| width.is_finite()) {
            column
        } else {
            Self::default()
        }
    }

    /// Written whole and then moved into place, so a crash can't leave half a file.
    fn write(self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let text = ron::ser::to_string_pretty(&self, ron::ser::PrettyConfig::default())
            .map_err(io::Error::other)?;
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        let written = fs::write(&temporary, text).and_then(|()| fs::rename(&temporary, path));
        if written.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        written
    }
}

/// Where the column's state is kept, and what was last read from or written there.
#[derive(Default)]
pub(crate) struct Remembered {
    /// `None` until the app boots, so a test's `App::new` reads and writes nothing.
    path: Option<PathBuf>,
    last: Column,
}

/// `QTABLE_LAYOUT_PATH`, which gives a capture a file of its own, or else beside the settings.
pub(crate) fn location() -> Option<PathBuf> {
    std::env::var_os("QTABLE_LAYOUT_PATH")
        .map(PathBuf::from)
        .or_else(|| Some(crate::remote::settings_file()?.with_file_name("layout.ron")))
}

/// At boot: put the column back as it was, and keep it at `path` from now on.
pub(crate) fn start(app: &mut App, path: Option<PathBuf>) -> Task<Message> {
    let Some(path) = path else {
        return Task::none();
    };
    let column = Column::read(&path);
    column.apply(app);
    app.sidebar.remembered = Remembered {
        path: Some(path),
        last: column,
    };
    // The Browser lists its presets whenever it comes to show.
    if super::shows(app, ColumnView::Browser) {
        crate::browser::presets::rescan(app)
    } else {
        Task::none()
    }
}

/// After every message: keep a change once any divider drag ends.
pub(crate) fn follow(app: &mut App) {
    let column = Column::of(app);
    if column == app.sidebar.remembered.last || app.dividers.dragging() {
        return;
    }
    let remembered = &mut app.sidebar.remembered;
    remembered.last = column;
    if let Some(path) = &remembered.path {
        // A failed write is tried again at the next change.
        let _ = column.write(path);
    }
}

#[cfg(test)]
mod tests;
