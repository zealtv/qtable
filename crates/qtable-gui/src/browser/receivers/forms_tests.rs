//! A node's other forms (`OVERLOADS`) in the Browser: the chip, the rows it opens, the ticks,
//! and what a drop does with them. The trees are small ones served by a stub receiver, so
//! nothing real is asked.
use super::tests::{add, app_with, drop_on, host_port, node, run, send, track};
use super::*;
use crate::browser::{DropTarget, Item};
use crate::info::Subject;
use qtable_engine::oscquery::FormStatus;

use super::stub::Stub;

/// A tree with one parameter that has four other forms (one usable as an event, a stop, one
/// qtable can't send, and one that stays offered), a plain parameter, and a node with no form
/// of its own whose first overload stands in for it.
const TREE: &str = r#"{"FULL_PATH":"/","CONTENTS":{
  "m":{"FULL_PATH":"/m","CONTENTS":{
    "gain":{"FULL_PATH":"/m/gain","TYPE":"f","ACCESS":3,"VALUE":[0.5],"RANGE":[{"MIN":0.0,"MAX":1.0}],
      "DESCRIPTION":"Output level",
      "OVERLOADS":[
        {"TYPE":"ff","ACCESS":2,"DESCRIPTION":"Fade to a value over a duration","RANGE":[{"MIN":0.0,"MAX":1.0},{"MIN":0}]},
        {"TYPE":"s","ACCESS":2,"DESCRIPTION":"Stop: freeze at the current output","RANGE":[{"VALS":["stop"]}]},
        {"TYPE":"d","ACCESS":2,"DESCRIPTION":"A double, which qtable cannot send"},
        {"TYPE":"fff","ACCESS":2,"DESCRIPTION":"Fade from one value to another over a duration","RANGE":[{"MIN":0.0,"MAX":1.0},{"MIN":0.0,"MAX":1.0},{"MIN":0}]}
      ]},
    "plain":{"FULL_PATH":"/m/plain","TYPE":"f","ACCESS":3,"VALUE":[0.5],"RANGE":[{"MIN":0.0,"MAX":1.0}]}
  }},
  "bare":{"FULL_PATH":"/bare","DESCRIPTION":"No form of its own","ACCESS":2,
    "OVERLOADS":[
      {"TYPE":"ii","ACCESS":2,"DESCRIPTION":"Pitch and velocity","RANGE":[{"MIN":0,"MAX":127},{"MIN":0,"MAX":127}]},
      {"TYPE":"iii","ACCESS":2,"DESCRIPTION":"Pitch, velocity and channel","RANGE":[{"MIN":0,"MAX":127},{"MIN":0,"MAX":127},{"MIN":0,"MAX":15}]}
    ]}
}}"#;

const GAIN: &str = "/m/gain";

