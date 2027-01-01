//! A receiver's own row: its Output without its Surfaces, by a drop among the Outputs or in the empty space and by
//! the menu; the receiver asked first when it isn't fetched, and why there is no Output; and Return on the row.
use super::discovery::{Event, Found, SERVICE};
use super::drop_tests::age;
use super::stub::{Reply as StubReply, Stub};
use super::tests::{add, app_of, app_with, browser, drive, drop_on, host_port, node, project};
use super::tests::{assert_went_to, run, send, serve, track};
use super::*;
use crate::browser::{Action as BrowserAction, DropTarget, Item};
use crate::context_menu::{Entry, MenuTarget};
use std::net::Ipv4Addr;

/// The set's Outputs, each as "name host:port".
fn outputs(app: &App) -> Vec<String> {
    let outputs = app.project().outputs.iter();
    outputs
        .map(|output| {
            let to = output.destination().unwrap();
            format!("{} {}:{}", output.name, to.host, to.port)
        })
        .collect()
}

fn status(app: &App) -> &str {
    app.status.message().unwrap_or_default()
}

fn root(id: ServerId) -> Item {
    Item::Node(node(id, "/"))
}

/// A stub found on the network as bopOS, and never asked.
fn found(app: &mut App, stub: &Stub) -> ServerId {
    let address = host_port(stub);
    let port = address.rsplit_once(':').unwrap().1.parse().unwrap();
    let event = Event::Found(Found {
        fullname: format!("bopOS.{SERVICE}"),
        name: "bopOS".to_owned(),
        address: Ipv4Addr::LOCALHOST,
        advertised: vec![Ipv4Addr::LOCALHOST],
        port,
    });
    let _ = send(app, Action::Discovered(event));
    app.receivers.servers().last().unwrap().id
}

/// The place that lights and the words beside the pointer while the server's row is held over `target`.
fn promised(app: &App, id: ServerId, target: DropTarget) -> (Option<DropTarget>, String) {
    match crate::browser::landing::landing(app, &root(id), target) {
        Ok(landing) => (
            landing.mark(),
            landing.words(app.project(), &label(app, &node(id, "/"))),
        ),
        Err(refused) => (None, refused),
    }
}

/// Add as Output in the menu on the server's row: whether it is on, its Info View line, and its message.
fn menu_item(app: &mut App, id: ServerId) -> (bool, String, Message) {
    let row = node(id, "/");
    let _ = send(app, Action::Menu(row.clone()));
    let entries = crate::context_menu::current_entries(app, MenuTarget::Receiver(row));
    let Some(Entry::Command {
        label: "Add as Output",
        enabled,
        message,
        subject: Some(subject),
        ..
    }) = entries.last()
    else {
        panic!("no Add as Output: {entries:?}")
    };
    let line = info_lines(&app.receivers, subject)[0].0.clone();
    (*enabled, line, message.clone())
}

fn by_menu(app: &mut App, id: ServerId) {
    let (enabled, _, message) = menu_item(app, id);
    assert!(enabled);
    let task = crate::update::update(app, message);
    drive(app, task, true);
    assert_eq!(app.menu_target(), None, "the menu closes");
}

fn undo(app: &mut App) {
    let _ = crate::undo::update(app, crate::undo::Step::Undo);
}

fn select(app: &mut App, name: &str) {
    let id = track(app, name);
    let select = crate::grid::Action::SelectTrack(id, false);
    let _ = crate::update::update(app, Message::Grid(select));
}

