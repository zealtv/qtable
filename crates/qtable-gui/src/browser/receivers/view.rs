//! The Receivers section's rows: the address field under the heading (decided 2026-12-09: at the
//! end of the list it sat below an open receiver's rows, out of sight), then one row per server
//! and its open namespace.
//! Built like the built-in devices' rows above it, so the Browser reads as one list.
use super::*;
use crate::browser::Item;
use crate::control::help::Help;
use crate::control::{SizeRole, Text};
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{Control, ControlId};
use crate::info::{Id, Subject};
use crate::style::detail;
use iced::widget::{Space, column, container, mouse_area, row, text};
use iced::{Alignment, Element, Length};

/// How far each level of the namespace steps in.
const INDENT: f32 = 10.0;
/// The width of a row's ▶ or ▼.
const DISCLOSURE: f32 = 12.0;
/// The side of a form row's tick box.
const TICK: f32 = 9.0;

/// The iced id of the address field, so a capture or a test can find it.
pub(crate) fn address_input_id() -> iced::widget::Id {
    iced::widget::Id::from("receiver-address")
}

/// The section's body: the address field, then the rows.
pub(crate) fn view(app: &App) -> Element<'_, Message> {
    let state = &app.receivers;
    let mut rows = column![
        address_field(app),
        Space::new().height(detail::DEVICE_HEADING_GAP)
    ];
    if state.servers().is_empty() {
        rows = rows.push(
            container(
                text("No OSCQuery servers found")
                    .size(detail::TEXT_SIZE)
                    .color(app.theme.text_disabled)
                    .wrapping(text::Wrapping::None),
            )
            .padding([2, 4])
            .height(20)
            .clip(true),
        );
    }
    for node in state.rows() {
        let forms = form_count(state, &node);
        rows = rows.push(row_view(app, node.clone()));
        for at in 0..forms {
            rows = rows.push(form_row_view(app, node.clone(), at));
        }
    }
    rows.into()
}

/// How many form rows show under `node`: its overloads, once its chip is clicked.
fn form_count(state: &State, node: &NodeRef) -> usize {
    state
        .node(node)
        .filter(|(_, namespace, found)| found.depth > 0 && namespace.forms_shown(&found.address))
        .map_or(0, |(_, namespace, found)| {
            namespace.overloads(&found.address).len()
        })
}

fn address_field(app: &App) -> Element<'_, Message> {
    app.controls().text(
        Control::new(
            ControlId::action(View::Browser, "receiver-address", ControlOwner::Song),
            Id::ReceiverAddress,
            Text {
                placeholder: "host:port".into(),
            },
        )
        .role(SizeRole::Fill)
        .input_id(Some(address_input_id())),
        &app.receivers.address,
        |address| Message::Receivers(Action::AddressChanged(address)),
        Message::Receivers(Action::Add),
    )
}

/// The chip beside a node's type that counts its other forms: the number of them, or, once some
/// are ticked, "+ticked of number" lit like a toggle. Clicking it lists them. A node with none
/// shows no chip.
fn chip<'a>(app: &'a App, node: &NodeRef, found: Option<&Node>) -> Element<'a, Message> {
    let theme = app.theme;
    let Some((namespace, found)) = app
        .receivers
        .server(node.server)
        .and_then(|server| server.namespace.as_ref())
        .zip(found)
        .filter(|(_, found)| found.depth > 0)
    else {
        return Space::new().into();
    };
    let count = namespace.overloads(&found.address).len();
    if count == 0 {
        return Space::new().into();
    }
    let ticked = namespace.ticks_at(&found.address);
    let shown = namespace.forms_shown(&found.address);
    let label = if ticked > 0 {
        format!("+{ticked} of {count}")
    } else {
        count.to_string()
    };
    let (fill, ink) = if ticked > 0 {
        (theme.chosen_default, theme.control_on_foreground)
    } else if shown {
        (theme.control_background, theme.control_foreground)
    } else {
        (theme.control_background, theme.text_disabled)
    };
    mouse_area(
        container(
            text(label)
                .size(detail::COMPACT_TEXT_SIZE)
                .color(ink)
                .wrapping(text::Wrapping::None),
        )
        .padding([0, 4])
        .style(move |_| iced::widget::container::Style {
            background: Some(fill.into()),
            border: iced::Border {
                color: theme.control_contrast_frame,
                width: 1.0,
                radius: 2.0.into(),
            },
            ..Default::default()
        }),
    )
    .on_press(Message::Receivers(Action::Forms(node.clone())))
    .interaction(iced::mouse::Interaction::Pointer)
    .into()
}

