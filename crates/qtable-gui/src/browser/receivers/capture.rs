//! Capture setup for the Receivers section (`tools/gui-capture.sh`):
//! `QTABLE_CAPTURE_RECEIVERS=<step>` opens the Browser and, from `open` on, starts a stub
//! receiver in this process serving `tests/fixtures/receivers.json` (NAME "bopOS", no OSC_IP, so
//! it sends to 127.0.0.1:9000), and drives the section through the same messages the user's
//! clicks and keys send, as far as the step goes:
//!
//! - `empty`: no server added yet, the address field under the heading;
//! - `discovery`: as `empty`, but the network search runs, so servers advertising `_oscjson._tcp`
//!   (bopOS, when it is running) appear as rows; every other step silences the search so a capture
//!   of the stub doesn't depend on what else is on the network;
//! - `apps`: the stub added, and beside it an app that takes OSC and serves no namespace (made up here,
//!   not on the network), its row chosen with the Info View on it;
//! - `app-menu`: as `apps`, with the menu a right-click on that row opens;
//! - `open`: the stub added and fetched, `/strings` and `/strings/p` opened, and the dim row
//!   `/strings/p/wide` chosen with its reason in the Info View;
//! - `server`: as `open`, with the server's row chosen and its grouped notices in the Info View;
//! - `drag`: `/strings` chosen and held mid-drag over the second track;
//! - `forms`: the chip of the node `QTABLE_CAPTURE_RECEIVER_NODE` names clicked, so its other forms
//!   list as rows (the stub has none: name a real receiver's node, such as bopOS's
//!   `/all/trig/gain`), with the Info View on the form `QTABLE_CAPTURE_RECEIVER_FORM` names (its
//!   place in the list, default 0);
//! - `imported`: on a set of three tracks with an Output already sending to 127.0.0.1:9000
//!   (its own, when no project is given), `/strings` dropped on the first track: the status bar
//!   reports the import and the Output it reused, and the new Surface shows;
//! - `menu`: the menu a right-click on `/brass` opens, with the Info View on the item
//!   `QTABLE_CAPTURE_RECEIVER_ITEM` names (`import`, `relative`, or `variable`, the default);
//! - `relative`, `variable`: as `imported`, but `/brass` by that menu's Import Relative, or Import
//!   Relative with Variable.
//!
//! To capture a real receiver instead of the stub, `QTABLE_CAPTURE_RECEIVER_ADDRESS=<host:port>`
//! names it, `QTABLE_CAPTURE_RECEIVER_OPEN=<address>,…` the containers to open (instead of
//! `/strings,/strings/p`) and `QTABLE_CAPTURE_RECEIVER_NODE=<address>` the node the step chooses,
//! holds or drops. The real receiver is only read: the import sends nothing. `QTABLE_CAPTURE_RECEIVER_TICK=<n>,<n>` ticks those of that node's other
//! forms (by place in its list) before the step runs, so `imported` drops them with the node.
//!
//! The stub lives for the process. Not saved: the set is the capture's own.
use super::*;
use crate::browser::Item;
use crate::info::{Id, Subject};

use super::stub;

/// The step asked for, if any.
pub(crate) fn step() -> Option<String> {
    std::env::var("QTABLE_CAPTURE_RECEIVERS").ok()
}

/// The receiver's `host:port`: the one named, else the stub's, starting it.
fn receiver_address() -> String {
    if let Ok(address) = std::env::var("QTABLE_CAPTURE_RECEIVER_ADDRESS") {
        return address;
    }
    let case = qtable_engine::oscquery::json::parse(
        include_str!("../../../tests/fixtures/receivers.json"),
        64,
    )
    .expect("the section's fixture is JSON");
    let stub = Box::leak(Box::new(stub::Stub::start()));
    stub.serve_server(
        &case.get("tree").expect("a tree").to_json_string(),
        &case.get("host_info").expect("HOST_INFO").to_json_string(),
    );
    stub.url().trim_start_matches("http://").to_owned()
}

