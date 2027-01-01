//! Apps that take OSC and serve no namespace: their rows, what a drop, a double-click, Return and
//! the menu make of one, how one that serves OSCQuery too shows once, and a fake `_osc._udp` service
//! heard over mDNS on a port of its own. Nothing here plays, and no Output sends to a port in use.
use super::apps::{AppRef, KNOWN};
use super::discovery::{Event, Found, SERVICE, events};
use super::tests::{
    add, app_of, app_with, assert_went_to, browser, drop_on, host_port, project, run, send, serve,
    track,
};
use super::*;
use crate::browser::{Action as BrowserAction, DropTarget, Item};
use crate::context_menu::{Entry, MenuTarget};
use iced::futures::StreamExt;
use mdns_sd::{ServiceDaemon, ServiceInfo};
use qtable_engine::engine::Command;
use qtable_engine::model::{Route, Track};
use std::net::Ipv4Addr;

const LOCAL: Ipv4Addr = Ipv4Addr::LOCALHOST;

fn announced(service: &str, name: &str, address: Ipv4Addr, port: u16) -> Found {
    Found {
        fullname: format!("{name}.{service}"),
        name: name.to_owned(),
        address,
        advertised: vec![address],
        port,
    }
}

fn hear(app: &mut App, event: Event) {
    let _ = send(app, Action::Discovered(event));
}

/// Announce an app by `_osc._udp`; its row's identity.
fn announce(app: &mut App, name: &str, address: Ipv4Addr, port: u16) -> AppRef {
    let found = announced(KNOWN[0].service, name, address, port);
    let id = AppRef(found.fullname.clone());
    hear(app, Event::App(&KNOWN[0], found));
    id
}

fn texts(app: &App) -> Vec<String> {
    crate::browser::tests::rendered_texts(crate::browser::content(app))
}

/// Each app row's name and address.
fn shown(app: &App) -> Vec<(String, String)> {
    app.receivers
        .apps()
        .map(|osc| (osc.name.clone(), osc.endpoint()))
        .collect()
}

fn outputs(app: &App) -> Vec<(String, String, u16)> {
    app.project()
        .outputs
        .iter()
        .map(|output| {
            let to = output.destination().unwrap();
            (output.name.clone(), to.host.clone(), to.port)
        })
        .collect()
}

fn routes_to(app: &App, name: &str, output: TrackId) -> bool {
    app.project()
        .resolved_route(track(app, name))
        .contains(&output)
}

fn undo(app: &mut App) {
    let _ = crate::undo::update(app, crate::undo::Step::Undo);
}

fn select(app: &mut App, name: &str) {
    let id = track(app, name);
    let _ = crate::update::update(
        app,
        Message::Grid(crate::grid::Action::SelectTrack(id, false)),
    );
}

fn status(app: &App) -> String {
    app.status.message().unwrap_or_default().to_owned()
}

#[test]
fn an_announced_app_is_a_row_with_its_address_and_nothing_to_open() {
    let mut app = app_with(&["A"]);
    assert!(texts(&app).iter().any(|t| t == "No receivers found"));
    let id = announce(&mut app, "Mixer", LOCAL, 9123);
    let words = texts(&app);
    assert!(words.iter().any(|t| t == "Mixer"), "{words:?}");
    assert!(words.iter().any(|t| t == "127.0.0.1:9123"), "{words:?}");
    assert!(!words.iter().any(|t| t == "No receivers found"));
    // Its row has no triangle: as many show without it.
    let triangles = |app: &App| texts(app).iter().filter(|t| *t == "▶").count();
    let with = triangles(&app);
    hear(&mut app, Event::Lost(id.0));
    assert_eq!(with, triangles(&app));
    assert!(texts(&app).iter().any(|t| t == "No receivers found"));
}

