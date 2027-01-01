//! The menu on a receiver's row: which items it offers for which node and why not, and what each
//! makes on the selected track.
use super::tests::{add, app_with, host_port, node, project, run, send, track};
use super::*;
use crate::browser::{DropTarget, Item};
use crate::context_menu::{Entry, MenuTarget};
use crate::info::Subject;
use crate::status::Severity;
use qtable_engine::model::{Device, SurfaceView, TARGET_PATH};

use super::stub::Stub;

/// `/seat` holds `seats` (alike), `/seat/master` (an entry more) and `/seat/count` (a method);
/// beside it a lone container, two bare methods, and a meter that makes no entry.
fn serve_family(seats: &[String]) -> Stub {
    let gain = |at: &str| {
        format!(
            r#""gain":{{"FULL_PATH":"/seat/{at}/gain","TYPE":"f","ACCESS":3,"VALUE":[0.5]}},
               "note":{{"FULL_PATH":"/seat/{at}/note","TYPE":"i","ACCESS":2}}"#
        )
    };
    let mut children: Vec<String> = seats
        .iter()
        .map(|at| {
            format!(
                r#""{at}":{{"FULL_PATH":"/seat/{at}","CONTENTS":{{{}}}}}"#,
                gain(at)
            )
        })
        .collect();
    children.push(format!(
        r#""master":{{"FULL_PATH":"/seat/master","CONTENTS":{{{},
            "mute":{{"FULL_PATH":"/seat/master/mute","TYPE":"T","ACCESS":3,"VALUE":[true]}}}}}}"#,
        gain("master")
    ));
    children.push(
        r#""count":{"FULL_PATH":"/seat/count","TYPE":"i","ACCESS":3,"VALUE":[4]}"#.to_owned(),
    );
    let tree = format!(
        r#"{{"FULL_PATH":"/","CONTENTS":{{
            "seat":{{"FULL_PATH":"/seat","CONTENTS":{{{}}}}},
            "mixer":{{"FULL_PATH":"/mixer","CONTENTS":{{
                "level":{{"FULL_PATH":"/mixer/level","TYPE":"f","ACCESS":3,"VALUE":[0.5]}}}}}},
            "fader":{{"FULL_PATH":"/fader","CONTENTS":{{
                "1":{{"FULL_PATH":"/fader/1","TYPE":"f","ACCESS":3,"VALUE":[0.5]}},
                "2":{{"FULL_PATH":"/fader/2","TYPE":"f","ACCESS":3,"VALUE":[0.5]}}}}}},
            "meters":{{"FULL_PATH":"/meters","CONTENTS":{{
                "in":{{"FULL_PATH":"/meters/in","TYPE":"f","ACCESS":1,"VALUE":[0.5]}}}}}}}}}}"#,
        children.join(",")
    );
    let stub = Stub::start();
    stub.serve_server(
        &tree,
        r#"{"NAME":"Seats","OSC_IP":"127.0.0.1","OSC_PORT":9,"OSC_TRANSPORT":"UDP"}"#,
    );
    stub
}

fn seats() -> Vec<String> {
    ["0", "1", "2", "3", "all"].map(str::to_owned).to_vec()
}

/// An app on `tracks` with the family's server open.
fn open_family(tracks: &[&str]) -> (Stub, App, ServerId) {
    let stub = serve_family(&seats());
    let mut app = app_with(tracks);
    let id = add(&mut app, &host_port(&stub));
    (stub, app, id)
}

fn select(app: &mut App, name: &str) -> TrackId {
    let id = track(app, name);
    let _ = crate::update::update(
        app,
        Message::Grid(crate::grid::Action::SelectTrack(id, false)),
    );
    id
}

/// The menu a right-click on `at` opens: each item's label, and its Info View line with whether
/// it can be pressed.
fn menu(app: &mut App, at: &NodeRef) -> Vec<(&'static str, bool, String)> {
    let _ = send(app, Action::Menu(at.clone()));
    assert_eq!(app.menu_target(), Some(MenuTarget::Receiver(at.clone())));
    crate::context_menu::current_entries(app, MenuTarget::Receiver(at.clone()))
        .into_iter()
        .map(|entry| match entry {
            Entry::Command {
                label,
                enabled,
                subject: Some(subject),
                ..
            } => {
                let lines = super::info_lines(&app.receivers, &subject);
                (label, enabled, lines[0].0.clone())
            }
            other => panic!("not a command that says what it acts on: {other:?}"),
        })
        .collect()
}

fn import_as(app: &mut App, at: &NodeRef, kind: ImportKind) {
    let task = send(app, Action::Import(at.clone(), kind));
    super::tests::drive(app, task, true);
}

