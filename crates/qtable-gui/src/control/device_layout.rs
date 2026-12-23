//! Shared device cells and fixed label rows on the device guideline's grid.
use super::rule::{Axis, Level, rule_sized};
use super::{Controls, State, Theme};
use crate::style::detail;
use iced::widget::{column, container, text};
use iced::{Element, Length};

pub(crate) fn labelled<'a, M: 'a, Key: crate::control_focus::ControlKey>(
    controls: Controls<'_, Key>,
    label: impl text::IntoFragment<'a>,
    state: State,
    content: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    column![
        container(
            controls
                .readout(label, state)
                .wrapping(text::Wrapping::None)
        )
        .height(detail::DEVICE_LABEL_ROW)
        .clip(true),
        container(content).height(detail::CONTROL_HEIGHT)
    ]
    .spacing(detail::LABEL_GAP)
    .width(Length::Fill)
    .into()
}

/// The title ink of an owner that may be inactive.
pub(crate) fn title_ink(theme: Theme, enabled: bool) -> iced::Color {
    if enabled {
        theme.control_foreground
    } else {
        theme.text_disabled
    }
}

/// A cell title's text, inked by the owner's state.
pub(crate) fn title_text<'a>(theme: Theme, label: String, enabled: bool) -> text::Text<'a> {
    text(label)
        .size(detail::TEXT_SIZE)
        .color(title_ink(theme, enabled))
}

/// The ink of a title's variable mark: lit, the colour a selected cell's edge takes, so the mark
/// and the variable's own cell read as one selection, on an inactive owner too; otherwise dimmer
/// than the title beside it, or as dim as an inactive owner's.
pub(crate) fn variable_mark_ink(theme: Theme, enabled: bool, lit: bool) -> iced::Color {
    match (lit, enabled) {
        (true, _) => theme.selection_background,
        (false, true) => theme.path_parent,
        (false, false) => theme.text_disabled,
    }
}

/// What a title's variable mark reads: a variable's braces, holding no name.
pub(crate) const VARIABLE_MARK: &str = "{ }";

/// A cell title and, for an owner that takes a variable, its mark at the strip's right
/// (`Some(lit)`). The title fills what the mark leaves and is cut short there, so the mark is always
/// whole and the strip keeps its size.
pub(crate) fn marked_title<'a, M: 'a>(
    theme: Theme,
    label: String,
    enabled: bool,
    mark: Option<bool>,
) -> Element<'a, M> {
    let title = container(title_text(theme, label, enabled).wrapping(text::Wrapping::None))
        .width(Length::Fill)
        .height(detail::DEVICE_CELL_STRIP)
        .align_y(iced::alignment::Vertical::Center)
        .clip(true);
    let mark = mark.map(|lit| {
        container(
            text(VARIABLE_MARK)
                .size(detail::NOTE_TEXT_SIZE)
                .color(variable_mark_ink(theme, enabled, lit))
                .wrapping(text::Wrapping::None),
        )
        .padding(iced::Padding::ZERO.horizontal(detail::DEVICE_CELL_PADDING))
    });
    iced::widget::row![title]
        .push(mark)
        .align_y(iced::Alignment::Center)
        .into()
}

/// A title strip's border: square, except the top corners follow the 1 px edge around the
/// owner, whose own corners have radius `outer`, so the strip doesn't poke past the curve.
pub(crate) fn strip_border(outer: f32) -> iced::Border {
    iced::Border {
        radius: iced::border::top((outer - detail::DEVICE_CELL_EDGE).max(0.0)),
        ..Default::default()
    }
}

/// A cell on the device guideline's grid. `title` is the owner's own element, flush to the
/// strip's right edge (a selectable title and a Bang). `selected` colours its edge; the widget
/// tree is the same either way. A cell without a body is its strip alone, and `height` may shrink
/// to fit.
pub(crate) fn cell_with<'a, M: 'a>(
    theme: Theme,
    title: Element<'a, M>,
    width: f32,
    height: impl Into<Length>,
    body: Option<Element<'a, M>>,
    selected: bool,
) -> Element<'a, M> {
    let mut cell = column![
        container(title)
            .height(detail::DEVICE_CELL_STRIP)
            .width(Length::Fill)
            .align_y(iced::alignment::Vertical::Center)
            .padding(iced::Padding {
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
                left: detail::DEVICE_CELL_PADDING,
            })
            .style(move |_| container::Style {
                background: Some(theme.device_title_background.into()),
                border: strip_border(theme.corner_cell),
                ..Default::default()
            })
    ];
    if let Some(body) = body {
        cell = cell.push(container(body).padding(iced::Padding {
            top: detail::DEVICE_ROW_GAP,
            right: detail::DEVICE_CELL_PADDING,
            bottom: detail::DEVICE_CELL_PADDING,
            left: detail::DEVICE_CELL_PADDING,
        }));
    }
    container(cell)
        .width(width)
        .height(height)
        .padding(detail::DEVICE_CELL_EDGE)
        .style(move |_| container::Style {
            background: Some(theme.detail_view_background.into()),
            border: iced::Border {
                color: if selected {
                    theme.selection_background
                } else {
                    theme.rule_ink(Level::Group)
                },
                width: detail::DEVICE_CELL_EDGE,
                radius: theme.corner_cell.into(),
            },
            ..Default::default()
        })
        .into()
}

