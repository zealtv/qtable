//! Finding receivers on the network: the Receivers section browses `_oscjson._tcp`, OSCQuery's
//! service, over mDNS (`mdns-sd`, pure Rust) while the Browser is open, and each service that
//! resolves becomes a row, as if its address had been typed. The same daemon browses the services
//! of [`apps::KNOWN`], whose apps take OSC and serve no namespace; those rows are in `apps`.
//!
//! The browse runs as an iced subscription, so it starts when the Browser opens and ends, daemon
//! thread included, when the Browser closes. A found server shows by its instance name; ▶ on its
//! row fetches it like any other. One that goes away leaves the list unless it is open (or being
//! fetched), where it stays as if typed. When a browse starts again, the servers an earlier browse
//! found and nobody opened are dropped first, since the removal that would have said so could not
//! arrive while nothing listened.
//!
//! A venue network may block mDNS, and macOS may ask to allow local network access the first time;
//! typing `host:port` covers both. A failure to start goes to the status bar once.
use super::*;
use iced::futures::stream::{BoxStream, SelectAll};
use iced::futures::{SinkExt, Stream, StreamExt, future};
use iced::stream;
use mdns_sd::{ResolvedService, ServiceDaemon, ServiceEvent};
use std::net::Ipv4Addr;

/// The service type OSCQuery servers advertise (the OSCQuery proposal's `_oscjson._tcp`).
pub(crate) const SERVICE: &str = "_oscjson._tcp.local.";

/// The port mDNS uses (RFC 6762). Tests browse and register on one of their own instead.
pub(crate) const MDNS_PORT: u16 = 5353;

/// What a service told: its instance name and where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    /// The service's full name, its identity while it stays on the network.
    pub(crate) fullname: String,
    /// The instance name, as its owner typed it ("bopOS").
    pub(crate) name: String,
    pub(crate) address: Ipv4Addr,
    /// Every IPv4 address it advertised, lowest first: `address` may be the loopback instead.
    pub(crate) advertised: Vec<Ipv4Addr>,
    pub(crate) port: u16,
}

/// What the browse tells the section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// A browse began: what an earlier one found and nobody opened is stale.
    Started,
    /// An OSCQuery service resolved (or resolved again, with news).
    Found(Found),
    /// So did one of the known services of apps that take OSC and serve no namespace.
    App(&'static apps::Known, Found),
    /// A service of either sort went away, by its full name, which ends in its type.
    Lost(String),
    /// The browse could not start or stopped: why, in words.
    Failed(String),
}

/// Read a resolved service. A service needs an IPv4 address and a port to be asked.
/// One that runs on this machine is asked at the loopback, so an Output made from it still
/// reaches it when the network changes: as observed with bopOS on 2026-12-09, a service on the
/// same Mac advertises only its network address, which DHCP or another venue changes. Otherwise,
/// of several addresses the lowest wins, so the pick stays the same between replies.
pub(crate) fn found_of(service: &ResolvedService) -> Option<Found> {
    found_with(service, qtable_engine::oscquery::is_own_address)
}

/// `found_of`, with `own` telling which addresses are this machine's.
pub(crate) fn found_with(
    service: &ResolvedService,
    own: impl Fn(Ipv4Addr) -> bool,
) -> Option<Found> {
    let mut addresses: Vec<Ipv4Addr> = service.get_addresses_v4().into_iter().collect();
    addresses.sort_unstable();
    let lowest = *addresses.first()?;
    let address = if addresses.iter().any(|&address| own(address)) {
        Ipv4Addr::LOCALHOST
    } else {
        lowest
    };
    if service.port == 0 {
        return None;
    }
    Some(Found {
        fullname: service.fullname.clone(),
        name: mdns_sd::instance_name_unescaped(&service.fullname),
        address,
        advertised: addresses,
        port: service.port,
    })
}

/// What each browse hears, with the known app service it asked for (None for OSCQuery's own).
type Heard = SelectAll<BoxStream<'static, (Option<&'static apps::Known>, ServiceEvent)>>;

/// Start a daemon on `port` with one browse per service type.
fn browse(port: u16) -> Result<(Shutdown, Heard), mdns_sd::Error> {
    let daemon = Shutdown(ServiceDaemon::new_with_port(port)?);
    let mut heard = SelectAll::new();
    for known in std::iter::once(None).chain(apps::KNOWN.iter().map(Some)) {
        let service = known.map_or(SERVICE, |known| known.service);
        let events = daemon.0.browse(service)?.into_stream();
        heard.push(events.map(move |event| (known, event)).boxed());
    }
    Ok((daemon, heard))
}

/// The browse's events, as long as the stream lives: it starts a daemon on `port`, and shuts it
/// down when the stream is dropped.
pub(crate) fn events(port: u16) -> impl Stream<Item = Event> {
    stream::channel(16, async move |mut output| {
        let (_shutdown, mut heard) = match browse(port) {
            Ok(browse) => browse,
            Err(error) => {
                let _ = output.send(failed(&error)).await;
                future::pending::<()>().await;
                return;
            }
        };
        // One start per browse, said here: the library's own `SearchStarted` comes again at every
        // retry of its query, interleaved with what it found.
        if output.send(Event::Started).await.is_err() {
            return;
        }
        while let Some((known, event)) = heard.next().await {
            let event = match event {
                ServiceEvent::ServiceResolved(service) => {
                    found_of(&service).map(|found| match known {
                        Some(known) => Event::App(known, found),
                        None => Event::Found(found),
                    })
                }
                ServiceEvent::ServiceRemoved(_, fullname) => Some(Event::Lost(fullname)),
                _ => None,
            };
            if let Some(event) = event
                && output.send(event).await.is_err()
            {
                return;
            }
        }
        // The daemon ended its side: say so, then wait to be dropped.
        let _ = output
            .send(Event::Failed("the search ended".to_owned()))
            .await;
        future::pending::<()>().await;
    })
}

