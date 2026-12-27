//! A choice as a list that stands open, for one with room to show it (decided 2026-12-23): six rows, the
//! chosen one lit, and a bar at the right where there are more. A click chooses; Up and Down take the
//! option above or below while it has focus and stop at the ends. The same list lies across as a row of tabs,
//! where Left and Right go along it too (decided 2026-12-23).
use super::measure::{Face, fit_ellipsis_kept, width_kept};
use super::widgets::{ControlMessage, Controls};
use super::{Control, ControlKind, Interaction, Look, SizeRole, State, Theme};
use crate::control::pixels::{Canvas, Frame};
use crate::control_focus::{ControlId, ControlKey};
use crate::style::VALUE_FONT;
use crate::style::detail::TEXT_SIZE;
use iced::keyboard::key::Named;
use iced::widget::canvas::{self, Program, Text};
use iced::{Element, Point, Rectangle, Renderer, Size, keyboard, mouse};

/// The rows in sight.
const ROWS: usize = 6;
/// The room before a label.
const INSET: f32 = 5.0;
/// The bar that shows which rows are in sight.
const BAR: f32 = 3.0;

/// Drawn by `Controls::option_list`, which holds the theme and how far it is scrolled.
pub(crate) struct OptionList {
    /// Each option's label, and the value it sends where that reads otherwise.
    pub options: Vec<(String, Option<String>)>,
    pub chosen: usize,
    /// As a row of tabs of one width: every option in sight, with a line between them.
    pub across: bool,
}

impl OptionList {
    /// The rows out of sight, above or below.
    fn hidden(&self) -> usize {
        if self.across {
            return 0;
        }
        self.options.len().saturating_sub(ROWS)
    }

    /// The first row in sight: where it was scrolled to, moved as little as brings the chosen one in
    /// sight when that has changed since `revealed`.
    fn first(&self, scrolled: usize, revealed: Option<usize>) -> usize {
        let first = if revealed == Some(self.chosen) {
            scrolled
        } else {
            scrolled.clamp((self.chosen + 1).saturating_sub(ROWS), self.chosen)
        };
        first.min(self.hidden())
    }

    /// The row at `slot` of those in sight.
    fn row(bounds: Rectangle, slot: usize) -> Rectangle {
        let height = (bounds.height - 2.0) / ROWS as f32;
        let top = |slot: usize| (slot as f32 * height).round();
        Rectangle {
            x: bounds.x + 1.0,
            y: bounds.y + 1.0 + top(slot),
            width: bounds.width - 2.0,
            height: top(slot + 1) - top(slot),
        }
    }

    /// The place of the tab `index`.
    fn tab(&self, bounds: Rectangle, index: usize) -> Rectangle {
        let width = (bounds.width - 1.0) / self.options.len().max(1) as f32;
        let left = |index: usize| (index as f32 * width).round();
        Rectangle {
            x: bounds.x + 1.0 + left(index),
            y: bounds.y + 1.0,
            width: left(index + 1) - left(index) - 1.0,
            height: bounds.height - 2.0,
        }
    }

    fn paint_across(&self, frame: &mut Frame, bounds: Rectangle, look: &Look, theme: &Theme) {
        frame.fill_rectangle(bounds.position(), bounds.size(), look.frame);
        for (index, (label, _)) in self.options.iter().enumerate() {
            let tab = self.tab(bounds, index);
            let (fill, ink) = if index == self.chosen {
                (look.accent, theme.control_on_foreground)
            } else {
                (look.fill, look.ink)
            };
            let face = frame.pixels().cell(tab, Size::new(1.0, 1.0));
            frame.fill_rectangle(face.position(), face.size(), fill);
            let face = Face::canvas(TEXT_SIZE as f32);
            frame.fill_text(Text {
                content: fit_ellipsis_kept(label, tab.width - 4.0, face),
                position: tab.center(),
                color: ink,
                size: (TEXT_SIZE as f32).into(),
                align_x: iced::alignment::Horizontal::Center.into(),
                align_y: iced::alignment::Vertical::Center,
                ..Text::default()
            });
        }
    }

    /// The option under `at`, with `first` the first row in sight.
    fn hit(&self, bounds: Rectangle, first: usize, at: Point) -> Option<usize> {
        if self.across {
            return (0..self.options.len()).find(|&index| self.tab(bounds, index).contains(at));
        }
        let shown = first..self.options.len().min(first + ROWS);
        let mut rows = shown.enumerate();
        let hit = rows.find(|(slot, _)| Self::row(bounds, *slot).contains(at));
        hit.map(|(_, option)| option)
    }

