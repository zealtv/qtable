//! Apps that announce where they take OSC and serve no OSCQuery namespace, such as Resolume. Each is a row
//! of the Receivers section with no ▶: there is nothing to fetch or open. A drop routes a track to an Output
//! at the app's address, one the set has or a new one, as one undo step (decided 2026-12-30). A drop among the
//! Outputs or in the empty space right of the tracks, a double-click, Return and the row's menu make that Output,
//! or find it, and go to it: a receiver may well come before the track that sends to it (decided 2026-12-31).
//!
//! What is announced is what shows. A controller announces its port as a receiver does, and nothing
//! in the announcement tells the two apart.
//!
//! An app that also serves OSCQuery shows once, as its server's row (`Server::stands_for`). That is
//! asked whenever the rows are drawn, so the app's own row comes back if only its server goes.
use super::*;
use crate::browser::Item;
use crate::context_menu::{Entry, MenuTarget, OpenMenu, command};
use crate::info::{Id, Subject};
use crate::status::Severity;
use qtable_engine::edit::ProjectEdit;
use qtable_engine::model::{Destination, Route, UdpMode};
use std::net::Ipv4Addr;

/// A service type whose apps take OSC. A type's name doesn't say so, nor on which port, so each is
/// listed here once it has been tried against the app.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Known {
    /// The service type to browse.
    pub(crate) service: &'static str,
    /// What announces it, as the Info View says it.
    pub(crate) app: &'static str,
    /// The UDP port the app takes OSC on; None for the port it announces.
    pub(crate) port: Option<u16>,
}

pub(crate) static KNOWN: [Known; 1] = [Known {
    service: "_osc._udp.local.",
    app: "An app that takes OSC",
    port: None,
}];

/// An app's identity while it stays on the network: its service's full name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AppRef(pub(super) String);

/// An app as it announces itself now.
pub(crate) struct OscApp {
    pub(crate) id: AppRef,
    /// What qtable calls it (`own_name`).
    pub(crate) name: String,
    /// The instance name it announces.
    announced: String,
    known: &'static Known,
    /// Where an Output sends to reach it: the loopback for an app on this machine.
    address: Ipv4Addr,
    advertised: Vec<Ipv4Addr>,
    port: u16,
}

impl OscApp {
    /// `address:port`, as the row shows it.
    pub(crate) fn endpoint(&self) -> String {
        format!("{}:{}", self.address, self.port)
    }

    fn destination(&self) -> Destination {
        Destination {
            host: self.address.to_string(),
            port: self.port,
            mode: UdpMode::Unicast,
        }
    }

    /// Whether `host` names the machine it runs on, by any address it advertised.
    fn is_at(&self, host: &str) -> bool {
        match host.parse::<Ipv4Addr>() {
            Ok(host) => host == self.address || self.advertised.contains(&host),
            Err(_) => self.address.is_loopback() && host.eq_ignore_ascii_case("localhost"),
        }
    }
}

impl Server {
    /// Whether this server is `osc` too, by what each announces. The announcements can't be
    /// matched by port, since OSCQuery's gives its HTTP port. So until the server is fetched, the
    /// same instance name at the same address makes them one. Once it is, `HOST_INFO` says where
    /// it takes OSC, and the port decides: two apps that share a name (both the computer's, say)
    /// come apart, and one app under two names comes together.
    fn stands_for(&self, osc: &OscApp) -> bool {
        let named = self.service.as_ref().is_some_and(|service| {
            service.address == osc.address && service.name.eq_ignore_ascii_case(&osc.announced)
        });
        let sends_to = self
            .namespace
            .as_ref()
            .and_then(|namespace| namespace.mapping.output.as_ref());
        match sends_to {
            Some(output) => {
                let to = &output.destination;
                to.port == osc.port && (named || osc.is_at(&to.host))
            }
            None => named,
        }
    }
}

impl State {
    /// The apps with a row of their own: those no server's row stands for.
    pub(crate) fn apps(&self) -> impl Iterator<Item = &OscApp> {
        self.apps
            .iter()
            .filter(|osc| !self.servers.iter().any(|server| server.stands_for(osc)))
    }

    /// The app `id` names while it is announced, whether or not it has a row of its own.
    pub(crate) fn app(&self, id: &AppRef) -> Option<&OscApp> {
        self.apps.iter().find(|osc| osc.id == *id)
    }