#[test]
fn a_drop_adds_an_output_and_routes_the_track_as_one_undo_step() {
    let mut app = app_with(&["A", "B"]);
    let id = announce(&mut app, "Mixer", LOCAL, 9123);
    let a = track(&app, "A");
    let before = app.project().clone();
    drop_on(&mut app, Item::App(id.clone()), DropTarget::Column(a));
    assert_eq!(
        outputs(&app),
        [("Mixer".to_owned(), "127.0.0.1".to_owned(), 9123)]
    );
    let output = app.project().outputs[0].id;
    assert!(routes_to(&app, "A", output) && !routes_to(&app, "B", output));
    assert!(app.project().track(a).unwrap().devices.is_empty());
    assert_eq!(
        status(&app),
        "A now sends to a new Output, Mixer (127.0.0.1:9123), as well as Main"
    );

    // The next track reuses it, in a step of its own.
    let b = track(&app, "B");
    drop_on(&mut app, Item::App(id), DropTarget::Column(b));
    assert_eq!(app.project().outputs.len(), 1);
    assert!(routes_to(&app, "B", output));
    assert_eq!(
        status(&app),
        "B now sends to Mixer (127.0.0.1:9123), as well as Main"
    );
    assert_eq!(app.engine.undo_label(), Some("Route Track"));
    undo(&mut app);
    assert!(routes_to(&app, "A", output) && !routes_to(&app, "B", output));
    undo(&mut app);
    assert_eq!(app.project().outputs, before.outputs);
    assert_eq!(app.project().tracks, before.tracks, "one undo took both");
}

#[test]
fn a_double_click_return_and_the_menu_add_the_output_and_go_to_it() {
    let clock = crate::gesture_clock::test::Clock::new();
    let by_double_click = |app: &mut App, id: &AppRef| {
        clock.advance(Duration::from_secs(1));
        for _ in 0..2 {
            browser(app, BrowserAction::Press(Item::App(id.clone())));
            browser(app, BrowserAction::Release);
        }
    };
    let by_return = |app: &mut App, id: &AppRef| {
        // Return reaches the Browser only while it has the keyboard.
        app.focus = crate::focus::Focus::Browser;
        app.browser.selected = Some(Item::App(id.clone()));
        browser(app, BrowserAction::Load);
    };
    let by_menu = |app: &mut App, id: &AppRef| {
        let _ = send(app, Action::AppMenu(id.clone()));
        let target = MenuTarget::ReceiverApp(id.clone());
        assert_eq!(app.menu_target(), Some(target.clone()));
        assert_eq!(app.browser.selected, Some(Item::App(id.clone())));
        let entries = crate::context_menu::current_entries(app, target);
        let [
            Entry::Command {
                label: "Add as Output",
                enabled: true,
                message,
                ..
            },
        ] = &entries[..]
        else {
            panic!("one item: {entries:?}")
        };
        let task = crate::update::update(app, message.clone());
        super::tests::drive(app, task, true);
        assert_eq!(app.menu_target(), None);
    };
    type Way<'a> = (&'a str, &'a dyn Fn(&mut App, &AppRef));
    let ways: [Way<'_>; 3] = [
        ("double-click", &by_double_click),
        ("Return", &by_return),
        ("menu", &by_menu),
    ];
    for (way, act) in ways {
        let mut app = app_with(&["A", "B"]);
        let id = announce(&mut app, "Mixer", LOCAL, 9123);
        app.chrome.outputs_open = false;
        let before = app.project().tracks.clone();
        act(&mut app, &id);
        assert_eq!(
            outputs(&app),
            [("Mixer".to_owned(), "127.0.0.1".to_owned(), 9123)],
            "{way}"
        );
        let output = app.project().outputs[0].id;
        assert_eq!(app.project().tracks, before, "{way}: no track is routed");
        assert_went_to(&app, output, way);
        assert!(app.chrome.outputs_open, "{way}");
        assert_eq!(status(&app), "Added the Output Mixer (127.0.0.1:9123)");
        // Again: the one there is gone to, and nothing is added.
        select(&mut app, "A");
        let revision = app.project_revision();
        act(&mut app, &id);
        assert_eq!(app.project_revision(), revision, "{way}");
        assert_went_to(&app, output, way);
        assert_eq!(status(&app), "Mixer (127.0.0.1:9123) is there already");
        undo(&mut app);
        assert!(app.project().outputs.is_empty(), "{way}: one step");
        assert_eq!(app.project().tracks, before, "{way}: one step");
    }
}

