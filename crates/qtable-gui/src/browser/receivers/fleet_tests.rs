//! Fleet drops against a stub receiver whose `/seat` holds three nodes of one shape, each
//! reporting its own gain: sibling rows chosen with shift and cmd, dropped on a track, become one
//! shared definition on that track and the clip tracks after it, or are refused whole.
use super::tests::{add, app_of, app_with, browser, drop_on, host_port, node, project, track};
use super::*;
use crate::browser::{Action as BrowserAction, Item};
use iced::keyboard::Modifiers;
use qtable_engine::edit::ProjectEdit;
use std::time::Duration;

use super::stub::Stub;

/// `/seat/1` to `/seat/3`, each a `gain` parameter reporting 0.1, 0.2 and 0.3, and `/mix/level`
/// beside them under another parent.
fn serve_seats() -> Stub {
    let stub = Stub::start();
    serve_gains(&stub, [0.1, 0.2, 0.3]);
    stub
}

/// Serve the seats' tree with `gains` as the values the seats report now.
fn serve_gains(stub: &Stub, gains: [f64; 3]) {
    let seat = |n: usize| {
        let gain = gains[n - 1];
        format!(
            r#""{n}":{{"FULL_PATH":"/seat/{n}","CONTENTS":{{"gain":{{"FULL_PATH":"/seat/{n}/gain","TYPE":"f","ACCESS":3,"VALUE":[{gain:?}],"RANGE":[{{"MIN":0.0,"MAX":1.0}}]}}}}}}"#
        )
    };
    let tree = format!(
        r#"{{"FULL_PATH":"/","CONTENTS":{{"seat":{{"FULL_PATH":"/seat","CONTENTS":{{{},{},{}}}}},"mix":{{"FULL_PATH":"/mix","CONTENTS":{{"level":{{"FULL_PATH":"/mix/level","TYPE":"f","ACCESS":3,"VALUE":[0.5],"RANGE":[{{"MIN":0.0,"MAX":1.0}}]}}}}}}}}}}"#,
        seat(1),
        seat(2),
        seat(3)
    );
    stub.serve_server(
        &tree,
        r#"{"NAME":"Seats","OSC_PORT":9000,"OSC_TRANSPORT":"UDP"}"#,
    );
}

/// Make the server's tree read as fetched longer ago than a drop imports from without asking.
fn age(app: &mut App, id: ServerId) {
    let namespace = app
        .receivers
        .servers
        .iter_mut()
        .find(|server| server.id == id)
        .and_then(|server| server.namespace.as_mut())
        .expect("a fetched tree");
    namespace.at = std::time::Instant::now()
        .checked_sub(FRESH + Duration::from_secs(1))
        .expect("a clock that far along");
}

fn gains(app: &App, names: &[&str]) -> Vec<f64> {
    names
        .iter()
        .flat_map(|name| surfaces(app, name))
        .map(|(_, _, gain)| gain)
        .collect()
}

fn near(got: &[f64], want: &[f64]) -> bool {
    got.len() == want.len() && got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-6)
}

fn modifiers(app: &mut App, modifiers: Modifiers) {
    let _ = crate::update::update(app, Message::ModifiersChanged(modifiers));
}

/// A click on a Browser row with `held` down: a press and a release, apart from any other click
/// so none reads as a double click.
fn click(app: &mut App, clock: &crate::gesture_clock::test::Clock, item: Item, held: Modifiers) {
    clock.advance(Duration::from_secs(1));
    modifiers(app, held);
    browser(app, BrowserAction::Press(item));
    browser(app, BrowserAction::Release);
    modifiers(app, Modifiers::NONE);
}

/// The server, with `/seat` open and `/seat/1` to `/seat/3` chosen by a click and a shift-click.
fn three_chosen(app: &mut App, clock: &crate::gesture_clock::test::Clock, stub: &Stub) -> ServerId {
    let id = add(app, &host_port(stub));
    let _ = crate::update::update(app, Message::Receivers(Action::Expand(node(id, "/seat"))));
    click(app, clock, Item::Node(node(id, "/seat/1")), Modifiers::NONE);
    click(
        app,
        clock,
        Item::Node(node(id, "/seat/3")),
        Modifiers::SHIFT,
    );
    id
}