    /// An app's service resolved: add its row, or bring the one it has up to date.
    pub(super) fn app_found(&mut self, known: &'static Known, found: discovery::Found) {
        let osc = OscApp {
            id: AppRef(found.fullname),
            name: own_name(&found.name).to_owned(),
            announced: found.name,
            known,
            address: found.address,
            advertised: found.advertised,
            port: known.port.unwrap_or(found.port),
        };
        match self.apps.iter_mut().find(|known| known.id == osc.id) {
            Some(known) => *known = osc,
            None => self.apps.push(osc),
        }
    }
}

/// Let go of the Browser's choice when it is an app whose row has gone, so Return can't act on a
/// row nobody sees.
pub(super) fn unchoose_hidden(app: &mut App) {
    if let Some(Item::App(id)) = &app.browser.selected
        && !app.receivers.apps().any(|osc| osc.id == *id)
    {
        app.browser.selected = None;
    }
}

/// An app's own name. Resolume announces itself after the Mac's user, "Someone - Resolume Avenue" as
/// seen on 2026-12-31, which would put that name in a set's Outputs; only the app is kept. Any other
/// name stays whole, since its " - " may mean anything.
fn own_name(announced: &str) -> &str {
    match announced.rsplit_once(" - ") {
        Some((_, app)) if app.starts_with("Resolume ") => app,
        _ => announced,
    }
}

/// What an app is called beside the pointer.
pub(crate) fn label(app: &App, id: &AppRef) -> String {
    app.receivers.app(id).map_or_else(
        || own_name(&mdns_sd::instance_name_unescaped(&id.0)).to_owned(),
        |osc| osc.name.clone(),
    )
}

/// Where an Output sends to reach the app `id` names, or that it has gone.
pub(crate) fn destination(app: &App, id: &AppRef) -> Result<Destination, String> {
    let osc = app.receivers.app(id);
    osc.map(OscApp::destination)
        .ok_or_else(|| format!("{} is no longer on the network", label(app, id)))
}

/// Where `track` sends to `destination` already: an Output, or Main, on its own route or its group's.
pub(crate) fn sending(
    project: &Project,
    track: TrackId,
    destination: &Destination,
) -> Option<TrackId> {
    let there = |id: &TrackId| {
        let output = project.destination(*id);
        output.is_some_and(|output| output.sends_to(destination))
    };
    let route = project.resolved_route(track).iter();
    route.copied().find(there)
}

/// Go to the Output at the app's address, adding it when the set has none. No track is routed.
pub(crate) fn add_output(app: &mut App, id: &AppRef) -> Task<Message> {
    match destination(app, id) {
        Ok(destination) => go_to_output(app, &label(app, id), &destination),
        Err(gone) => {
            app.status.show_error(gone);
            Task::none()
        }
    }
}

/// Go to the Output that sends to `destination`, adding it as `name` when the set has none: what an app's row
/// and a server's do alike.
pub(super) fn go_to_output(app: &mut App, name: &str, destination: &Destination) -> Task<Message> {
    let existing = app.project().output_sending_to(destination);
    if existing.is_none() {
        let add = ProjectEdit::AddOutput {
            name: unused_name(app.project(), name),
            host: destination.host.clone(),
            port: destination.port,
        };
        if !crate::edit_actions::run_edit(app, Command::Edit(add)) {
            return Task::none();
        }
    }
    let Some(output) = app.project().output_sending_to(destination) else {
        return Task::none();
    };
    let to = output_text(app.project(), output);
    let words = match existing {
        Some(_) => format!("{to} is there already"),
        None => format!("Added the Output {to}"),
    };
    app.status.show(words, Severity::Notice);
    show(app, output);
    let select = Message::Grid(crate::grid::Action::SelectTrack(output, false));
    // The keyboard stays where it was, in the Browser as a rule, as when a device loads.
    let focus = app.focus;
    let task = crate::update::update(app, select);
    app.focus = focus;
    task
}

/// Open the Outputs and scroll them to `output`, without selecting it.
fn show(app: &mut App, output: TrackId) {
    app.chrome.outputs_open = true;
    crate::browser::request_column(app, output);
}

