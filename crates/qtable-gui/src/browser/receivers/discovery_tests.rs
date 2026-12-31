//! Discovery: what a found service does to the Receivers section, and one real round trip over
//! mDNS on a port of its own (so the machine's mDNS responder and other browsers never see it).
//! The rows are driven through the same `Action::Discovered` the subscription sends.
use super::discovery::{Event, Found, MDNS_PORT, SERVICE, events, found_of, found_with};
use super::tests::{add, app_with, host_port, node, run, send, serve};
use super::*;
use crate::browser::Item;
use iced::futures::StreamExt;
use mdns_sd::{ServiceDaemon, ServiceInfo};
use std::net::Ipv4Addr;
use std::time::Duration;

fn found(name: &str, address: Ipv4Addr, port: u16) -> Found {
    Found {
        fullname: format!("{name}.{SERVICE}"),
        name: name.to_owned(),
        address,
        advertised: vec![address],
        port,
    }
}

fn hear(app: &mut App, event: Event) {
    let _ = send(app, Action::Discovered(event));
}

fn texts(app: &App) -> Vec<String> {
    crate::browser::tests::rendered_texts(crate::browser::content(app))
}

/// The stub's address as a found service would give it.
fn stub_found(name: &str, stub: &super::stub::Stub) -> Found {
    let (host, port) = host_port(stub)
        .rsplit_once(':')
        .map(|(h, p)| (h.to_owned(), p.to_owned()))
        .unwrap();
    found(name, host.parse().unwrap(), port.parse().unwrap())
}

#[test]
fn a_found_service_becomes_a_row_that_opens_like_a_typed_server() {
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    assert!(texts(&app).iter().any(|t| t == "No receivers found"));

    hear(&mut app, Event::Found(stub_found("polyvid", &stub)));
    let servers = app.receivers.servers();
    assert_eq!(servers.len(), 1);
    assert_eq!(
        servers[0].name(),
        "polyvid",
        "the advertised name, until fetched"
    );
    assert_eq!(servers[0].endpoint, host_port(&stub));
    assert!(servers[0].namespace.is_none(), "found is not fetched");
    assert!(
        stub.request_lines().is_empty(),
        "finding a server asks it nothing"
    );
    let words = texts(&app);
    assert!(words.iter().any(|t| t == "polyvid"), "{words:?}");
    assert!(
        !words.iter().any(|t| t == "No receivers found"),
        "a row replaces the line: {words:?}"
    );

    // ▶ on its row fetches it, and the receiver's own NAME takes over.
    let id = app.receivers.servers()[0].id;
    let task = send(&mut app, Action::Toggle(id));
    run(&mut app, task);
    assert_eq!(app.receivers.server(id).unwrap().name(), "bopOS");
    assert!(app.receivers.server(id).unwrap().open);
}

#[test]
fn typing_still_works_beside_found_rows_and_finds_the_same_server() {
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    hear(
        &mut app,
        Event::Found(found("elsewhere", Ipv4Addr::new(10, 9, 8, 7), 9999)),
    );
    hear(&mut app, Event::Found(stub_found("polyvid", &stub)));
    assert_eq!(app.receivers.servers().len(), 2);

    // The address of a found server, typed, adds nothing: it opens that row.
    let id = add(&mut app, &host_port(&stub));
    assert_eq!(app.receivers.servers().len(), 2);
    assert_eq!(id, app.receivers.servers()[1].id);
    assert!(app.receivers.server(id).unwrap().namespace.is_some());

    // And an address nobody advertised adds a third.
    let stub2 = serve();
    add(&mut app, &host_port(&stub2));
    assert_eq!(app.receivers.servers().len(), 3);
}

#[test]
fn a_service_at_an_address_already_typed_is_that_row_not_a_second() {
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    let id = add(&mut app, &host_port(&stub));
    assert_eq!(app.receivers.server(id).unwrap().name(), "bopOS");

    hear(&mut app, Event::Found(stub_found("polyvid", &stub)));
    assert_eq!(app.receivers.servers().len(), 1);
    let server = app.receivers.server(id).unwrap();
    assert!(server.namespace.is_some(), "what was fetched stays");
    assert_eq!(
        server.service.as_ref().map(|s| s.name.as_str()),
        Some("polyvid")
    );
    // Its service going away leaves it, as it was typed and is open.
    hear(&mut app, Event::Lost(stub_found("polyvid", &stub).fullname));
    assert_eq!(app.receivers.servers().len(), 1);
}

