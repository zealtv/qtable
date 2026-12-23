//! The strip at the right of a list that scrolls (decided 2026-12-23): its scrollbar, with a tick over it
//! for each row, so a row that fires out of view shows. The scrollbar is the list's own, so dragging it
//! and clicking beside its thumb scroll as anywhere; the ticks lie over it and take no press, so nothing
//! here fires a row.
use crate::app::App;
use crate::control::Theme;
use crate::control::help::Help as _;
use crate::info::Id;
use crate::messages::Message;
use crate::style::detail;
use iced::widget::canvas::{self, Canvas, Frame, Geometry};
use iced::widget::{container, scrollable};
use iced::{Border, Color, Element, Length, Point, Rectangle, Renderer, Size, mouse};
use qtable_engine::model::{DeviceId, EventRef, TriggersDevice};

const WIDTH: f32 = detail::TRIGGERS_STRIP_WIDTH;
const HEIGHT: f32 = detail::TRIGGERS_LIST_HEIGHT;
/// A tick's width, and the most of its height.
const TICK: f32 = 5.0;
/// The least height of a tick that says something, which takes the whole width: with a hundred rows one of
/// a pixel is easy to miss.
const MARK_LEAST: f32 = 3.0;

/// How the rows of a list stand in it, all alike but for the selected one, which may hold several lines.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Rows {
    pub count: usize,
    /// From the top of a row to the top of the next, and the gap in it.
    pub pitch: f32,
    pub gap: f32,
    /// The selected row, and how much taller it is than the others.
    pub chosen: Option<(usize, f32)>,
}

impl Rows {
    pub(super) fn height(&self) -> f32 {
        let taller = self.chosen.map_or(0.0, |(_, taller)| taller);
        (self.count as f32 * self.pitch - self.gap).max(0.0) + taller
    }

    /// The top and height of the tick of row `index`: where the row stands in the list, as the thumb shows
    /// what is in view. Each keeps a pixel from the next while there is room.
    fn tick(&self, index: usize) -> (f32, f32) {
        let before = (self.chosen).filter(|(chosen, _)| *chosen < index);
        let top = index as f32 * self.pitch + before.map_or(0.0, |(_, taller)| taller);
        let tall = (HEIGHT / self.count.max(1) as f32).floor() - 1.0;
        let tall = tall.clamp(1.0, TICK);
        let top = (top * HEIGHT / self.height()).round();
        (top.min(HEIGHT - tall), tall)
    }

    /// The same for a tick that says something.
    fn mark(&self, index: usize) -> (f32, f32) {
        let (top, tall) = self.tick(index);
        let height = tall.max(MARK_LEAST);
        let top = top - ((height - tall) / 2.0).floor();
        (top.clamp(0.0, HEIGHT - height), height)
    }
}

/// The scrollbar the ticks lie over.
pub(super) fn scrollbar() -> scrollable::Scrollbar {
    scrollable::Scrollbar::new()
        .width(WIDTH)
        .scroller_width(WIDTH)
}

pub(super) fn style(
    theme: Theme,
) -> impl Fn(&iced::Theme, scrollable::Status) -> scrollable::Style {
    move |iced, status| {
        let held = matches!(
            status,
            scrollable::Status::Hovered {
                is_vertical_scrollbar_hovered: true,
                ..
            } | scrollable::Status::Dragged {
                is_vertical_scrollbar_dragged: true,
                ..
            }
        );
        let thumb = if held {
            theme.pad_light
        } else {
            theme.pad_background
        };
        let border = Border::default().rounded(1);
        scrollable::Style {
            vertical_rail: scrollable::Rail {
                background: Some(theme.chain_background.into()),
                border,
                scroller: scrollable::Scroller {
                    background: thumb.into(),
                    border,
                },
            },
            ..scrollable::default(iced, status)
        }
    }
}

/// What the ticks show, by row.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Ticks {
    rows: Rows,
    ink: Color,
    /// The rows whose ticks say something: the selected row, then those whose last fire sent nothing, then
    /// those that fired a moment ago, each over the ones before.
    pub(super) marks: Vec<(usize, Color)>,
}