/// Over another Output, the space beside them, the empty space right of the tracks and by the menu: the Output is
/// added, or gone to when it is there, and nothing is imported or routed.
#[test]
fn a_receivers_own_row_adds_its_output_and_imports_nothing() {
    for way in ["an Output", "the Outputs", "the empty space", "the menu"] {
        let stub = serve();
        let mut set = project(&["A"]);
        let edit = ProjectEdit::AddOutput {
            name: "Stage".into(),
            host: "127.0.0.1".into(),
            port: 9200,
        };
        qtable_engine::edit::apply(&mut set, edit).unwrap();
        let mut app = app_of(set);
        let id = add(&mut app, &host_port(&stub));
        app.chrome.outputs_open = false;
        let before = app.project().clone();
        let target = match way {
            "an Output" => Some(DropTarget::Column(before.outputs[0].id)),
            "the Outputs" => Some(DropTarget::Outputs),
            "the empty space" => Some(DropTarget::Empty),
            _ => None,
        };
        let act = |app: &mut App| match target {
            Some(target) => drop_on(app, root(id), target),
            None => by_menu(app, id),
        };
        if let Some(target) = target {
            let new = (Some(DropTarget::Outputs), "New Output: bopOS".to_owned());
            assert_eq!(promised(&app, id, target), new, "{way}");
        }
        act(&mut app);
        let there = ["Stage 127.0.0.1:9200", "bopOS 127.0.0.1:9000"];
        assert_eq!(outputs(&app), there, "{way}");
        assert_eq!(app.project().tracks, before.tracks, "{way}: none routed");
        assert_eq!(app.project().definitions, before.definitions, "{way}");
        assert_eq!(status(&app), "Added the Output bopOS (127.0.0.1:9000)");
        let output = app.project().outputs[1].id;
        assert_went_to(&app, output, way);
        assert!(app.chrome.outputs_open, "{way}");

        // Again: the one there is gone to.
        select(&mut app, "A");
        if let Some(target) = target {
            let go = (
                Some(DropTarget::Column(output)),
                "Go to Output: bopOS".to_owned(),
            );
            assert_eq!(promised(&app, id, target), go, "{way}");
        }
        let revision = app.project_revision();
        act(&mut app);
        assert_eq!(app.project_revision(), revision, "{way}");
        assert_went_to(&app, output, way);
        assert_eq!(status(&app), "bopOS (127.0.0.1:9000) is there already");
        undo(&mut app);
        assert_eq!(app.project().outputs, before.outputs, "{way}: one step");
    }
}

/// An import sends to the Output the row made, whichever comes first, and the row goes to the one an import made.
#[test]
fn an_import_and_the_row_find_the_same_output() {
    for import_first in [false, true] {
        let stub = serve();
        let mut app = app_with(&["A"]);
        let id = add(&mut app, &host_port(&stub));
        let a = track(&app, "A");
        let mut places = [DropTarget::Outputs, DropTarget::Column(a)];
        if import_first {
            places.reverse();
        }
        for place in places {
            drop_on(&mut app, root(id), place);
            assert_eq!(outputs(&app), ["bopOS 127.0.0.1:9000"], "{import_first}");
        }
        let set = app.project();
        assert_eq!(set.track(a).unwrap().devices.len(), 1, "imported whole");
        assert!(set.resolved_route(a).contains(&set.outputs[0].id));
    }
}

/// Only the server's own row: a node among the Outputs still needs a track, and its menu has no such item.
#[test]
fn a_node_inside_the_receiver_is_no_output() {
    let stub = serve();
    let mut app = app_with(&["A"]);
    let id = add(&mut app, &host_port(&stub));
    let before = app.project().clone();
    let strings = node(id, "/strings");
    drop_on(&mut app, Item::Node(strings.clone()), DropTarget::Outputs);
    assert_eq!(*app.project(), before);
    assert_eq!(status(&app), "No track here: drop on a track");
    let _ = send(&mut app, Action::Menu(strings.clone()));
    let entries = crate::context_menu::current_entries(&app, MenuTarget::Receiver(strings));
    assert_eq!(entries.len(), ImportKind::ALL.len());
}

/// One not fetched yet is asked, and the Output is added when it answers: new, or the one the set has. Its row
/// stays shut.
#[test]
fn a_receiver_not_fetched_yet_is_asked_first() {
    for menu in [false, true] {
        let stub = serve();
        let mut app = app_with(&["A"]);
        let id = found(&mut app, &stub);
        let promise = promised(&app, id, DropTarget::Empty);
        let add_as = "Add as Output: bopOS".to_owned();
        assert_eq!(promise, (Some(DropTarget::Outputs), add_as));
        let (_, line, _) = menu_item(&mut app, id);
        assert_eq!(line, "Not fetched: it is asked for its address first");
        app.close_overlay();
        let before = app.project().clone();
        assert!(stub.request_lines().is_empty());
        let act = |app: &mut App| match menu {
            true => by_menu(app, id),
            false => drop_on(app, root(id), DropTarget::Empty),
        };
        act(&mut app);
        assert_eq!(stub.request_lines().len(), 2, "the tree and HOST_INFO");
        assert_eq!(outputs(&app), ["bopOS 127.0.0.1:9000"]);
        assert_eq!(app.project().tracks, before.tracks);
        assert_eq!(status(&app), "Added the Output bopOS (127.0.0.1:9000)");
        let server = app.receivers.server(id).unwrap();
        assert!(!server.open && !server.is_fetching() && server.namespace.is_some());

        // Another that sends there too is asked in its turn, and goes to the Output there is.
        let twin = serve();
        let id = add_unasked(&mut app, &twin);
        let revision = app.project_revision();
        drop_on(&mut app, root(id), DropTarget::Outputs);
        assert_eq!(app.project_revision(), revision);
        assert_eq!(status(&app), "bopOS (127.0.0.1:9000) is there already");
    }
}

