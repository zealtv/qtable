//! Draggable dividers between window regions, as in Live: the left column's width, one for each
//! view it shows, and the Detail View's height. Sizes belong to the GUI, not the set; the
//! column's widths are kept between launches (`sidebar::remembered`).
//!
//! With Clip View and Device View both on, Clip View sits above Device View, as in Live 12:
//! Device View keeps its one height and the divider above Clip View sizes Clip View alone. When
//! the window can't hold both above the grid's minimum, Device View waits (`devices_wait`).
use crate::messages::Message;
use crate::sidebar::ColumnView;
use crate::style::detail::DEFAULT_BROWSER_WIDTH;
use iced::widget::{container, mouse_area};
use iced::{Element, Length, Point, Size, mouse};

pub(crate) const THICKNESS: f32 = 4.0;
const MIN_COLUMN_WIDTH: f32 = 120.0;
/// The Detail View's default share of the column below the Control Bar: grid 3, detail 2.
const DEFAULT_DETAIL_SHARE: f32 = 0.4;
/// The least Detail View height: the device view's own height (238 pt), chosen 2026-12-16 so a
/// clip shows its first message lanes. At that height the clip editor shows the ruler, three
/// 24 pt lanes and the Message row, and the left column shows the Clip fields and the Launch
/// header, its follow-action rows a scroll away. (On 2026-12-15 it was 360 pt, which also kept the
/// follow-action rows in view; the lanes were what mattered.) Below the column's full height it
/// scrolls.
const MIN_DETAIL_HEIGHT: f32 = crate::style::detail::DEVICE_DETAIL_HEIGHT;
/// The Detail View never gives up more than this, however short the window: it keeps showing
/// and scrolls, rather than vanishing under the grid.
const DETAIL_FLOOR_HEIGHT: f32 = 120.0;
/// Room the grid keeps beside the left column and above the Detail View.
const MIN_GRID_WIDTH: f32 = 360.0;
/// Header row, three slot rows, status row and Mixer (`grid::band::least_height`).
const MIN_GRID_HEIGHT: f32 = crate::grid::band::least_height();
/// Height taken by the Control Bar, Status bar and the gaps between regions.
const WINDOW_CHROME_HEIGHT: f32 = 90.0;
/// What the layout takes before it shares the window between the grid and an undragged Detail
/// View: the bars, the gaps and the divider. The figure above is more generous, to keep room.
const SHARE_CHROME_HEIGHT: f32 = 68.0;
/// The shortest window that still shows the grid's minimum above the Detail View's, so nothing
/// overlaps the track header row or the first slot rows. It holds one view: a window too short
/// for both lets Device View wait rather than raising this.
pub(crate) const MIN_WINDOW_HEIGHT: f32 =
    WINDOW_CHROME_HEIGHT + MIN_GRID_HEIGHT + MIN_DETAIL_HEIGHT;
