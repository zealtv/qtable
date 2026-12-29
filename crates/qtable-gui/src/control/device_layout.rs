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
        (true, _) => theme.selection_ink,
        (false, true) => theme.path_parent,
        (false, false) => theme.text_disabled,
    }
}

/// A cell title in `ink`, `height` tall and, for an owner that takes a variable, its mark at the
/// right. The title fills what the mark leaves and is cut short there, so the mark is always whole
/// and the line keeps its size.
pub(crate) fn marked_title<'a, M: 'a>(
    ink: iced::Color,
    label: String,
    height: f32,
    mark: Option<Element<'a, M>>,
) -> Element<'a, M> {
    let title = text(label).size(detail::TEXT_SIZE).color(ink);
    let title = container(title.wrapping(text::Wrapping::None))
        .width(Length::Fill)
        .height(height)
        .align_y(iced::alignment::Vertical::Center)
        .clip(true);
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
    let strip = Some(theme.device_title_background);
    cell(theme, title, strip, width, height, body, selected)
}

/// A cell of `size` without a strip: the name stands on the cell's own ground, over its content, on a
/// line as high.
pub(crate) fn named_cell<'a, M: 'a>(
    theme: Theme,
    name: Element<'a, M>,
    size: iced::Size,
    body: Option<Element<'a, M>>,
    selected: bool,
) -> Element<'a, M> {
    cell(theme, name, None, size.width, size.height, body, selected)
}

fn cell<'a, M: 'a>(
    theme: Theme,
    title: Element<'a, M>,
    strip: Option<iced::Color>,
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
                background: strip.map(Into::into),
                border: strip_border(crate::style::detail::CORNER_CELL),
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
    framed(theme, cell.into(), width, height, selected)
}

/// The edge and ground of a cell round `content`, which brings its own padding.
pub(crate) fn framed<'a, M: 'a>(
    theme: Theme,
    content: Element<'a, M>,
    width: f32,
    height: impl Into<Length>,
    selected: bool,
) -> Element<'a, M> {
    container(content)
        .width(width)
        .height(height)
        .padding(theme.pixels.line(detail::DEVICE_CELL_EDGE))
        .style(move |_| container::Style {
            background: Some(theme.detail_view_background.into()),
            border: if selected {
                theme.selected_edge(detail::CORNER_CELL)
            } else {
                iced::Border {
                    color: theme.rule_ink(Level::Group),
                    width: theme.pixels.line(detail::DEVICE_CELL_EDGE),
                    radius: detail::CORNER_CELL.into(),
                }
            },
            ..Default::default()
        })
        .into()
}

/// The line at the foot of a device's face, on a display as wide as the face.
pub(crate) fn foot<'a, M: 'a>(theme: Theme, line: impl Into<Element<'a, M>>) -> Element<'a, M> {
    container(line)
        .width(Length::Fill)
        .height(FOOT_HEIGHT)
        .align_y(iced::alignment::Vertical::Center)
        .clip(true)
        .style(move |_| container::Style {
            background: Some(theme.field_background.into()),
            border: iced::Border {
                radius: crate::style::detail::CORNER_CELL.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

/// Lower than a control, so that it stands clear of what is over it (decided 2026-12-28).
pub(crate) const FOOT_HEIGHT: f32 = 16.0;

/// The height of a heading and its rule.
pub(crate) const HEADING_HEIGHT: f32 = detail::DEVICE_HEADING_ROW + detail::DEVICE_CELL_EDGE;

/// A section's heading on `width`: dim text, cut short where it is longer, over a 1 px rule.
pub(crate) fn heading<'a, M: 'a>(theme: Theme, label: &str, width: f32) -> Element<'a, M> {
    use super::measure::{Face, fit_ellipsis_kept};
    let face = Face::canvas(detail::HEADING_TEXT_SIZE as f32);
    heading_line(theme, fit_ellipsis_kept(label, width, face))
}

fn heading_line<'a, M: 'a>(theme: Theme, label: impl text::IntoFragment<'a>) -> Element<'a, M> {
    heading_band(theme, heading_text(theme, label))
}

/// A heading's words: small and dim, on one line.
pub(crate) fn heading_text<'a>(
    theme: Theme,
    label: impl text::IntoFragment<'a>,
) -> iced::widget::Text<'a> {
    text(label)
        .size(detail::HEADING_TEXT_SIZE)
        .color(theme.label_ink)
        .wrapping(text::Wrapping::None)
}

/// A heading of any `words`, on their 1 px rule.
pub(crate) fn heading_band<'a, M: 'a>(
    theme: Theme,
    words: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    // The rule may take a little more than its point, and the two stay as high.
    let rule = theme.pixels.line(detail::DEVICE_CELL_EDGE);
    column![
        container(words)
            .height(HEADING_HEIGHT - rule)
            .align_y(iced::alignment::Vertical::Center),
        rule_sized(
            &theme,
            Axis::Horizontal,
            Level::Group,
            detail::DEVICE_CELL_EDGE
        ),
    ]
    .into()
}

/// A section heading over a run of rows: dim text, a 1 px rule, then the gap to the rows.
pub(crate) fn section_heading<'a, M: 'a>(
    theme: Theme,
    label: impl text::IntoFragment<'a>,
    content: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    column![
        heading_line(theme, label),
        iced::widget::Space::new().height(detail::DEVICE_HEADING_GAP),
        content.into(),
    ]
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heading_height_keeps_the_face_geometry() {
        assert_eq!(detail::DEVICE_HEADING, 15.0);
        assert_eq!(detail::DEVICE_SCROLL_GUTTER, 4.0);
    }

    #[test]
    fn title_ink_follows_the_owner_state() {
        let theme = crate::control::LIVE_DARK;
        assert_eq!(title_ink(theme, true), theme.control_foreground);
        assert_eq!(title_ink(theme, false), theme.text_disabled);
    }

    /// Told apart from the strip or the cell's ground it stands on, and lit from dim, whatever the
    /// owner's state.
    #[test]
    fn a_variable_mark_reads_on_its_ground_lit_and_dim() {
        let theme = crate::control::LIVE_DARK;
        let grounds = [theme.device_title_background, theme.detail_view_background];
        let cases = grounds.map(|ground| [(ground, true), (ground, false)]);
        for (ground, enabled) in cases.into_iter().flatten() {
            let contrast = |ink: iced::Color| {
                let (a, b) = (ink.relative_luminance(), ground.relative_luminance());
                (a.max(b) + 0.05) / (a.min(b) + 0.05)
            };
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
}