/// A typed server whose first fetch never came back.
fn add_unasked(app: &mut App, stub: &Stub) -> ServerId {
    let _ = send(app, Action::AddressChanged(host_port(stub)));
    let _ = send(app, Action::Add);
    app.receivers.servers().last().unwrap().id
}

/// While it is being asked the status bar says so. One being opened as the drop lands opens all the same.
#[test]
fn a_drop_while_the_row_is_opening_leaves_it_open() {
    let stub = serve();
    let mut app = app_with(&["A"]);
    let id = found(&mut app, &stub);
    let opening = send(&mut app, Action::Toggle(id));
    let asked = add_output(&mut app, id);
    assert_eq!(status(&app), "Asking bopOS for its address…");
    run(&mut app, opening);
    assert!(app.project().outputs.is_empty(), "the later ask's reply");
    drive(&mut app, asked, true);
    assert_eq!(outputs(&app), ["bopOS 127.0.0.1:9000"]);
    assert!(app.receivers.server(id).unwrap().open);
}

/// One that doesn't answer changes nothing, and the status bar says what came of it.
#[test]
fn a_receiver_that_does_not_answer_adds_nothing_and_says_so() {
    let stub = serve();
    stub.reply("/", StubReply::Status(500, "Internal Server Error"));
    let mut app = app_with(&["A"]);
    let id = found(&mut app, &stub);
    let before = app.project().clone();
    drop_on(&mut app, root(id), DropTarget::Outputs);
    assert_eq!(*app.project(), before);
    let said = status(&app);
    assert!(
        said.starts_with("Can't read the receiver at")
            && said.ends_with("so bopOS wasn't added as an Output"),
        "{said}"
    );
    let server = app.receivers.server(id).unwrap();
    assert!(!server.open && !server.is_fetching());

    // A typed one that never answered leaves the list too, its text back in the field.
    let typed = Stub::start();
    typed.reply("/", StubReply::Status(500, "Internal Server Error"));
    let id = add_unasked(&mut app, &typed);
    drop_on(&mut app, root(id), DropTarget::Outputs);
    assert!(app.receivers.server(id).is_none());
    assert_eq!(app.receivers.address, host_port(&typed));
    assert!(status(&app).ends_with("wasn't added as an Output"));
}

/// One that names no address qtable can send to is refused with the mapping's reason: when it answers, while it is
/// held, on the drop, and in its menu.
#[test]
fn a_receiver_with_no_udp_address_is_refused_with_the_reason() {
    let tcp = r#"{"NAME":"Desk","OSC_PORT":9000,"OSC_TRANSPORT":"TCP"}"#;
    let port = r#"{"NAME":"Desk","OSC_PORT":70000}"#;
    let cases = [
        (
            Some(tcp),
            "Can't add Desk as an Output: the receiver asks for TCP, which qtable does not send",
        ),
        (
            Some(port),
            "Can't add Desk as an Output: the receiver names a destination qtable cannot send to: \
             OSC_PORT 70000 is outside 1–65535",
        ),
        (
            None,
            "Can't add bopOS as an Output: no HOST_INFO answer, so no destination",
        ),
    ];
    for (host_info, why) in cases {
        let stub = serve();
        let tree = r#"{"FULL_PATH":"/","CONTENTS":{"a":{"FULL_PATH":"/a","TYPE":"f","ACCESS":3}}}"#;
        stub.serve_server(tree, host_info.unwrap_or("{}"));
        if host_info.is_none() {
            stub.reply("/?HOST_INFO", StubReply::Status(404, "Not Found"));
        }
        let mut app = app_with(&["A"]);
        let id = found(&mut app, &stub);
        let before = app.project().clone();
        drop_on(&mut app, root(id), DropTarget::Empty);
        assert_eq!(status(&app), why, "once it has answered");
        assert_eq!(promised(&app, id, DropTarget::Empty), (None, why.into()));
        app.status.clear_transient();
        drop_on(&mut app, root(id), DropTarget::Outputs);
        assert_eq!(status(&app), why, "at once");
        let (enabled, line, _) = menu_item(&mut app, id);
        assert_eq!((enabled, line.as_str()), (false, why));
        assert_eq!(*app.project(), before);
    }
}