#[test]
fn the_same_service_again_is_one_row_and_a_second_service_is_another() {
    let mut app = app_with(&["Strings"]);
    let one = found("one", Ipv4Addr::new(10, 0, 0, 1), 5552);
    hear(&mut app, Event::Found(one.clone()));
    hear(&mut app, Event::Found(one));
    assert_eq!(app.receivers.servers().len(), 1);
    // The service moved before anyone asked it: the row follows.
    hear(
        &mut app,
        Event::Found(found("one", Ipv4Addr::new(10, 0, 0, 2), 5553)),
    );
    assert_eq!(app.receivers.servers().len(), 1);
    assert_eq!(app.receivers.servers()[0].endpoint, "10.0.0.2:5553");
    hear(
        &mut app,
        Event::Found(found("two", Ipv4Addr::new(10, 0, 0, 3), 5552)),
    );
    assert_eq!(app.receivers.servers().len(), 2);
}

#[test]
fn a_service_that_goes_away_leaves_unless_it_is_open() {
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    let gone = found("gone", Ipv4Addr::new(10, 0, 0, 1), 5552);
    let kept = stub_found("kept", &stub);
    hear(&mut app, Event::Found(gone.clone()));
    hear(&mut app, Event::Found(kept.clone()));
    let kept_id = app.receivers.servers()[1].id;
    let gone_id = app.receivers.servers()[0].id;
    let task = send(&mut app, Action::Toggle(kept_id));
    run(&mut app, task);
    // The row that goes away is the one chosen: the choice goes with it.
    app.browser.selected = Some(Item::Node(node(gone_id, "/")));

    hear(&mut app, Event::Lost(gone.fullname.clone()));
    assert_eq!(app.receivers.servers().len(), 1);
    assert_eq!(app.browser.selected, None);

    // An open one stays, as if typed, and a second loss changes nothing.
    hear(&mut app, Event::Lost(kept.fullname.clone()));
    assert_eq!(app.receivers.servers().len(), 1);
    assert!(app.receivers.server(kept_id).unwrap().service.is_none());
    hear(&mut app, Event::Lost(kept.fullname));
    assert_eq!(app.receivers.servers().len(), 1);

    // With nothing left found, the list can read as empty again.
    let mut app = app_with(&["Strings"]);
    hear(&mut app, Event::Found(gone.clone()));
    hear(&mut app, Event::Lost(gone.fullname));
    assert!(texts(&app).iter().any(|t| t == "No receivers found"));
}

#[test]
fn a_new_browse_drops_what_the_last_found_and_nobody_opened() {
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    hear(
        &mut app,
        Event::Found(found("stale", Ipv4Addr::new(10, 0, 0, 1), 5552)),
    );
    hear(&mut app, Event::Found(stub_found("opened", &stub)));
    let opened = app.receivers.servers()[1].id;
    let task = send(&mut app, Action::Toggle(opened));
    run(&mut app, task);
    // A server typed by hand is never the browse's to drop.
    let typed = serve();
    let typed_id = add(&mut app, &host_port(&typed));
    assert_eq!(app.receivers.servers().len(), 3);

    hear(&mut app, Event::Started);
    let ids: Vec<ServerId> = app.receivers.servers().iter().map(|s| s.id).collect();
    assert_eq!(ids, [opened, typed_id]);
    assert!(app.receivers.server(opened).unwrap().service.is_none());
}

#[test]
fn the_search_asks_only_while_the_browser_is_open() {
    let mut app = app_with(&["Strings"]);
    app.chrome.browser_open = true;
    assert!(super::discovery::wanted(&app));
    app.chrome.browser_open = false;
    assert!(!super::discovery::wanted(&app));
    // Nor behind another of the column's views.
    crate::sidebar::show(&mut app, crate::sidebar::ColumnView::Monitor);
    assert!(!super::discovery::wanted(&app));
}

#[test]
fn a_failure_to_search_goes_to_the_status_bar_and_leaves_typing_alone() {
    let stub = serve();
    let mut app = app_with(&["Strings"]);
    hear(&mut app, Event::Failed("no multicast".to_owned()));
    let status = app.status.message().unwrap_or_default().to_owned();
    assert!(status.contains("no multicast"), "{status}");
    assert!(status.contains("type"), "{status}");
    add(&mut app, &host_port(&stub));
    assert_eq!(app.receivers.servers().len(), 1);
}

#[test]
fn a_service_is_read_as_its_lowest_ipv4_address_and_needs_one() {
    let service = |addresses: &str, port: u16| {
        ServiceInfo::new(
            SERVICE,
            "bop.OS",
            "bop.local.",
            addresses,
            port,
            None::<std::collections::HashMap<String, String>>,
        )
        .unwrap()
        .as_resolved_service()
    };
    let read = found_of(&service("192.168.1.20,127.0.0.1", 5552)).unwrap();
    assert_eq!(read.address, Ipv4Addr::new(127, 0, 0, 1));
    assert_eq!(read.port, 5552);
    assert_eq!(read.name, "bop.OS", "the instance name, unescaped");
    assert_eq!(found_of(&service("fe80::1", 5552)), None, "no IPv4 address");
    assert_eq!(found_of(&service("127.0.0.1", 0)), None, "no port");
}