#[test]
fn an_output_at_the_address_is_reused_and_a_taken_name_gets_a_number() {
    let mut set = project(&["A"]);
    for (name, port) in [("Stage", 9123), ("Lights", 9124)] {
        let edit = ProjectEdit::AddOutput {
            name: name.into(),
            host: "127.0.0.1".into(),
            port,
        };
        qtable_engine::edit::apply(&mut set, edit).unwrap();
    }
    let mut app = app_of(set);
    let a = track(&app, "A");
    let stage = app.project().outputs[0].id;
    let id = announce(&mut app, "Mixer", LOCAL, 9123);
    drop_on(&mut app, Item::App(id.clone()), DropTarget::Column(a));
    assert_eq!(app.project().outputs.len(), 2, "no third Output");
    assert!(routes_to(&app, "A", stage));

    // Again: it sends there already, so nothing changes, least of all the tick going out.
    let revision = app.project_revision();
    drop_on(&mut app, Item::App(id), DropTarget::Column(a));
    assert_eq!(app.project_revision(), revision);
    assert!(routes_to(&app, "A", stage));
    assert_eq!(status(&app), "A already sends to Stage (127.0.0.1:9123)");

    let id = announce(&mut app, "Lights", Ipv4Addr::new(192, 0, 2, 7), 9124);
    drop_on(&mut app, Item::App(id), DropTarget::Column(a));
    assert_eq!(
        outputs(&app)[2],
        ("Lights 2".to_owned(), "192.0.2.7".to_owned(), 9124)
    );
}

#[test]
fn a_track_that_sends_there_by_main_or_its_group_gets_no_second_output() {
    let mut set = project(&["A"]);
    let main = set.main.id;
    let mut there = Track::new_output(TrackId(999), "there", "127.0.0.1", 9123);
    let edit = ProjectEdit::SetDestination {
        output: main,
        destination: there.output.take(),
    };
    qtable_engine::edit::apply(&mut set, edit).unwrap();
    let a = set.tracks[0].id;
    let edit = ProjectEdit::CreateGroup { tracks: vec![a] };
    qtable_engine::edit::apply(&mut set, edit).unwrap();
    let mut app = app_of(set);
    assert_eq!(app.project().track(a).unwrap().route, Route::Group);
    let id = announce(&mut app, "Mixer", LOCAL, 9123);
    drop_on(&mut app, Item::App(id), DropTarget::Column(a));
    assert!(app.project().outputs.is_empty(), "Main sends there already");
    assert_eq!(app.project().track(a).unwrap().route, Route::Group);

    // A group routes as a track does.
    let group = app.project().tracks.iter().find(|t| t.is_group()).unwrap();
    let group = group.id;
    let id = announce(&mut app, "Lights", LOCAL, 9124);
    drop_on(&mut app, Item::App(id), DropTarget::Column(group));
    let output = app.project().outputs[0].id;
    assert!(routes_to(&app, "A", output), "through its group");
}

/// What a drop of `id` on `target` would do: the place that lights and the words beside the pointer.
fn promised(app: &App, id: &AppRef, target: DropTarget) -> (Option<DropTarget>, String) {
    let item = Item::App(id.clone());
    match crate::browser::landing::landing(app, &item, target) {
        Ok(landing) => (
            landing.mark(),
            landing.words(app.project(), &apps::label(app, id)),
        ),
        Err(refused) => (None, refused),
    }
}

