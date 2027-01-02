//! The Browser's Receivers against a stub receiver: a stub HTTP server on 127.0.0.1 that serves a
//! fixture, so nothing real is asked. The engine's `plan` is the logic under test elsewhere; these
//! tests ask that the section fetches off the UI thread, shows the tree in place with what the
//! mapping made of it, and that a drop submits one plan's one edit for one node on one track.
use super::*;
use crate::browser::{Action as BrowserAction, DropTarget, Item};
use crate::info::Subject;
use iced::Point;
use iced::{Rectangle, Size};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::Engine;
use qtable_engine::model::{Project, TrackId};
use qtable_engine::oscquery::json;
use std::time::{Duration, Instant};

use super::stub::{Reply as StubReply, Stub};

/// The section's fixture: its `tree` and `host_info`, as the compact text a server would send.
fn fixture() -> (String, String) {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/receivers.json");
    let case = json::parse(&std::fs::read_to_string(path).unwrap(), 64).unwrap();
    (
        case.get("tree").unwrap().to_json_string(),
        case.get("host_info").unwrap().to_json_string(),
    )
}

pub(super) fn serve() -> Stub {
    let (tree, host_info) = fixture();
    let stub = Stub::start();
    stub.serve_server(&tree, &host_info);
    stub
}

/// A set with the named tracks and one scene.
pub(super) fn project(names: &[&str]) -> Project {
    let mut project = Project::default();
    for name in names {
        qtable_engine::edit::apply(
            &mut project,
            ProjectEdit::AddTrack {
                name: (*name).into(),
            },
        )
        .unwrap();
    }
    project
}

pub(super) fn app_of(project: Project) -> App {
    App::new(Engine::new(project).unwrap(), "120".into(), None)
}

pub(in crate::browser) fn app_with(names: &[&str]) -> App {
    app_of(project(names))
}

pub(in crate::browser) fn track(app: &App, name: &str) -> TrackId {
    app.project()
        .tracks
        .iter()
        .find(|t| t.name == name)
        .unwrap()
        .id
}

pub(super) fn send(app: &mut App, action: Action) -> Task<Message> {
    crate::update::update(app, Message::Receivers(action))
}

/// A Browser action, run to its end: a drop from an old tree asks the receiver again first.
pub(super) fn browser(app: &mut App, action: BrowserAction) {
    let task = crate::update::update(app, Message::Browser(action));
    drive(app, task, true);
}

/// Run `task` to its end, feeding each message it publishes back through the router. Waits for
/// work on other threads (a fetch) for a few seconds.
pub(super) fn run(app: &mut App, task: Task<Message>) {
    drive(app, task, false);
}