/// One row: a server's, or a node's below it.
fn row_view(app: &App, node: NodeRef) -> Element<'_, Message> {
    let theme = app.theme;
    let state = &app.receivers;
    let Some(server) = state.server(node.server) else {
        return Space::new().into();
    };
    let namespace = server.namespace.as_ref();
    let found = namespace.and_then(|namespace| namespace.node(&node.address));
    let is_server = found.is_none_or(|found| found.depth == 0);
    let chosen = app.browser.selected.as_ref() == Some(&Item::Node(node.clone()))
        || app.browser.nodes.contains(&node);
    // A node that makes no entry reads dim; a server not yet fetched reads as usual.
    let dim = found.is_some_and(|found| found.entries == 0);
    // A chosen row takes the selection's ink, dim or not: grey on the selection reads poorly,
    // and the Info View says why a dim row is dim.
    let ink = if chosen {
        theme.control_on_foreground
    } else if dim {
        theme.text_disabled
    } else {
        theme.control_foreground
    };
    let (depth, open, container_row) = match (is_server, found) {
        (true, _) => (0, server.open, true),
        (false, Some(found)) => (
            found.depth,
            namespace.is_some_and(|namespace| namespace.is_open(&found.address)),
            found.container,
        ),
        (false, None) => (0, false, false),
    };
    let disclosure: Element<'_, Message> = if container_row {
        let glyph = if open { "▼" } else { "▶" };
        let toggle = if is_server {
            Message::Receivers(Action::Toggle(node.server))
        } else {
            Message::Receivers(Action::Expand(node.clone()))
        };
        mouse_area(
            container(text(glyph).size(detail::COMPACT_TEXT_SIZE).color(ink))
                .width(DISCLOSURE)
                .align_x(iced::alignment::Horizontal::Center),
        )
        .on_press(toggle)
        .interaction(iced::mouse::Interaction::Pointer)
        .into()
    } else {
        Space::new().width(DISCLOSURE).into()
    };
    let name = if is_server {
        server.name().to_owned()
    } else {
        found.map(|found| found.name.clone()).unwrap_or_default()
    };
    // The right-hand words: a server's address (or that it is being asked), a method's type,
    // a chosen container's entry count.
    let count = |entries: usize| match entries {
        1 => "1 entry".to_owned(),
        n => format!("{n} entries"),
    };
    let aside = match found {
        _ if is_server && server.is_fetching() => "Fetching…".to_owned(),
        Some(found) if chosen && (found.container || is_server) => count(found.entries),
        _ if is_server => server.endpoint.clone(),
        Some(found) => found.type_tag.clone().unwrap_or_default(),
        None => String::new(),
    };
    let content = row![
        Space::new().width(INDENT * depth as f32),
        disclosure,
        text(name)
            .size(detail::TEXT_SIZE)
            .color(ink)
            .wrapping(text::Wrapping::None),
        Space::new().width(Length::Fill),
        chip(app, &node, found),
        text(aside)
            .size(detail::TEXT_SIZE)
            .color(if chosen { ink } else { theme.text_disabled })
            .wrapping(text::Wrapping::None),
    ]
    .spacing(2)
    .align_y(Alignment::Center);
    let subject = if is_server {
        Subject::Receiver(node.server)
    } else {
        Subject::ReceiverNode(node.clone())
    };
    let id = if is_server {
        Id::ReceiverServer
    } else {
        Id::ReceiverNode
    };
    mouse_area(
        container(content)
            .padding([2, 4])
            .width(Length::Fill)
            .height(20)
            .clip(true)
            .style(move |_| iced::widget::container::Style {
                background: chosen.then_some(theme.selection_background.into()),
                ..Default::default()
            }),
    )
    .on_press(Message::Browser(crate::browser::Action::Press(Item::Node(
        node,
    ))))
    .interaction(iced::mouse::Interaction::Pointer)
    .info_about(id, subject, Message::Info)
}

/// The `at`th other form of a node, as a row under it: a tick, its type, the receiver's
/// description. A click ticks or unticks it. A form the mapping can't use reads dim and can't be
/// ticked; one that stands in as the node's own form reads ticked, and stays.
fn form_row_view(app: &App, node: NodeRef, at: usize) -> Element<'_, Message> {
    let theme = app.theme;
    let Some((_, namespace, found)) = app.receivers.node(&node) else {
        return Space::new().into();
    };
    let Some(overload) = namespace.overloads(&found.address).get(at) else {
        return Space::new().into();
    };
    let tickable = overload.tickable();
    let ticked = namespace.is_ticked(&found.address, overload);
    let stands_in = overload.status == qtable_engine::oscquery::FormStatus::Imported;
    let (box_fill, ink) = if ticked {
        (theme.chosen_default, theme.control_foreground)
    } else if stands_in {
        (theme.control_on_inactive, theme.control_foreground)
    } else if tickable {
        (theme.control_background, theme.control_foreground)
    } else {
        (theme.control_background, theme.text_disabled)
    };
    let tick = container(Space::new())
        .width(TICK)
        .height(TICK)
        .style(move |_| iced::widget::container::Style {
            background: Some(box_fill.into()),
            border: iced::Border {
                color: if tickable || stands_in {
                    theme.control_contrast_frame
                } else {
                    theme.text_disabled
                },
                width: 1.0,
                radius: 1.0.into(),
            },
            ..Default::default()
        });
    let content = row![
        Space::new().width(INDENT * (found.depth + 1) as f32),
        container(tick)
            .width(DISCLOSURE)
            .align_x(iced::alignment::Horizontal::Center),
        text(overload.form.clone().unwrap_or_else(|| "?".to_owned()))
            .size(detail::TEXT_SIZE)
            .color(ink)
            .wrapping(text::Wrapping::None),
        text(overload.description.clone())
            .size(detail::TEXT_SIZE)
            .color(theme.text_disabled)
            .wrapping(text::Wrapping::None),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    let area = mouse_area(
        container(content)
            .padding([2, 4])
            .width(Length::Fill)
            .height(20)
            .clip(true),
    );
    let area = if tickable {
        area.on_press(Message::Receivers(Action::Tick(node.clone(), at)))
            .interaction(iced::mouse::Interaction::Pointer)
    } else {
        area
    };
    area.info_about(
        Id::ReceiverForm,
        Subject::ReceiverForm(node, at),
        Message::Info,
    )
}