fn chosen(app: &App) -> Vec<String> {
    app.browser
        .nodes
        .iter()
        .map(|node| node.address.clone())
        .collect()
}

/// Each Surface on `track`: its definition, its Target Path, and the gain it holds.
fn surfaces(app: &App, name: &str) -> Vec<(qtable_engine::model::DefinitionId, String, f64)> {
    let project = app.project();
    project
        .track(track(app, name))
        .unwrap()
        .devices
        .iter()
        .filter_map(|device| device.surface_view(&project.definitions))
        .map(|surface| {
            let gain = &surface.parameters()[0];
            (
                surface.instance.definition,
                surface.path().as_str().to_owned(),
                surface.number(&gain.key, &gain.fields[0]),
            )
        })
        .collect()
}

#[test]
fn shift_and_cmd_click_choose_sibling_nodes_only() {
    let clock = crate::gesture_clock::test::Clock::new();
    let stub = serve_seats();
    let mut app = app_with(&["A"]);
    let id = three_chosen(&mut app, &clock, &stub);
    assert_eq!(
        chosen(&app),
        ["/seat/1", "/seat/2", "/seat/3"],
        "a shift range"
    );
    assert_eq!(app.browser.selected, Some(Item::Node(node(id, "/seat/3"))));

    // Cmd takes one out and puts it back, in document order.
    click(
        &mut app,
        &clock,
        Item::Node(node(id, "/seat/2")),
        Modifiers::COMMAND,
    );
    assert_eq!(chosen(&app), ["/seat/1", "/seat/3"]);
    click(
        &mut app,
        &clock,
        Item::Node(node(id, "/seat/2")),
        Modifiers::COMMAND,
    );
    assert_eq!(chosen(&app), ["/seat/1", "/seat/2", "/seat/3"]);
    // Shift runs from the last node clicked without shift.
    click(
        &mut app,
        &clock,
        Item::Node(node(id, "/seat/3")),
        Modifiers::COMMAND,
    );
    click(
        &mut app,
        &clock,
        Item::Node(node(id, "/seat/3")),
        Modifiers::COMMAND,
    );
    click(
        &mut app,
        &clock,
        Item::Node(node(id, "/seat/2")),
        Modifiers::SHIFT,
    );
    assert_eq!(chosen(&app), ["/seat/2", "/seat/3"]);

    // A node under another parent isn't a sibling: it is chosen alone.
    let _ = crate::update::update(
        &mut app,
        Message::Receivers(Action::Expand(node(id, "/mix"))),
    );
    click(
        &mut app,
        &clock,
        Item::Node(node(id, "/mix/level")),
        Modifiers::COMMAND,
    );
    assert!(chosen(&app).is_empty());
    assert_eq!(
        app.browser.selected,
        Some(Item::Node(node(id, "/mix/level")))
    );
    // Nor is the server's row: a modified click on it chooses it alone.
    click(
        &mut app,
        &clock,
        Item::Node(node(id, "/seat/1")),
        Modifiers::NONE,
    );
    click(
        &mut app,
        &clock,
        Item::Node(node(id, "/seat/2")),
        Modifiers::SHIFT,
    );
    click(
        &mut app,
        &clock,
        Item::Node(node(id, "/")),
        Modifiers::SHIFT,
    );
    assert!(chosen(&app).is_empty());
    assert_eq!(app.browser.selected, Some(Item::Node(node(id, "/"))));

    // A plain click on one of several chosen chooses it alone; the chosen rows all draw so.
    click(
        &mut app,
        &clock,
        Item::Node(node(id, "/seat/1")),
        Modifiers::NONE,
    );
    click(
        &mut app,
        &clock,
        Item::Node(node(id, "/seat/3")),
        Modifiers::SHIFT,
    );
    assert_eq!(chosen(&app).len(), 3);
    click(
        &mut app,
        &clock,
        Item::Node(node(id, "/seat/2")),
        Modifiers::NONE,
    );
    assert!(chosen(&app).is_empty());
    assert_eq!(app.browser.selected, Some(Item::Node(node(id, "/seat/2"))));
}