/// `run`, passing over the widget operations (focus checks) a Browser release also asks for
/// when `widgets` is set, since no window holds the widgets here.
pub(in crate::browser) fn drive(app: &mut App, task: Task<Message>, widgets: bool) {
    use iced::futures::{FutureExt, StreamExt};
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut pending = vec![task];
    while let Some(task) = pending.pop() {
        let Some(mut stream) = iced_runtime::task::into_stream(task) else {
            continue;
        };
        loop {
            match stream.next().now_or_never() {
                Some(Some(iced_runtime::Action::Output(message))) => {
                    pending.push(crate::update::update(app, message));
                }
                Some(Some(iced_runtime::Action::Widget(_))) if widgets => {}
                Some(Some(other)) => panic!("unexpected action: {other:?}"),
                Some(None) => break,
                None => {
                    assert!(Instant::now() < deadline, "the task never finished");
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }
}

/// Type `address` and press Return, waiting for the reply. The server's id.
pub(super) fn add(app: &mut App, address: &str) -> ServerId {
    let _ = send(app, Action::AddressChanged(address.to_owned()));
    let task = send(app, Action::Add);
    run(app, task);
    app.receivers.servers().last().expect("a server").id
}

pub(super) fn node(server: ServerId, address: &str) -> NodeRef {
    NodeRef {
        server,
        address: address.to_owned(),
    }
}

fn shown(app: &App) -> Vec<String> {
    app.receivers
        .rows()
        .into_iter()
        .map(|row| row.address)
        .collect()
}

/// Drag `item` from the Browser and drop it on `target`, through the window's own messages.
pub(super) fn drop_on(app: &mut App, item: Item, target: DropTarget) {
    app.cursor = Point::ORIGIN;
    browser(app, BrowserAction::Press(item));
    app.browser.geometry.borrow_mut().insert(
        "test",
        vec![(
            Rectangle::new(Point::new(100.0, 100.0), Size::new(100.0, 100.0)),
            target,
        )],
    );
    let _ = crate::update::update(app, Message::CursorMoved(Point::new(120.0, 120.0)));
    browser(app, BrowserAction::Release);
}

/// The Browser has gone to `output`: selected, its settings in the Detail View, and the keyboard still the Browser's.
pub(super) fn assert_went_to(app: &App, output: TrackId, way: &str) {
    let owner = Some(crate::selection::ColumnOwner::Track(output));
    assert_eq!(app.selection.owner, owner, "{way}");
    let detail = crate::view::detail_view(app);
    let texts = crate::browser::tests::rendered_texts_at(detail, Size::new(1400.0, 400.0));
    let name = &app.project().output(output).unwrap().name;
    assert!(
        texts.contains(name) && texts.iter().any(|text| text == "Throughput"),
        "{way}: {texts:?}"
    );
    assert_eq!(app.focus, crate::focus::Focus::Browser, "{way}");
}

pub(super) fn host_port(stub: &Stub) -> String {
    stub.url()
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_owned()
}

#[test]
fn a_typed_address_adds_a_server_and_fetches_it_off_the_ui_thread() {
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    let _ = send(&mut app, Action::AddressChanged(host_port(&stub)));
    let started = Instant::now();
    let task = send(&mut app, Action::Add);
    // Nothing was asked of the server on the UI thread: the request waits in the task.
    let server = &app.receivers.servers()[0];
    assert!(server.is_fetching() && server.namespace.is_none());
    assert!(stub.seen().is_empty(), "{:?}", stub.request_lines());
    assert!(started.elapsed() < Duration::from_millis(250));
    assert_eq!(
        app.receivers.address, "",
        "the field empties for the next one"
    );
    run(&mut app, task);
    let server = &app.receivers.servers()[0];
    assert!(!server.is_fetching() && server.open);
    assert_eq!(server.url, stub.url(), "host:port reads as an http URL");
    assert_eq!(server.name(), "bopOS", "the row takes HOST_INFO's NAME");
    assert_eq!(stub.request_lines().len(), 2, "the tree and HOST_INFO");

    // The same address again finds the server rather than adding a second.
    add(&mut app, &stub.url());
    assert_eq!(app.receivers.servers().len(), 1);
}

/// A typed address whose first fetch fails is most likely a typo (the second review's L4): its
/// row leaves the list and the text goes back in the field to be put right. A server that has
/// answered before stays, closed.
#[test]
fn a_failed_first_fetch_says_so_removes_the_row_and_gives_the_text_back() {
    let stub = Stub::start();
    stub.reply("/", StubReply::Status(503, "Service Unavailable"));
    let mut app = app_with(&["Strings"]);
    let errors = app.status.errors_reported();
    let typed = format!(" {} ", host_port(&stub));
    let _ = send(&mut app, Action::AddressChanged(typed.clone()));
    let task = send(&mut app, Action::Add);
    assert_eq!(app.receivers.address, "", "the field empties while it asks");
    run(&mut app, task);
    assert_eq!(app.status.errors_reported(), errors + 1);
    let message = app.status.message().unwrap().to_owned();
    assert!(message.contains("503"), "{message}");
    assert!(app.receivers.servers().is_empty(), "no dead row stays");
    assert_eq!(app.receivers.address, typed.trim(), "the text comes back");

    // Something typed while it asked is not overwritten.
    let task = send(&mut app, Action::Add);
    let _ = send(&mut app, Action::AddressChanged("10.0.0.9:9000".into()));
    run(&mut app, task);
    assert!(app.receivers.servers().is_empty());
    assert_eq!(app.receivers.address, "10.0.0.9:9000");

    // A server that answered once and fails later stays in the list, closed.
    let (tree, host_info) = fixture();
    stub.serve_server(&tree, &host_info);
    let id = add(&mut app, &host_port(&stub));
    assert!(app.receivers.server(id).unwrap().namespace.is_some());
    stub.reply("/", StubReply::Status(503, "Service Unavailable"));
    let _ = send(&mut app, Action::Toggle(id));
    let task = send(&mut app, Action::Toggle(id));
    run(&mut app, task);
    let server = app.receivers.server(id).expect("it stays");
    assert!(!server.open && !server.is_fetching());

    // An empty address asks nothing, and says what to type.
    let errors = app.status.errors_reported();
    let _ = send(&mut app, Action::AddressChanged("  ".into()));
    let task = send(&mut app, Action::Add);
    run(&mut app, task);
    assert_eq!(app.receivers.servers().len(), 1, "nothing was added");
    assert_eq!(app.status.errors_reported(), errors + 1);
}

#[test]
fn a_reply_from_an_earlier_ask_is_ignored() {
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    let old = app.receivers.serial;
    // Closing and opening it again asks again; the first ask's late reply then turns up.
    let _ = send(&mut app, Action::Toggle(id));
    let _ = send(&mut app, Action::Toggle(id));
    let _ = send(&mut app, Action::Fetched(id, old, Err("late".into())));
    assert!(
        app.receivers.server(id).unwrap().is_fetching(),
        "the new ask is still waited for"
    );
    assert_eq!(app.status.errors_reported(), 0);
}

#[test]
fn a_server_opens_in_place_with_its_containers_closed_and_no_row_cap() {
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    assert_eq!(shown(&app), ["/", "/strings", "/brass", "/all"]);
    let _ = send(&mut app, Action::Expand(node(id, "/strings")));
    assert_eq!(
        shown(&app),
        [
            "/",
            "/strings",
            "/strings/p",
            "/strings/e",
            "/brass",
            "/all"
        ]
    );
    let _ = send(&mut app, Action::Expand(node(id, "/strings/p")));
    assert!(shown(&app).contains(&"/strings/p/gain".to_owned()));
    // Closing a container hides everything below it, and remembers what was open inside.
    let _ = send(&mut app, Action::Expand(node(id, "/strings")));
    assert_eq!(shown(&app), ["/", "/strings", "/brass", "/all"]);
    // ▶ on the server closes it to its row; opening it asks again and keeps what was open.
    let task = send(&mut app, Action::Toggle(id));
    run(&mut app, task);
    assert_eq!(shown(&app), ["/"]);
    let task = send(&mut app, Action::Toggle(id));
    run(&mut app, task);
    assert_eq!(stub.request_lines().len(), 4, "opened again, asked again");
    let _ = send(&mut app, Action::Expand(node(id, "/strings")));
    assert!(shown(&app).contains(&"/strings/p/gain".to_owned()));

    // A tree of 1,200 nodes in three containers opens as three rows: nothing is capped.
    let seat = |name: &str| {
        let methods: Vec<String> = (0..400)
            .map(|n| {
                format!(
                    r#""v{n}":{{"FULL_PATH":"/{name}/v{n}","TYPE":"f","ACCESS":3,"VALUE":[0.5],"RANGE":[{{"MIN":0.0,"MAX":1.0}}]}}"#
                )
            })
            .collect();
        format!(
            r#""{name}":{{"FULL_PATH":"/{name}","CONTENTS":{{{}}}}}"#,
            methods.join(",")
        )
    };
    let tree = format!(
        r#"{{"FULL_PATH":"/","CONTENTS":{{{},{},{}}}}}"#,
        seat("a"),
        seat("b"),
        seat("c")
    );
    let big = Stub::start();
    big.serve_server(&tree, r#"{"NAME":"Big","OSC_PORT":9000}"#);
    let big_id = add(&mut app, &host_port(&big));
    let rows = |app: &App| {
        app.receivers
            .rows()
            .into_iter()
            .filter(|row| row.server == big_id)
            .count()
    };
    assert_eq!(rows(&app), 4);
    let _ = send(&mut app, Action::Expand(node(big_id, "/b")));
    assert_eq!(rows(&app), 404, "all 400 below /b, with no cap");
}

#[test]
fn a_node_that_makes_nothing_reads_dim_and_the_info_view_says_why() {
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    let (_, _, wide) = app.receivers.node(&node(id, "/strings/p/wide")).unwrap();
    assert_eq!(wide.entries, 0, "a d (double) makes no entry: dim");
    let (_, _, gain) = app.receivers.node(&node(id, "/strings/p/gain")).unwrap();
    assert_eq!(gain.entries, 1);
    let (_, _, strings) = app.receivers.node(&node(id, "/strings")).unwrap();
    assert!(strings.entries > 1, "a container counts what is below it");

    let lines = |subject: Subject| -> Vec<String> {
        info_lines(&app.receivers, &subject)
            .into_iter()
            .map(|(line, _)| line)
            .collect()
    };
    let wide = lines(Subject::ReceiverNode(node(id, "/strings/p/wide")));
    assert_eq!(wide[0], "/strings/p/wide · d");
    let left_out = wide
        .iter()
        .find(|line| line.starts_with("Left out (d): "))
        .unwrap_or_else(|| panic!("{wide:?}"));
    // The reason in words, never the bare code.
    assert!(!left_out.contains("unsupported_type"), "{left_out}");
    assert_eq!(
        lines(Subject::ReceiverNode(node(id, "/strings/p/gain")))[1..],
        ["Output level", "Imports as a parameter (f)"]
    );
    // The server's row carries the tree's notices, grouped by cause.
    let server = lines(Subject::Receiver(id));
    assert_eq!(server[0], stub.url());
    assert!(server[1].contains("left out"), "{server:?}");
    let at = server.iter().position(|line| line == "Notices");
    assert!(at.is_some_and(|at| server.len() > at + 1), "{server:?}");
}

#[test]
fn notices_on_the_server_row_are_one_line_a_cause_with_a_count() {
    // 60 parameters with a MIN and no MAX, and one method asking for reliable delivery.
    let mut methods = Vec::new();
    for n in 0..60 {
        methods.push(format!(
            r#""x{n}":{{"FULL_PATH":"/p/x{n}","TYPE":"f","ACCESS":3,"VALUE":[0.5],"RANGE":[{{"MIN":0.0}}]}}"#
        ));
    }
    methods.push(
        r#""save":{"FULL_PATH":"/p/save","TYPE":"i","ACCESS":2,"CRITICAL":true,"RANGE":[{"MIN":0,"MAX":7}]}"#
            .to_owned(),
    );
    let tree = format!(
        r#"{{"FULL_PATH":"/","CONTENTS":{{"p":{{"FULL_PATH":"/p","CONTENTS":{{{}}}}}}}}}"#,
        methods.join(",")
    );
    let stub = Stub::start();
    stub.serve_server(&tree, &fixture().1);
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    let namespace = app
        .receivers
        .server(id)
        .unwrap()
        .namespace
        .as_ref()
        .unwrap();
    assert_eq!(
        namespace.notice_lines(),
        [
            "no MIN or MAX: the type's own limits stand in (60 addresses, such as /p/x0)",
            "/p/save: asks for reliable delivery, which UDP cannot give"
        ]
    );
}

#[test]
fn argument_names_of_the_wrong_shape_make_one_notice_line_whatever_was_wrong() {
    // Too short, a number among them, and no array at all: three faults, one cause.
    let tree = r#"{"FULL_PATH":"/","CONTENTS":{
        "a":{"FULL_PATH":"/a","TYPE":"ff","ACCESS":2,"ARGUMENT_NAMES":["x"]},
        "b":{"FULL_PATH":"/b","TYPE":"ff","ACCESS":2,"ARGUMENT_NAMES":["x",2]},
        "c":{"FULL_PATH":"/c","TYPE":"f","ACCESS":2,"ARGUMENT_NAMES":"x"}}}"#;
    let stub = Stub::start();
    stub.serve_server(tree, r#"{"OSC_PORT":9000}"#);
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    let namespace = app
        .receivers
        .server(id)
        .unwrap()
        .namespace
        .as_ref()
        .unwrap();
    let names: Vec<_> = namespace
        .notice_lines()
        .into_iter()
        .filter(|line| line.contains("ARGUMENT_NAMES"))
        .collect();
    assert_eq!(
        names,
        [
            "ARGUMENT_NAMES of the wrong shape was ignored: its arguments keep qtable's names (3 addresses, such as /a)"
        ]
    );
    assert_eq!(namespace.left_out(), 0, "nothing is refused over its names");
    // And a node's own line says it where it was raised.
    let lines: Vec<_> = info_lines(&app.receivers, &Subject::ReceiverNode(node(id, "/c")))
        .into_iter()
        .map(|(line, _)| line)
        .collect();
    assert!(
        lines
            .iter()
            .any(|line| line.contains("ARGUMENT_NAMES of the wrong shape")),
        "{lines:?}"
    );
}

#[test]
fn a_drop_imports_that_one_node_on_that_track_in_one_undo_step() {
    let stub = serve();
    let mut app = app_with(&["Strings", "Brass"]);
    let id = add(&mut app, &host_port(&stub));
    let strings = track(&app, "Strings");
    let revision = app.project_revision();
    let outputs = app.project().outputs.len();
    drop_on(
        &mut app,
        Item::Node(node(id, "/strings")),
        DropTarget::Column(strings),
    );
    assert_eq!(app.project_revision(), revision + 1, "one edit");
    let devices = &app.project().track(strings).unwrap().devices;
    assert_eq!(devices.len(), 1);
    let surface = devices[0].surface_view(&app.project().definitions).unwrap();
    let addresses: Vec<String> = surface
        .events()
        .iter()
        .map(|e| e.path.text().to_owned())
        .chain(
            surface
                .parameters()
                .iter()
                .map(|p| p.path.text().to_owned()),
        )
        .collect();
    assert!(!addresses.is_empty());
    assert!(
        addresses.iter().all(|a| a.contains("/strings/")),
        "only the dropped node: {addresses:?}"
    );
    // A new Output, sending where HOST_INFO points (no OSC_IP: the server's own address).
    assert_eq!(app.project().outputs.len(), outputs + 1);
    let output = app.project().outputs.last().unwrap();
    let destination = &output.output.as_ref().unwrap().destination;
    assert_eq!(
        (destination.host.as_str(), destination.port),
        ("127.0.0.1", 9000)
    );
    assert_eq!(
        app.selection.devices,
        [devices[0].id],
        "the new Target is shown"
    );
    let message = app.status.message().unwrap();
    assert!(
        message.starts_with("Imported bopOS /strings: ")
            && message.contains(" on Strings, sending to bopOS (127.0.0.1:9000)"),
        "{message}"
    );
    // One undo takes it all back: the Surface and the Output.
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert!(app.project().track(strings).unwrap().devices.is_empty());
    assert_eq!(app.project().outputs.len(), outputs);
}

#[test]
fn an_output_already_sending_to_the_receiver_is_reused() {
    let stub = serve();
    let mut project = project(&["Strings", "Brass"]);
    qtable_engine::edit::apply(
        &mut project,
        ProjectEdit::AddOutput {
            name: "Stage".into(),
            host: "127.0.0.1".into(),
            port: 9000,
        },
    )
    .unwrap();
    let mut app = app_of(project);
    let stage = app.project().outputs[0].id;
    let id = add(&mut app, &host_port(&stub));
    let strings = track(&app, "Strings");
    drop_on(
        &mut app,
        Item::Node(node(id, "/strings")),
        DropTarget::Column(strings),
    );
    assert_eq!(app.project().outputs.len(), 1, "no second Output");
    // The track routes to it, beside the routes it had.
    assert!(matches!(
        &app.project().track(strings).unwrap().route,
        qtable_engine::model::Route::Outputs(outputs) if outputs.contains(&stage)
    ));
    let message = app.status.message().unwrap();
    assert!(
        message.contains("sending to Stage (127.0.0.1:9000)"),
        "{message}"
    );

    // An Output elsewhere is not reused: the next import adds one, and the one after reuses it.
    let mut app = app_with(&["Strings", "Brass"]);
    let id = add(&mut app, &host_port(&stub));
    for (name, address) in [("Strings", "/strings"), ("Brass", "/brass")] {
        let track = track(&app, name);
        drop_on(
            &mut app,
            Item::Node(node(id, address)),
            DropTarget::Column(track),
        );
    }
    assert_eq!(
        app.project().outputs.len(),
        1,
        "the second drop reused the first's"
    );
}

#[test]
fn a_chain_drop_inserts_before_the_device_under_the_marker() {
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    let strings = track(&app, "Strings");
    drop_on(
        &mut app,
        Item::Node(node(id, "/brass")),
        DropTarget::Column(strings),
    );
    let first = app.project().track(strings).unwrap().devices[0].id;
    drop_on(
        &mut app,
        Item::Node(node(id, "/all")),
        DropTarget::Chain {
            track: strings,
            before: Some(first),
        },
    );
    let devices = &app.project().track(strings).unwrap().devices;
    assert_eq!(devices.len(), 2);
    assert_eq!(
        devices[1].id, first,
        "the /all Target landed before /brass's"
    );
}

/// A node dropped in the empty space gets a track with clips, named as its Surface is, that sends to the
/// receiver; one undo takes back the track, the Surface and the Output.
#[test]
fn a_node_dropped_in_the_empty_space_gets_a_track_of_its_own() {
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    let before = app.project().clone();
    drop_on(
        &mut app,
        Item::Node(node(id, "/strings")),
        DropTarget::Empty,
    );
    let set = app.project();
    let [first, added] = &set.tracks[..] else {
        panic!("one track more");
    };
    assert_eq!(*first, before.tracks[0], "the track there is left alone");
    assert_eq!(added.name, "bopOS");
    assert_eq!(added.devices.len(), 1);
    assert_eq!(added.devices[0].name, added.name);
    assert!(set.resolved_route(added.id).contains(&set.outputs[0].id));
    assert_eq!(app.selection.tracks, [added.id]);
    assert_eq!(app.selection.devices, [added.devices[0].id]);
    let said = app.status.message().unwrap();
    assert!(said.starts_with("Imported bopOS /strings: "), "{said}");
    assert!(said.contains(" on bopOS, sending to bopOS ("), "{said}");
    assert_eq!(app.engine.undo_label(), Some("Import Receiver"));
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(app.project().tracks, before.tracks);
    assert_eq!(app.project().outputs, before.outputs);
}

#[test]
fn a_node_that_makes_nothing_refuses_the_drop_and_changes_nothing() {
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    let strings = track(&app, "Strings");
    let revision = app.project_revision();
    let wide = Item::Node(node(id, "/strings/p/wide"));
    app.cursor = Point::ORIGIN;
    browser(&mut app, BrowserAction::Press(wide.clone()));
    app.browser.geometry.borrow_mut().insert(
        "test",
        vec![(
            Rectangle::new(Point::new(100.0, 100.0), Size::new(100.0, 100.0)),
            DropTarget::Column(strings),
        )],
    );
    let _ = crate::update::update(&mut app, Message::CursorMoved(Point::new(120.0, 120.0)));
    let drag = app.device_drag.as_ref().unwrap();
    assert_eq!(drag.over, None);
    assert_eq!(
        drag.refused.as_deref(),
        Some("Nothing to import at bopOS /strings/p/wide")
    );
    browser(&mut app, BrowserAction::Release);
    assert_eq!(app.project_revision(), revision);
    assert_eq!(
        app.status.message(),
        Some("Nothing to import at bopOS /strings/p/wide"),
        "the status bar says so on release"
    );

    // A server that hasn't answered can't be dropped either.
    let unopened = Stub::start();
    let _ = send(&mut app, Action::AddressChanged(host_port(&unopened)));
    let _ = send(&mut app, Action::Add); // never run: no reply
    let pending = app.receivers.servers().last().unwrap().id;
    drop_on(
        &mut app,
        Item::Node(node(pending, "/")),
        DropTarget::Column(strings),
    );
    assert_eq!(app.project_revision(), revision);
}

/// A double-click opens or closes a server's row or a container, as Live's Browser opens a
/// folder, and loads a method (decided 2026-12-09, as Live's Browser does).
#[test]
fn a_double_click_opens_a_server_or_a_container_and_imports_nothing() {
    let clock = crate::gesture_clock::test::Clock::new();
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    let strings = track(&app, "Strings");
    let _ = crate::update::update(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(strings, false)),
    );
    let revision = app.project_revision();
    let double = |app: &mut App, item: &Item| {
        clock.advance(Duration::from_secs(1));
        browser(app, BrowserAction::Press(item.clone()));
        browser(app, BrowserAction::Release);
        clock.advance(Duration::from_millis(100));
        browser(app, BrowserAction::Press(item.clone()));
        browser(app, BrowserAction::Release);
    };
    let container = Item::Node(node(id, "/brass"));
    double(&mut app, &container);
    assert!(
        app.receivers
            .server(id)
            .unwrap()
            .namespace
            .as_ref()
            .unwrap()
            .is_open("/brass")
    );
    double(&mut app, &container);
    assert!(
        !app.receivers
            .server(id)
            .unwrap()
            .namespace
            .as_ref()
            .unwrap()
            .is_open("/brass")
    );

    // The server's row closes, then opens again, asking the receiver again as ▶ does.
    let asked = stub.request_lines().len();
    let row = Item::Node(node(id, "/"));
    double(&mut app, &row);
    assert!(!app.receivers.server(id).unwrap().open);
    double(&mut app, &row);
    assert!(app.receivers.server(id).unwrap().open);
    assert_eq!(
        stub.request_lines().len(),
        asked + 2,
        "the tree and HOST_INFO"
    );
    assert_eq!(app.project_revision(), revision, "nothing imported");
    assert!(app.project().track(strings).unwrap().devices.is_empty());
}

#[test]
fn double_click_and_return_import_on_the_selected_track() {
    let clock = crate::gesture_clock::test::Clock::new();
    let stub = serve();
    let mut app = app_with(&["Strings", "Brass"]);
    let id = add(&mut app, &host_port(&stub));
    let brass = track(&app, "Brass");
    let _ = crate::update::update(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(brass, false)),
    );
    let revision = app.project_revision();
    // A method: a container opens instead.
    let item = Item::Node(node(id, "/brass/p/gain"));
    clock.advance(Duration::from_millis(100));
    browser(&mut app, BrowserAction::Press(item.clone()));
    browser(&mut app, BrowserAction::Release);
    assert_eq!(
        app.project_revision(),
        revision,
        "one click only chooses it"
    );
    clock.advance(Duration::from_millis(100));
    browser(&mut app, BrowserAction::Press(item.clone()));
    assert_eq!(app.project_revision(), revision + 1);
    assert_eq!(app.project().track(brass).unwrap().devices.len(), 1);

    // Return in the Browser loads the chosen node as well.
    let _ = crate::update::update(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(brass, false)),
    );
    app.focus = crate::focus::Focus::Browser;
    app.chrome.browser_open = true;
    app.browser.selected = Some(Item::Node(node(id, "/all")));
    let _ = crate::update::update(
        &mut app,
        Message::KeyPressed {
            key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
            modifiers: iced::keyboard::Modifiers::NONE,
            repeat: false,
            ignored: true,
        },
    );
    assert_eq!(app.project_revision(), revision + 2);
    assert_eq!(app.project().track(brass).unwrap().devices.len(), 2);
}

