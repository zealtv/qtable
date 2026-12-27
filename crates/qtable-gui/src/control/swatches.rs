//! The colour chooser: Live's clip palette as one grid of swatches. The context menus and the clip
//! inspector both show it, so a colour looks the same and sits in the same place in each.
//!
//! The caller says how wide a swatch is, what a pick sends and how its help is attached.
use super::Theme;
use super::theme::ink_on;
use crate::style::detail::{SWATCH_GAP, SWATCH_HEIGHT};
use iced::widget::{Button, Space, button, column, row};
use iced::{Border, Color, Element};
use qtable_engine::model::{Colour, LIVE_CLIP_PALETTE};

/// Live lays its 70 clip colours out 14 across.
const PER_ROW: usize = 14;

/// The grid's height, for a caller that sizes itself before it draws.
pub(crate) fn height() -> f32 {
    let rows = LIVE_CLIP_PALETTE.len().div_ceil(PER_ROW) as f32;
    rows * SWATCH_HEIGHT + (rows - 1.0) * SWATCH_GAP
}

/// The grid, with `current` ringed. A colour outside the palette rings nothing.
pub(crate) fn grid<'a, M: Clone + 'a>(
    theme: Theme,
    swatch_width: f32,
    current: Colour,
    on_pick: impl Fn(Colour) -> M,
    help: impl Fn(Button<'a, M>) -> Element<'a, M>,
) -> Element<'a, M> {
    let rows = LIVE_CLIP_PALETTE.chunks(PER_ROW).map(|chunk| {
        row(chunk.iter().map(|&colour| {
            help(
                button(Space::new())
                    .width(swatch_width)
                    .height(SWATCH_HEIGHT)
                    .padding(0)
                    .on_press(on_pick(colour))
                    .style(move |_, status| style(&theme, colour, colour == current, status)),
            )
        }))
        .spacing(SWATCH_GAP)
        .into()
    });
    column(rows).spacing(SWATCH_GAP).into()
}

/// A colour swatch is a plain square, as Live's are (decided 2026-12-17): the current colour takes
/// a 2 px ring that shows on the menu and a hovered one a 1 px ring, with no rounding.
fn style(theme: &Theme, colour: Colour, current: bool, status: button::Status) -> button::Style {
    button::Style {
        background: Some(crate::outputs::to_colour(colour).into()),
        border: Border {
            color: match (current, status) {
                (true, _) => ink_on(theme, theme.control_background),
                (false, button::Status::Hovered) => theme.control_foreground,
                _ => Color::TRANSPARENT,
            },
            width: theme.pixels.line(if current { 2.0 } else { 1.0 }),
            radius: 0.0.into(),
        },
        ..button::Style::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_fills_five_rows_of_fourteen() {
        assert_eq!(LIVE_CLIP_PALETTE.len(), 5 * PER_ROW);
        assert_eq!(height(), 5.0 * SWATCH_HEIGHT + 4.0 * SWATCH_GAP);
    }

    #[test]
    fn swatches_are_square_in_every_state() {
        let colour = LIVE_CLIP_PALETTE[0];
        for current in [false, true] {
            for status in [
                button::Status::Active,
                button::Status::Hovered,
                button::Status::Pressed,
            ] {
                let style = style(&super::super::LIVE_DARK, colour, current, status);
                assert_eq!(style.border.radius, iced::border::Radius::from(0.0));
            }
        }
    }
}
