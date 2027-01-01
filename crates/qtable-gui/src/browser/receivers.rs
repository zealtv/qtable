//! The Browser's Receivers section: OSCQuery servers and their namespaces, opened in place, whose
//! nodes are dragged onto a track like a built-in device to import them as a Surface.
//!
//! A server is added by typing its address (`host:port`, or a URL with a path) and pressing
//! Return; one whose first fetch fails leaves the list again, its text back in the field. ▶ on
//! its row fetches it again and opens its namespace, containers closed. The fetch
//! runs on a thread of its own, together with the mapping that marks each node, so a slow
//! receiver or a big tree never stops the window; a late reply from an earlier ask is dropped.
//! A node that would make no entry reads dim, and the Info View says why when it is pointed at;
//! the server's row carries the mapping's notices, grouped by cause.
//!
//! A double-click on a server's row or a container opens or closes it, as Live's Browser opens a
//! folder (decided 2026-12-09, after a double-click meant to open bopOS imported all 830 of its
//! entries); on a method it loads, as Return and a drag load any row but the server's own. Return there
//! opens or closes it too (decided 2026-12-31), and a drag onto a track imports it whole.
//!
//! Dropping a node (or double-clicking a method, or Return) asks `qtable_engine::oscquery::plan` for
//! that one subtree on that one track and submits its one edit: one undo step, nothing sent. A
//! drop imports the receiver's values as they are now: when its tree was fetched more than
//! [`FRESH`] ago, the drop asks the receiver again first and imports from that reply, since a
//! row can sit open all session while the receiver's own panel moves its values. The
//! import sends to an Output that already sends to the receiver's address, else adds one: there
//! is no Output choice here (decided 2026-12-09), and a track's Output chooser is the one place to
//! change it. Errors and the result go to the status bar.
//!
//! A node with other forms (`OVERLOADS`) shows a count chip beside its type; clicking it lists
//! those forms as rows under the node, each with its type, the receiver's description and a tick.
//! Nothing imports from an overload unless it is ticked: a ticked form goes into the drop's
//! `ImportRequest::forms` and comes in as an event; an unticked one adds nothing, and its reason
//! reads in the Info View. Until the chip is clicked the section looks as it did without them.
//!
//! A server's own row dropped among the Outputs or in the empty space right of the tracks, or its menu's Add as
//! Output, makes the Output an import would send to, or goes to the one the set has, and imports nothing
//! (decided 2026-12-31). A server not fetched yet is asked first, since its `HOST_INFO` gives the address.
//!
//! An app that announces an OSC port and serves no namespace has a row too, after the servers'
//! (`apps`): it opens nothing, and dropping it routes the track to an Output at its address.
//!
//! The servers are GUI session state about the network, not part of the set: they stay when
//! another set is opened, and go when the app quits.
use crate::app::App;
use crate::browser::landing::{self, Onto};
use crate::messages::Message;
use iced::Task;
use qtable_engine::edit::{NewTrackLoad, ProjectEdit};
use qtable_engine::engine::Command;
use qtable_engine::model::{DeviceId, FieldKey, NewDevice, Project, TrackId};
use qtable_engine::oscquery::{
    Endpoint, Fetched, FormChoice, FormStatus, ImportRequest, ImportTrack, Limits, Mapping,
    NoticeCode, OutputChoice, ProposedOutput, SkipReason, SourceNode,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How old a fetched tree may be for a drop to import from it without asking the receiver
/// again: a few seconds, so a drop straight after opening a row asks nothing twice.
pub(crate) const FRESH: Duration = Duration::from_secs(5);

pub(crate) mod apps;
#[cfg(test)]
mod apps_tests;
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) mod capture;
pub(crate) mod discovery;
#[cfg(test)]
mod discovery_tests;
#[cfg(test)]
mod drop_tests;
#[cfg(test)]
mod forms_tests;
pub(crate) mod menu;
#[cfg(test)]
mod menu_tests;
mod reasons;
#[cfg(test)]
mod server_output_tests;
/// The engine's stub HTTP receiver, shared by the tests and the capture hook.
#[cfg(any(test, feature = "dev-hooks"))]
#[path = "../../../qtable-engine/tests/support/oscquery_stub.rs"]
mod stub;
#[cfg(test)]
pub(super) mod tests;
mod view;

pub(crate) use discovery::subscription;
pub(crate) use menu::ImportKind;
pub(crate) use view::view;

/// A server's identity for this session: its place in the list can change, its id can't.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ServerId(u64);

/// One node of one server's namespace, by its address (the server's row is its root).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct NodeRef {
    pub(crate) server: ServerId,
    pub(crate) address: String,
}

/// What the section remembers while the app runs.
#[derive(Default)]
pub(crate) struct State {
    /// The address field's text.
    pub(crate) address: String,
    servers: Vec<Server>,
    /// The apps announced now that take OSC and serve no namespace, in the order they were heard.
    apps: Vec<apps::OscApp>,
    /// The last id and fetch serial handed out.
    next_id: u64,
    serial: u64,
    /// The items of the menu open on a row, or last open.
    offers: Option<menu::Offers>,
    /// The siblings each Surface's variable left out at its import, by device and the
    /// variable's field: what the Info View lists on its VARIABLES cell. Kept until another set opens.
    unlike: HashMap<(DeviceId, FieldKey), Vec<String>>,
}

/// A server: where it is, and what it answered last.
pub(crate) struct Server {
    pub(crate) id: ServerId,
    /// The URL asked for, `http://host:port/path`.
    pub(crate) url: String,
    /// `host:port`, as the row shows it.
    pub(crate) endpoint: String,
    /// Whether its namespace shows under it.
    pub(crate) open: bool,
    /// The serial of the fetch being waited for, if any.
    fetching: Option<u64>,
    pub(crate) namespace: Option<Namespace>,
    /// The mDNS service this server stands for while the network still advertises it: found,
    /// not typed.
    pub(crate) service: Option<discovery::Service>,
    /// What waits for the fetch under way, to be done from its reply.
    waiting: Option<Waiting>,
    /// The text typed to add it, until it first answers: a server that never did leaves the
    /// list, and this goes back in the field to be put right.
    typed: Option<String>,
}