fn failed(error: &mdns_sd::Error) -> Event {
    Event::Failed(error.to_string())
}

/// Ends the daemon's thread when the browse's stream is dropped.
struct Shutdown(ServiceDaemon);

impl Drop for Shutdown {
    fn drop(&mut self) {
        let _ = self.0.shutdown();
    }
}

/// The browse as a subscription: running while `app` asks for it (the column is open on the Browser).
pub(crate) fn subscription(app: &App) -> iced::Subscription<Message> {
    if !wanted(app) {
        return iced::Subscription::none();
    }
    iced::Subscription::run_with(MDNS_PORT, |port| {
        events(*port).map(|event| Message::Receivers(Action::Discovered(event)))
    })
}

/// Whether the section should be looking: the left column is open on the Browser (Map Mode, which
/// stands over it for a moment, stops nothing), and no capture asked for a still
/// picture of something else.
pub(super) fn wanted(app: &App) -> bool {
    crate::sidebar::open_on(app, crate::sidebar::ColumnView::Browser) && !muted()
}

/// Captures of the stub receiver stay the same whatever else is on the network; only the
/// `discovery` step looks.
#[cfg(any(test, feature = "dev-hooks"))]
fn muted() -> bool {
    capture::step().is_some_and(|step| step != "discovery")
}

#[cfg(not(any(test, feature = "dev-hooks")))]
fn muted() -> bool {
    false
}

/// Act on what the browse said.
pub(crate) fn heard(app: &mut App, event: Event) {
    match event {
        Event::Started => {
            app.receivers.apps.clear();
            let stale: Vec<ServerId> = app
                .receivers
                .servers
                .iter()
                .filter(|server| server.service.is_some() && !server.keeps_without_service())
                .map(|server| server.id)
                .collect();
            for id in stale {
                remove(app, id);
            }
            for server in &mut app.receivers.servers {
                // An open one stays, as if typed, until the browse says it is there again.
                server.service = None;
            }
        }
        Event::Found(found) => app.receivers.found(found),
        Event::App(known, found) => app.receivers.app_found(known, found),
        Event::Lost(fullname) => {
            app.receivers.apps.retain(|osc| osc.id.0 != fullname);
            let Some(server) = app
                .receivers
                .servers
                .iter_mut()
                .find(|server| server.service.as_ref().is_some_and(|s| s.fullname == fullname))
            else {
                return;
            };
            if server.keeps_without_service() {
                server.service = None;
            } else {
                let id = server.id;
                remove(app, id);
            }
        }
        Event::Failed(why) => app.status.show_error(format!(
            "Can't look for receivers on the network ({why}); type an OSCQuery server's address instead"
        )),
    }
}

/// Take a server out of the list, and its row out of the Browser's choice.
pub(super) fn remove(app: &mut App, id: ServerId) {
    app.receivers.servers.retain(|server| server.id != id);
    if matches!(&app.browser.selected, Some(crate::browser::Item::Node(node)) if node.server == id)
    {
        app.browser.selected = None;
    }
}

/// A server a browse found: what the row shows before it is fetched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Service {
    pub(crate) fullname: String,
    pub(crate) name: String,
    pub(crate) address: Ipv4Addr,
}

impl Server {
    /// Whether the server stays in the list when its service goes: it is showing its namespace
    /// or being fetched.
    fn keeps_without_service(&self) -> bool {
        self.open || self.is_fetching()
    }
}

impl State {
    /// A service resolved: add its server, or update the one that stands for it. A server typed
    /// at the same address becomes the found one (it takes the service's name until fetched).
    fn found(&mut self, found: Found) {
        let endpoint = format!("{}:{}", found.address, found.port);
        // Spelled as a typed address is, so the two find one server.
        let url = qtable_engine::oscquery::HttpUrl::parse(&format!("http://{endpoint}"))
            .map_or_else(|_| format!("http://{endpoint}/"), |url| url.to_string());
        let service = Service {
            fullname: found.fullname.clone(),
            name: found.name.clone(),
            address: found.address,
        };
        if let Some(server) = self.servers.iter_mut().find(|server| {
            server
                .service
                .as_ref()
                .is_some_and(|s| s.fullname == found.fullname)
        }) {
            // The same service again: it may have moved, which matters only until it is asked.
            if server.namespace.is_none() && !server.is_fetching() {
                server.url = url;
                server.endpoint = endpoint;
            }
            server.service = Some(service);
            return;
        }
        if let Some(server) = self.servers.iter_mut().find(|server| server.url == url) {
            server.service = Some(service);
            return;
        }
        self.next_id += 1;
        let id = ServerId(self.next_id);
        self.servers.push(Server {
            id,
            url,
            endpoint,
            open: false,
            fetching: None,
            namespace: None,
            service: Some(service),
            waiting: None,
            typed: None,
        });
    }
}