fn surface<'a>(app: &'a App, name: &str) -> (&'a Device, SurfaceView<'a>) {
    let project = app.project();
    let [device] = &project.track(track(app, name)).unwrap().devices[..] else {
        panic!("one device on {name}")
    };
    (device, device.surface_view(&project.definitions).unwrap())
}

/// The addresses under the Surface's entries as typed: absolute, or relative to its Target Path.
fn entry_paths(view: &SurfaceView<'_>) -> Vec<String> {
    let mut paths: Vec<String> = view
        .parameters()
        .iter()
        .filter(|p| p.key.0 != TARGET_PATH)
        .map(|p| format!("{:?}", p.path))
        .chain(view.events().iter().map(|e| format!("{:?}", e.path)))
        .collect();
    paths.sort();
    paths
}

#[test]
fn a_right_click_chooses_the_row_and_offers_what_its_node_allows() {
    let (_stub, mut app, id) = open_family(&["Chase"]);
    const LABELS: [&str; 3] = ["Import", "Import Relative", "Import Relative with Variable"];
    let offered = |app: &mut App, at: &str| {
        let row = node(id, at);
        let items = menu(app, &row);
        assert_eq!(app.browser.selected, Some(Item::Node(row)), "{at}");
        // A server's own row has Add as Output after them (`server_output_tests`).
        assert_eq!(items.len(), if at == "/" { 4 } else { 3 }, "{at}");
        assert_eq!(
            items.iter().take(3).map(|i| i.0).collect::<Vec<_>>(),
            LABELS
        );
        items
            .into_iter()
            .take(3)
            .map(|(_, enabled, info)| (enabled, info))
            .collect::<Vec<_>>()
    };
    let on = |text: &str| (true, text.to_owned());
    let off = |text: &str| (false, text.to_owned());
    let root = "The whole tree has nothing to be relative to";
    assert_eq!(
        offered(&mut app, "/"),
        [
            on("Imports all 17 entries at the addresses the receiver gives."),
            off(root),
            off(root),
        ]
    );
    let method = "Nothing under /fader/1 to be relative to";
    assert_eq!(
        offered(&mut app, "/fader/1"),
        [
            on("Imports /fader/1 at the address the receiver gives."),
            off(method),
            off(method),
        ]
    );
    assert_eq!(
        offered(&mut app, "/mixer"),
        [
            on("Imports the entry under /mixer at the address the receiver gives."),
            on(
                "Imports the entry under /mixer with paths relative to it. The Surface's Target \
                 Path starts as /mixer: change it to point the Surface at another node."
            ),
            off("No sibling is shaped like /mixer"),
        ]
    );
    assert_eq!(
        offered(&mut app, "/seat/3"),
        [
            on("Imports the 2 entries under /seat/3 at the addresses the receiver gives."),
            on(
                "Imports the 2 entries under /seat/3 with paths relative to it. The Surface's \
                 Target Path starts as /seat/3: change it to point the Surface at another node."
            ),
            on(
                "Imports the 2 entries under /seat/3 with paths relative to it. The Surface's \
                 Target Path is /seat/{seat}: seat is 0..3, all, and starts on 3."
            ),
        ]
    );
    let dim = "Nothing to import at Seats /meters";
    assert_eq!(offered(&mut app, "/meters"), [off(dim), off(dim), off(dim)]);

    // The variable's item also names the siblings it leaves out.
    let _ = send(&mut app, Action::Menu(node(id, "/seat/3")));
    let subject = Subject::ReceiverImport(node(id, "/seat/3"), ImportKind::Variable);
    assert_eq!(
        super::info_lines(&app.receivers, &subject)[1],
        (
            "2 unlike siblings left out: /seat/master, /seat/count".to_owned(),
            true
        )
    );
}

/// A disabled item's reason and a refused import's are the engine's one text.
#[test]
fn an_item_is_off_for_the_reason_its_import_is_refused() {
    let (_stub, mut app, id) = open_family(&["Chase"]);
    select(&mut app, "Chase");
    let revision = app.project_revision();
    let mut refused = 0;
    for at in ["/", "/fader/1", "/mixer"] {
        let row = node(id, at);
        for (kind, (label, enabled, why)) in ImportKind::ALL.into_iter().zip(menu(&mut app, &row)) {
            if enabled {
                continue;
            }
            refused += 1;
            import_as(&mut app, &row, kind);
            assert_eq!(app.status.severity(), Severity::Error, "{at} {label}");
            let said = app.status.message().unwrap().to_owned();
            assert!(
                said.starts_with("Can't import Seats")
                    && said.to_lowercase().ends_with(&why.to_lowercase()),
                "{at} {label}: {said:?} against {why:?}"
            );
        }
    }
    assert_eq!(refused, 5);
    assert_eq!(app.project_revision(), revision, "nothing placed");
}