/// Route `track` to an Output at the app's address, one the set has or a new one, in one undo step; then
/// select the track and show the Output. The track's Surfaces send it their values at once, as they do to
/// an Output ticked in its route, which keeps whatever else it holds. A track in a group that sent where the
/// group does sends to the app alone from then on. A track that sends there already (through its group, or
/// to Main) stays as it is, since a second Output would send everything twice.
pub(crate) fn route(app: &mut App, id: &AppRef, track: TrackId) -> Task<Message> {
    let (name, destination) = match destination(app, id) {
        Ok(destination) => (label(app, id), destination),
        Err(gone) => {
            app.status.show_error(gone);
            return Task::none();
        }
    };
    let project = app.project();
    let Some(from) = project.track(track) else {
        return Task::none();
    };
    let (from, group) = (from.name.clone(), from.is_group());
    if let Some(output) = sending(project, track, &destination) {
        let to = output_text(project, output);
        app.status
            .show(format!("{from} already sends to {to}"), Severity::Notice);
        return Task::none();
    }
    let new = project.output_sending_to(&destination).is_none();
    let left = left_behind(project, track);
    let edit = ProjectEdit::RouteTrackTo {
        track,
        name: name.clone(),
        destination: destination.clone(),
    };
    // A step of its own, whatever else the drag's release commits.
    let refused = format!("Can't route {from} to {name}");
    let done = crate::gesture_steps::isolated(app, |app| {
        crate::edit_actions::run_edit_said(app, Command::Edit(edit), &refused)
    });
    let Some(output) = sending(app.project(), track, &destination).filter(|_| done) else {
        return Task::none();
    };
    let to = output_text(app.project(), output);
    let new = if new { "a new Output, " } else { "" };
    let rest = left.unwrap_or_else(|| beside(app.project(), track, output));
    app.status.show(
        format!("{from} now sends to {new}{to}{rest}"),
        Severity::Notice,
    );
    show(app, output);
    let select = if group {
        crate::grid::Action::SelectGroup(track, false)
    } else {
        crate::grid::Action::SelectTrack(track, false)
    };
    crate::update::update(app, Message::Grid(select))
}

/// The end of the line for a track that sent where its group did, which its own route takes the place of.
fn left_behind(project: &Project, track: TrackId) -> Option<String> {
    let model = project.track(track)?;
    if model.route != Route::Group || project.routed_outputs(track).next().is_none() {
        return None;
    }
    let group = project.track(model.group?)?;
    Some(format!(", and no longer where {} does", group.name))
}

/// The end of the line for a track whose route holds more than `output`: what else it sends to.
fn beside(project: &Project, track: TrackId, output: TrackId) -> String {
    let others: Vec<&str> = project
        .routed_outputs(track)
        .filter(|to| to.id != output)
        .map(|to| to.name.as_str())
        .collect();
    match &others[..] {
        [] => String::new(),
        [one] => format!(", as well as {one}"),
        [most @ .., last] => format!(", as well as {} and {last}", most.join(", ")),
    }
}

/// An Output's name and `host:port`.
fn output_text(project: &Project, output: TrackId) -> String {
    let Some(output) = project.destination(output) else {
        return String::new();
    };
    match output.destination() {
        Some(to) => format!("{} ({}:{})", output.name, to.host, to.port),
        None => output.name.clone(),
    }
}

/// `name`, with a number after it when an Output has it already, as an import names one.
fn unused_name(project: &Project, name: &str) -> String {
    let taken = |name: &str| project.outputs.iter().any(|output| output.name == name);
    if !taken(name) {
        return name.to_owned();
    }
    (2..)
        .map(|number| format!("{name} {number}"))
        .find(|name| !taken(name))
        .expect("a set holds finitely many Outputs")
}

/// Open the menu on an app's row, which the click also selects.
pub(super) fn open_menu(app: &mut App, id: AppRef) {
    app.focus = crate::focus::Focus::Browser;
    app.control_focus.clear();
    crate::browser::choose(app, Item::App(id.clone()));
    app.open_overlay(crate::overlay::Overlay::Context(OpenMenu {
        at: app.cursor,
        target: MenuTarget::ReceiverApp(id),
    }));
}

pub(crate) fn menu_entries(id: &AppRef) -> Vec<Entry> {
    vec![
        command(
            "Add as Output",
            "",
            Message::Receivers(Action::AddOutput(id.clone())),
            Id::ReceiverAddOutput,
            true,
        )
        .about(Subject::ReceiverApp(id.clone())),
    ]
}

/// The Info View's lines for an app's row and its menu, each with whether it reads dim.
pub(super) fn info_lines(state: &State, id: &AppRef) -> Vec<(String, bool)> {
    let Some(osc) = state.app(id) else {
        return Vec::new();
    };
    let service = osc.known.service.trim_end_matches(".local.");
    vec![
        (osc.endpoint(), false),
        (format!("Found on the network as {}", osc.announced), true),
        (format!("{}, by its {service} service", osc.known.app), true),
    ]
}
