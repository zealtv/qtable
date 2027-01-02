//! The Receivers section's rows: the address field under the heading (decided 2026-12-09: at the
//! end of the list it sat below an open receiver's rows, out of sight), then one row per server
//! and its open namespace.
//! Built like the built-in devices' rows above it, so the Browser reads as one list.
use super::*;
use crate::browser::Item;
use crate::browser::tree_row::{self, DISCLOSURE, INDENT, TreeRow};
use crate::control::help::Help;
use crate::control::{SizeRole, Text};
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{Control, ControlId};
use crate::info::{Id, Subject};
use crate::style::detail;
use iced::widget::{Space, column, container, mouse_area, row, text};
use iced::{Alignment, Element, Length};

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
    if state.servers().is_empty() && state.apps().next().is_none() {
        rows = rows.push(
            container(
                text("No receivers found")
                    .size(detail::TEXT_SIZE)
                    .color(app.theme.label_ink)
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
    for osc in state.apps() {
        rows = rows.push(app_row_view(app, osc));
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
                width: theme.pixels.line(1.0),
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
    let chosen = app.browser.selected.as_ref() == Some(&Item::Node(node.clone()));
    // A node that makes no entry reads dim; a server not yet fetched reads as usual.
    let dim = found.is_some_and(|found| found.entries == 0);
    let ink = TreeRow::ink(app, chosen, dim);
    let (depth, open, container_row) = match (is_server, found) {
        (true, _) => (0, server.open, true),
        (false, Some(found)) => (
            found.depth,
            namespace.is_some_and(|namespace| namespace.is_open(&found.address)),
            found.container,
        ),
        (false, None) => (0, false, false),
    };
    let opens = container_row.then(|| {
        let toggle = if is_server {
            Message::Receivers(Action::Toggle(node.server))
        } else {
            Message::Receivers(Action::Expand(node.clone()))
        };
        (open, toggle)
    });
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
    let aside = row![
        chip(app, &node, found),
        text(aside)
            .size(detail::TEXT_SIZE)
            .color(if chosen { ink } else { theme.label_ink })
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
    tree_row::view(
        app,
        TreeRow {
            depth,
            opens,
            name,
            words: None,
            aside: Some(aside.into()),
            chosen,
            dim,
            press: Message::Browser(crate::browser::Action::Press(Item::Node(node.clone()))),
            menu: Some(Message::Receivers(Action::Menu(node))),
        },
    )
    .info_about(id, subject, Message::Info)
}

/// The row of an app that takes OSC and serves no namespace: a server's row without its ▶.
fn app_row_view<'a>(app: &'a App, osc: &'a super::apps::OscApp) -> Element<'a, Message> {
    let item = Item::App(osc.id.clone());
    let chosen = app.browser.selected.as_ref() == Some(&item);
    let aside = text(osc.endpoint())
        .size(detail::TEXT_SIZE)
        .color(if chosen {
            TreeRow::ink(app, chosen, false)
        } else {
            app.theme.label_ink
        })
        .wrapping(text::Wrapping::None);
    tree_row::view(
        app,
        TreeRow {
            depth: 0,
            opens: None,
            name: osc.name.clone(),
            words: None,
            aside: Some(aside.into()),
            chosen,
            dim: false,
            press: Message::Browser(crate::browser::Action::Press(item)),
            menu: Some(Message::Receivers(Action::AppMenu(osc.id.clone()))),
        },
    )
    .info_about(
        Id::ReceiverApp,
        Subject::ReceiverApp(osc.id.clone()),
        Message::Info,
    )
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
                width: theme.pixels.line(1.0),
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
            .color(theme.label_ink)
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