fn send(app: &mut App, action: Action) {
    let _ = crate::update::update(app, Message::Receivers(action));
}

fn node(app: &App, address: &str) -> Option<NodeRef> {
    let server = app.receivers.servers().first()?.id;
    Some(NodeRef {
        server,
        address: address.to_owned(),
    })
}

/// The node the step works on: the one named, else the stub's `default`.
fn chosen(default: &str) -> String {
    std::env::var("QTABLE_CAPTURE_RECEIVER_NODE").unwrap_or_else(|_| default.to_owned())
}

/// Set the app up as `step` says, before the first frame.
pub(crate) fn apply(app: &mut App) {
    let Some(step) = step() else {
        return;
    };
    crate::sidebar::show(app, crate::sidebar::ColumnView::Browser);
    app.chrome.info_open = true;
    app.focus = crate::focus::Focus::Browser;
    if step == "empty" || step == "discovery" {
        return;
    }
    send(app, Action::AddressChanged(receiver_address()));
    // The add, then the fetch itself, blocking: the stub answers at once, and there is no
    // executor to wait on before the first frame. The section's own path (a thread and a task)
    // is tested.
    let _ = crate::update::update(app, Message::Receivers(Action::Add));
    let Some(server) = app.receivers.servers().first() else {
        return;
    };
    let (id, url) = (server.id, server.url.clone());
    let serial = app.receivers.serial;
    send(app, Action::Fetched(id, serial, fetch_now(&url)));
    if matches!(step.as_str(), "apps" | "app-menu" | "app-drag") {
        show_app(app, step == "app-menu");
        return;
    }
    let open = std::env::var("QTABLE_CAPTURE_RECEIVER_OPEN")
        .unwrap_or_else(|_| "/strings,/strings/p".to_owned());
    for address in open.split(',') {
        if let Some(node) = node(app, address.trim()) {
            send(app, Action::Expand(node));
        }
    }
    if let Ok(ticks) = std::env::var("QTABLE_CAPTURE_RECEIVER_TICK")
        && let Some(node) = node(app, &chosen("/strings"))
    {
        for at in ticks.split(',').filter_map(|n| n.trim().parse().ok()) {
            send(app, Action::Tick(node.clone(), at));
        }
    }
    match step.as_str() {
        "forms" => {
            let Some(node) = node(app, &chosen("/strings")) else {
                return;
            };
            send(app, Action::Forms(node.clone()));
            let at = std::env::var("QTABLE_CAPTURE_RECEIVER_FORM")
                .ok()
                .and_then(|n| n.trim().parse().ok())
                .unwrap_or(0);
            app.browser.selected = Some(Item::Node(node.clone()));
            app.info
                .show(Id::ReceiverForm, Subject::ReceiverForm(node, at));
        }
        "drag" => {
            if let Some(node) = node(app, &chosen("/strings")) {
                app.browser.selected = Some(Item::Node(node));
            }
        }
        "open" => {
            if let Some(node) = node(app, &chosen("/strings/p/wide")) {
                app.browser.selected = Some(Item::Node(node.clone()));
                app.info.show(Id::ReceiverNode, Subject::ReceiverNode(node));
            }
        }
        "server" => {
            if let Some(node) = node(app, "/") {
                app.browser.selected = Some(Item::Node(node));
                app.info.show(Id::ReceiverServer, Subject::Receiver(id));
            }
        }
        "imported" => {
            let Some(node) = node(app, &chosen("/strings")) else {
                return;
            };
            let Some(track) = app.project().tracks.first().map(|track| track.id) else {
                return;
            };
            app.browser.selected = Some(Item::Node(node.clone()));
            import_now(
                app,
                &node,
                Onto::Track { track, at: None },
                ImportKind::Absolute,
            );
        }
        "relative" | "variable" => {
            let (Some(node), Some(track)) = (
                node(app, &chosen("/brass")),
                app.project().tracks.first().map(|track| track.id),
            ) else {
                return;
            };
            app.browser.selected = Some(Item::Node(node.clone()));
            import_now(app, &node, Onto::Track { track, at: None }, kind(&step));
        }
        "menu" => {
            let Some(node) = node(app, &chosen("/brass")) else {
                return;
            };
            // Beside the tree, as a click on the row's name opens it.
            app.cursor = iced::Point::new(120.0, 312.0);
            send(app, Action::Menu(node.clone()));
            let item = std::env::var("QTABLE_CAPTURE_RECEIVER_ITEM");
            let kind = kind(item.as_deref().unwrap_or("variable"));
            app.info
                .show(kind.info(), Subject::ReceiverImport(node, kind));
        }
        _ => {}
    }
}