/// Over another Output, the space beside them, their foot or the empty space right of the tracks: the drop adds
/// the app's Output, or goes to it.
#[test]
fn a_drop_among_the_outputs_or_in_the_empty_space_adds_the_apps_output_and_routes_nothing() {
    for place in ["an Output", "the Outputs", "the empty space"] {
        let mut set = project(&["A"]);
        let edit = ProjectEdit::AddOutput {
            name: "Stage".into(),
            host: "127.0.0.1".into(),
            port: 9200,
        };
        qtable_engine::edit::apply(&mut set, edit).unwrap();
        let mut app = app_of(set);
        app.chrome.outputs_open = false;
        let target = match place {
            "an Output" => DropTarget::Column(app.project().outputs[0].id),
            "the Outputs" => DropTarget::Outputs,
            _ => DropTarget::Empty,
        };
        let id = announce(&mut app, "Mixer", LOCAL, 9123);
        let tracks = app.project().tracks.clone();
        assert_eq!(
            promised(&app, &id, target),
            (Some(DropTarget::Outputs), "New Output: Mixer".to_owned()),
            "{place}"
        );
        drop_on(&mut app, Item::App(id.clone()), target);
        assert_eq!(
            outputs(&app),
            [
                ("Stage".to_owned(), "127.0.0.1".to_owned(), 9200),
                ("Mixer".to_owned(), "127.0.0.1".to_owned(), 9123)
            ],
            "{place}"
        );
        assert_eq!(app.project().tracks, tracks, "{place}: no track is routed");
        let mixer = app.project().outputs[1].id;
        let owner = Some(crate::selection::ColumnOwner::Track(mixer));
        assert_eq!(app.selection.owner, owner, "{place}");
        assert!(app.chrome.outputs_open, "{place}");

        // Again, over the same place: its own Output lights, and is gone to.
        select(&mut app, "A");
        let revision = app.project_revision();
        assert_eq!(
            promised(&app, &id, target),
            (
                Some(DropTarget::Column(mixer)),
                "Go to Output: Mixer".to_owned()
            ),
            "{place}"
        );
        drop_on(&mut app, Item::App(id), target);
        assert_eq!(app.project_revision(), revision, "{place}");
        assert_eq!(app.selection.owner, owner, "{place}");
        undo(&mut app);
        assert_eq!(app.project().outputs.len(), 1, "{place}: one step");
    }
}

/// On a track, a group, or a track's device chain: the words name both ends, the track is selected and the
/// Outputs open on the one it now sends to, which isn't selected.
#[test]
fn a_drop_on_a_track_or_a_group_routes_it_selects_it_and_shows_the_output() {
    use crate::selection::ColumnOwner;
    for place in ["title", "chain", "group"] {
        let mut set = project(&["A", "B"]);
        let (a, b) = (set.tracks[0].id, set.tracks[1].id);
        let edit = ProjectEdit::CreateGroup { tracks: vec![b] };
        qtable_engine::edit::apply(&mut set, edit).unwrap();
        let group = set.tracks.iter().find(|t| t.is_group()).unwrap().id;
        let mut app = app_of(set);
        app.chrome.outputs_open = false;
        let id = announce(&mut app, "Mixer", LOCAL, 9123);
        let (target, on, owner) = match place {
            "title" => (DropTarget::Column(a), a, ColumnOwner::Track(a)),
            "chain" => {
                let before = None;
                (
                    DropTarget::Chain { track: a, before },
                    a,
                    ColumnOwner::Track(a),
                )
            }
            _ => (DropTarget::Column(group), group, ColumnOwner::Group(group)),
        };
        let name = app.project().track(on).unwrap().name.clone();
        assert_eq!(
            promised(&app, &id, target),
            (
                Some(DropTarget::Column(on)),
                format!("Send {name} to Mixer")
            )
        );
        drop_on(&mut app, Item::App(id.clone()), target);
        let output = app.project().outputs[0].id;
        assert!(
            app.project().resolved_route(on).contains(&output),
            "{place}"
        );
        assert_eq!(app.selection.owner, Some(owner), "{place}");
        assert_eq!(app.selection.tracks, [on], "{place}");
        assert!(app.chrome.outputs_open, "{place}");

        // Now that it sends there, nothing lights, and a drop changes and moves nothing.
        let elsewhere = if on == a { "B" } else { "A" };
        select(&mut app, elsewhere);
        app.chrome.outputs_open = false;
        let (selected, revision) = (app.selection.owner, app.project_revision());
        assert_eq!(
            promised(&app, &id, target),
            (None, format!("{name} already sends to Mixer")),
            "{place}"
        );
        drop_on(&mut app, Item::App(id), target);
        assert_eq!(app.project_revision(), revision, "{place}");
        assert_eq!(app.selection.owner, selected, "{place}");
        assert!(!app.chrome.outputs_open, "{place}");
        assert_eq!(app.status.severity(), crate::status::Severity::Notice);
    }
}