#[test]
fn three_nodes_dropped_give_three_surfaces_on_consecutive_tracks_sharing_one_definition() {
    let clock = crate::gesture_clock::test::Clock::new();
    let stub = serve_seats();
    let mut app = app_with(&["Before", "A", "B", "C", "After"]);
    let id = three_chosen(&mut app, &clock, &stub);
    let revision = app.project_revision();
    let outputs = app.project().outputs.len();
    clock.advance(Duration::from_secs(1));
    // Dragging one of the chosen rows carries them all.
    let a = track(&app, "A");
    drop_on(
        &mut app,
        Item::Node(node(id, "/seat/2")),
        DropTarget::Column(a),
    );
    assert_eq!(app.project_revision(), revision + 1, "one edit");
    let placed: Vec<_> = ["A", "B", "C"]
        .iter()
        .map(|name| {
            let held = surfaces(&app, name);
            assert_eq!(held.len(), 1, "one Target on {name}");
            held[0].clone()
        })
        .collect();
    assert!(surfaces(&app, "Before").is_empty() && surfaces(&app, "After").is_empty());
    assert!(
        placed
            .iter()
            .all(|(definition, _, _)| *definition == placed[0].0),
        "one definition: {placed:?}"
    );
    let paths: Vec<&str> = placed.iter().map(|(_, path, _)| path.as_str()).collect();
    assert_eq!(paths, ["/seat/1", "/seat/2", "/seat/3"]);
    let gains: Vec<f64> = placed.iter().map(|(_, _, gain)| *gain).collect();
    for (gain, want) in gains.iter().zip([0.1, 0.2, 0.3]) {
        assert!((gain - want).abs() < 1e-6, "each its own values: {gains:?}");
    }
    assert_eq!(app.project().outputs.len(), outputs + 1, "one Output");
    let message = app.status.message().unwrap();
    assert!(
        message.starts_with(
            "Imported Seats /seat/1 … /seat/3: 3 Surfaces (A to C), 1 entry, to Seats"
        ),
        "{message}"
    );
    // One undo takes all of it back.
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert!(
        ["A", "B", "C"]
            .iter()
            .all(|name| surfaces(&app, name).is_empty())
    );
    assert_eq!(app.project().outputs.len(), outputs);
}

#[test]
fn return_loads_the_chosen_nodes_from_the_selected_track() {
    let clock = crate::gesture_clock::test::Clock::new();
    let stub = serve_seats();
    let mut app = app_with(&["A", "B", "C"]);
    three_chosen(&mut app, &clock, &stub);
    let a = track(&app, "A");
    let _ = crate::update::update(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(a, false)),
    );
    app.focus = crate::focus::Focus::Browser;
    app.chrome.browser_open = true;
    let _ = crate::update::update(
        &mut app,
        Message::KeyPressed {
            key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
            modifiers: Modifiers::NONE,
            repeat: false,
            ignored: true,
        },
    );
    let paths: Vec<String> = ["A", "B", "C"]
        .iter()
        .flat_map(|name| surfaces(&app, name))
        .map(|(_, path, _)| path)
        .collect();
    assert_eq!(paths, ["/seat/1", "/seat/2", "/seat/3"]);
}