    fn paint_from(
        &self,
        frame: &mut Frame,
        bounds: Rectangle,
        look: &Look,
        theme: &Theme,
        first: usize,
    ) {
        if self.across {
            return self.paint_across(frame, bounds, look, theme);
        }
        frame.fill_rectangle(bounds.position(), bounds.size(), look.frame);
        let well = frame.pixels().inside(bounds, 1.0);
        frame.fill_rectangle(well.position(), well.size(), look.fill);
        let hidden = self.hidden();
        let bar = if hidden > 0 { BAR + 1.0 } else { 0.0 };
        let shown = self.options.iter().enumerate().skip(first).take(ROWS);
        for (slot, (index, (label, value))) in shown.enumerate() {
            let row = Self::row(bounds, slot);
            let chosen = index == self.chosen;
            if chosen {
                let size = Size::new(row.width - bar, row.height);
                frame.fill_rectangle(row.position(), size, look.accent);
            }
            let ink = if chosen {
                theme.control_on_foreground
            } else {
                look.ink
            };
            let right = row.x + row.width - bar - INSET;
            let mut write = |content: String, x: f32, font, align: iced::alignment::Horizontal| {
                frame.fill_text(Text {
                    content,
                    position: Point::new(x, row.center_y()),
                    color: ink,
                    size: (TEXT_SIZE as f32).into(),
                    font,
                    align_x: align.into(),
                    align_y: iced::alignment::Vertical::Center,
                    ..Text::default()
                });
            };
            let face = Face::canvas(TEXT_SIZE as f32);
            let bold = Face {
                font: VALUE_FONT,
                ..face
            };
            // The value takes no more than half, and the label what is left.
            let room = right - row.x - INSET;
            let value = value
                .as_ref()
                .map(|v| fit_ellipsis_kept(v, room / 2.0, bold));
            let taken = value.as_ref().map_or(0.0, |v| width_kept(v, bold) + INSET);
            let label = fit_ellipsis_kept(label, room - taken, face);
            let left = iced::alignment::Horizontal::Left;
            write(label, row.x + INSET, iced::Font::DEFAULT, left);
            if let Some(value) = value {
                write(value, right, VALUE_FONT, iced::alignment::Horizontal::Right);
            }
        }
        if hidden > 0 {
            let share = |rows: usize| well.height * rows as f32 / self.options.len() as f32;
            let corner = Point::new(well.x + well.width - BAR, well.y + share(first));
            frame.fill_rectangle(corner, Size::new(BAR, share(ROWS)), look.frame);
            let bar = Size::new(BAR - 1.0, share(ROWS));
            frame.fill_rectangle(corner, bar, theme.text_disabled);
        }
    }
}

impl ControlKind for OptionList {
    fn look(&self, theme: &Theme, state: State, _: Interaction) -> Look {
        Look {
            fill: theme.control_background,
            ink: theme.control_foreground,
            frame: theme.control_contrast_frame,
            accent: if state.inactive {
                theme.value_arc_inactive
            } else {
                theme.selection_background
            },
        }
    }

    fn role(&self) -> SizeRole {
        SizeRole::Fill
    }
}

struct Hosted<F, Key: ControlKey> {
    control: Control<OptionList, Key>,
    theme: Theme,
    focused: bool,
    on_choose: F,
}

struct Scroll<Key> {
    id: Option<ControlId<Key>>,
    first: usize,
    /// The option last brought in sight.
    revealed: Option<usize>,
    /// The part of a row the wheel has moved so far.
    rest: f32,
}

impl<Key> Default for Scroll<Key> {
    fn default() -> Self {
        Self {
            id: None,
            first: 0,
            revealed: None,
            rest: 0.0,
        }
    }
}

impl<M, F: Fn(usize) -> M, Key: ControlKey> Program<M> for Hosted<F, Key> {
    type State = Scroll<Key>;