/// What waits for a server's reply.
#[derive(Clone, Debug)]
enum Waiting {
    /// An import, for the receiver's current values.
    Import {
        node: NodeRef,
        onto: Onto,
        kind: ImportKind,
    },
    /// The server's Output, for its address. `open` when the row was being opened already; else it stays shut.
    Output { open: bool },
}

impl Server {
    /// The row's name: the receiver's own `NAME` once fetched, else the name it advertised, else
    /// its address.
    pub(crate) fn name(&self) -> &str {
        self.namespace
            .as_ref()
            .and_then(|namespace| namespace.name.as_deref())
            .or_else(|| self.service.as_ref().map(|service| service.name.as_str()))
            .unwrap_or(&self.endpoint)
    }

    pub(crate) fn is_fetching(&self) -> bool {
        self.fetching.is_some()
    }
}

/// A fetched tree, read for the Browser: its nodes in document order, each marked with what the
/// mapping made of it.
pub(crate) struct Namespace {
    fetched: Arc<Fetched>,
    /// Seconds since the Unix epoch at the fetch, kept in the snapshot.
    fetched_at: Option<u64>,
    /// When the reply came, by the monotonic clock: how old its values are.
    at: Instant,
    /// The receiver's `NAME`, when its `HOST_INFO` gives one.
    name: Option<String>,
    /// Every node, the root first, in document order.
    pub(crate) nodes: Vec<Node>,
    index: HashMap<String, usize>,
    /// The containers shown open, by address.
    open: HashSet<String>,
    /// The mapping of the whole tree, read once at the fetch.
    mapping: Mapping,
    /// What became of the forms at each address.
    forms: HashMap<String, Vec<Form>>,
    /// The other forms (`OVERLOADS`) of each node that lists any, in the receiver's order.
    overloads: HashMap<String, Vec<Overload>>,
    /// The nodes whose overloads show as rows, by address: the chip is clicked.
    forms_open: HashSet<String>,
    /// The overloads ticked to import, as (address, `TYPE` as written).
    ticked: HashSet<(String, String)>,
}

/// What a refetch keeps of the namespace it replaces: what the user opened and ticked.
#[derive(Default)]
pub(crate) struct Kept {
    open: HashSet<String>,
    forms_open: HashSet<String>,
    ticked: HashSet<(String, String)>,
}

/// One other form of a node: an entry of its `OVERLOADS`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Overload {
    /// Its `TYPE` as written: what a tick names. None when it has none.
    pub(crate) form: Option<String>,
    /// Its `DESCRIPTION`, else its node's; empty when neither has one.
    pub(crate) description: String,
    /// What the mapping made of it, with nothing ticked.
    pub(crate) status: FormStatus,
}

impl Overload {
    /// Whether a tick could import it: the mapping offers it as an event.
    pub(crate) fn tickable(&self) -> bool {
        self.form.is_some() && self.status == FormStatus::Offered
    }
}

/// One node of the namespace.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Node {
    pub(crate) address: String,
    pub(crate) name: String,
    pub(crate) depth: usize,
    pub(crate) type_tag: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) container: bool,
    /// The index after the last node below this one: `nodes[at + 1..end]` is its subtree.
    end: usize,
    /// How many entries the mapping made at or below this node: none reads dim.
    pub(crate) entries: usize,
}

/// What became of one form at an address.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Form {
    Event(String),
    Parameter(String),
    Skipped(Option<String>, SkipReason),
}

/// The reply to one fetch: the tree, and the mapping read from it on the same thread.
pub(crate) struct Reply {
    fetched: Arc<Fetched>,
    mapping: Mapping,
}

impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reply")
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Action {
    AddressChanged(String),
    /// Return in the address field: add that server (or find it) and open it.
    Add,
    /// ▶ on a server's row: fetch it again and open it, or close it.
    Toggle(ServerId),
    /// The triangle on a container: show or hide what is below it.
    Expand(NodeRef),
    /// The chip on a node: list its other forms as rows, or hide them.
    Forms(NodeRef),
    /// The tick on one of a node's other forms, by its place in the node's list.
    Tick(NodeRef, usize),
    /// A right-click on a row: select it and open its menu at the pointer.
    Menu(NodeRef),
    /// An item of that menu: import the node onto the selected track.
    Import(NodeRef, ImportKind),
    /// A right-click on an app's row: select it and open its menu at the pointer.
    AppMenu(apps::AppRef),
    /// The item of that menu: add an Output at the app's address, or find it, and go to it.
    AddOutput(apps::AppRef),
    /// Add as Output, on a server's row: the same for the address its `HOST_INFO` gives.
    AddServerOutput(ServerId),
    /// The reply to fetch number `serial` of a server.
    Fetched(ServerId, u64, Result<Arc<Reply>, String>),
    /// What the network search heard.
    Discovered(discovery::Event),
}

pub(crate) fn update(app: &mut App, action: Action) -> Task<Message> {
    let task = act(app, action);
    apps::unchoose_hidden(app);
    task
}