#[test]
fn arrow_keys_run_on_from_the_devices_into_the_receivers_and_open_containers() {
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    app.focus = crate::focus::Focus::Browser;
    app.chrome.browser_open = true;
    let key = |app: &mut App, named| {
        let _ = crate::update::update(
            app,
            Message::KeyPressed {
                key: iced::keyboard::Key::Named(named),
                modifiers: iced::keyboard::Modifiers::NONE,
                repeat: false,
                ignored: true,
            },
        );
    };
    use iced::keyboard::key::Named;
    app.browser.selected = Some(qtable_engine::model::NewDevice::Lfo.into());
    // Past the shipped scripts' folder.
    key(&mut app, Named::ArrowDown);
    let scripts = &app.browser.selected;
    assert!(
        matches!(scripts, Some(Item::ScriptFolder(_))),
        "{scripts:?}"
    );
    // And the Reference's two.
    for _ in 0..3 {
        key(&mut app, Named::ArrowDown);
    }
    assert_eq!(app.browser.selected, Some(Item::Node(node(id, "/"))));
    key(&mut app, Named::ArrowDown);
    assert_eq!(app.browser.selected, Some(Item::Node(node(id, "/strings"))));
    key(&mut app, Named::ArrowRight);
    key(&mut app, Named::ArrowDown);
    assert_eq!(
        app.browser.selected,
        Some(Item::Node(node(id, "/strings/p")))
    );
    key(&mut app, Named::ArrowUp);
    key(&mut app, Named::ArrowLeft);
    assert_eq!(shown(&app), ["/", "/strings", "/brass", "/all"]);
    // Left on the server's row closes it to its row, without asking again.
    app.browser.selected = Some(Item::Node(node(id, "/")));
    key(&mut app, Named::ArrowLeft);
    assert_eq!(shown(&app), ["/"]);
    key(&mut app, Named::ArrowRight);
    assert_eq!(shown(&app), ["/", "/strings", "/brass", "/all"]);
    assert_eq!(stub.request_lines().len(), 2);
}