/// The status line names what else the track sends to, or whose route it left.
#[test]
fn the_status_line_after_a_route_names_the_whole_route() {
    let mut app = app_with(&["A", "B"]);
    let (a, b) = (track(&app, "A"), track(&app, "B"));
    let edit = ProjectEdit::CreateGroup { tracks: vec![b] };
    assert!(crate::edit_actions::run_edit(&mut app, Command::Edit(edit)));
    let group = app.project().group_tracks().next().unwrap().name.clone();
    let mixer = announce(&mut app, "Mixer", LOCAL, 9123);
    let lamp = announce(&mut app, "Lamp", LOCAL, 9124);
    drop_on(&mut app, Item::App(mixer), DropTarget::Column(a));
    drop_on(&mut app, Item::App(lamp.clone()), DropTarget::Column(a));
    assert_eq!(
        status(&app),
        "A now sends to a new Output, Lamp (127.0.0.1:9124), as well as Main and Mixer"
    );
    // B followed its group to Main: from now on it sends to the lamp alone.
    drop_on(&mut app, Item::App(lamp), DropTarget::Column(b));
    assert_eq!(
        status(&app),
        format!("B now sends to Lamp (127.0.0.1:9124), and no longer where {group} does")
    );
    let output = app.project().outputs[1].id;
    assert_eq!(app.project().track(b).unwrap().route, Route::single(output));
}

#[test]
fn a_drop_on_main_changes_nothing_and_says_where_to() {
    let mut app = app_with(&["A"]);
    let id = announce(&mut app, "Mixer", LOCAL, 9123);
    let revision = app.project_revision();
    let main = app.project().main.id;
    drop_on(&mut app, Item::App(id), DropTarget::Column(main));
    assert_eq!(app.project_revision(), revision);
    assert_eq!(
        status(&app),
        "Drop on a track to route it there, or on the Outputs to add one"
    );
}

#[test]
fn resolume_goes_by_the_apps_name_and_another_app_by_all_it_announces() {
    let mut app = app_with(&["A"]);
    let id = announce(&mut app, "Someone - Resolume Avenue", LOCAL, 7000);
    announce(&mut app, "Stage - Left", LOCAL, 9123);
    let names: Vec<_> = shown(&app).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["Resolume Avenue", "Stage - Left"]);
    let found = apps::info_lines(&app.receivers, &id);
    assert_eq!(
        found[1].0,
        "Found on the network as Someone - Resolume Avenue"
    );
    drop_on(&mut app, Item::App(id), DropTarget::Outputs);
    assert_eq!(outputs(&app)[0].0, "Resolume Avenue");
}

/// Over a chain the whole track takes the drop, and no gap is marked.
#[test]
fn a_drop_on_a_device_chain_routes_its_track() {
    let mut app = app_with(&["A"]);
    let a = track(&app, "A");
    let id = announce(&mut app, "Mixer", LOCAL, 9123);
    let over = DropTarget::Chain {
        track: a,
        before: None,
    };
    browser(&mut app, BrowserAction::Press(Item::App(id.clone())));
    app.browser.geometry.borrow_mut().insert(
        "test",
        vec![(
            iced::Rectangle::with_size(iced::Size::new(500.0, 500.0)),
            over,
        )],
    );
    crate::browser::cursor(&mut app, iced::Point::new(50.0, 50.0));
    let drag = app.device_drag.as_ref().unwrap();
    assert_eq!(drag.over, Some(DropTarget::Column(a)));
    assert_eq!(drag.refused, None);
    browser(&mut app, BrowserAction::Cancel);

    drop_on(&mut app, Item::App(id), over);
    assert_eq!(app.project().outputs.len(), 1);
    assert!(routes_to(&app, "A", app.project().outputs[0].id));
}

