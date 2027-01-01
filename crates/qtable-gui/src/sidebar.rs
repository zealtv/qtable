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

pub(crate) mod modulation;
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
    /// What modulators move, and what moves the selected control.
    Modulation,
}

impl ColumnView {
    pub(crate) const COUNT: usize = 3;

    fn label(self) -> &'static str {
        match self {
            Self::Browser => "Browser",
            Self::Monitor => "Monitor",
            Self::Modulation => "Mod",
        }
    }

    fn help(self) -> Id {
        match self {
            Self::Browser => Id::BrowserTab,
            Self::Monitor => Id::MonitorTab,
            Self::Modulation => Id::ModulationTab,
        }
    }
}

/// The views the header offers, as tabs.
const TABS: [ColumnView; ColumnView::COUNT] = [
    ColumnView::Browser,
    ColumnView::Monitor,
    ColumnView::Modulation,
];

/// How far a view's list is scrolled, kept while another view stands in its place: the window forgets a list
/// that it no longer draws.
#[derive(Debug, Default)]
pub(crate) struct Place {
    offset: f32,
    away: bool,
}

impl Place {
    /// After every message: where to scroll the list that has just come back.
    fn follow(&mut self, shows: bool) -> Option<f32> {
        if !shows {
            self.away = true;
            return None;
        }
        std::mem::take(&mut self.away).then_some(self.offset)
    }
}

/// Scrolls the list `id` to `offset` down.
fn scroll_to(id: iced::widget::Id, offset: f32) -> Task<Message> {
    let to = iced::widget::scrollable::AbsoluteOffset {
        x: None,
        y: Some(offset),
    };
    iced::widget::operation::scroll_to(id, to)
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) view: ColumnView,
    pub(crate) browser: Place,
    pub(crate) monitor: monitor::State,
    pub(crate) modulation: modulation::State,
    /// Whether Device View had the keys when the column last didn't: only then do the chain's
    /// selected devices narrow what a view follows. They stay selected after a click on their track's
    /// header, which asks for the whole track.
    by_device: bool,
    pub(crate) remembered: remembered::Remembered,
}

impl State {
    /// Another set: its tracks and devices are others, whatever their ids.
    pub(crate) fn reset_for_project(&mut self) {
        self.by_device = false;
        self.monitor.reset_for_project();
        self.modulation = modulation::State::default();
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Action {
    /// A press on a view's tab.
    Show(ColumnView),
    /// The Browser's list is scrolled this far.
    Scrolled(f32),
    Monitor(monitor::Action),
    Modulation(modulation::Action),
}

fn msg(action: Action) -> Message {
    Message::Sidebar(action)
}

pub(crate) fn update(app: &mut App, action: Action) -> Task<Message> {
    match action {
        Action::Monitor(action) => return monitor::update(app, action),
        Action::Modulation(action) => modulation::update(app, action),
        Action::Scrolled(offset) => app.sidebar.browser.offset = offset,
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

/// After every message: each view keeps up with the selection and the set.
pub(crate) fn follow(app: &mut App) -> Task<Message> {
    if app.focus != Focus::Browser {
        app.sidebar.by_device = app.focus == Focus::Detail && crate::device_chain::shown(app);
    }
    let shows = shows(app, ColumnView::Browser);
    let browser = app.sidebar.browser.follow(shows);
    let browser = browser.map(|offset| scroll_to(crate::browser::list_id(), offset));
    let browser = browser.unwrap_or_else(Task::none);
    Task::batch([browser, monitor::follow(app), modulation::follow(app)])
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
        ColumnView::Modulation => modulation::view(app),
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

/// How wide each tab is in a column `width` wide, and whether the shown view's tool has room beside them. The
/// last tab gives way first, down to what its short name needs; then the tool goes, and then all three draw in.
fn tabs(width: f32, tool: f32) -> ([f32; ColumnView::COUNT], bool) {
    const FULL: f32 = detail::COLUMN_TAB_WIDTH;
    const LEAST: f32 = detail::COLUMN_TAB_LEAST;
    // The strip's own lines, and the margin round it.
    let room = width - 2.0 - (ColumnView::COUNT + 1) as f32;
    let beside = room - tool - 2.0 * FULL;
    if beside >= LEAST {
        return ([FULL, FULL, beside.min(FULL)], true);
    }
    let alone = room - 2.0 * FULL;
    if alone >= LEAST {
        return ([FULL, FULL, alone.min(FULL)], false);
    }
    let long = ((room - LEAST) / 2.0).floor();
    ([long, long, LEAST], false)
}

/// The tabs, and the shown view's tools at the right end where they have room.
fn header(app: &App) -> Element<'_, Message> {
    let shown = app.sidebar.view;
    let tool = match shown {
        ColumnView::Browser => detail::COLUMN_TAB_HEIGHT + TOOL_MARGIN,
        ColumnView::Monitor | ColumnView::Modulation => 0.0,
    };
    let (widths, has_room) = tabs(app.dividers.column_width(shown), tool);
    let tabs = (TABS.into_iter().zip(widths)).map(|(view, width)| {
        (
            Control::new(
                ControlId::action(View::Browser, view.label(), ControlOwner::Song),
                view.help(),
                ViewTab {
                    label: view.label().into(),
                },
            )
            .role(SizeRole::Fixed {
                width,
                height: detail::COLUMN_TAB_HEIGHT,
            })
            .lit(view == shown),
            msg(Action::Show(view)),
        )
    });
    let tabs = app.controls().view_tabs(tabs);
    row![container(tabs).padding(1), Space::new().width(Length::Fill)]
        .push(has_room.then(|| tools(app, shown)).flatten())
        .height(detail::COLUMN_HEADER_HEIGHT)
        .into()
}

/// Clear of the column's outline.
const TOOL_MARGIN: f32 = 3.0;

/// What `view` puts at the header's right end: the Browser, the button that opens the library's
/// folder. The others have none.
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
            let clear = iced::Padding::from([2, 0]).right(TOOL_MARGIN);
            Some(container(folder).padding(clear).into())
        }
        ColumnView::Monitor | ColumnView::Modulation => None,
    }
}
