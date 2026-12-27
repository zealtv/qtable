//! The window's left column: a shell that shows one of several views, chosen by the tabs in its
//! header. The shell owns what every view shares (the frame, the width, the focus outline and
//! the header); a view brings only its content and, where it has any, its header tools.
//!
//! Which view shows belongs to the GUI session, as the column's switch does (`chrome`): it
//! outlives a project load, and `remembered` keeps it between launches. In Map Mode the mapping list stands in the
//! column's place (`map_mode::list_view`), and the view shown before comes back after it.
use crate::app::App;
use crate::control::{Button, Face, Glyph, SizeRole, ViewTab};
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{Control, ControlId};
use crate::focus::Focus;
use crate::info::Id;
use crate::messages::Message;
use crate::style::detail;
use iced::widget::{Space, column, container, row};
use iced::{Element, Length, Task};

pub(crate) mod monitor;
pub(crate) mod remembered;
#[cfg(test)]
mod tests;

/// A view the column can show.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum ColumnView {
    #[default]
    Browser,
    /// What the selection sends.
    Monitor,
}

impl ColumnView {
    pub(crate) const COUNT: usize = 2;

    fn label(self) -> &'static str {
        match self {
            Self::Browser => "Browser",
            Self::Monitor => "Monitor",
        }
    }

    fn help(self) -> Id {
        match self {
            Self::Browser => Id::BrowserTab,
            Self::Monitor => Id::MonitorTab,
        }
    }
}

/// The views the header offers, as tabs.
const TABS: [ColumnView; ColumnView::COUNT] = [ColumnView::Browser, ColumnView::Monitor];

#[derive(Default)]
pub(crate) struct State {
    pub(crate) view: ColumnView,
    pub(crate) monitor: monitor::State,
    pub(crate) remembered: remembered::Remembered,
}

#[derive(Debug, Clone)]
pub(crate) enum Action {
    /// A press on a view's tab.
    Show(ColumnView),
    Monitor(monitor::Action),
}

fn msg(action: Action) -> Message {
    Message::Sidebar(action)
}

pub(crate) fn update(app: &mut App, action: Action) -> Task<Message> {
    match action {
        Action::Monitor(action) => return monitor::update(app, action),
        Action::Show(view) => {
            app.close_overlay();
            show(app, view);
            app.focus = Focus::Browser;
            crate::browser::cancel(app);
            app.info.update(crate::info::Hover::Clear);
        }
    }
    Task::none()
}

/// Open the column on `view`: what anything that puts something in a view for the user to see
/// calls first.
pub(crate) fn show(app: &mut App, view: ColumnView) {
    app.sidebar.view = view;
    app.chrome.browser_open = true;
}

/// Whether the column is open on `view`. In Map Mode the mapping list may stand over it.
pub(crate) fn open_on(app: &App, view: ColumnView) -> bool {
    app.chrome.browser_open && app.sidebar.view == view
}

/// Whether `view` is on screen.
pub(crate) fn shows(app: &App, view: ColumnView) -> bool {
    open_on(app, view) && !app.map_mode.on
}

/// The column with the view it is open on.
pub(crate) fn view(app: &App) -> Element<'_, Message> {
    let theme = app.theme;
    let shown = app.sidebar.view;
    let content = match shown {
        ColumnView::Browser => crate::browser::content(app),
        ColumnView::Monitor => monitor::view(app),
    };
    container(column![header(app), content])
        .width(app.dividers.column_width(shown))
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(theme.surface_background.into()),
            text_color: Some(theme.control_foreground),
            border: crate::focus::border(&theme, app.focus == Focus::Browser),
            ..Default::default()
        })
        .into()
}

/// The tabs, and the shown view's tools at the right end.
fn header(app: &App) -> Element<'_, Message> {
    let shown = app.sidebar.view;
    let tabs = app.controls().view_tabs(TABS.map(|view| {
        (
            Control::new(
                ControlId::action(View::Browser, view.label(), ControlOwner::Song),
                view.help(),
                ViewTab {
                    label: view.label().into(),
                },
            )
            .role(SizeRole::Fixed {
                width: detail::COLUMN_TAB_WIDTH,
                height: detail::COLUMN_TAB_HEIGHT,
            })
            .lit(view == shown),
            msg(Action::Show(view)),
        )
    }));
    row![container(tabs).padding(1), Space::new().width(Length::Fill)]
        .push(tools(app, shown))
        .height(detail::COLUMN_HEADER_HEIGHT)
        .into()
}

/// What `view` puts at the header's right end: the Browser, the button that opens the library's
/// folder. The Monitor has no tools yet.
fn tools(app: &App, view: ColumnView) -> Option<Element<'_, Message>> {
    match view {
        ColumnView::Browser => {
            let folder = app.controls().button(
                Control::new(
                    ControlId::action(View::Browser, "library-folder", ControlOwner::Song),
                    Id::LibraryFolder,
                    Button {
                        face: Face::Glyph(Glyph::Folder),
                        latched: false,
                    },
                )
                .role(SizeRole::Fixed {
                    width: detail::COLUMN_TAB_HEIGHT,
                    height: detail::COLUMN_TAB_HEIGHT,
                }),
                Message::Presets(crate::browser::presets::Action::ShowLibrary),
            );
            // Clear of the column's outline, and all the room two tabs leave at the least width.
            let clear = iced::Padding::from([2, 0]).right(3);
            Some(container(folder).padding(clear).into())
        }
        ColumnView::Monitor => None,
    }
}