fn act(app: &mut App, action: Action) -> Task<Message> {
    match action {
        Action::AddressChanged(address) => {
            app.receivers.address = address;
            Task::none()
        }
        Action::Add => add(app),
        Action::Toggle(id) => {
            let Some(server) = app.receivers.server_mut(id) else {
                return Task::none();
            };
            if server.open {
                server.open = false;
                server.fetching = None;
                server.waiting = None;
                Task::none()
            } else {
                fetch(app, id)
            }
        }
        Action::Expand(node) => {
            app.receivers.expand(&node, None);
            Task::none()
        }
        Action::Forms(node) => {
            app.receivers.show_forms(&node, None);
            Task::none()
        }
        Action::Tick(node, at) => {
            app.receivers.tick(&node, at);
            Task::none()
        }
        Action::Menu(node) => {
            menu::open(app, node);
            Task::none()
        }
        Action::Import(node, kind) => {
            app.close_overlay();
            crate::browser::import_selected(app, &node, kind)
        }
        Action::AppMenu(id) => {
            apps::open_menu(app, id);
            Task::none()
        }
        Action::AddOutput(id) => {
            app.close_overlay();
            crate::browser::load_chosen(app, &crate::browser::Item::App(id))
        }
        Action::AddServerOutput(id) => {
            app.close_overlay();
            add_output(app, id)
        }
        Action::Fetched(id, serial, reply) => {
            let Some(server) = app.receivers.server_mut(id) else {
                return Task::none();
            };
            if server.fetching != Some(serial) {
                return Task::none();
            }
            server.fetching = None;
            let waiting = server.waiting.take();
            match (reply, waiting) {
                (Ok(reply), waiting) => {
                    // A menu open on this server's row shows the tree this one replaces: it closes.
                    app.receivers
                        .offers
                        .take_if(|offers| offers.node.server == id);
                    let Some(server) = app.receivers.server_mut(id) else {
                        return Task::none();
                    };
                    let kept = server
                        .namespace
                        .take()
                        .map(Namespace::into_kept)
                        .unwrap_or_default();
                    server.namespace = Some(Namespace::new(&reply, kept));
                    // Asked only for its address, it opens nothing.
                    server.open |= !matches!(waiting, Some(Waiting::Output { open: false }));
                    server.typed = None;
                    app.status.clear_transient();
                    match waiting {
                        Some(Waiting::Import { node, onto, kind }) => {
                            import_now(app, &node, onto, kind);
                        }
                        Some(Waiting::Output { .. }) => return add_output(app, id),
                        None => {}
                    }
                }
                // A drop's refetch that fails imports nothing, and leaves the tree as it was.
                (Err(error), Some(Waiting::Import { node, .. })) => {
                    let what = label(app, &node);
                    app.status
                        .show_error(format!("{error}, so {what} wasn't imported"));
                }
                // A typed server that never answered is most likely a typo: it leaves the list,
                // and its text goes back in the field unless something else was typed since.
                (Err(error), waiting)
                    if server.namespace.is_none()
                        && server.service.is_none()
                        && server.typed.is_some() =>
                {
                    let error = unanswered(server, error, waiting.as_ref());
                    let typed = server.typed.take().unwrap_or_default();
                    discovery::remove(app, id);
                    if app.receivers.address.is_empty() {
                        app.receivers.address = typed;
                    }
                    app.status.show_error(error);
                }
                (Err(error), waiting) => {
                    let error = unanswered(server, error, waiting.as_ref());
                    server.open = false;
                    app.status.show_error(error);
                }
            }
            Task::none()
        }
        Action::Discovered(event) => {
            discovery::heard(app, event);
            Task::none()
        }
    }
}

/// Why a server that didn't answer changed nothing: the fetch's `error`, and the Output that waited for it.
fn unanswered(server: &Server, error: String, waiting: Option<&Waiting>) -> String {
    match waiting {
        Some(Waiting::Output { .. }) => {
            format!("{error}, so {} wasn't added as an Output", server.name())
        }
        Some(Waiting::Import { .. }) | None => error,
    }
}

/// The URL a typed address stands for: `host:port` gains `http://`, a URL stays as typed.
pub(crate) fn url_of(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return None;
    }
    if typed.contains("://") {
        Some(typed.to_owned())
    } else {
        Some(format!("http://{typed}"))
    }
}

/// Add the typed server, or find it among those added, and open it.
fn add(app: &mut App) -> Task<Message> {
    let Some(url) = url_of(&app.receivers.address) else {
        app.status
            .show_error("Type a receiver's address, such as 192.168.1.20:9000");
        return Task::none();
    };
    let parsed = match qtable_engine::oscquery::HttpUrl::parse(&url) {
        Ok(parsed) => parsed,
        Err(error) => {
            app.status
                .show_error(format!("Can't read {url} as a receiver's address: {error}"));
            return Task::none();
        }
    };
    let url = parsed.to_string();
    let state = &mut app.receivers;
    let id = match state.servers.iter().find(|server| server.url == url) {
        Some(server) => server.id,
        None => {
            state.next_id += 1;
            let id = ServerId(state.next_id);
            state.servers.push(Server {
                id,
                endpoint: format!("{}:{}", parsed.host, parsed.port),
                url,
                open: false,
                fetching: None,
                namespace: None,
                service: None,
                waiting: None,
                typed: Some(state.address.trim().to_owned()),
            });
            id
        }
    };
    state.address.clear();
    fetch(app, id)
}

/// Ask a server for its tree, on a thread of its own, and open it when it answers.
fn fetch(app: &mut App, id: ServerId) -> Task<Message> {
    app.receivers.serial += 1;
    let serial = app.receivers.serial;
    let Some(server) = app.receivers.server_mut(id) else {
        return Task::none();
    };
    server.fetching = Some(serial);
    // A drop waiting for an earlier fetch waits no longer: this one supersedes it.
    server.waiting = None;
    let url = server.url.clone();
    app.status.clear_transient();
    Task::perform(fetch_off_thread(url), move |reply| {
        Message::Receivers(Action::Fetched(id, serial, reply))
    })
}

/// `fetch` blocks for up to its timeout, and a big tree takes a while to map, so neither runs on
/// the executor or the UI thread.
async fn fetch_off_thread(url: String) -> Result<Arc<Reply>, String> {
    let (reply, wait) = iced::futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = reply.send(fetch_now(&url));
    });
    wait.await
        .unwrap_or_else(|_| Err("The fetch stopped before it answered".to_owned()))
}