#[test]
fn a_row_follows_its_app_and_goes_and_returns_with_it() {
    let mut app = app_with(&["A"]);
    let id = announce(&mut app, "Mixer", LOCAL, 9123);
    app.browser.selected = Some(Item::App(id.clone()));
    // The same service at a new port and address: one row, no stale one.
    announce(&mut app, "Mixer", Ipv4Addr::new(192, 0, 2, 7), 9200);
    assert_eq!(
        shown(&app),
        [("Mixer".to_owned(), "192.0.2.7:9200".to_owned())]
    );
    assert_eq!(app.browser.selected, Some(Item::App(id.clone())));

    let _ = send(&mut app, Action::AppMenu(id.clone()));
    hear(&mut app, Event::Lost(id.0.clone()));
    assert!(shown(&app).is_empty());
    assert_eq!(app.browser.selected, None, "the choice goes with the row");
    let revision = app.project_revision();
    let a = track(&app, "A");
    drop_on(&mut app, Item::App(id.clone()), DropTarget::Column(a));
    assert_eq!(app.project_revision(), revision);
    assert_eq!(status(&app), "Mixer is no longer on the network");

    announce(&mut app, "Mixer", LOCAL, 9123);
    assert_eq!(shown(&app).len(), 1);
    // A new browse starts from nothing: what is still there answers it.
    hear(&mut app, Event::Started);
    assert!(shown(&app).is_empty());
}

#[test]
fn the_arrows_step_onto_an_app_row_and_left_and_right_leave_it() {
    use iced::keyboard::{Key, key::Named};
    let mut app = app_with(&["A"]);
    crate::sidebar::show(&mut app, crate::sidebar::ColumnView::Browser);
    let id = announce(&mut app, "Mixer", LOCAL, 9123);
    app.focus = crate::focus::Focus::Browser;
    app.browser.selected = Some(Item::Device(qtable_engine::model::NewDevice::Surface));
    for _ in 0..60 {
        let _ = crate::browser::keyboard(&mut app, &Key::Named(Named::ArrowDown), false, true);
    }
    assert_eq!(app.browser.selected, Some(Item::App(id.clone())));
    for key in [Named::ArrowRight, Named::ArrowLeft] {
        let _ = crate::browser::keyboard(&mut app, &Key::Named(key), false, true);
        assert_eq!(app.browser.selected, Some(Item::App(id.clone())));
    }
}

/// An app that announces both services under one name at one address is its server's row alone,
/// until that server goes.
#[test]
fn an_app_that_announces_both_shows_once_as_the_oscquery_row() {
    let mut app = app_with(&["A"]);
    let id = announce(&mut app, "Both", LOCAL, 9123);
    app.browser.selected = Some(Item::App(id));
    let server = announced(SERVICE, "both", LOCAL, 5552);
    hear(&mut app, Event::Found(server.clone()));
    assert!(shown(&app).is_empty());
    assert_eq!(app.receivers.servers().len(), 1);
    assert_eq!(app.browser.selected, None, "its row is hidden");
    // The same name on another machine is another app.
    announce(&mut app, "Both", Ipv4Addr::new(192, 0, 2, 7), 9123);
    assert_eq!(shown(&app).len(), 1);
    announce(&mut app, "Both", LOCAL, 9123);
    hear(&mut app, Event::Lost(server.fullname));
    assert_eq!(
        shown(&app),
        [("Both".to_owned(), "127.0.0.1:9123".to_owned())]
    );
}