/// A receiver on this machine that advertises only its network address (bopOS on 2026-12-09)
/// is asked at the loopback, so an Output made from it outlives a change of network; another
/// host keeps the address it advertised. Which addresses are this machine's is the engine's
/// `is_own_address`, tested there; here a stand-in says so.
#[test]
fn a_service_on_this_machine_reads_as_the_loopback() {
    let service = |addresses: &str| {
        ServiceInfo::new(
            SERVICE,
            "bopOS",
            "bop.local.",
            addresses,
            5552,
            None::<std::collections::HashMap<String, String>>,
        )
        .unwrap()
        .as_resolved_service()
    };
    let mine = Ipv4Addr::new(192, 168, 88, 249);
    let own = |address: Ipv4Addr| address == mine;
    let read = found_with(&service("192.168.88.249"), own).unwrap();
    assert_eq!(read.address, Ipv4Addr::LOCALHOST, "advertised as {mine}");
    assert_eq!(read.port, 5552);
    // Beside another host's lower address, it is still this machine's.
    let read = found_with(&service("192.168.88.249,10.0.0.5"), own).unwrap();
    assert_eq!(read.address, Ipv4Addr::LOCALHOST);
    let elsewhere = found_with(&service("192.168.88.30,192.168.88.40"), own).unwrap();
    assert_eq!(
        elsewhere.address,
        Ipv4Addr::new(192, 168, 88, 30),
        "the lowest"
    );
    // TEST-NET-1 (RFC 5737) is never this machine's, by the real test too.
    let real = found_of(&service("192.0.2.7")).unwrap();
    assert_eq!(real.address, Ipv4Addr::new(192, 0, 2, 7));
}

/// A service registered with one daemon is found by the browse of another, and its removal is
/// heard too. Both use a port of their own, so only this test hears them.
#[test]
fn a_registered_service_is_heard_found_and_then_lost_over_mdns() {
    assert_ne!(PORT, MDNS_PORT);
    let publisher = ServiceDaemon::new_with_port(PORT).expect("a daemon");
    let info = ServiceInfo::new(
        SERVICE,
        "qtable-discovery-test",
        "qtable-discovery-test.local.",
        "127.0.0.1",
        9123,
        None::<std::collections::HashMap<String, String>>,
    )
    .unwrap();
    let fullname = info.get_fullname().to_owned();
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
    // Wait for the browse to start, then publish.
    let wait = |what: &str, mut matches: Box<dyn FnMut(&Event) -> bool>| {
        let end = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            let left = end.saturating_duration_since(std::time::Instant::now());
            match heard.recv_timeout(left) {
                Ok(event) if matches(&event) => return event,
                Ok(Event::Failed(why)) => panic!("the search failed: {why}"),
                Ok(_) => {}
                Err(_) => panic!("never heard {what}"),
            }
        }
    };
    wait("the search start", Box::new(|e| *e == Event::Started));
    publisher.register(info).unwrap();
    let name = fullname.clone();
    let Event::Found(heard_found) = wait(
        "the service",
        Box::new(move |e| matches!(e, Event::Found(f) if f.fullname == name)),
    ) else {
        unreachable!()
    };
    assert_eq!(heard_found.name, "qtable-discovery-test");
    assert_eq!(heard_found.address, Ipv4Addr::new(127, 0, 0, 1));
    assert_eq!(heard_found.port, 9123);

    // The library says "search started" again at each retry of its query. That is not a new
    // browse: heard as one, it would drop the row it just found.
    let quiet = std::time::Instant::now() + Duration::from_secs(4);
    while let Ok(event) =
        heard.recv_timeout(quiet.saturating_duration_since(std::time::Instant::now()))
    {
        assert_ne!(
            event,
            Event::Started,
            "a retry of the query reads as a new browse"
        );
    }

    let _ = publisher.unregister(&fullname);
    let name = fullname.clone();
    wait(
        "its removal",
        Box::new(move |e| matches!(e, Event::Lost(n) if *n == name)),
    );
    let _ = publisher.shutdown();
    // Dropping the stream shuts its daemon down.
    let _ = stop.send(());
    browse.join().unwrap();
}

/// A port no other test or the system's responder uses.
const PORT: u16 = 15353;