/// The fetch and the mapping, blocking.
pub(crate) fn fetch_now(url: &str) -> Result<Arc<Reply>, String> {
    let fetched = qtable_engine::oscquery::fetch(url, &Limits::default())
        .map_err(|error| format!("Can't read the receiver at {url}: {error}"))?;
    let mapping = qtable_engine::oscquery::map(
        &fetched.tree,
        fetched.host_info.as_ref().ok(),
        &Endpoint::from_url(&fetched.url),
        &[],
        &[],
    );
    Ok(Arc::new(Reply {
        fetched: Arc::new(fetched),
        mapping,
    }))
}

impl State {
    /// Another set is opening: the servers stay, and what was noted about this set's Surfaces goes, with
    /// any Output and any import still waiting to be added to it.
    pub(crate) fn reset_for_project(&mut self) {
        self.offers = None;
        self.unlike.clear();
        for server in &mut self.servers {
            server.waiting = None;
        }
    }

    pub(crate) fn servers(&self) -> &[Server] {
        &self.servers
    }

    pub(crate) fn server(&self, id: ServerId) -> Option<&Server> {
        self.servers.iter().find(|server| server.id == id)
    }

    fn server_mut(&mut self, id: ServerId) -> Option<&mut Server> {
        self.servers.iter_mut().find(|server| server.id == id)
    }

    /// A node and the server it belongs to, while that server's tree is fetched.
    pub(crate) fn node(&self, node: &NodeRef) -> Option<(&Server, &Namespace, &Node)> {
        let server = self.server(node.server)?;
        let namespace = server.namespace.as_ref()?;
        let found = namespace.node(&node.address)?;
        Some((server, namespace, found))
    }

    /// Show or hide what a fetched server holds, without asking it again.
    pub(crate) fn show(&mut self, id: ServerId, open: bool) {
        if let Some(server) = self.server_mut(id)
            && server.namespace.is_some()
        {
            server.open = open;
        }
    }

    /// Show (`Some(true)`), hide (`Some(false)`) or flip (`None`) what is below a container.
    pub(crate) fn expand(&mut self, node: &NodeRef, open: Option<bool>) {
        let Some(namespace) = self
            .server_mut(node.server)
            .and_then(|server| server.namespace.as_mut())
        else {
            return;
        };
        if !namespace.node(&node.address).is_some_and(|n| n.container) {
            return;
        }
        let now = namespace.open.contains(&node.address);
        if open.unwrap_or(!now) {
            namespace.open.insert(node.address.clone());
        } else {
            namespace.open.remove(&node.address);
        }
    }

    /// Show (`Some(true)`), hide (`Some(false)`) or flip (`None`) the rows of a node's other
    /// forms. A node with none, or the server's own row, has nothing to show.
    pub(crate) fn show_forms(&mut self, node: &NodeRef, open: Option<bool>) {
        let Some(namespace) = self
            .server_mut(node.server)
            .and_then(|server| server.namespace.as_mut())
        else {
            return;
        };
        if namespace.root().address == node.address || namespace.overloads(&node.address).is_empty()
        {
            return;
        }
        let now = namespace.forms_open.contains(&node.address);
        if open.unwrap_or(!now) {
            namespace.forms_open.insert(node.address.clone());
        } else {
            namespace.forms_open.remove(&node.address);
        }
    }

    /// Tick or untick the node's `at`th other form. Only a form the mapping offers can be
    /// ticked: one it can't use, or that already stands in as the node's own, stays as it is.
    pub(crate) fn tick(&mut self, node: &NodeRef, at: usize) {
        let Some(namespace) = self
            .server_mut(node.server)
            .and_then(|server| server.namespace.as_mut())
        else {
            return;
        };
        let Some(form) = namespace
            .overloads(&node.address)
            .get(at)
            .filter(|overload| overload.tickable())
            .and_then(|overload| overload.form.clone())
        else {
            return;
        };
        let key = (node.address.clone(), form);
        if !namespace.ticked.remove(&key) {
            namespace.ticked.insert(key);
        }
    }

    /// Every row the section shows, top to bottom: each server, then, while it is open, the
    /// nodes whose containers are all open.
    pub(crate) fn rows(&self) -> Vec<NodeRef> {
        let mut rows = Vec::new();
        for server in &self.servers {
            let Some(namespace) = server.namespace.as_ref() else {
                rows.push(NodeRef {
                    server: server.id,
                    address: "/".to_owned(),
                });
                continue;
            };
            rows.push(NodeRef {
                server: server.id,
                address: namespace.root().address.clone(),
            });
            if server.open {
                rows.extend(namespace.shown().map(|node| NodeRef {
                    server: server.id,
                    address: node.address.clone(),
                }));
            }
        }
        rows
    }
}