impl Ticks {
    pub(super) fn of(
        app: &App,
        (id, list, on): (DeviceId, &TriggersDevice, bool),
        rows: Rows,
    ) -> Self {
        let (theme, feedback) = (app.theme, &app.event_feedback);
        let at = |event: &EventRef| list.position(&event.key);
        let chosen = rows
            .chosen
            .map(|(row, _)| (row, theme.selection_background));
        let failed = (feedback.all_failed())
            .filter(|event| event.device == id)
            .filter_map(|event| Some((at(event)?, theme.alert)));
        // On a device that is off a fire sends nothing, so it doesn't read as taken.
        let lit = feedback
            .fading(std::time::Instant::now())
            .filter(|(event, _)| on && event.device == id)
            .filter_map(|(event, a)| Some((at(event)?, Color { a, ..Color::WHITE })));
        Self {
            rows,
            ink: if on {
                theme.control_selection_frame
            } else {
                theme.display_guide
            },
            marks: chosen.into_iter().chain(failed).chain(lit).collect(),
        }
    }

    pub(super) fn paint(&self, frame: &mut Frame) {
        let left = (WIDTH - TICK) / 2.0;
        let mut last = None;
        for row in 0..self.rows.count {
            let (top, tall) = self.rows.tick(row);
            // Rows that share a pixel share a tick.
            if last.replace(top) != Some(top) {
                frame.fill_rectangle(Point::new(left, top), Size::new(TICK, tall), self.ink);
            }
        }
        for &(row, ink) in &self.marks {
            let (top, tall) = self.rows.mark(row);
            frame.fill_rectangle(Point::new(0.0, top), Size::new(WIDTH, tall), ink);
        }
    }
}

impl canvas::Program<Message> for Ticks {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        self.paint(&mut frame);
        vec![frame.into_geometry()]
    }
}

/// The ticks, to lie over the list at its right.
pub(super) fn over<'a>(ticks: Ticks) -> Element<'a, Message> {
    let ticks = Canvas::new(ticks).width(WIDTH).height(HEIGHT);
    container(ticks.info(Id::TriggersStrip, Message::Info))
        .align_right(Length::Fill)
        .height(HEIGHT)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(count: usize) -> Rows {
        Rows {
            count,
            pitch: 17.0,
            gap: 1.0,
            chosen: None,
        }
    }

    #[test]
    fn a_tick_a_row_fills_the_strip_with_a_gap_while_there_is_room() {
        for (count, tall) in [(8, 5.0), (19, 5.0), (30, 2.0), (59, 1.0), (118, 1.0)] {
            let ticks: Vec<_> = (0..count).map(|row| rows(count).tick(row)).collect();
            assert!(
                ticks.iter().all(|tick| tick.1 == tall),
                "{count}: {ticks:?}"
            );
            for pair in ticks.windows(2) {
                let clear = pair[1].0 - (pair[0].0 + tall);
                assert!(
                    clear >= if count < 60 { 1.0 } else { 0.0 },
                    "{count}: {pair:?}"
                );
            }
            let (top, tall) = ticks[count - 1];
            assert!(top + tall <= HEIGHT, "{count}");
            assert!(top + tall > HEIGHT - 2.0 * HEIGHT / count as f32, "{count}");
        }
        // Past a pixel a row they share, and the last is still inside.
        assert_eq!(rows(400).tick(0).0, rows(400).tick(1).0);
        assert_eq!(rows(400).tick(399), (HEIGHT - 1.0, 1.0));
    }

    #[test]
    fn a_mark_stands_over_its_tick_and_inside_the_strip() {
        for count in [8, 50, 128, 400] {
            for row in 0..count {
                let ((top, tall), (from, height)) = (rows(count).tick(row), rows(count).mark(row));
                assert!(height >= MARK_LEAST && from >= 0.0 && from + height <= HEIGHT);
                assert!(
                    from <= top && top + tall <= from + height,
                    "{row} of {count}"
                );
            }
        }
    }

    #[test]
    fn the_rows_after_a_tall_one_stand_lower() {
        let tall = Rows {
            chosen: Some((3, 54.0)),
            ..rows(20)
        };
        assert_eq!(tall.height(), 20.0 * 17.0 - 1.0 + 54.0);
        // Row 4 stands at 122 of 393.
        assert_eq!(tall.tick(4).0, (122.0 * HEIGHT / 393.0).round());
        assert!(tall.tick(3).0 < rows(20).tick(3).0);
    }
}