#[test]
fn the_whole_drop_is_refused_when_the_tracks_run_out() {
    let clock = crate::gesture_clock::test::Clock::new();
    let stub = serve_seats();
    let mut app = app_with(&["A", "B"]);
    let id = three_chosen(&mut app, &clock, &stub);
    let revision = app.project_revision();
    clock.advance(Duration::from_secs(1));
    app.cursor = iced::Point::ORIGIN;
    browser(
        &mut app,
        BrowserAction::Press(Item::Node(node(id, "/seat/1"))),
    );
    app.browser.geometry.borrow_mut().insert(
        "test",
        vec![(
            iced::Rectangle::new(
                iced::Point::new(100.0, 100.0),
                iced::Size::new(100.0, 100.0),
            ),
            DropTarget::Column(track(&app, "A")),
        )],
    );
    let _ = crate::update::update(
        &mut app,
        Message::CursorMoved(iced::Point::new(120.0, 120.0)),
    );
    let drag = app.device_drag.as_ref().unwrap();
    assert_eq!(
        drag.refused.as_deref(),
        Some("3 nodes need 3 tracks from A on: there are 2"),
        "the drag says so before the drop"
    );
    browser(&mut app, BrowserAction::Release);
    assert_eq!(app.project_revision(), revision, "nothing placed");
    assert!(surfaces(&app, "A").is_empty() && surfaces(&app, "B").is_empty());
    assert_eq!(
        app.status.message(),
        Some("3 nodes need 3 tracks from A on: there are 2"),
        "and the status bar says so on release"
    );
    assert_eq!(app.status.severity(), crate::status::Severity::Error);
}

#[test]
fn several_nodes_dropped_right_of_the_last_track_say_there_is_no_track() {
    let clock = crate::gesture_clock::test::Clock::new();
    let stub = serve_seats();
    let mut app = app_with(&["A", "B", "C"]);
    three_chosen(&mut app, &clock, &stub);
    let revision = app.project_revision();
    clock.advance(Duration::from_secs(1));
    let first = app.browser.nodes[0].clone();
    drop_on(&mut app, Item::Node(first), DropTarget::Empty);
    assert_eq!(app.project_revision(), revision, "nothing placed");
    assert_eq!(
        app.status.message(),
        Some("3 nodes need 3 tracks: there is no track here")
    );
    assert_eq!(app.status.severity(), crate::status::Severity::Error);
}

#[test]
fn the_whole_drop_is_refused_when_a_path_would_move_an_address() {
    let clock = crate::gesture_clock::test::Clock::new();
    let stub = serve_seats();
    let mut set = project(&["A", "B", "C"]);
    let b = set.tracks[1].id;
    qtable_engine::edit::apply(
        &mut set,
        ProjectEdit::SetTrackPath {
            track: b,
            path: "/stage".into(),
        },
    )
    .unwrap();
    let mut app = app_of(set);
    let id = three_chosen(&mut app, &clock, &stub);
    let revision = app.project_revision();
    let outputs = app.project().outputs.len();
    let errors = app.status.errors_reported();
    clock.advance(Duration::from_secs(1));
    let a = track(&app, "A");
    drop_on(
        &mut app,
        Item::Node(node(id, "/seat/1")),
        DropTarget::Column(a),
    );
    assert_eq!(app.project_revision(), revision, "the set is as it was");
    assert!(
        ["A", "B", "C"]
            .iter()
            .all(|name| surfaces(&app, name).is_empty())
    );
    assert_eq!(
        app.project().outputs.len(),
        outputs,
        "no Output left behind"
    );
    assert_eq!(app.status.errors_reported(), errors + 1);
    let message = app.status.message().unwrap();
    assert!(
        message.contains("B's Path (/stage) would move"),
        "{message}"
    );
}

#[test]
fn a_long_fleet_names_its_first_and_last_nodes() {
    let stub = serve_seats();
    let mut app = app_with(&["A"]);
    let id = add(&mut app, &host_port(&stub));
    let nodes: Vec<NodeRef> = (1..=54).map(|n| node(id, &format!("/seat/{n}"))).collect();
    assert_eq!(
        fleet::label(&app, &nodes),
        "Seats /seat/1 … /seat/54 (54 nodes)"
    );
    assert_eq!(fleet::label(&app, &nodes[..2]), "Seats /seat/1, /seat/2");
}