#[test]
fn the_browser_draws_the_section_and_the_bar_has_no_import_button() {
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    let texts = crate::browser::tests::rendered_texts(crate::browser::content(&app));
    assert!(texts.iter().any(|t| t == "Receivers"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "No receivers found"), "{texts:?}");
    let _ = send(&mut app, Action::AddressChanged(host_port(&stub)));
    let task = send(&mut app, Action::Add);
    let texts = crate::browser::tests::rendered_texts(crate::browser::content(&app));
    assert!(texts.iter().any(|t| t == "Fetching…"), "{texts:?}");
    run(&mut app, task);
    let id = app.receivers.servers()[0].id;
    app.browser.selected = Some(Item::Node(node(id, "/strings")));
    let texts = crate::browser::tests::rendered_texts(crate::browser::content(&app));
    for expected in ["bopOS", &host_port(&stub), "strings", "brass", "all"] {
        assert!(texts.iter().any(|t| t == expected), "{expected}: {texts:?}");
    }
    assert!(texts.iter().any(|t| t.ends_with(" entries")), "{texts:?}");

    // At a window's width: a 300 pt Control Bar has dropped Save As.
    let bar = crate::browser::tests::rendered_texts_at(
        crate::transport::view(&app),
        iced::Size::new(1600.0, 40.0),
    );
    assert!(bar.iter().any(|t| t == "Save As"), "{bar:?}");
    assert!(!bar.iter().any(|t| t == "Import"), "{bar:?}");
}