fn serve_overloads() -> Stub {
    let stub = Stub::start();
    stub.serve_server(TREE, r#"{"NAME":"Forms","OSC_PORT":9000}"#);
    stub
}

fn namespace(app: &App, id: ServerId) -> &Namespace {
    app.receivers
        .server(id)
        .and_then(|server| server.namespace.as_ref())
        .expect("fetched")
}

fn texts(app: &App) -> Vec<String> {
    crate::browser::tests::rendered_texts(crate::browser::view(app))
}

fn lines(app: &App, subject: Subject) -> Vec<String> {
    info_lines(&app.receivers, &subject)
        .into_iter()
        .map(|(line, _)| line)
        .collect()
}

/// The Surface's event and parameter addresses on `track`, events first.
fn addresses(app: &App, track: TrackId) -> (Vec<String>, Vec<String>) {
    let devices = &app.project().track(track).unwrap().devices;
    let surface = devices[0].surface_view(&app.project().definitions).unwrap();
    (
        surface
            .events()
            .iter()
            .map(|e| e.path.text().to_owned())
            .collect(),
        surface
            .parameters()
            .iter()
            .map(|p| p.path.text().to_owned())
            .collect(),
    )
}

/// Open `/m` and `/` containers the tests look into.
fn open_all(app: &mut App, id: ServerId) {
    let _ = send(app, Action::Expand(node(id, "/m")));
}

#[test]
fn a_node_with_other_forms_shows_a_chip_and_lists_them_only_when_it_is_clicked() {
    let stub = serve_overloads();
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    open_all(&mut app, id);
    let ns = namespace(&app, id);
    assert_eq!(ns.overloads(GAIN).len(), 4);
    assert!(ns.overloads("/m/plain").is_empty(), "a plain node has none");

    // Quiet: the chip counts them, and none of their words show yet.
    let before = texts(&app);
    assert!(before.iter().any(|t| t == "4"), "the chip: {before:?}");
    assert!(
        !before.iter().any(|t| t.contains("Fade to a value")),
        "{before:?}"
    );
    assert_eq!(
        before.iter().filter(|t| t.as_str() == "ff").count(),
        0,
        "{before:?}"
    );

    // Clicking the chip lists the forms as rows: type, then the receiver's own description.
    let _ = send(&mut app, Action::Forms(node(id, GAIN)));
    let open = texts(&app);
    for expected in [
        "ff",
        "Fade to a value over a duration",
        "s",
        "Stop: freeze at the current output",
        "d",
        "fff",
    ] {
        assert!(open.iter().any(|t| t == expected), "{expected}: {open:?}");
    }
    // Clicking it again hides them, and the node's navigation rows are the nodes alone.
    assert!(
        app.receivers.rows().iter().all(|row| row.address != "ff"),
        "form rows are not nodes"
    );
    let _ = send(&mut app, Action::Forms(node(id, GAIN)));
    assert_eq!(texts(&app), before);
    // A node with no other forms has nothing to open.
    let _ = send(&mut app, Action::Forms(node(id, "/m/plain")));
    assert!(!namespace(&app, id).forms_shown("/m/plain"));
}

#[test]
fn what_the_mapping_made_of_each_form_decides_whether_it_can_be_ticked() {
    let stub = serve_overloads();
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    open_all(&mut app, id);
    let status = |at: usize| namespace(&app, id).overloads(GAIN)[at].status;
    assert_eq!(status(0), FormStatus::Offered);
    assert!(matches!(status(2), FormStatus::Unusable(_)), "a d");

    // Tick `ff`: ticked, and the chip reads it. Tick it again: unticked.
    let _ = send(&mut app, Action::Tick(node(id, GAIN), 0));
    let ns = namespace(&app, id);
    assert!(ns.is_ticked(GAIN, &ns.overloads(GAIN)[0]));
    assert_eq!(ns.ticks_at(GAIN), 1);
    let chip = texts(&app);
    assert!(chip.iter().any(|t| t == "+1 of 4"), "{chip:?}");
    let _ = send(&mut app, Action::Tick(node(id, GAIN), 0));
    assert_eq!(namespace(&app, id).ticks_at(GAIN), 0);

    // A form qtable can't send can't be ticked.
    let _ = send(&mut app, Action::Tick(node(id, GAIN), 2));
    assert_eq!(namespace(&app, id).ticks_at(GAIN), 0);

    // A node with no form of its own has its first usable overload standing in: it is already
    // imported, so a tick on it changes nothing, and only the next is offered.
    let bare = |at: usize| namespace(&app, id).overloads("/bare")[at].status;
    assert_eq!(bare(0), FormStatus::Imported);
    assert_eq!(bare(1), FormStatus::Offered);
    let _ = send(&mut app, Action::Tick(node(id, "/bare"), 0));
    assert_eq!(namespace(&app, id).ticks_at("/bare"), 0);
    let _ = send(&mut app, Action::Tick(node(id, "/bare"), 1));
    assert_eq!(namespace(&app, id).ticks_at("/bare"), 1);
}

#[test]
fn a_ticked_form_goes_into_the_drop_and_unticked_forms_add_nothing() {
    let stub = serve_overloads();
    let mut app = app_with(&["Plain", "Ticked"]);
    let id = add(&mut app, &host_port(&stub));
    open_all(&mut app, id);
    let (plain, ticked) = (track(&app, "Plain"), track(&app, "Ticked"));

    // Nothing ticked: the node's own form only, whatever it lists.
    drop_on(
        &mut app,
        Item::Node(node(id, "/m")),
        DropTarget::Column(plain),
    );
    let (events, parameters) = addresses(&app, plain);
    assert!(events.is_empty(), "{events:?}");
    assert_eq!(parameters.len(), 2, "gain and plain: {parameters:?}");

    // Tick `fff`: the drop makes one event more, at the node's address, and nothing else.
    let _ = send(&mut app, Action::Tick(node(id, GAIN), 3));
    drop_on(
        &mut app,
        Item::Node(node(id, "/m")),
        DropTarget::Column(ticked),
    );
    let (events, parameters) = addresses(&app, ticked);
    assert_eq!(events.len(), 1, "{events:?}");
    assert!(events[0].ends_with("gain"), "{events:?}");
    assert_eq!(parameters.len(), 2, "{parameters:?}");
    assert_eq!(
        app.status.message().unwrap().matches("3 entries").count(),
        1,
        "{:?}",
        app.status.message()
    );
}

#[test]
fn only_the_forms_ticked_at_or_below_the_dropped_node_go_with_it() {
    let stub = serve_overloads();
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    let _ = send(&mut app, Action::Tick(node(id, GAIN), 0));
    let _ = send(&mut app, Action::Tick(node(id, "/bare"), 1));
    let ns = namespace(&app, id);
    let paths = |address: &str| -> Vec<String> {
        ns.ticked_under(address)
            .into_iter()
            .map(|f| format!("{}:{}", f.full_path, f.form))
            .collect()
    };
    assert_eq!(paths("/m"), ["/m/gain:ff"]);
    assert_eq!(paths(GAIN), ["/m/gain:ff"]);
    assert_eq!(paths("/bare"), ["/bare:iii"]);
    assert_eq!(paths("/m/plain"), Vec::<String>::new());
    assert_eq!(paths("/"), ["/bare:iii", "/m/gain:ff"], "the whole tree");

    // A drop of `/m` leaves `/bare`'s tick unsent: no event of `iii`'s, and no notice that a
    // tick named no form.
    let strings = track(&app, "Strings");
    drop_on(
        &mut app,
        Item::Node(node(id, "/m")),
        DropTarget::Column(strings),
    );
    let (events, _) = addresses(&app, strings);
    assert_eq!(events.len(), 1, "{events:?}");
    assert!(!events[0].contains("bare"), "{events:?}");
}

#[test]
fn a_refetch_keeps_what_was_ticked_and_opened_while_the_form_is_still_offered() {
    let stub = serve_overloads();
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    open_all(&mut app, id);
    let _ = send(&mut app, Action::Forms(node(id, GAIN)));
    let _ = send(&mut app, Action::Tick(node(id, GAIN), 0));
    let _ = send(&mut app, Action::Tick(node(id, GAIN), 3));

    let again = |app: &mut App| {
        let task = send(app, Action::Toggle(id));
        run(app, task);
        let task = send(app, Action::Toggle(id));
        run(app, task);
    };
    again(&mut app);
    let ns = namespace(&app, id);
    assert!(ns.forms_shown(GAIN), "the list stays open");
    assert_eq!(ns.ticks_at(GAIN), 2);

    // The receiver now lists `ff` no more: its tick goes, the other stays.
    let without = TREE.replace(
        r#"{"TYPE":"ff","ACCESS":2,"DESCRIPTION":"Fade to a value over a duration","RANGE":[{"MIN":0.0,"MAX":1.0},{"MIN":0}]},"#,
        "",
    );
    assert_ne!(without, TREE);
    stub.serve_server(&without, r#"{"NAME":"Forms","OSC_PORT":9000}"#);
    again(&mut app);
    let ns = namespace(&app, id);
    assert_eq!(ns.overloads(GAIN).len(), 3);
    assert_eq!(
        ns.ticked_under(GAIN)
            .into_iter()
            .map(|f| f.form)
            .collect::<Vec<_>>(),
        ["fff"]
    );
}

#[test]
fn the_info_view_says_what_each_form_became_and_why() {
    let stub = serve_overloads();
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    open_all(&mut app, id);
    let form = |app: &App, at: usize| lines(app, Subject::ReceiverForm(node(id, GAIN), at));

    let offered = form(&app, 0);
    assert_eq!(offered[0], "/m/gain · ff");
    assert_eq!(offered[1], "Fade to a value over a duration");
    assert_eq!(offered[2], "Not imported. Tick to add it as an event.");
    let unusable = form(&app, 2);
    assert!(unusable[2].starts_with("Left out: "), "{unusable:?}");
    assert!(!unusable[2].contains("unsupported_type"), "{unusable:?}");
    let stand_in = lines(&app, Subject::ReceiverForm(node(id, "/bare"), 0));
    assert!(
        stand_in[2].starts_with("Imported as this node's form"),
        "{stand_in:?}"
    );

    let _ = send(&mut app, Action::Tick(node(id, GAIN), 0));
    assert_eq!(form(&app, 0)[2], "Ticked: imports as an event");

    // The node itself says it has forms, and the plain one doesn't.
    let node_lines = lines(&app, Subject::ReceiverNode(node(id, GAIN)));
    assert!(
        node_lines
            .iter()
            .any(|l| l.starts_with("4 other forms not imported unless ticked")),
        "{node_lines:?}"
    );
    let plain = lines(&app, Subject::ReceiverNode(node(id, "/m/plain")));
    assert!(!plain.iter().any(|l| l.contains("other form")), "{plain:?}");
}

#[test]
fn a_ticked_form_comes_in_when_the_node_is_loaded_by_double_click_or_return_too() {
    let stub = serve_overloads();
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    open_all(&mut app, id);
    let strings = track(&app, "Strings");
    let _ = crate::update::update(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(strings, false)),
    );
    let _ = send(&mut app, Action::Tick(node(id, GAIN), 0));
    app.focus = crate::focus::Focus::Browser;
    app.chrome.browser_open = true;
    app.browser.selected = Some(Item::Node(node(id, "/m")));
    let _ = crate::update::update(
        &mut app,
        Message::KeyPressed {
            key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
            modifiers: iced::keyboard::Modifiers::NONE,
            repeat: false,
            ignored: true,
        },
    );
    let (events, _) = addresses(&app, strings);
    assert_eq!(events.len(), 1, "{events:?}");
}

/// `/seat/1` to `/seat/3`, each a `gain` parameter with a `ff` overload reporting no value.
fn serve_seats() -> Stub {
    let seat = |n: u32| {
        format!(
            r#""{n}":{{"FULL_PATH":"/seat/{n}","CONTENTS":{{"gain":{{"FULL_PATH":"/seat/{n}/gain","TYPE":"f","ACCESS":3,"VALUE":[0.{n}],"RANGE":[{{"MIN":0.0,"MAX":1.0}}],"OVERLOADS":[{{"TYPE":"ff","ACCESS":2,"DESCRIPTION":"Fade","RANGE":[{{"MIN":0.0,"MAX":1.0}},{{"MIN":0}}]}}]}}}}}}"#
        )
    };
    let tree = format!(
        r#"{{"FULL_PATH":"/","CONTENTS":{{"seat":{{"FULL_PATH":"/seat","CONTENTS":{{{},{},{}}}}}}}}}"#,
        seat(1),
        seat(2),
        seat(3)
    );
    let stub = Stub::start();
    stub.serve_server(&tree, r#"{"NAME":"Seats","OSC_PORT":9000}"#);
    stub
}

#[test]
fn a_form_ticked_on_any_seat_of_a_fleet_drop_is_an_event_of_the_shared_definition() {
    let stub = serve_seats();
    let mut app = app_with(&["A", "B", "C"]);
    let id = add(&mut app, &host_port(&stub));
    let _ = send(&mut app, Action::Expand(node(id, "/seat")));
    let seats: Vec<NodeRef> = (1..=3).map(|n| node(id, &format!("/seat/{n}"))).collect();
    let fleet = |app: &mut App| {
        app.browser.nodes = seats.clone();
        app.browser.selected = Some(Item::Node(seats[1].clone()));
    };
    let a = track(&app, "A");

    // Ticked on the second seat's gain only: the one definition gets the event, and each seat's
    // Surface is the same shape.
    let _ = send(&mut app, Action::Tick(node(id, "/seat/2/gain"), 0));
    fleet(&mut app);
    drop_on(
        &mut app,
        Item::Node(seats[1].clone()),
        DropTarget::Column(a),
    );
    let message = app.status.message().unwrap().to_owned();
    assert!(
        message.contains("3 Surfaces (A to C), 2 entries"),
        "{message}"
    );
    for name in ["A", "B", "C"] {
        let (events, parameters) = addresses(&app, track(&app, name));
        assert_eq!(events.len(), 1, "{name}: {events:?}");
        assert_eq!(parameters.len(), 1, "{name}: {parameters:?}");
    }

    // Unticked: one entry each.
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    let _ = send(&mut app, Action::Tick(node(id, "/seat/2/gain"), 0));
    fleet(&mut app);
    drop_on(
        &mut app,
        Item::Node(seats[1].clone()),
        DropTarget::Column(a),
    );
    let message = app.status.message().unwrap();
    assert!(
        message.contains("3 Surfaces (A to C), 1 entry"),
        "{message}"
    );
}