impl Namespace {
    fn new(reply: &Reply, kept: Kept) -> Self {
        let fetched = reply.fetched.clone();
        let mut nodes = Vec::new();
        let root = &fetched.tree.root;
        let address = root
            .full_path()
            .filter(|path| path.starts_with('/'))
            .unwrap_or(&fetched.url.path)
            .to_owned();
        walk(root, address.clone(), address, 0, &mut nodes);
        let index = nodes
            .iter()
            .enumerate()
            .map(|(at, node)| (node.address.clone(), at))
            .collect();
        let mapping = reply.mapping.clone();
        let mut forms: HashMap<String, Vec<Form>> = HashMap::new();
        let mut made = Vec::new();
        for event in &mapping.definition.events {
            if let Some(source) = &event.source {
                let origin = &source.origin;
                forms
                    .entry(origin.full_path.clone())
                    .or_default()
                    .push(Form::Event(origin.form.clone()));
                made.push(origin.full_path.clone());
            }
        }
        for parameter in &mapping.definition.parameters {
            if let Some(source) = &parameter.source {
                let origin = &source.origin;
                forms
                    .entry(origin.full_path.clone())
                    .or_default()
                    .push(Form::Parameter(origin.form.clone()));
                made.push(origin.full_path.clone());
            }
        }
        for skipped in &mapping.skipped {
            forms
                .entry(skipped.path.clone())
                .or_default()
                .push(Form::Skipped(skipped.source_type.clone(), skipped.reason));
        }
        let mut overloads: HashMap<String, Vec<Overload>> = HashMap::new();
        for at in &mapping.forms {
            let others: Vec<Overload> = at
                .forms
                .iter()
                .filter(|form| form.overload)
                .map(|form| Overload {
                    form: form.source_type.clone(),
                    description: form.description.clone(),
                    status: form.status,
                })
                .collect();
            if !others.is_empty() {
                overloads.insert(at.path.clone(), others);
            }
        }
        // A tick or an open list holds across a refetch only while its form is still offered.
        let still = |address: &String| overloads.contains_key(address);
        let forms_open = kept.forms_open.into_iter().filter(still).collect();
        let ticked = kept
            .ticked
            .into_iter()
            .filter(|(address, form)| {
                overloads.get(address).is_some_and(|others| {
                    others
                        .iter()
                        .any(|o| o.tickable() && o.form.as_deref() == Some(form))
                })
            })
            .collect();
        let mut namespace = Namespace {
            name: fetched
                .host_info
                .as_ref()
                .ok()
                .and_then(|info| info.name())
                .map(str::to_owned),
            at: Instant::now(),
            fetched_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .map(|since| since.as_secs()),
            fetched,
            nodes,
            index,
            open: kept.open,
            mapping,
            forms,
            overloads,
            forms_open,
            ticked,
        };
        for address in made {
            namespace.count_entry(&address);
        }
        namespace
    }

    fn into_kept(self) -> Kept {
        Kept {
            open: self.open,
            forms_open: self.forms_open,
            ticked: self.ticked,
        }
    }

    /// Add one made entry to the node at `address` and to every node above it, up to the root.
    fn count_entry(&mut self, address: &str) {
        let mut at = Some(address);
        while let Some(address) = at {
            if let Some(&found) = self.index.get(address) {
                self.nodes[found].entries += 1;
            }
            if address == self.nodes[0].address {
                break;
            }
            at = match address.rsplit_once('/') {
                Some(("", rest)) if !rest.is_empty() => Some("/"),
                Some((parent, _)) if !parent.is_empty() => Some(parent),
                _ => None,
            };
        }
    }

    pub(crate) fn root(&self) -> &Node {
        &self.nodes[0]
    }

    pub(crate) fn node(&self, address: &str) -> Option<&Node> {
        self.index.get(address).map(|&at| &self.nodes[at])
    }

    pub(crate) fn is_open(&self, address: &str) -> bool {
        self.open.contains(address)
    }

    /// The nodes below the root that show: those whose containers are all open.
    pub(crate) fn shown(&self) -> impl Iterator<Item = &Node> {
        let mut at = 1;
        std::iter::from_fn(move || {
            let node = self.nodes.get(at)?;
            at = if node.container && !self.open.contains(&node.address) {
                node.end
            } else {
                at + 1
            };
            Some(node)
        })
    }

    /// The other forms (`OVERLOADS`) of the node at `address`, in the receiver's order.
    pub(crate) fn overloads(&self, address: &str) -> &[Overload] {
        self.overloads.get(address).map_or(&[], Vec::as_slice)
    }

    /// Whether the node's overloads show as rows.
    pub(crate) fn forms_shown(&self, address: &str) -> bool {
        self.forms_open.contains(address)
    }

    /// Whether `overload` of the node at `address` is ticked.
    pub(crate) fn is_ticked(&self, address: &str, overload: &Overload) -> bool {
        overload
            .form
            .as_ref()
            .is_some_and(|form| self.ticked.contains(&(address.to_owned(), form.clone())))
    }

    /// How many of the node's overloads are ticked.
    pub(crate) fn ticks_at(&self, address: &str) -> usize {
        self.overloads(address)
            .iter()
            .filter(|overload| self.is_ticked(address, overload))
            .count()
    }

    /// The ticked forms at or below `address`, for an import of that subtree; every tick when
    /// `address` is the root.
    pub(crate) fn ticked_under(&self, address: &str) -> Vec<FormChoice> {
        let all = address == self.root().address;
        let below = format!("{}/", address.trim_end_matches('/'));
        let mut forms: Vec<FormChoice> = self
            .ticked
            .iter()
            .filter(|(at, _)| all || at == address || at.starts_with(&below))
            .map(|(full_path, form)| FormChoice {
                full_path: full_path.clone(),
                form: form.clone(),
            })
            .collect();
        forms.sort_by(|a, b| (&a.full_path, &a.form).cmp(&(&b.full_path, &b.form)));
        forms
    }

    /// What became of each form at `address`.
    pub(crate) fn forms(&self, address: &str) -> &[Form] {
        self.forms.get(address).map_or(&[], Vec::as_slice)
    }

    /// The notices raised at `address`, in words.
    pub(crate) fn notices_at(&self, address: &str) -> Vec<String> {
        self.mapping
            .notices
            .iter()
            .filter(|notice| notice.path == address)
            .map(|notice| match &notice.form {
                Some(form) => format!("{form}: {}", reasons::notice(notice)),
                None => reasons::notice(notice),
            })
            .collect()
    }

    /// Every notice of the tree, one line a cause with how many addresses raised it (decided
    /// 2026-12-08: bopOS's whole tree gives 1,160 notices, 1,156 of them one cause).
    pub(crate) fn notice_lines(&self) -> Vec<String> {
        let mut causes: Vec<(String, Vec<&str>)> = Vec::new();
        for notice in &self.mapping.notices {
            let text = reasons::notice(notice);
            match causes.iter_mut().find(|(cause, _)| *cause == text) {
                Some((_, paths)) => paths.push(&notice.path),
                None => causes.push((text, vec![&notice.path])),
            }
        }
        causes
            .into_iter()
            .map(|(text, paths)| {
                let mut distinct = paths.clone();
                distinct.sort_unstable();
                distinct.dedup();
                match distinct.len() {
                    1 => format!("{}: {text}", paths[0]),
                    n => format!("{text} ({n} addresses, such as {})", paths[0]),
                }
            })
            .collect()
    }

