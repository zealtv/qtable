//! The rows of an open dropdown. A row is a name, and may have more: a picture before it, a dim note at its
//! right, a rule above it, or no way to choose it now (accepted 2026-12-29). A list whose rows are only names
//! is drawn as iced draws its own.
use crate::control::menu::ink;
use crate::control::picture::{self, Picture};
use crate::control::{Theme, measure};
use crate::style::detail::{
    MENU_CHECK_INSET, MENU_LABEL_INSET, MENU_LEAD_WIDTH, MENU_ROW_HEIGHT, MENU_SEPARATOR_HEIGHT,
    MENU_SHORTCUT_INSET, NOTE_TEXT_SIZE,
};
use iced::advanced::text::{self, Renderer as _, Text};
use iced::advanced::{
    Clipboard, Layout, Renderer as _, Shell, Widget, layout, renderer, widget::Tree,
};
use iced::{
    Color, Element, Event, Font, Length, Padding, Pixels, Point, Rectangle, Renderer, Size,
    alignment, mouse, touch,
};
use std::borrow::Cow;

/// The room between a name and its note, at least.
const NOTE_GAP: f32 = 8.0;
/// The most room a note asks for; a longer one is cut where the list gives it no more.
const NOTE_ROOM: f32 = 160.0;

/// What a row has beside its name.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Extra {
    pub picture: Option<Picture>,
    pub note: Option<Cow<'static, str>>,
    /// A rule above it, where a new block begins.
    pub rule: bool,
    /// It stands in the list, dimmed, and can't be chosen.
    pub disabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Row {
    pub label: String,
    pub extra: Extra,
}

/// What the list says of the pointer.
pub(super) enum Pointed {
    /// It is over this row, or over none that can be chosen.
    At(Option<usize>),
    Chose(usize),
}

/// How a list looks: its words, and the colours of the row that is lit.
#[derive(Clone, Copy)]
pub(super) struct Look {
    pub theme: Theme,
    pub font: Font,
    pub size: Pixels,
    pub padding: Padding,
    pub lit: Color,
}

impl Look {
    /// Whether any row has more than its name. Then every row leaves room for the mark of the chosen one
    /// and for a picture, so that the names line up.
    fn rich(rows: &[Row]) -> bool {
        rows.iter().any(|row| row.extra != Extra::default())
    }

    fn line(&self) -> Pixels {
        text::LineHeight::default().to_absolute(self.size)
    }

    fn row_height(&self, rich: bool) -> f32 {
        if rich {
            MENU_ROW_HEIGHT
        } else {
            f32::from(self.line()) + self.padding.y()
        }
    }

    /// Where a name begins.
    fn name(&self, rows: &[Row]) -> f32 {
        if !Self::rich(rows) {
            self.padding.left
        } else if rows.iter().any(|row| row.extra.picture.is_some()) {
            MENU_LABEL_INSET + MENU_LEAD_WIDTH
        } else {
            MENU_LABEL_INSET
        }
    }

    /// The width that shows every row whole.
    pub(super) fn width(&self, rows: &[Row]) -> f32 {
        let wide = |words: &str, size: Pixels| {
            let face = measure::Face {
                size,
                font: self.font,
                shaping: text::Shaping::default(),
            };
            measure::width_kept(words, face)
        };
        let right = if Self::rich(rows) {
            MENU_SHORTCUT_INSET
        } else {
            self.padding.right
        };
        let widest = rows.iter().map(|row| {
            let note = row.extra.note.as_deref();
            let note = note.map_or(0.0, |note| {
                NOTE_GAP + wide(note, NOTE_TEXT_SIZE.into()).min(NOTE_ROOM)
            });
            wide(&row.label, self.size) + note
        });
        (self.name(rows) + widest.fold(0.0, f32::max) + right).ceil()
    }

    /// Where each row stands below the top of the list, without its rule: from, to.
    pub(super) fn places(&self, rows: &[Row]) -> Vec<(f32, f32)> {
        let height = self.row_height(Self::rich(rows));
        let mut top = 0.0;
        rows.iter()
            .map(|row| {
                if row.extra.rule {
                    top += MENU_SEPARATOR_HEIGHT;
                }
                let from = top;
                top += height;
                (from, top)
            })
            .collect()
    }
}

/// Every row, however many are in sight: a scrollable shows it.
pub(super) struct Rows<'a> {
    pub rows: &'a [Row],
    pub look: Look,
    /// The chosen one, and the one that is lit.
    pub chosen: Option<usize>,
    pub at: Option<usize>,
}

impl Rows<'_> {
    /// The row that can be chosen at `y` below the list's top.
    fn under(&self, y: f32) -> Option<usize> {
        let places = self.look.places(self.rows);
        let at = places
            .iter()
            .position(|&(from, to)| (from..to).contains(&y))?;
        (!self.rows[at].extra.disabled).then_some(at)
    }
}

