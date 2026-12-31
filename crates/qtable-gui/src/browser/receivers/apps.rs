//! Apps that announce where they take OSC and serve no OSCQuery namespace, such as Resolume. Each is a row
//! of the Receivers section with no ▶: there is nothing to fetch or open. A drop routes a track to an Output
//! at the app's address, one the set has or a new one, as one undo step (decided 2026-12-30). A
//! drop among the Outputs, a double-click, Return and the row's menu make that Output, or find it, and go to it: a receiver may
//! well come before the track that sends to it (decided 2026-12-31).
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
use qtable_engine::model::{Destination, UdpMode};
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

/// Whether `target` lies among the Outputs, where an app gets its Output and routes nothing.
pub(crate) fn in_outputs(app: &App, target: DropTarget) -> bool {
    let project = app.project();
    match target {
        DropTarget::Outputs => true,
        DropTarget::Column(track) => project.outputs.iter().any(|output| output.id == track),
        DropTarget::Chain { .. } | DropTarget::Empty => false,
    }
}

/// Where a drop of `id` over `target` lands. An app has no place in a chain, so there the drop is the
/// track's. Anywhere among the Outputs it goes to its own Output, whichever one is under the pointer:
/// the one the set has, or a new one.
pub(crate) fn landing(app: &App, id: &AppRef, target: DropTarget) -> DropTarget {
    let target = match target {
        DropTarget::Chain { track, .. } => DropTarget::Column(track),
        target => target,
    };
    if !in_outputs(app, target) {
        return target;
    }
    let osc = app.receivers.app(id);
    osc.and_then(|osc| app.project().output_sending_to(&osc.destination()))
        .map_or(DropTarget::Outputs, DropTarget::Column)
}

/// The words beside a dragged app that can land on `over`.
pub(crate) fn drag_label(app: &App, id: &AppRef, over: Option<DropTarget>) -> String {
    let name = label(app, id);
    match over {
        Some(DropTarget::Outputs) => format!("New Output: {name}"),
        Some(target) if in_outputs(app, target) => format!("Go to Output: {name}"),
        _ => name,
    }
}

/// What an app is called beside the pointer.
pub(crate) fn label(app: &App, id: &AppRef) -> String {
    app.receivers.app(id).map_or_else(
        || own_name(&mdns_sd::instance_name_unescaped(&id.0)).to_owned(),
        |osc| osc.name.clone(),
    )
}

/// Why nothing can be routed to `id`; None while it is announced.
pub(crate) fn refusal(app: &App, id: &AppRef) -> Option<String> {
    app.receivers
        .app(id)
        .is_none()
        .then(|| format!("{} is no longer on the network", label(app, id)))
}

/// Why an app can't land on `target`; None when it can.
pub(crate) fn track_refusal(app: &App, target: DropTarget) -> Option<String> {
    let routes = target
        .track()
        .and_then(|track| app.project().track(track))
        .is_some_and(|track| track.capabilities().routes);
    (!routes && !in_outputs(app, target))
        .then(|| "Drop on a track to route it there, or on the Outputs to add one".to_owned())
}

/// Go to the Output at the app's address, adding it when the set has none. No track is routed.
pub(crate) fn add_output(app: &mut App, id: &AppRef) -> Task<Message> {
    if let Some(refused) = refusal(app, id) {
        app.status.show_error(refused);
        return Task::none();
    }
    let Some(osc) = app.receivers.app(id) else {
        return Task::none();
    };
    let (name, destination) = (osc.name.clone(), osc.destination());
    let existing = app.project().output_sending_to(&destination);
    if existing.is_none() {
        let add = ProjectEdit::AddOutput {
            name: unused_name(app.project(), &name),
            host: destination.host.clone(),
            port: destination.port,
        };
        if !crate::edit_actions::run_edit(app, Command::Edit(add)) {
            return Task::none();
        }
    }
    let Some(output) = app.project().output_sending_to(&destination) else {
        return Task::none();
    };
    let to = output_text(app.project(), output);
    let words = match existing {
        Some(_) => format!("{to} is there already"),
        None => format!("Added the Output {to}"),
    };
    app.status.show(words, Severity::Notice);
    app.chrome.outputs_open = true;
    let select = Message::Grid(crate::grid::Action::SelectTrack(output, false));
    Task::batch([
        crate::update::update(app, select),
        crate::grid::reveal_column(app.project(), output),
    ])
}

/// Route `track` to an Output at the app's address, one the set has or a new one, in one undo step.
/// The track's Surfaces send it their values at once, as they do to an Output ticked in its route.
/// A track in a group that sent where the group does sends to the app alone from then on. A track that sends there already (through its group, or to Main) stays as it is,
/// since a second Output would send everything twice.
pub(crate) fn route(app: &mut App, id: &AppRef, track: TrackId) {
    let Some(osc) = app.receivers.app(id) else {
        return;
    };
    let (name, destination) = (osc.name.clone(), osc.destination());
    let project = app.project();
    let from = project
        .track(track)
        .map(|track| track.name.clone())
        .unwrap_or_default();
    let sending = project
        .resolved_route(track)
        .iter()
        .find(|id| {
            project
                .destination(**id)
                .is_some_and(|output| output.sends_to(&destination))
        })
        .copied();
    if let Some(output) = sending {
        let to = output_text(project, output);
        app.status
            .show(format!("{from} already sends to {to}"), Severity::Notice);
        return;
    }
    let existing = project.output_sending_to(&destination);
    let mut edits = Vec::new();
    // Tried on a copy first: a refused route must not leave the new Output behind.
    let mut trial = project.clone();
    let planned = (|| {
        if existing.is_none() {
            let add = ProjectEdit::AddOutput {
                name: unused_name(project, &name),
                host: destination.host.clone(),
                port: destination.port,
            };
            qtable_engine::edit::apply(&mut trial, add.clone())?;
            edits.push(add);
        }
        let output = trial
            .output_sending_to(&destination)
            .expect("there already, or just added");
        let route = ProjectEdit::ToggleOutputInRoute {
            tracks: vec![track],
            output,
        };
        qtable_engine::edit::apply(&mut trial, route.clone())?;
        edits.push(route);
        Ok::<_, qtable_engine::model::ModelError>(output)
    })();
    let output = match planned {
        Ok(output) => output,
        Err(error) => {
            app.status
                .show_error(format!("Can't route {from} to {name}: {error}"));
            return;
        }
    };
    // One gesture token for both edits, and for nothing else: one undo step.
    let done = crate::gesture_steps::isolated(app, |app| {
        edits
            .into_iter()
            .all(|edit| crate::edit_actions::run_edit(app, Command::Edit(edit)))
    });
    if done {
        let to = output_text(app.project(), output);
        let new = if existing.is_none() {
            "a new Output, "
        } else {
            ""
        };
        app.status
            .show(format!("{from} now sends to {new}{to}"), Severity::Notice);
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