    /// How many forms of the whole tree made no entry.
    pub(crate) fn left_out(&self) -> usize {
        self.mapping.skipped.len()
    }

    /// How many entries the whole tree makes.
    pub(crate) fn entries(&self) -> usize {
        self.root().entries
    }
}

/// The nodes of a tree in document order, by the addresses its `CONTENTS` names spell, as the
/// plan finds a picked subtree.
fn walk(node: &SourceNode, address: String, name: String, depth: usize, nodes: &mut Vec<Node>) {
    let at = nodes.len();
    nodes.push(Node {
        address: address.clone(),
        name,
        depth,
        type_tag: node.type_tag().map(str::to_owned),
        description: node.description().map(str::to_owned),
        container: node.contents().is_some_and(|contents| !contents.is_empty()),
        end: at + 1,
        entries: 0,
    });
    let prefix = if address.ends_with('/') {
        address.clone()
    } else {
        format!("{address}/")
    };
    for (child_name, child) in node.contents().unwrap_or_default() {
        walk(
            child,
            format!("{prefix}{child_name}"),
            child_name.clone(),
            depth + 1,
            nodes,
        );
    }
    nodes[at].end = nodes.len();
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// What the Info View adds for a receiver's row, line by line, each with whether it reads dim:
/// for a server, where it is and the notices of its tree, grouped by cause; for a node, its
/// address and description, then what each of its forms became and why.
pub(crate) fn info_lines(state: &State, subject: &crate::info::Subject) -> Vec<(String, bool)> {
    use crate::info::Subject;
    let mut lines = Vec::new();
    match subject {
        Subject::Receiver(id) => {
            let Some(server) = state.server(*id) else {
                return lines;
            };
            lines.push((server.url.clone(), false));
            if let Some(service) = &server.service {
                lines.push((format!("Found on the network as {}", service.name), true));
            }
            match &server.namespace {
                _ if server.is_fetching() => lines.push(("Fetching…".to_owned(), true)),
                None => lines.push(("Not fetched: ▶ asks it for its namespace".to_owned(), true)),
                Some(namespace) => {
                    lines.push((
                        format!(
                            "{}, {}, {} left out",
                            plural(namespace.nodes.len(), "node", "nodes"),
                            plural(namespace.entries(), "entry", "entries"),
                            plural(namespace.left_out(), "form", "forms"),
                        ),
                        false,
                    ));
                    let notices = namespace.notice_lines();
                    if !notices.is_empty() {
                        lines.push(("Notices".to_owned(), true));
                        lines.extend(notices.into_iter().map(|line| (line, false)));
                    }
                }
            }
        }
        Subject::ReceiverNode(node) => {
            let Some((_, namespace, found)) = state.node(node) else {
                return lines;
            };
            lines.push((
                match &found.type_tag {
                    Some(tag) => format!("{} · {tag}", found.address),
                    None => found.address.clone(),
                },
                false,
            ));
            if let Some(description) = found.description.as_ref().filter(|d| !d.is_empty()) {
                lines.push((description.clone(), false));
            }
            for form in namespace.forms(&found.address) {
                lines.push(match form {
                    Form::Event(tag) => (format!("Imports as an event ({tag})"), false),
                    Form::Parameter(tag) => (format!("Imports as a parameter ({tag})"), false),
                    Form::Skipped(tag, reason) => {
                        let tag = tag
                            .as_deref()
                            .map(|tag| format!(" ({tag})"))
                            .unwrap_or_default();
                        (format!("Left out{tag}: {}", reasons::skip(*reason)), true)
                    }
                });
            }
            let others = namespace.overloads(&found.address).len();
            if others > 0 && found.depth > 0 {
                lines.push((
                    format!(
                        "{} not imported unless ticked: the chip lists {}",
                        plural(others, "other form", "other forms"),
                        if others == 1 { "it" } else { "them" },
                    ),
                    true,
                ));
            }
            lines.extend(
                namespace
                    .notices_at(&found.address)
                    .into_iter()
                    .map(|line| (line, true)),
            );
            if found.container {
                lines.push(match found.entries {
                    0 => ("Nothing below it imports".to_owned(), true),
                    1 => ("1 entry below it".to_owned(), false),
                    n => (format!("{n} entries below it"), false),
                });
            }
        }
        Subject::ReceiverForm(node, at) => {
            let Some((_, namespace, found)) = state.node(node) else {
                return lines;
            };
            let Some(overload) = namespace.overloads(&found.address).get(*at) else {
                return lines;
            };
            lines.push((
                match &overload.form {
                    Some(tag) => format!("{} · {tag}", found.address),
                    None => found.address.clone(),
                },
                false,
            ));
            if !overload.description.is_empty() {
                lines.push((overload.description.clone(), false));
            }
            lines.push(match overload.status {
                FormStatus::Offered if namespace.is_ticked(&found.address, overload) => {
                    ("Ticked: imports as an event".to_owned(), false)
                }
                FormStatus::Offered => {
                    ("Not imported. Tick to add it as an event.".to_owned(), true)
                }
                FormStatus::Imported => (
                    "Imported as this node's form: it has no usable form of its own".to_owned(),
                    false,
                ),
                FormStatus::Alternate => (
                    "Kept in the snapshot only: another form is the parameter".to_owned(),
                    true,
                ),
                FormStatus::Unusable(reason) => {
                    (format!("Left out: {}", reasons::skip(reason)), true)
                }
            });
        }
        Subject::ReceiverApp(id) => return apps::info_lines(state, id),
        Subject::ReceiverImport(node, kind) => return menu::info_lines(state, node, *kind),
        Subject::ReceiverOutput(node) => return menu::output_lines(state, node),
        // A VARIABLES cell of a Surface whose import left siblings out of the variable.
        Subject::SurfaceField(entry, field) if entry.key() == qtable_engine::model::TARGET_PATH => {
            let unlike = entry
                .device()
                .and_then(|device| state.unlike.get(&(device, field.clone())));
            lines.extend(
                unlike
                    .and_then(|unlike| menu::unlike_line(unlike))
                    .map(|line| (line, true)),
            );
        }
        _ => {}
    }
    lines
}

/// What a row whose receiver hasn't answered says instead of importing.
const UNFETCHED: &str = "Open the receiver first: ▶ on its row fetches its namespace";

/// The words a dragged node shows beside the pointer: its server and address.
pub(crate) fn label(app: &App, node: &NodeRef) -> String {
    match app.receivers.node(node) {
        Some((server, namespace, found)) if found.address == namespace.root().address => {
            server.name().to_owned()
        }
        Some((server, _, found)) => format!("{} {}", server.name(), found.address),
        // Until it is fetched, a server has its own row alone.
        None => match app.receivers.server(node.server) {
            Some(server) if server.namespace.is_none() => server.name().to_owned(),
            _ => node.address.clone(),
        },
    }
}

/// A double-click on `node`, or Return on a server's row: a server's row opens (asking it again) or closes, as ▶ does, and a
/// container opens or closes, as its triangle does. None for a method, which the double-click
/// loads.
pub(crate) fn double_click(app: &mut App, node: &NodeRef) -> Option<Task<Message>> {
    let server = app.receivers.server(node.server)?;
    let root = server
        .namespace
        .as_ref()
        .is_none_or(|namespace| namespace.root().address == node.address);
    if root {
        return Some(update(app, Action::Toggle(node.server)));
    }
    if !app.receivers.node(node)?.2.container {
        return None;
    }
    app.receivers.expand(node, None);
    Some(Task::none())
}

/// Whether a drop of `node` could import anything: its tree is fetched and something below it
/// makes an entry.
pub(crate) fn importable(app: &App, node: &NodeRef) -> bool {
    app.receivers
        .node(node)
        .is_some_and(|(_, _, found)| found.entries > 0)
}

/// Why no import of `node` makes anything, however it comes in; None when one could.
pub(crate) fn nothing_to_import(app: &App, node: &NodeRef) -> Option<String> {
    (!importable(app, node)).then(|| format!("Nothing to import at {}", label(app, node)))
}

/// Whether `item` is a receiver's own row, which stands for its whole tree.
pub(crate) fn is_server(app: &App, item: &crate::browser::Item) -> bool {
    let crate::browser::Item::Node(node) = item else {
        return false;
    };
    let server = app.receivers.server(node.server);
    let namespace = server.and_then(|server| server.namespace.as_ref());
    namespace.is_none_or(|namespace| namespace.root().address == node.address)
}

/// The Output an import from the server sends to, or why there is none; None until it is fetched, since its
/// `HOST_INFO` says where it takes OSC.
pub(crate) fn proposed(app: &App, id: ServerId) -> Option<Result<&ProposedOutput, String>> {
    let server = app.receivers.server(id)?;
    let mapping = &server.namespace.as_ref()?.mapping;
    Some(mapping.output.as_ref().ok_or_else(|| {
        let why = mapping.notices.iter().find(|notice| {
            matches!(
                notice.code,
                NoticeCode::HostInfoUnavailable
                    | NoticeCode::TcpUnsupported
                    | NoticeCode::InvalidDestination
            )
        });
        let why = why.map_or_else(|| "it names no destination".to_owned(), reasons::notice);
        format!("Can't add {} as an Output: {why}", server.name())
    }))
}

/// Go to the Output at the server's address, adding it when the set has none, as `apps::add_output` does for an
/// app. Nothing is imported and no track is routed. A server not fetched yet is asked first.
pub(crate) fn add_output(app: &mut App, id: ServerId) -> Task<Message> {
    match proposed(app, id) {
        Some(Ok(ProposedOutput { name, destination })) => {
            let (name, destination) = (name.clone(), destination.clone());
            apps::go_to_output(app, &name, &destination)
        }
        Some(Err(why)) => {
            app.status.show_error(why);
            Task::none()
        }
        None => {
            let open = app.receivers.server(id).is_some_and(|server| {
                server.is_fetching()
                    && !matches!(server.waiting, Some(Waiting::Output { open: false }))
            });
            ask_first(app, id, Waiting::Output { open }, "address").unwrap_or_else(Task::none)
        }
    }
}

/// Import `node` as `kind` onto the track `onto` names, or one of its own: one plan, one edit, one undo step. When the
/// tree is older than [`FRESH`], the receiver is asked again first and the import waits for its
/// reply.
pub(crate) fn import(app: &mut App, node: &NodeRef, onto: Onto, kind: ImportKind) -> Task<Message> {
    let waiting = Waiting::Import {
        node: node.clone(),
        onto,
        kind,
    };
    refetch_first(app, node.server, waiting).unwrap_or_else(|| {
        import_now(app, node, onto, kind);
        Task::none()
    })
}

/// When the server's tree is older than [`FRESH`], ask it again and keep `waiting` for the reply:
/// the fetch's task. None when the tree is fresh enough (or not fetched), to import at once.
fn refetch_first(app: &mut App, id: ServerId, waiting: Waiting) -> Option<Task<Message>> {
    let server = app.receivers.server(id)?;
    if server.namespace.as_ref()?.at.elapsed() < FRESH {
        return None;
    }
    ask_first(app, id, waiting, "current values")
}

/// Ask the server for its tree and keep `waiting` for the reply: the fetch's task. The status bar says what it is
/// asked for. None when the server has gone.
fn ask_first(app: &mut App, id: ServerId, waiting: Waiting, what: &str) -> Option<Task<Message>> {
    let name = app.receivers.server(id)?.name().to_owned();
    let task = fetch(app, id);
    app.receivers.server_mut(id)?.waiting = Some(waiting);
    app.status.show(
        format!("Asking {name} for its {what}…"),
        crate::status::Severity::Notice,
    );
    Some(task)
}

/// Import `node` from the tree as last fetched.
fn import_now(app: &mut App, node: &NodeRef, onto: Onto, kind: ImportKind) {
    let Some((server, namespace, found)) = app.receivers.node(node) else {
        let fetched = app
            .receivers
            .server(node.server)
            .filter(|server| server.namespace.is_some());
        app.status.show_error(match fetched {
            Some(server) => format!(
                "Can't import {} {}: the receiver no longer has it",
                server.name(),
                node.address
            ),
            None => UNFETCHED.to_owned(),
        });
        return;
    };
    let fetched = namespace.fetched.clone();
    let root = namespace.root().address.clone();
    let what = if found.address == root {
        server.name().to_owned()
    } else {
        format!("{} {}", server.name(), found.address)
    };
    let request = menu::request(namespace, found, kind);
    commit(app, &fetched, request, onto, &what);
}

/// Plan `request` against `fetched` for the track `onto` names and submit its one edit: one undo step,
/// nothing sent. The import sends to an Output that already sends to the receiver, else adds one. The status
/// bar says what landed where (`what` names it), and the first new Surface shows in the Detail View.
fn commit(app: &mut App, fetched: &Fetched, mut request: ImportRequest, onto: Onto, what: &str) {
    // A plan names the track its Surface goes on, so it reads a copy of the set that has the new one.
    let mut with_track = None;
    let (track, gap) = match onto {
        Onto::Track { track, at } => (track, at),
        Onto::NewTrack => {
            let mut set = app.project().clone();
            let name = String::new();
            let added = qtable_engine::edit::apply(&mut set, ProjectEdit::AddTrack { name });
            let (Ok(_), Some(track)) = (added, set.tracks.last().map(|track| track.id)) else {
                return;
            };
            with_track = Some(set);
            (track, None)
        }
    };
    let set = with_track.as_ref().unwrap_or(app.project());
    request.tracks = vec![ImportTrack {
        track,
        path: None,
        gap,
    }];
    let mut planned = qtable_engine::oscquery::plan(set, fetched, &request);
    // Reuse an Output that already sends to the receiver, rather than add a second one.
    if let Ok(plan) = &planned
        && let Some(proposed) = &plan.mapping.output
        && let Some(output) = app.project().output_sending_to(&proposed.destination)
    {
        request.output = OutputChoice::Existing(output);
        planned = qtable_engine::oscquery::plan(set, fetched, &request);
    }
    let plan = match planned {
        Ok(plan) => plan,
        Err(error) => {
            app.status
                .show_error(format!("Can't import {what}: {error}"));
            return;
        }
    };
    let entries = menu::entries_of(&plan.mapping);
    let left_out = plan.mapping.skipped.len();
    let before_devices = landing::devices_on(app.project(), onto);
    let before_outputs: Vec<TrackId> = app.project().outputs.iter().map(|o| o.id).collect();
    let edit = match (onto, plan.edit) {
        (Onto::NewTrack, ProjectEdit::ImportReceiver(import)) => {
            // The Surface's own name, which is the receiver's.
            let named = match import.definition.name.as_str() {
                "" => NewDevice::Surface.name(),
                name => name,
            };
            ProjectEdit::LoadOnNewTrack {
                name: landing::new_track_name(app, NewDevice::Surface, named),
                load: NewTrackLoad::Import(import),
            }
        }
        (_, edit) => edit,
    };
    if crate::edit_actions::run_edit_report(app, Command::Edit(edit), None).is_none() {
        // The engine refused, and the set is as it was: its words are in the status bar.
        return;
    }
    let project = app.project();
    let placed = landing::placed(project, onto, &before_devices);
    let name = placed
        .and_then(|(track, _)| project.track(track))
        .map(|track| track.name.clone())
        .unwrap_or_default();
    // The Output it sends to: the one reused, or the one it added.
    let output = match request.output {
        OutputChoice::Existing(output) => Some(output),
        _ => project
            .outputs
            .iter()
            .map(|o| o.id)
            .find(|id| !before_outputs.contains(id)),
    };
    let sending = output.and_then(|id| project.output(id)).and_then(|output| {
        let own = output.output.as_ref()?;
        Some((
            output.name.clone(),
            format!("{}:{}", own.destination.host, own.destination.port),
        ))
    });
    let text = match request.pick.as_deref() {
        Some(at) if request.relative => menu::imported_text(
            what,
            at,
            entries,
            &name,
            sending.as_ref().map(|(name, _)| name.as_str()),
            left_out,
            plan.variable.as_ref(),
        ),
        _ => imported_text(what, entries, &name, sending.as_ref(), left_out),
    };
    if let Some((track, device)) = placed {
        // An id can come back after an undo, so an import says what holds for it anew.
        app.receivers
            .unlike
            .retain(|(known, _), _| *known != device);
        if let Some(found) = &plan.variable
            && let Ok(variable) = &found.variable
            && !found.unlike.is_empty()
        {
            let cell = (device, variable.field_key());
            app.receivers.unlike.insert(cell, found.unlike.clone());
        }
        landing::show(app, onto, (track, device));
    }
    app.status.show(text, crate::status::Severity::Notice);
}

/// The status line after an absolute import: what came in, where, and the Output it sends to
/// (`sending`, its name and `host:port`). The status bar's tooltip holds a line too long for it.
fn imported_text(
    what: &str,
    entries: usize,
    track: &str,
    sending: Option<&(String, String)>,
    left_out: usize,
) -> String {
    let mut text = format!(
        "Imported {what}: {} on {track}",
        plural(entries, "entry", "entries")
    );
    if let Some((name, address)) = sending {
        text.push_str(&format!(", sending to {name} ({address})"));
    }
    if left_out > 0 {
        text.push_str(&format!("; {left_out} left out"));
    }
    text
}