/// The first drop straight after a fetch asks nothing more; a drop from a tree older than
/// `FRESH` asks the receiver again and imports the values it reports now (the second review's
/// M2: a row open all session would otherwise import, and Play send back, values nobody chose).
#[test]
fn a_drop_from_an_old_tree_asks_again_and_imports_the_values_reported_now() {
    let stub = serve_seats();
    let mut app = app_with(&["A", "B"]);
    let id = add(&mut app, &host_port(&stub));
    let _ = crate::update::update(
        &mut app,
        Message::Receivers(Action::Expand(node(id, "/seat"))),
    );
    let asked = stub.request_lines().len();
    let a = track(&app, "A");
    drop_on(
        &mut app,
        Item::Node(node(id, "/seat/1")),
        DropTarget::Column(a),
    );
    assert_eq!(
        stub.request_lines().len(),
        asked,
        "a fresh tree asks nothing"
    );
    assert!(
        near(&gains(&app, &["A"]), &[0.1]),
        "{:?}",
        gains(&app, &["A"])
    );

    // The receiver's own panel moves the gain; the row stays open, its tree grows old.
    serve_gains(&stub, [0.9, 0.2, 0.3]);
    age(&mut app, id);
    let revision = app.project_revision();
    let b = track(&app, "B");
    drop_on(
        &mut app,
        Item::Node(node(id, "/seat/1")),
        DropTarget::Column(b),
    );
    assert_eq!(
        stub.request_lines().len(),
        asked + 2,
        "the tree and HOST_INFO again"
    );
    assert_eq!(
        app.project_revision(),
        revision + 1,
        "one edit, one undo step"
    );
    assert!(
        near(&gains(&app, &["B"]), &[0.9]),
        "{:?}",
        gains(&app, &["B"])
    );
    assert!(
        app.status
            .message()
            .unwrap()
            .starts_with("Imported Seats /seat/1"),
        "{:?}",
        app.status.message()
    );
    let server = app.receivers.server(id).unwrap();
    assert!(server.open && !server.is_fetching());
    assert!(
        server.namespace.as_ref().unwrap().is_open("/seat"),
        "the refetch keeps what was open"
    );
}

#[test]
fn a_fleet_drop_from_an_old_tree_imports_each_seats_values_reported_now() {
    let clock = crate::gesture_clock::test::Clock::new();
    let stub = serve_seats();
    let mut app = app_with(&["A", "B", "C"]);
    let id = three_chosen(&mut app, &clock, &stub);
    serve_gains(&stub, [0.7, 0.8, 0.9]);
    age(&mut app, id);
    clock.advance(Duration::from_secs(1));
    let revision = app.project_revision();
    let a = track(&app, "A");
    drop_on(
        &mut app,
        Item::Node(node(id, "/seat/2")),
        DropTarget::Column(a),
    );
    assert_eq!(app.project_revision(), revision + 1, "one edit");
    let got = gains(&app, &["A", "B", "C"]);
    assert!(near(&got, &[0.7, 0.8, 0.9]), "{got:?}");
}

/// A refetch that fails imports nothing from the old tree, says why, and leaves the tree shown.
#[test]
fn a_drop_whose_refetch_fails_imports_nothing_and_says_so() {
    let stub = serve_seats();
    let mut app = app_with(&["A"]);
    let id = add(&mut app, &host_port(&stub));
    stub.reply(
        "/",
        super::stub::Reply::Status(500, "Internal Server Error"),
    );
    age(&mut app, id);
    let revision = app.project_revision();
    let a = track(&app, "A");
    drop_on(
        &mut app,
        Item::Node(node(id, "/seat/1")),
        DropTarget::Column(a),
    );
    assert_eq!(app.project_revision(), revision, "nothing imported");
    let message = app.status.message().unwrap();
    assert!(
        message.starts_with("Can't read the receiver at")
            && message.ends_with("so Seats /seat/1 wasn't imported"),
        "{message}"
    );
    let server = app.receivers.server(id).unwrap();
    assert!(server.open && server.namespace.is_some(), "the tree stays");
}