#[test]
fn servers_stay_when_another_set_is_opened() {
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    app.reset_for_project();
    assert!(
        app.receivers
            .server(id)
            .is_some_and(|s| s.namespace.is_some())
    );
}

#[test]
fn importing_sends_nothing_even_to_an_output_that_already_sends_there() {
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let port = receiver.addr().port();
    let stub = Stub::start();
    stub.serve_server(
        &fixture().0,
        &format!(r#"{{"NAME":"bopOS","OSC_IP":"127.0.0.1","OSC_PORT":{port}}}"#),
    );
    let mut project = project(&["Strings"]);
    qtable_engine::edit::apply(
        &mut project,
        ProjectEdit::AddOutput {
            name: "Stage".into(),
            host: "127.0.0.1".into(),
            port,
        },
    )
    .unwrap();
    let mut app = app_of(project);
    let id = add(&mut app, &host_port(&stub));
    let strings = track(&app, "Strings");
    let revision = app.project_revision();
    drop_on(
        &mut app,
        Item::Node(node(id, "/strings")),
        DropTarget::Column(strings),
    );
    assert_eq!(app.project_revision(), revision + 1);
    assert_eq!(app.project().outputs.len(), 1, "reused");
    assert!(
        receiver
            .wait_for_messages(1, Duration::from_millis(300))
            .is_err(),
        "the import sent OSC"
    );
}

/// Where the Browser lays out each text, and the address field, top to bottom.
fn laid_out(app: &App) -> (Vec<(String, f32)>, Option<f32>) {
    use iced::advanced::widget::{Operation, Tree, operation::TextInput};
    use iced::advanced::{Layout, layout};
    #[derive(Default)]
    struct Seen {
        texts: Vec<(String, f32)>,
        field: Option<f32>,
    }
    impl Operation for Seen {
        fn text(&mut self, _: Option<&iced::widget::Id>, bounds: Rectangle, text: &str) {
            self.texts.push((text.to_owned(), bounds.y));
        }
        fn text_input(
            &mut self,
            id: Option<&iced::widget::Id>,
            bounds: Rectangle,
            _: &mut dyn TextInput,
        ) {
            if id == Some(&view::address_input_id()) {
                self.field = Some(bounds.y);
            }
        }
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
    }
    let mut element = crate::browser::content(app);
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let node = element.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, Size::new(300.0, 4000.0)),
    );
    let mut seen = Seen::default();
    element
        .as_widget_mut()
        .operate(&mut tree, Layout::new(&node), &renderer, &mut seen);
    (seen.texts, seen.field)
}

/// The address field sits directly under the Receivers heading, above every server's rows, so an
/// open receiver's namespace never pushes it out of sight (decided 2026-12-09).
#[test]
fn the_address_field_sits_under_the_receivers_heading() {
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    app.chrome.browser_open = true;
    let empty = laid_out(&app);
    let y = |texts: &[(String, f32)], wanted: &str| {
        texts
            .iter()
            .find(|(text, _)| text == wanted)
            .unwrap_or_else(|| panic!("no {wanted:?} in {texts:?}"))
            .1
    };
    let field = empty.1.expect("the address field");
    assert!(y(&empty.0, "Receivers") < field);
    assert!(field < y(&empty.0, "No receivers found"));

    let id = add(&mut app, &host_port(&stub));
    let _ = send(&mut app, Action::Expand(node(id, "/strings")));
    let (texts, field) = laid_out(&app);
    let field = field.expect("the address field");
    assert!(y(&texts, "Receivers") < field);
    assert!(field < y(&texts, "bopOS"), "{texts:?}");
    assert!(field < y(&texts, "strings"), "{texts:?}");
}
