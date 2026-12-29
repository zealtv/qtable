//! The look of what is selected on a panel: its edge, and the ground of a selected value. Every box, cell and
//! stem that `selection_ink` marks takes it from here.
//!
//! In Dark a box at rest has a quiet edge or none, so the pale ink of the selection says it alone. In Light
//! everything has a dark edge, and the selection's dark ink is told from it by hue only (decided 2026-12-29), so
//! there the edge is twice as thick, and a value stands on the pale colour of the selection.
use super::Theme;
use iced::Border;
use iced::widget::container::Style;

impl Theme {
    /// How thick the edge or the stem of what is selected is, in points.
    pub(crate) fn selected_line(&self) -> f32 {
        self.mark().map_or(1.0, |_| 2.0)
    }

    /// The edge of what is selected, inside its own size, whose edge at rest has `corner`. The software renderer
    /// loses a border whose corners are rounded by no more than half its width, so such a corner is square.
    pub(crate) fn selected_edge(&self, corner: f32) -> Border {
        let half = self.pixels.line(self.selected_line()) / 2.0;
        Border {
            color: self.selection_ink,
            width: self.pixels.line(self.selected_line()),
            radius: if self.mark().is_some() && corner <= half {
                0.0.into()
            } else {
                corner.into()
            },
        }
    }

    /// A value or a piece of an address in a message, `rest` its look while it isn't selected. A piece has no edge
    /// at rest and little room round its words, so a thin one says enough.
    pub(crate) fn selected_value(&self, rest: Style) -> Style {
        let corner = crate::style::detail::CORNER_CONTROL;
        let border = if rest.border.width == 0.0 {
            Border {
                color: self.selection_ink,
                width: self.pixels.line(1.0),
                radius: corner.into(),
            }
        } else {
            self.selected_edge(corner)
        };
        Style {
            background: (self.mark())
                .map(|_| self.selection_background.into())
                .or(rest.background),
            border,
            ..rest
        }
    }
}

#[cfg(test)]
mod tests;