/// Once a server is fetched, its `HOST_INFO` (OSC on port 9000 here) decides, not the names.
#[test]
fn a_fetched_server_is_matched_by_where_it_takes_osc() {
    let stub = serve();
    let mut app = app_with(&["A"]);
    let port = host_port(&stub)
        .rsplit_once(':')
        .unwrap()
        .1
        .parse()
        .unwrap();
    // Another app under the server's own name, and the server's app under another name.
    announce(&mut app, "Studio", LOCAL, 9123);
    let mut other = announced(KNOWN[0].service, "Player OSC", LOCAL, 9000);
    other.advertised = vec![Ipv4Addr::new(192, 0, 2, 7)];
    hear(&mut app, Event::App(&KNOWN[0], other));
    hear(
        &mut app,
        Event::Found(announced(SERVICE, "Studio", LOCAL, port)),
    );
    assert_eq!(
        shown(&app),
        [("Player OSC".to_owned(), "127.0.0.1:9000".to_owned())],
        "by name until it is asked"
    );
    let id = app.receivers.servers()[0].id;
    let task = send(&mut app, Action::Toggle(id));
    run(&mut app, task);
    assert_eq!(
        shown(&app),
        [("Studio".to_owned(), "127.0.0.1:9123".to_owned())]
    );

    // A server typed by hand is matched the same way.
    let mut app = app_with(&["A"]);
    announce(&mut app, "Player OSC", LOCAL, 9000);
    add(&mut app, &host_port(&stub));
    assert!(shown(&app).is_empty());
}

#[test]
fn the_info_view_says_where_it_is_and_how_it_was_found() {
    let mut app = app_with(&["A"]);
    let id = announce(&mut app, "Mixer", LOCAL, 9123);
    let lines = super::info_lines(&app.receivers, &crate::info::Subject::ReceiverApp(id));
    let lines: Vec<&str> = lines.iter().map(|(line, _)| line.as_str()).collect();
    assert_eq!(
        lines,
        [
            "127.0.0.1:9123",
            "Found on the network as Mixer",
            "An app that takes OSC, by its _osc._udp service"
        ]
    );
}

/// A fake `_osc._udp` service, heard by the browse the section runs: found, moved to another port
/// under the same name, quit, and back.
#[test]
fn a_fake_osc_service_is_heard_found_moved_lost_and_found_again_over_mdns() {
    let publisher = ServiceDaemon::new_with_port(PORT).expect("a daemon");
    let service = |port: u16| {
        ServiceInfo::new(
            KNOWN[0].service,
            "qtable-apps-test",
            "qtable-apps-test.local.",
            "127.0.0.1",
            port,
            None::<std::collections::HashMap<String, String>>,
        )
        .unwrap()
    };
    let fullname = service(9123).get_fullname().to_owned();
    let (heard_tx, heard) = std::sync::mpsc::channel();
    let (stop, mut stopped) = iced::futures::channel::oneshot::channel::<()>();
    let browse = std::thread::spawn(move || {
        iced::futures::executor::block_on(async move {
            let mut events = Box::pin(events(PORT));
            loop {
                match iced::futures::future::select(events.next(), &mut stopped).await {
                    iced::futures::future::Either::Left((Some(event), _)) => {
                        let _ = heard_tx.send(event);
                    }
                    _ => return,
                }
            }
        });
    });
    let mut app = app_with(&["A"]);
    // Feed the section what the browse hears until its rows read as wanted.
    let mut until = |what: &str, wanted: &[&str]| {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let rows: Vec<String> = shown(&app).into_iter().map(|(_, at)| at).collect();
            if rows == wanted {
                return;
            }
            let left = end.saturating_duration_since(Instant::now());
            match heard.recv_timeout(left) {
                Ok(Event::Failed(why)) => panic!("the search failed: {why}"),
                Ok(event) => hear(&mut app, event),
                Err(_) => panic!("never {what}: {rows:?}"),
            }
        }
    };
    publisher.register(service(9123)).unwrap();
    until("found", &["127.0.0.1:9123"]);
    publisher.register(service(9200)).unwrap();
    until("moved", &["127.0.0.1:9200"]);
    let gone = publisher.unregister(&fullname).unwrap();
    until("lost", &[]);
    let _ = gone.recv_timeout(Duration::from_secs(5));
    publisher.register(service(9123)).unwrap();
    until("found again", &["127.0.0.1:9123"]);

    let _ = publisher.shutdown();
    let _ = stop.send(());
    browse.join().unwrap();
}

/// A port no other test or the system's responder uses.
const PORT: u16 = 15354;