/// A section heading over a run of cells: dim text, a 1 px rule, then the gap to the cells.
pub(crate) fn section_heading<'a, M: 'a>(
    theme: Theme,
    label: impl text::IntoFragment<'a>,
    content: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    use iced::widget::Space;
    column![
        container(
            text(label)
                .size(detail::HEADING_TEXT_SIZE)
                .color(theme.text_disabled)
                .wrapping(text::Wrapping::None)
        )
        .height(detail::DEVICE_HEADING_ROW)
        .align_y(iced::alignment::Vertical::Center),
        rule_sized(
            &theme,
            Axis::Horizontal,
            Level::Group,
            detail::DEVICE_CELL_EDGE
        ),
        Space::new().height(detail::DEVICE_HEADING_GAP),
        content.into(),
    ]
    .into()
}

/// How far [`dependants`] moves its content right: the rule and the tick off it. A label column
/// inside the bracket is this much narrower than one outside, so the fields share one left edge.
pub(crate) const DEPENDANTS_INDENT: f32 = detail::DEPENDENCY_RULE_WIDTH + detail::CONTROL_GAP;

/// Enclose dependants below a parent field. Detached dependants keep the bracket dimmed.
pub(crate) fn dependants<'a, M: 'a>(
    theme: Theme,
    attached: bool,
    content: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    use iced::widget::{Space, row};
    let ink = bracket_ink(theme, attached);
    let line = |width, height| {
        container(Space::new())
            .width(width)
            .height(height)
            .style(move |_| container::Style {
                background: Some(ink.into()),
                ..Default::default()
            })
    };
    row![
        line(Length::Fixed(detail::DEPENDENCY_RULE_WIDTH), Length::Fill),
        column![
            line(
                Length::Fixed(detail::CONTROL_GAP),
                Length::Fixed(detail::DEPENDENCY_RULE_WIDTH)
            ),
            Space::new().height(Length::Fill),
            line(
                Length::Fixed(detail::CONTROL_GAP),
                Length::Fixed(detail::DEPENDENCY_RULE_WIDTH)
            ),
        ]
        .height(Length::Fill),
        content.into(),
    ]
    .height(Length::Fill)
    .into()
}

fn bracket_ink(theme: Theme, attached: bool) -> iced::Color {
    iced::Color {
        a: if attached {
            1.0
        } else {
            detail::DEPENDENCY_DIM_ALPHA
        },
        ..theme.rule_ink(Level::Group)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heading_height_keeps_the_face_geometry() {
        assert_eq!(detail::DEVICE_HEADING, 16.0);
        assert_eq!(detail::DEVICE_SCROLL_GUTTER, 4.0);
    }

    #[test]
    fn title_ink_follows_the_owner_state() {
        let theme = crate::control::LIVE_DARK;
        assert_eq!(title_ink(theme, true), theme.control_foreground);
        assert_eq!(title_ink(theme, false), theme.text_disabled);
    }

    /// Told apart from the strip it stands on, and lit from dim, whatever the owner's state.
    #[test]
    fn a_variable_mark_reads_on_the_title_strip_lit_and_dim() {
        let theme = crate::control::LIVE_DARK;
        let contrast = |ink: iced::Color| {
            let (a, b) = (
                ink.relative_luminance(),
                theme.device_title_background.relative_luminance(),
            );
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        for enabled in [true, false] {
            let [dim, lit] = [false, true].map(|lit| variable_mark_ink(theme, enabled, lit));
            assert!(contrast(lit) > 4.5, "{}", contrast(lit));
            assert!(contrast(lit) > 2.0 * contrast(dim));
            // As readable as an inactive title at the least, and never as strong as an active one.
            assert!(contrast(dim) >= contrast(title_ink(theme, false)));
            assert!(contrast(dim) < contrast(title_ink(theme, true)));
        }
    }

    #[test]
    fn cells_build_with_and_without_selection_or_body() {
        let theme = crate::control::LIVE_DARK;
        for selected in [false, true] {
            let _: Element<'_, ()> = cell_with(
                theme,
                text("t").into(),
                118.0,
                Length::Shrink,
                None,
                selected,
            );
        }
    }

    #[test]
    fn detached_dependants_dim_the_bracket_without_hiding_it() {
        let ink = |attached| bracket_ink(crate::control::LIVE_DARK, attached);
        assert_eq!(ink(true), crate::control::LIVE_DARK.rule_ink(Level::Group));
        assert!(ink(false).a > 0.0 && ink(false).a < ink(true).a);
        assert_eq!(ink(false).r, ink(true).r);
    }
}