/// An Output can be had of a receiver nothing imports from.
#[test]
fn a_receiver_with_nothing_to_import_still_has_an_output() {
    let stub = Stub::start();
    let host_info = r#"{"NAME":"Desk","OSC_PORT":9000}"#;
    stub.serve_server(r#"{"FULL_PATH":"/","CONTENTS":{}}"#, host_info);
    let mut app = app_with(&["A"]);
    let id = add(&mut app, &host_port(&stub));
    drop_on(&mut app, root(id), DropTarget::Empty);
    assert_eq!(outputs(&app), ["Desk 127.0.0.1:9000"]);
}

/// Another set opened before the reply gets no Output from the drop on the last one.
#[test]
fn an_output_waited_for_is_not_added_to_the_next_set() {
    let stub = serve();
    let mut app = app_with(&["A"]);
    let id = found(&mut app, &stub);
    let asked = add_output(&mut app, id);
    app.reset_for_project();
    drive(&mut app, asked, true);
    assert!(app.receivers.server(id).unwrap().namespace.is_some());
    assert!(app.project().outputs.is_empty());
}

/// Nor do the Surfaces of a drop that waited for the values reported now, on a track or in one of their own.
#[test]
fn an_import_waited_for_is_not_added_to_the_next_set() {
    for new in [false, true] {
        let stub = serve();
        let mut app = app_with(&["A"]);
        let id = add(&mut app, &host_port(&stub));
        age(&mut app, id);
        let onto = if new {
            Onto::NewTrack
        } else {
            let track = track(&app, "A");
            Onto::Track { track, at: None }
        };
        let asked = import(&mut app, &node(id, "/"), onto, ImportKind::Absolute);
        assert!(app.receivers.server(id).unwrap().is_fetching());
        // The next set has a track of the same id.
        let next = Command::LoadProject(project(&["Other"]));
        app.engine.execute(next).unwrap();
        app.reset_for_project();
        let before = app.project().clone();
        drive(&mut app, asked, true);
        assert!(!app.receivers.server(id).unwrap().is_fetching());
        assert_eq!(*app.project(), before, "a new track: {new}");
    }
}

fn press_return(app: &mut App, repeat: bool) {
    app.focus = crate::focus::Focus::Browser;
    app.chrome.browser_open = true;
    let task = crate::update::update(
        app,
        Message::KeyPressed {
            key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
            modifiers: iced::keyboard::Modifiers::NONE,
            repeat,
            ignored: true,
        },
    );
    drive(app, task, true);
}

/// Return on the server's row does what a double-click there does, whether it is not fetched, open or shut, and
/// imports nothing (decided 2026-12-31). Held down, it does it once.
#[test]
fn return_on_a_receivers_own_row_opens_or_closes_it_as_a_double_click_does() {
    let clock = crate::gesture_clock::test::Clock::new();
    for double_click in [false, true] {
        let stub = serve();
        let mut app = app_with(&["A"]);
        let id = found(&mut app, &stub);
        select(&mut app, "A");
        let before = app.project().clone();
        let act = |app: &mut App| {
            if double_click {
                clock.advance(Duration::from_secs(1));
                for _ in 0..2 {
                    browser(app, BrowserAction::Press(root(id)));
                    browser(app, BrowserAction::Release);
                }
            } else {
                app.browser.selected = Some(root(id));
                press_return(app, false);
                press_return(app, true);
            }
            let server = app.receivers.server(id).unwrap();
            assert_eq!(*app.project(), before, "nothing imported");
            (server.open, stub.request_lines().len())
        };
        assert_eq!(act(&mut app), (true, 2), "not fetched: asked, and open");
        assert_eq!(act(&mut app), (false, 2), "open: shut");
        assert_eq!(act(&mut app), (true, 4), "shut: asked again, and open");
    }
}
