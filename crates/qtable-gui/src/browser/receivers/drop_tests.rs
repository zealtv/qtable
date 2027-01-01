//! A drop's one node on one track: the click that chooses it, whatever keys are held, and the
//! receiver asked again first when its tree has aged.
use super::tests::{add, app_with, browser, drop_on, host_port, node, track};
use super::*;
use crate::browser::{Action as BrowserAction, DropTarget, Item};
use iced::keyboard::Modifiers;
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
pub(super) fn age(app: &mut App, id: ServerId) {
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

/// Shift and cmd choose a row as a plain click does, and a drag with either carries that one node.
#[test]
fn a_shift_or_cmd_click_chooses_one_row_and_its_drag_places_one_surface() {
    let clock = crate::gesture_clock::test::Clock::new();
    for held in [Modifiers::NONE, Modifiers::SHIFT, Modifiers::COMMAND] {
        let stub = serve_seats();
        let mut app = app_with(&["A", "B", "C"]);
        let id = add(&mut app, &host_port(&stub));
        let _ = crate::update::update(
            &mut app,
            Message::Receivers(Action::Expand(node(id, "/seat"))),
        );
        let item = |at: &str| Item::Node(node(id, at));
        clock.advance(Duration::from_secs(1));
        browser(&mut app, BrowserAction::Press(item("/seat/1")));
        browser(&mut app, BrowserAction::Release);
        clock.advance(Duration::from_secs(1));
        modifiers(&mut app, held);
        browser(&mut app, BrowserAction::Press(item("/seat/3")));
        browser(&mut app, BrowserAction::Release);
        assert_eq!(app.browser.selected, Some(item("/seat/3")), "{held:?}");
        let drawn = crate::browser::tests::rendered_texts(crate::browser::content(&app));
        assert_eq!(
            drawn.iter().filter(|text| *text == "1 entry").count(),
            1,
            "{held:?}: one row reads as chosen"
        );

        clock.advance(Duration::from_secs(1));
        let a = track(&app, "A");
        drop_on(&mut app, item("/seat/3"), DropTarget::Column(a));
        modifiers(&mut app, Modifiers::NONE);
        let on = |name| surfaces(&app, name).len();
        assert_eq!([on("A"), on("B"), on("C")], [1, 0, 0], "{held:?}");
        assert!(near(&gains(&app, &["A"]), &[0.3]), "{held:?}");
    }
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

/// One held for the reply goes in a track of its own as well, though another is chosen meanwhile, and what the
/// reply no longer has adds no track.
#[test]
fn a_drop_in_the_empty_space_from_an_old_tree_waits_for_the_values_reported_now() {
    let stub = serve_seats();
    let mut app = app_with(&["A"]);
    let id = add(&mut app, &host_port(&stub));
    serve_gains(&stub, [0.9, 0.2, 0.3]);
    age(&mut app, id);
    let revision = app.project_revision();
    let seat = Item::Node(node(id, "/seat/1"));
    drop_on(&mut app, seat, DropTarget::Empty);
    assert_eq!(app.project_revision(), revision + 1, "one step");
    assert_eq!(app.project().tracks.len(), 2);
    assert!(near(&gains(&app, &["Seats"]), &[0.9]));

    let bare = r#"{"FULL_PATH":"/","CONTENTS":{}}"#;
    stub.serve_server(bare, r#"{"NAME":"Seats","OSC_PORT":9000}"#);
    age(&mut app, id);
    let gone = Item::Node(node(id, "/seat/2"));
    drop_on(&mut app, gone, DropTarget::Empty);
    assert_eq!(app.project().tracks.len(), 2);
    assert_eq!(
        app.status.message(),
        Some("Can't import Seats /seat/2: the receiver no longer has it")
    );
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