#[test]
fn a_right_press_on_a_row_opens_its_menu() {
    use iced::advanced::widget::{Operation, Tree};
    use iced::advanced::{Layout, Shell, layout, mouse};
    use iced::{Event, Point, Rectangle, Size};
    #[derive(Default)]
    struct Mixer(Option<Rectangle>);
    impl Operation for Mixer {
        fn text(&mut self, _: Option<&iced::widget::Id>, bounds: Rectangle, text: &str) {
            if text == "mixer" {
                self.0 = Some(bounds);
            }
        }
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
    }
    let (_stub, app, id) = open_family(&["Chase"]);
    let mut element = super::view(&app);
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let laid = element.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, Size::new(300.0, 2000.0)),
    );
    let mut seen = Mixer::default();
    element
        .as_widget_mut()
        .operate(&mut tree, Layout::new(&laid), &renderer, &mut seen);
    let at: Point = seen.0.expect("the row for /mixer").center();
    let mut messages = Vec::new();
    element.as_widget_mut().update(
        &mut tree,
        &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
        Layout::new(&laid),
        mouse::Cursor::Available(at),
        &renderer,
        &mut iced::advanced::clipboard::Null,
        &mut Shell::new(&mut messages),
        &Rectangle::new(Point::ORIGIN, Size::new(300.0, 2000.0)),
    );
    assert!(
        matches!(&messages[..], [Message::Receivers(Action::Menu(row))] if *row == node(id, "/mixer")),
        "{messages:?}"
    );
}