/// An app beside the stub's row, chosen, with its menu open when `menu`.
fn show_app(app: &mut App, menu: bool) {
    let address = std::net::Ipv4Addr::LOCALHOST;
    let known = &apps::KNOWN[0];
    let name = "Studio Mac - Video Mixer";
    let found = discovery::Found {
        fullname: format!("{name}.{}", known.service),
        name: name.to_owned(),
        address,
        advertised: vec![address],
        port: 7700,
    };
    // The stub's tree closed, so the two rows stand together.
    if let Some(id) = app.receivers.servers().first().map(|server| server.id) {
        app.receivers.show(id, false);
    }
    send(app, Action::Discovered(discovery::Event::App(known, found)));
    let Some(id) = app.receivers.apps().next().map(|osc| osc.id.clone()) else {
        return;
    };
    let info = if menu {
        app.cursor = iced::Point::new(120.0, 312.0);
        send(app, Action::AppMenu(id.clone()));
        Id::ReceiverAddOutput
    } else {
        app.browser.selected = Some(Item::App(id.clone()));
        Id::ReceiverApp
    };
    app.info.show(info, Subject::ReceiverApp(id));
}

/// The same beside a server found and not fetched, for a picture that asks nothing of a stub.
#[cfg(test)]
pub(crate) fn show_beside_a_server(app: &mut App, menu: bool) {
    let address = std::net::Ipv4Addr::LOCALHOST;
    let found = discovery::Found {
        fullname: format!("bopOS.{}", discovery::SERVICE),
        name: "bopOS".to_owned(),
        address,
        advertised: vec![address],
        port: 5552,
    };
    send(app, Action::Discovered(discovery::Event::Found(found)));
    show_app(app, menu);
}

/// The kind of import a step or `QTABLE_CAPTURE_RECEIVER_ITEM` names.
fn kind(name: &str) -> ImportKind {
    match name {
        "relative" => ImportKind::Relative,
        "variable" => ImportKind::Variable,
        _ => ImportKind::Absolute,
    }
}

/// The node `drag` holds over the grid, if that is the step.
pub(crate) fn held(app: &App) -> Option<Item> {
    match step().as_deref() {
        Some("drag") => node(app, &chosen("/strings")).map(Item::Node),
        Some("app-drag") => app.browser.selected.clone(),
        _ => None,
    }
}

/// The starting set for `imported`, `relative` and `variable`: three plain tracks and an Output already sending where the
/// stub's `HOST_INFO` points, so the import reuses it.
/// The other steps use the set given.
pub(crate) fn project() -> Option<qtable_engine::model::Project> {
    use qtable_engine::edit::{ProjectEdit, apply};
    let names: &[&str] = match step().as_deref() {
        Some("imported" | "relative" | "variable") => &["Strings", "Brass", "All"],
        _ => return None,
    };
    let mut project = qtable_engine::model::Project::default();
    for &name in names {
        apply(&mut project, ProjectEdit::AddTrack { name: name.into() }).ok()?;
    }
    apply(
        &mut project,
        ProjectEdit::AddOutput {
            name: "bopOS".into(),
            host: "127.0.0.1".into(),
            port: 9000,
        },
    )
    .ok()?;
    apply(
        &mut project,
        ProjectEdit::AddScene {
            at: 0,
            name: "Intro".into(),
        },
    )
    .ok()?;
    Some(project)
}
