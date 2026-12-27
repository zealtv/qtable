//! The iced palette and the older widget helpers.
//! Each takes its colours from the theme it is given, most through the control kinds' looks.
use crate::control::widgets::Looks;
use crate::control::{self, State};
use control::text_field::TextField;
use iced::widget::{Button, button, text};
use iced::{Border, Theme};

pub(crate) mod detail;

/// Pointer distance from a viewport edge over which held-drag scrolling accelerates.
pub(crate) const DRAG_SCROLL_ZONE: f32 = 32.0;

/// Portable value weight chosen from 2026-10-12 compact-control references.
pub(crate) const VALUE_FONT: iced::Font = iced::Font {
    weight: iced::font::Weight::Semibold,
    ..iced::Font::DEFAULT
};

/// The iced palette, derived from the same theme as the controls.
pub fn live_theme(theme: &crate::control::Theme) -> Theme {
    Theme::custom(
        "Live",
        iced::theme::Palette {
            background: theme.surface_background,
            text: theme.control_foreground,
            primary: theme.control_background,
            success: theme.chosen_play,
            warning: theme.chosen_default,
            danger: theme.chosen_alert,
        },
    )
}

/// The window itself: the theme's ground behind the regions. iced's own palette keeps the regions' ground,
/// since what it makes of that decides whether the title bar is a light or a dark one.
pub(crate) fn window(theme: &control::Theme, live: &Theme) -> iced::theme::Style {
    iced::theme::Style {
        background_color: theme.window_background,
        ..iced::theme::Base::base(live)
    }
}

/// Small flat button with a dark control background, as in Live's top bar.
pub fn flat<'a, M: Clone + 'a>(
    theme: &control::Theme,
    label: impl text::IntoFragment<'a>,
) -> Button<'a, M> {
    let kind = control::Button {
        face: control::Face::Text(String::new()),
        latched: false,
    };
    button(text(label).size(detail::TEXT_SIZE).font(VALUE_FONT))
        .padding([2, 8])
        .style(control::widgets::flat_style(Looks::of(
            &kind,
            theme,
            State::default(),
        )))
}

/// The Info View's frame: a view, so it rounds at `CORNER_VIEW` (a tooltip keeps a control's radius).
pub fn view_panel(theme: &control::Theme) -> iced::widget::container::Style {
    framed_panel(theme, detail::CORNER_VIEW)
}

/// A recessed display with an outline.
fn framed_panel(theme: &control::Theme, radius: f32) -> iced::widget::container::Style {
    iced::widget::container::Style {
        text_color: Some(theme.control_foreground),
        background: Some(theme.field_background.into()),
        border: Border {
            color: theme.framed(theme.surface_highlight),
            width: theme.pixels.line(1.0),
            radius: radius.into(),
        },
        ..Default::default()
    }
}

/// Small dark tooltip bubble.
pub fn tooltip(theme: &control::Theme) -> iced::widget::container::Style {
    framed_panel(theme, detail::CORNER_CONTROL)
}

fn text_looks(theme: &control::Theme, invalid: bool) -> Looks {
    let kind = control::Text {
        placeholder: "".into(),
    };
    Looks::of(
        &kind,
        theme,
        State {
            invalid,
            ..State::default()
        },
    )
}

/// Dark display-style text field.
pub fn input<'a, M: Clone + 'a>(
    theme: &control::Theme,
    placeholder: &str,
    value: &str,
) -> TextField<'a, M> {
    control::widgets::field(text_looks(theme, false), placeholder, value)
}

/// Keep rejected text visible with the same validation colour in every panel.
pub(crate) fn field_style(
    theme: &control::Theme,
    invalid: bool,
) -> impl Fn(&Theme, iced::widget::text_input::Status) -> iced::widget::text_input::Style + use<> {
    control::widgets::field_style(text_looks(theme, invalid))
}

/// The status bar and its controls retain their normal background at every severity.
pub(crate) fn status_strip(theme: control::Theme) -> iced::widget::container::Style {
    iced::widget::container::Style {
        text_color: Some(theme.control_foreground),
        background: Some(theme.status_background.into()),
        ..Default::default()
    }
}