impl Widget<Pointed, iced::Theme, Renderer> for Rows<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let height = self
            .look
            .places(self.rows)
            .last()
            .map_or(0.0, |place| place.1);
        layout::Node::new(limits.resolve(Length::Fill, Length::Shrink, Size::new(0.0, height)))
    }

    fn update(
        &mut self,
        _: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Pointed>,
        _: &Rectangle,
    ) {
        let Some(pointer) = cursor.position_in(layout.bounds()) else {
            return;
        };
        let under = self.under(pointer.y);
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                if let Some(row) = under {
                    shell.publish(Pointed::Chose(row));
                }
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if under != self.at => {
                shell.publish(Pointed::At(under));
                shell.request_redraw();
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        let pointer = cursor.position_in(layout.bounds());
        match pointer.and_then(|at| self.under(at.y)) {
            Some(_) => mouse::Interaction::Pointer,
            None => mouse::Interaction::default(),
        }
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &iced::Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let (look, bounds) = (self.look, layout.bounds());
        let theme = &look.theme;
        let border = crate::control::menu::panel_style(theme).border;
        let rich = Look::rich(self.rows);
        let name = look.name(self.rows);
        for (index, (row, (from, to))) in self.rows.iter().zip(look.places(self.rows)).enumerate() {
            let area = Rectangle::new(
                Point::new(bounds.x, bounds.y + from),
                Size::new(bounds.width, to - from),
            );
            let above = if row.extra.rule {
                MENU_SEPARATOR_HEIGHT
            } else {
                0.0
            };
            if area.y + area.height < viewport.y || area.y - above > viewport.y + viewport.height {
                continue;
            }
            let within = Rectangle {
                x: area.x + border.width,
                width: area.width - border.width * 2.0,
                ..area
            };
            if row.extra.rule {
                let line = theme.pixels.line(1.0);
                let rule = Rectangle {
                    y: area.y - (MENU_SEPARATOR_HEIGHT + line) / 2.0,
                    height: line,
                    ..within
                };
                fill(
                    renderer,
                    rule,
                    theme.rule_ink(crate::control::rule::Level::Light),
                );
            }
            let lit = self.at == Some(index) && !row.extra.disabled;
            if lit {
                fill(renderer, within, look.lit);
            }
            let shown = if lit {
                theme.control_on_foreground
            } else {
                ink(theme, row.extra.disabled)
            };
            let mut write = |words: &str, size: Pixels, x: f32, align_x, ink| {
                let text = Text {
                    content: words.to_owned(),
                    bounds: Size::new(f32::INFINITY, area.height),
                    size,
                    line_height: text::LineHeight::default(),
                    font: look.font,
                    align_x,
                    align_y: alignment::Vertical::Center,
                    shaping: text::Shaping::default(),
                    wrapping: text::Wrapping::default(),
                };
                renderer.fill_text(text, Point::new(x, area.center_y()), ink, *viewport);
            };
            write(
                &row.label,
                look.size,
                area.x + name,
                text::Alignment::Default,
                shown,
            );
            if let Some(note) = row.extra.note.as_deref() {
                let dim = if lit { shown } else { theme.text_disabled };
                let right = area.x + area.width - MENU_SHORTCUT_INSET;
                let face = |size| measure::Face {
                    size,
                    font: look.font,
                    shaping: text::Shaping::default(),
                };
                let label = measure::width_kept(&row.label, face(look.size));
                let room = right - (area.x + name + label + NOTE_GAP);
                let note = measure::fit_ellipsis(note, room, face(NOTE_TEXT_SIZE.into()));
                write(
                    &note,
                    NOTE_TEXT_SIZE.into(),
                    right,
                    text::Alignment::Right,
                    dim,
                );
            }
            if rich && self.chosen == Some(index) {
                let mark = crate::control::menu::Check::Radio.glyph();
                write(
                    mark,
                    NOTE_TEXT_SIZE.into(),
                    area.x + MENU_CHECK_INSET,
                    text::Alignment::Default,
                    shown,
                );
            }
            if let Some(picture) = row.extra.picture {
                // In the middle of its column, whatever its width.
                let room = picture::SIZE;
                let left = area.x + MENU_LABEL_INSET + (room.width - picture.width()) / 2.0;
                let at = Point::new(left, area.y + ((area.height - room.height) / 2.0).floor());
                picture.draw(renderer, theme.pixels, at, shown);
            }
        }
    }
}

fn fill(renderer: &mut Renderer, bounds: Rectangle, ink: Color) {
    let quad = renderer::Quad {
        bounds,
        ..renderer::Quad::default()
    };
    renderer.fill_quad(quad, ink);
}

impl<'a> From<Rows<'a>> for Element<'a, Pointed> {
    fn from(rows: Rows<'a>) -> Self {
        Element::new(rows)
    }
}