/// The fleet's status line fits the status bar (the second review's L5). At the default 1024 pt
/// window the bar's message box showed 66 to 72 characters on 2026-12-09, by the font's widths
/// (captures cut lines at 66, 69 and 72); the line it replaced, "…: 3 entries each on 3 tracks,
/// Strings to All, sharing one definition, sending to bopOS (127.0.0.1:5552)", ran past it by
/// half again. What, how many Surfaces and on which tracks come first, so a cut takes the Output.
#[test]
fn a_fleet_status_line_counts_the_surfaces_and_fits_the_bar() {
    const FITS: usize = 70;
    let tracks = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    let bopos = ("bopOS".to_owned(), "127.0.0.1:5552".to_owned());
    let seats: Vec<String> = (1..=54).map(|n| format!("T{n}")).collect();
    let fleet = imported_text("bopOS /0 … /53", 15, &seats, Some(&bopos), 0);
    assert_eq!(
        fleet,
        "Imported bopOS /0 … /53: 54 Surfaces (T1 to T54), 15 entries, to bopOS"
    );
    assert!(
        fleet.chars().count() <= FITS,
        "{} characters",
        fleet.chars().count()
    );
    let three = imported_text(
        "bopOS /0 … /2",
        15,
        &tracks(&["Seat 0", "Seat 1", "Seat 2"]),
        Some(&bopos),
        0,
    );
    assert_eq!(
        three,
        "Imported bopOS /0 … /2: 3 Surfaces (Seat 0 to Seat 2), 15 entries, to bopOS"
    );
    // One node on one track keeps its words, the Output's address included.
    assert_eq!(
        imported_text("bopOS /all", 15, &tracks(&["Strings"]), Some(&bopos), 2),
        "Imported bopOS /all: 15 entries on Strings, sending to bopOS (127.0.0.1:5552); 2 left out"
    );
}

/// Three or more chosen nodes drag as the first and the last with a count, and the status line
/// names them without it, since it counts the Surfaces.
#[test]
fn several_chosen_nodes_drag_with_a_count_and_report_without_one() {
    let mut app = app_with(&["A"]);
    let stub = serve_seats();
    let id = add(&mut app, &host_port(&stub));
    let nodes: Vec<NodeRef> = ["/seat/1", "/seat/2", "/seat/3"]
        .iter()
        .map(|address| node(id, address))
        .collect();
    assert_eq!(
        fleet::label(&app, &nodes),
        "Seats /seat/1 … /seat/3 (3 nodes)"
    );
    assert_eq!(fleet::named(&app, &nodes), "Seats /seat/1 … /seat/3");
    assert_eq!(fleet::named(&app, &nodes[..2]), "Seats /seat/1, /seat/2");
}

/// Whether each device on the named tracks shows expanded.
fn expanded(app: &App, names: &[&str]) -> Vec<bool> {
    names
        .iter()
        .flat_map(|name| {
            app.project()
                .track(track(app, name))
                .unwrap()
                .devices
                .iter()
        })
        .map(|device| device.expanded)
        .collect()
}

/// An imported Surface opens collapsed, from a single drop or a fleet's (decided 2026-12-09): its face
/// is the receiver's controls, and the editor beside it took about 450 px.
#[test]
fn an_imported_surface_opens_collapsed_from_one_node_or_a_fleet() {
    let clock = crate::gesture_clock::test::Clock::new();
    let stub = serve_seats();
    let mut app = app_with(&["A", "B", "C", "D"]);
    let id = three_chosen(&mut app, &clock, &stub);
    clock.advance(Duration::from_secs(1));
    let a = track(&app, "A");
    drop_on(
        &mut app,
        Item::Node(node(id, "/seat/1")),
        DropTarget::Column(a),
    );
    assert_eq!(expanded(&app, &["A", "B", "C"]), [false, false, false]);

    clock.advance(Duration::from_secs(1));
    browser(&mut app, BrowserAction::Press(Item::Node(node(id, "/mix"))));
    browser(&mut app, BrowserAction::Release);
    clock.advance(Duration::from_secs(1));
    let d = track(&app, "D");
    drop_on(
        &mut app,
        Item::Node(node(id, "/mix")),
        DropTarget::Column(d),
    );
    assert_eq!(expanded(&app, &["D"]), [false]);
}