    fn update(
        &self,
        state: &mut Scroll<Key>,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<M>> {
        let list = &self.control.kind;
        if state.id != Some(self.control.id) {
            *state = Scroll::default();
            state.id = Some(self.control.id);
        }
        state.first = list.first(state.first, state.revealed);
        state.revealed = Some(list.chosen);
        match event {
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let at = cursor.position_over(bounds)?;
                Some(match list.hit(bounds, state.first, at) {
                    Some(option) if option != list.chosen => {
                        canvas::Action::publish((self.on_choose)(option)).and_capture()
                    }
                    _ => canvas::Action::capture(),
                })
            }
            canvas::Event::Mouse(mouse::Event::WheelScrolled { delta })
                if list.hidden() > 0 && cursor.is_over(bounds) =>
            {
                let rows = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => -y,
                    mouse::ScrollDelta::Pixels { x, y } if x.abs() > y.abs() => return None,
                    mouse::ScrollDelta::Pixels { y, .. } => {
                        -y / OptionList::row(bounds, 0).height.max(1.0)
                    }
                };
                state.rest += rows;
                let whole = state.rest.trunc();
                state.rest -= whole;
                let first = state.first as f32 + whole;
                state.first = (first.max(0.0) as usize).min(list.hidden());
                Some(canvas::Action::request_redraw().and_capture())
            }
            canvas::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                if self.focused =>
            {
                let up = match key {
                    keyboard::Key::Named(Named::ArrowLeft) if list.across => true,
                    keyboard::Key::Named(Named::ArrowRight) if list.across => false,
                    _ => super::adjustment::arrow(key, *modifiers)?,
                };
                let next = if up {
                    list.chosen.saturating_sub(1)
                } else {
                    (list.chosen + 1).min(list.options.len().saturating_sub(1))
                };
                Some(if next == list.chosen {
                    canvas::Action::capture()
                } else {
                    canvas::Action::publish((self.on_choose)(next)).and_capture()
                })
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &Scroll<Key>,
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, self.theme.pixels, bounds.size());
        let list = &self.control.kind;
        let look = list.look(&self.theme, self.control.state, Interaction::Idle);
        let bounds = Rectangle::with_size(bounds.size());
        let first = list.first(state.first, state.revealed);
        list.paint_from(&mut frame, bounds, &look, &self.theme, first);
        vec![frame.into_geometry()]
    }
}

impl<Key: ControlKey> Controls<'_, Key> {
    /// A choice as an open list. `on_choose` is published for another option than the chosen one.
    pub(crate) fn option_list<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<OptionList, Key>,
        on_choose: impl Fn(usize) -> M + 'e,
    ) -> Element<'e, M> {
        let (role, state) = (control.role, control.state);
        let (id, help) = (control.id, control.identity.clone());
        let widget = Canvas::new(
            self.theme.pixels,
            Hosted {
                focused: self.focus.has(id),
                control,
                theme: self.theme,
                on_choose,
            },
        )
        .width(role.width())
        .height(role.height().map_or(iced::Length::Fill, Into::into));
        let widget = self.help(widget, help);
        self.outlines()
            .wrap(id, state.enabled, state.invalid, widget, M::focused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(count: usize, chosen: usize) -> OptionList {
        let options = (0..count).map(|n| (format!("Option {n}"), None));
        OptionList {
            options: options.collect(),
            chosen,
            across: false,
        }
    }

    #[test]
    fn six_rows_show_and_the_chosen_one_comes_in_sight_by_the_least_scroll() {
        // Six or fewer never scroll.
        assert_eq!(list(6, 5).first(3, None), 0);
        assert_eq!(list(10, 0).first(0, None), 0);
        assert_eq!(list(10, 5).first(0, None), 0);
        assert_eq!(list(10, 6).first(0, None), 1);
        assert_eq!(list(10, 9).first(0, None), 4);
        assert_eq!(list(10, 2).first(4, None), 2);
        // Scrolled away from by hand, it stays away until another is chosen.
        assert_eq!(list(10, 0).first(4, Some(0)), 4);
        assert_eq!(list(10, 1).first(4, Some(0)), 1);
        // Options that go take their rows with them.
        assert_eq!(list(7, 0).first(4, Some(0)), 1);
    }

    #[test]
    fn the_rows_fill_the_well_without_a_gap() {
        let bounds = Rectangle::with_size(Size::new(110.0, 101.0));
        let rows: Vec<Rectangle> = (0..ROWS)
            .map(|slot| OptionList::row(bounds, slot))
            .collect();
        assert_eq!(rows[0].y, 1.0);
        for pair in rows.windows(2) {
            assert_eq!(pair[0].y + pair[0].height, pair[1].y);
            assert!((16.0..=17.0).contains(&pair[0].height));
        }
        assert_eq!(rows[ROWS - 1].y + rows[ROWS - 1].height, 100.0);
    }
}