/// The narrowest window that shows the left column beside the grid.
pub(crate) const MIN_WINDOW_WIDTH: f32 = MIN_COLUMN_WIDTH + MIN_GRID_WIDTH;
/// The size the window opens at, in points of the screen, and the one assumed until it says its own.
pub(crate) const DEFAULT_WINDOW: Size = Size::new(1024.0, 768.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Divider {
    /// Between the left column, on this view, and the grid; drags horizontally.
    Column(ColumnView),
    /// Between the grid and the Detail View; drags vertically.
    Detail,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Drag {
    divider: Divider,
    start_cursor: Point,
    start_size: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Sizes {
    /// The left column's width on each view: one wants room for its columns, another doesn't.
    column_widths: [f32; ColumnView::COUNT],
    /// `None` until dragged: the Detail View then takes its default share of the column.
    detail_height: Option<f32>,
    window: Size,
    drag: Option<Drag>,
    /// Both views are on: Device View's height and the line between the views sit under Clip View.
    stacked: bool,
}

impl Default for Sizes {
    fn default() -> Self {
        Self {
            column_widths: [DEFAULT_BROWSER_WIDTH; ColumnView::COUNT],
            detail_height: None,
            window: DEFAULT_WINDOW,
            drag: None,
            stacked: false,
        }
    }
}

impl Sizes {
    /// Startup-only capture layout: reveal the full argument row without desktop input.
    #[cfg(any(test, feature = "dev-hooks"))]
    pub(crate) fn capture_hit_arguments(&mut self) {
        self.detail_height = Some(360.0);
    }

    /// Startup-only capture layout: a left column `width` px wide on every view (clamped like
    /// a drag), to check how its contents sit in it.
    #[cfg(any(test, feature = "dev-hooks"))]
    pub(crate) fn capture_browser_width(&mut self, width: f32) {
        self.column_widths = [width; ColumnView::COUNT];
    }

    /// Startup-only capture layout: the Detail View dragged to `height` px (clamped like a drag),
    /// so a short or minimum Detail View can be captured without desktop input.
    #[cfg(any(test, feature = "dev-hooks"))]
    pub(crate) fn capture_detail_height(&mut self, height: f32) {
        self.detail_height = Some(height);
    }

    /// Room for the clip editor's lanes: seven lanes and the strip beneath.
    #[cfg(any(test, feature = "dev-hooks"))]
    pub(crate) fn capture_lanes(&mut self) {
        self.detail_height = Some(560.0);
    }

    /// The left column's width in px on `view`, kept clear of the grid's minimum at the current
    /// window size.
    pub(crate) fn column_width(&self, view: ColumnView) -> f32 {
        self.column_widths[view as usize].clamp(MIN_COLUMN_WIDTH, self.max(Divider::Column(view)))
    }

    /// The left column's widths as chosen, whatever the window has room for now.
    pub(crate) fn column_widths(&self) -> [f32; ColumnView::COUNT] {
        self.column_widths
    }

    pub(crate) fn set_column_widths(&mut self, widths: [f32; ColumnView::COUNT]) {
        self.column_widths = widths;
    }

    pub(crate) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The Browser's width, which the mapping list takes with its place.
    pub(crate) fn browser_width(&self) -> f32 {
        self.column_width(ColumnView::Browser)
    }

    /// The Detail View height in px once dragged, kept clear of the grid's minimum at the
    /// current window size; `None` while it still takes its default share (2 of 5 parts).
    pub(crate) fn detail_height(&self) -> Option<f32> {
        self.detail_height
            .map(|height| height.clamp(self.min_detail_height(), self.max(Divider::Detail)))
    }

    /// The Detail View's minimum: `MIN_DETAIL_HEIGHT`, or less where the window is too short to
    /// give that and still keep the grid's minimum. Then the grid keeps its minimum and the Detail
    /// View's column scrolls (down to `DETAIL_FLOOR_HEIGHT`); the Detail View is never hidden.
    fn min_detail_height(&self) -> f32 {
        MIN_DETAIL_HEIGHT.min(self.max(Divider::Detail))
    }

    /// Both views are on (or not): set after every message from the app's state.
    pub(crate) fn stack(&mut self, stacked: bool) {
        self.stacked = stacked;
    }

    /// Room under the grid's minimum for the Detail View.
    fn room(&self) -> f32 {
        (self.window.height - WINDOW_CHROME_HEIGHT - MIN_GRID_HEIGHT).max(0.0)
    }

    /// The window can't hold Clip View's minimum and Device View above the grid's minimum, so
    /// with both on Device View waits, hidden whole, until there is room again.
    pub(crate) fn devices_wait(&self) -> bool {
        self.room() < MIN_DETAIL_HEIGHT + THICKNESS + crate::style::detail::DEVICE_DETAIL_HEIGHT
    }

    /// Device View and the line above it, while both views show: what Clip View can't take.
    fn under_clip(&self) -> f32 {
        if self.stacked && !self.devices_wait() {
            THICKNESS + crate::style::detail::DEVICE_DETAIL_HEIGHT
        } else {
            0.0
        }
    }

    /// Clip View's height while both views show: dragged, or its default share, kept clear of
    /// the grid's minimum and Device View.
    pub(crate) fn clip_height(&self) -> f32 {
        self.detail_height().unwrap_or_else(|| {
            self.default_detail_height()
                .max(self.min_detail_height())
                .min(self.max(Divider::Detail))
        })
    }

    /// Device mode has one height; the remembered Clip/Scene size is left untouched.
    pub(crate) fn shown_detail_height(&self, devices: bool) -> Option<f32> {
        if devices {
            Some(
                crate::style::detail::DEVICE_DETAIL_HEIGHT
                    .min((self.window.height - WINDOW_CHROME_HEIGHT - MIN_GRID_HEIGHT).max(0.0)),
            )
        } else {
            // Even the default share must reach the Detail View's minimum, so opening a clip shows
            // its controls however the window is sized; the grid gives way down to its own minimum.
            self.detail_height().or_else(|| {
                let share = self.default_detail_height();
                let shown = share
                    .max(self.min_detail_height())
                    .min(self.max(Divider::Detail));
                (shown != share).then_some(shown)
            })
        }
    }

    pub(crate) fn lock_detail(&mut self) {
        if self
            .drag
            .is_some_and(|drag| drag.divider == Divider::Detail)
        {
            self.end();
        }
    }

    /// The height on screen, where a drag starts. With both views, or in a short window, the
    /// layout is handed a height; otherwise it shares the window itself.
    fn drawn_detail_height(&self) -> f32 {
        if self.stacked && !self.devices_wait() {
            self.clip_height()
        } else {
            let shared = (self.window.height - SHARE_CHROME_HEIGHT) * DEFAULT_DETAIL_SHARE;
            self.shown_detail_height(false).unwrap_or(shared)
        }
    }

    /// Estimate of the default share in px, for the heights the layout is handed.
    fn default_detail_height(&self) -> f32 {
        (self.window.height - WINDOW_CHROME_HEIGHT) * DEFAULT_DETAIL_SHARE
    }

    /// The window's size in qtable's points.
    pub(crate) fn window(&self) -> Size {
        self.window
    }

    pub(crate) fn resize_window(&mut self, window: Size) {
        self.window = window;
    }

    /// Start dragging from the cursor's current position.
    pub(crate) fn begin(&mut self, divider: Divider, cursor: Point) {
        let start_size = match divider {
            Divider::Column(view) => self.column_width(view),
            Divider::Detail => self.drawn_detail_height(),
        };
        self.drag = Some(Drag {
            divider,
            start_cursor: cursor,
            start_size,
        });
    }

    /// Follow the cursor while a drag runs; the Detail View grows as the cursor moves up.
    pub(crate) fn drag_to(&mut self, cursor: Point) {
        let Some(drag) = self.drag else { return };
        match drag.divider {
            Divider::Column(view) => {
                let width = drag.start_size + cursor.x - drag.start_cursor.x;
                self.column_widths[view as usize] =
                    width.clamp(MIN_COLUMN_WIDTH, self.max(drag.divider));
            }
            Divider::Detail => {
                let height = drag.start_size - (cursor.y - drag.start_cursor.y);
                self.detail_height =
                    Some(height.clamp(self.min_detail_height(), self.max(Divider::Detail)));
            }
        }
    }

    pub(crate) fn end(&mut self) {
        self.drag = None;
    }

    /// Largest size for the divider; never below its floor, so a tiny window overflows
    /// rather than inverting the clamp range.
    fn max(&self, divider: Divider) -> f32 {
        match divider {
            Divider::Column(_) => (self.window.width - MIN_GRID_WIDTH).max(MIN_COLUMN_WIDTH),
            Divider::Detail => (self.room() - self.under_clip()).max(DETAIL_FLOOR_HEIGHT),
        }
    }
}

/// The strip between two regions that starts a drag when pressed.
pub(crate) fn handle<'a>(
    theme: crate::control::Theme,
    divider: Divider,
    draggable: bool,
) -> Element<'a, Message> {
    let (width, height, interaction) = match divider {
        Divider::Column(_) => (
            Length::Fixed(THICKNESS),
            Length::Fill,
            mouse::Interaction::ResizingHorizontally,
        ),
        Divider::Detail => (
            Length::Fill,
            Length::Fixed(THICKNESS),
            mouse::Interaction::ResizingVertically,
        ),
    };
    let strip = container("")
        .width(width)
        .height(height)
        .style(move |_| container::Style {
            background: Some(theme.divider.into()),
            ..Default::default()
        });
    if draggable {
        mouse_area(strip)
            .on_press(Message::BeginDrag(divider))
            .interaction(interaction)
            .into()
    } else {
        strip.into()
    }
}

#[cfg(test)]
mod tests;