#[test]
fn import_relative_points_one_surface_at_the_node_with_its_editor_showing() {
    let (_stub, mut app, id) = open_family(&["Lead", "Chase"]);
    select(&mut app, "Chase");
    let before = app.project().clone();
    let row = node(id, "/seat/3");
    menu(&mut app, &row);
    import_as(&mut app, &row, ImportKind::Relative);
    assert!(app.menu_target().is_none(), "the menu closed");
    let (device, view) = surface(&app, "Chase");
    assert!(device.expanded, "the Target Path shows");
    assert_eq!(view.path().as_str(), "/seat/3");
    assert!(view.variables().is_empty());
    assert_eq!(
        entry_paths(&view),
        [r#"Relative("/gain")"#, r#"Relative("/note")"#]
    );
    assert_eq!(
        app.status.message(),
        Some("Imported Seats /seat/3 relative: 2 entries on Chase, to Seats")
    );
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(app.project().tracks, before.tracks, "one step");
    assert_eq!(app.project().outputs, before.outputs);
}

#[test]
fn a_path_variable_reaches_the_like_siblings_and_its_cell_names_the_others() {
    let (_stub, mut app, id) = open_family(&["Chase"]);
    select(&mut app, "Chase");
    let row = node(id, "/seat/3");
    menu(&mut app, &row);
    import_as(&mut app, &row, ImportKind::Variable);
    let (device, view) = surface(&app, "Chase");
    assert!(device.expanded);
    assert_eq!(view.path().as_str(), "/seat/{seat}");
    let [variable] = view.variables() else {
        panic!("one variable")
    };
    assert_eq!(variable.values.text(), "0..3, all");
    assert_eq!(variable.current().text(), "3");
    assert_eq!(
        app.status.message(),
        Some(
            "Imported Seats /seat/3 as /seat/{seat}: seat = 0..3, all; 2 entries on Chase; \
             2 unlike siblings left out"
        )
    );

    let cell = Subject::SurfaceField(
        crate::info::EntryRef::surface(
            true,
            track(&app, "Chase"),
            device.id,
            &qtable_engine::model::EntryKey(TARGET_PATH.into()),
        ),
        variable.field_key(),
    );
    assert_eq!(
        super::info_lines(&app.receivers, &cell),
        [(
            "2 unlike siblings left out: /seat/master, /seat/count".to_owned(),
            true
        )]
    );
    // Another set's devices take the same ids.
    app.reset_for_project();
    assert!(super::info_lines(&app.receivers, &cell).is_empty());
}

#[test]
fn import_from_the_menu_is_the_absolute_import_a_drop_makes() {
    let (_stub, mut app, id) = open_family(&["Dropped", "Picked"]);
    let row = node(id, "/seat/3");
    let dropped = track(&app, "Dropped");
    super::tests::drop_on(
        &mut app,
        Item::Node(row.clone()),
        DropTarget::Column(dropped),
    );
    select(&mut app, "Picked");
    menu(&mut app, &row);
    import_as(&mut app, &row, ImportKind::Absolute);
    assert_eq!(
        app.status.message(),
        Some("Imported Seats /seat/3: 2 entries on Picked, sending to Seats (127.0.0.1:9)")
    );
    let absolute = [r#"Absolute("/seat/3/gain")"#, r#"Absolute("/seat/3/note")"#];
    for name in ["Dropped", "Picked"] {
        let (device, view) = surface(&app, name);
        assert!(!device.expanded, "{name}");
        assert!(view.path().is_empty(), "{name}");
        assert_eq!(entry_paths(&view), absolute, "{name}");
    }
}

#[test]
fn a_menu_import_needs_a_track_that_takes_a_surface() {
    let (_stub, mut app, id) = open_family(&["Chase"]);
    let row = node(id, "/seat/3");
    app.selection.owner = None;
    app.selection.anchor = None;
    app.selection.tracks.clear();
    app.selection.clip = None;
    let revision = app.project_revision();
    import_as(&mut app, &row, ImportKind::Relative);
    assert_eq!(
        app.status.message(),
        Some("Select a track to load a device")
    );
    assert_eq!(app.project_revision(), revision);
}

/// A relative entry takes the Paths above it, so one set on the track would send it elsewhere.
#[test]
fn a_relative_import_is_refused_whole_when_a_path_would_move_an_address() {
    let (_stub, mut app, id) = open_family(&["Chase"]);
    let chase = select(&mut app, "Chase");
    app.engine
        .execute(Command::Edit(
            qtable_engine::edit::ProjectEdit::SetTrackPath {
                track: chase,
                path: "/stage".into(),
            },
        ))
        .unwrap();
    let revision = app.project_revision();
    let outputs = app.project().outputs.len();
    for kind in [ImportKind::Relative, ImportKind::Variable] {
        import_as(&mut app, &node(id, "/seat/3"), kind);
        let message = app.status.message().unwrap();
        assert!(
            message.contains("Chase's Path (/stage) would move"),
            "{message}"
        );
        assert_eq!(app.project_revision(), revision, "the set is as it was");
        assert_eq!(app.project().outputs.len(), outputs);
    }
    import_as(&mut app, &node(id, "/seat/3"), ImportKind::Absolute);
    assert_eq!(app.project_revision(), revision + 1, "no Path moves it");
}

/// The receiver is asked again for a tree that has aged, as a drop asks it, and the kind chosen
/// is the kind that lands.
#[test]
fn a_menu_import_from_an_old_tree_asks_the_receiver_first() {
    let (stub, mut app, id) = open_family(&["Chase"]);
    select(&mut app, "Chase");
    let asked = stub.request_lines().len();
    let namespace = app.receivers.server_mut(id).unwrap().namespace.as_mut();
    namespace.unwrap().at = Instant::now()
        .checked_sub(FRESH + Duration::from_secs(1))
        .unwrap();
    import_as(&mut app, &node(id, "/seat/1"), ImportKind::Variable);
    assert_eq!(stub.request_lines().len(), asked + 2);
    let (_, view) = surface(&app, "Chase");
    assert_eq!(view.path().as_str(), "/seat/{seat}");
    assert_eq!(view.variables()[0].current().text(), "1");
}

#[test]
fn the_menu_closes_when_the_tree_it_shows_is_replaced() {
    let (_stub, mut app, id) = open_family(&["Chase"]);
    let task = fetch(&mut app, id);
    menu(&mut app, &node(id, "/seat/3"));
    run(&mut app, task);
    assert!(app.menu_target().is_none());
}

#[test]
fn a_receiver_that_has_not_answered_offers_no_import_and_says_what_to_do() {
    let stub = Stub::start();
    let mut app = super::tests::app_of(project(&["Chase"]));
    let _ = send(&mut app, Action::AddressChanged(host_port(&stub)));
    let _ = send(&mut app, Action::Add); // never run: no reply
    let id = app.receivers.servers()[0].id;
    for (label, enabled, why) in menu(&mut app, &node(id, "/")).into_iter().take(3) {
        assert!(!enabled, "{label}");
        assert_eq!(why, UNFETCHED);
    }
}

/// More names than a variable holds: the import is relative, and says why it is no more.
#[test]
fn a_family_too_big_for_a_variable_imports_relative_and_says_why() {
    let names: Vec<String> = (0..300).map(|n| format!("s{n}")).collect();
    let stub = serve_family(&names);
    let mut app = app_with(&["Chase"]);
    let id = add(&mut app, &host_port(&stub));
    select(&mut app, "Chase");
    let row = node(id, "/seat/s7");
    let items = menu(&mut app, &row);
    assert!(items[2].1, "still offered");
    let subject = Subject::ReceiverImport(row.clone(), ImportKind::Variable);
    let why = super::info_lines(&app.receivers, &subject)[1].0.clone();
    let why = why.strip_prefix("No variable: ").expect("why").to_owned();
    import_as(&mut app, &row, ImportKind::Variable);
    let (_, view) = surface(&app, "Chase");
    assert_eq!(view.path().as_str(), "/seat/s7");
    assert!(view.variables().is_empty());
    assert_eq!(
        app.status.message().unwrap(),
        format!(
            "Imported Seats /seat/s7 relative: 2 entries on Chase, to Seats; no variable: {why}"
        )
    );
}
