//! One row of the Browser's trees, the devices' and the receivers' alike: a 20 px line stepped in
//! by its depth, a ▶ where there is something to open, its name, and what stands at its right.
use crate::app::App;
use crate::messages::Message;
use crate::style::detail;
use iced::widget::{Space, container, mouse_area, row, text};
use iced::{Alignment, Element, Length};

/// A row's height.
pub(super) const HEIGHT: f32 = 20.0;
/// How far each level steps in.
pub(super) const INDENT: f32 = 10.0;
/// The width of a row's ▶ or ▼.
pub(super) const DISCLOSURE: f32 = 12.0;

pub(super) struct TreeRow<'a> {
    pub depth: usize,
    /// For a row that opens: whether it is open, and what a click on its triangle sends.
    pub opens: Option<(bool, Message)>,
    pub name: String,
    /// What stands at the right edge, after the name.
    pub aside: Option<Element<'a, Message>>,
    pub chosen: bool,
    /// Whether it reads dim: nothing it could load.
    pub dim: bool,
    pub press: Message,
    pub menu: Option<Message>,
}

impl TreeRow<'_> {
    /// A chosen row takes the selection's ink, dim or not: grey on the selection reads poorly,
    /// and the Info View says why a dim row is dim.
    pub(super) fn ink(app: &App, chosen: bool, dim: bool) -> iced::Color {
        if chosen {
            app.theme.control_on_foreground
        } else if dim {
            app.theme.text_disabled
        } else {
            app.theme.control_foreground
        }
    }
}

pub(super) fn view<'a>(app: &App, of: TreeRow<'a>) -> Element<'a, Message> {
    let theme = app.theme;
    let ink = TreeRow::ink(app, of.chosen, of.dim);
    let disclosure: Element<'a, Message> = match of.opens {
        Some((open, toggle)) => mouse_area(
            container(
                text(if open { "▼" } else { "▶" })
                    .size(detail::COMPACT_TEXT_SIZE)
                    .color(ink),
            )
            .width(DISCLOSURE)
            .align_x(iced::alignment::Horizontal::Center),
        )
        .on_press(toggle)
        .interaction(iced::mouse::Interaction::Pointer)
        .into(),
        None => Space::new().width(DISCLOSURE).into(),
    };
    let content = row![
        Space::new().width(INDENT * of.depth as f32),
        disclosure,
        text(of.name)
            .size(detail::TEXT_SIZE)
            .color(ink)
            .wrapping(text::Wrapping::None),
        Space::new().width(Length::Fill),
    ]
    .push(of.aside)
    .spacing(2)
    .align_y(Alignment::Center);
    let chosen = of.chosen;
    let area = mouse_area(
        container(content)
            .padding([2, 4])
            .width(Length::Fill)
            .height(HEIGHT)
            .clip(true)
            .style(move |_| iced::widget::container::Style {
                background: chosen.then_some(theme.selection_background.into()),
                ..Default::default()
            }),
    )
    .on_press(of.press)
    .interaction(iced::mouse::Interaction::Pointer);
    match of.menu {
        Some(menu) => area.on_right_press(menu),
        None => area,
    }
    .into()
}
