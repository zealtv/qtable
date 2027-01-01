//! The menu on a receiver's row: Import, Import Relative and Import Relative with Variable,
//! each onto the selected track. A drag, a double-click on a method and Return below a server's row
//! import absolutely, as Import does (decided 2026-12-21). A server's own row has Add as Output too, which imports nothing.
//!
//! What each item would do is worked out once, when the menu opens, and kept while it is open: a
//! variable reads every sibling of the node. An item that can't apply reads disabled, and
//! its reason is the refusal the import itself would give (`oscquery::check` and `plan` share it).
use super::*;
use crate::context_menu::{Entry, MenuTarget, OpenMenu, command};
use crate::info::Id;
use qtable_engine::oscquery::{ImportVariable, variable_name};

/// How a node comes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImportKind {
    /// Every entry at the address the receiver gives it.
    Absolute,
    /// The entries relative to the node, which the Surface's Target Path holds.
    Relative,
    /// Relative, with a variable that reaches the node's like siblings.
    Variable,
}

impl ImportKind {
    pub(crate) const ALL: [Self; 3] = [Self::Absolute, Self::Relative, Self::Variable];

    fn label(self) -> &'static str {
        match self {
            Self::Absolute => "Import",
            Self::Relative => "Import Relative",
            Self::Variable => "Import Relative with Variable",
        }
    }

    pub(super) fn info(self) -> Id {
        match self {
            Self::Absolute => Id::ReceiverImport,
            Self::Relative => Id::ReceiverImportRelative,
            Self::Variable => Id::ReceiverImportVariable,
        }
    }
}

/// The open menu's items, in `ImportKind::ALL`'s order.
#[derive(Debug)]
pub(crate) struct Offers {
    pub(super) node: NodeRef,
    items: [Offer; 3],
    /// Add as Output, on a server's own row.
    output: Option<Offer>,
}

/// One item: what it would import, in the Info View's lines; or why it can't.
type Offer = Result<Vec<(String, bool)>, String>;

/// Open the menu on `node`'s row, which the click also selects.
pub(super) fn open(app: &mut App, node: NodeRef) {
    app.focus = crate::focus::Focus::Browser;
    app.control_focus.clear();
    crate::browser::choose(app, crate::browser::Item::Node(node.clone()));
    app.receivers.offers = Some(Offers {
        items: ImportKind::ALL.map(|kind| offer(app, &node, kind)),
        output: is_server(app, &crate::browser::Item::Node(node.clone()))
            .then(|| offer_output(app, node.server)),
        node: node.clone(),
    });
    app.open_overlay(crate::overlay::Overlay::Context(OpenMenu {
        at: app.cursor,
        target: MenuTarget::Receiver(node),
    }));
}

pub(crate) fn entries(app: &App, node: &NodeRef) -> Vec<Entry> {
    let Some(offers) = app.receivers.offers_for(node) else {
        return Vec::new();
    };
    ImportKind::ALL
        .into_iter()
        .zip(&offers.items)
        .map(|(kind, offer)| {
            command(
                kind.label(),
                "",
                Message::Receivers(Action::Import(node.clone(), kind)),
                kind.info(),
                offer.is_ok(),
            )
            .about(crate::info::Subject::ReceiverImport(node.clone(), kind))
        })
        .chain(offers.output.as_ref().map(|offer| {
            command(
                "Add as Output",
                "",
                Message::Receivers(Action::AddServerOutput(node.server)),
                Id::ReceiverAddOutput,
                offer.is_ok(),
            )
            .about(crate::info::Subject::ReceiverOutput(node.clone()))
        }))
        .collect()
}

/// The Info View's lines for one item of the open menu, each with whether it reads dim.
pub(super) fn info_lines(state: &State, node: &NodeRef, kind: ImportKind) -> Vec<(String, bool)> {
    let Some(offers) = state.offers_for(node) else {
        return Vec::new();
    };
    lines_of(&offers.items[kind as usize])
}

/// The same for Add as Output.
pub(super) fn output_lines(state: &State, node: &NodeRef) -> Vec<(String, bool)> {
    let offers = state.offers_for(node);
    let output = offers.and_then(|offers| offers.output.as_ref());
    output.map(lines_of).unwrap_or_default()
}

fn lines_of(offer: &Offer) -> Vec<(String, bool)> {
    match offer {
        Ok(lines) => lines.clone(),
        Err(why) => vec![(why.clone(), false)],
    }
}

impl State {
    /// The open menu's items, when it is `node`'s.
    pub(crate) fn offers_for(&self, node: &NodeRef) -> Option<&Offers> {
        self.offers.as_ref().filter(|offers| offers.node == *node)
    }
}

/// Where the server's Output sends, or why it can have none.
fn offer_output(app: &App, id: ServerId) -> Offer {
    let line = match proposed(app, id) {
        None => "Not fetched: it is asked for its address first".to_owned(),
        Some(proposed) => {
            let to = &proposed?.destination;
            format!("{}:{}", to.host, to.port)
        }
    };
    Ok(vec![(line, false)])
}

fn offer(app: &App, node: &NodeRef, kind: ImportKind) -> Offer {
    let Some((_, namespace, found)) = app.receivers.node(node) else {
        return Err(UNFETCHED.to_owned());
    };
    if let Some(why) = nothing_to_import(app, node) {
        return Err(why);
    }
    let at = &found.address;
    if kind == ImportKind::Absolute {
        // Counted at the fetch: reading the whole tree again would hold the window up.
        let entries = found.entries + namespace.ticked_under(at).len();
        let what = if *at == namespace.root().address {
            format!("Imports all {}", plural(entries, "entry", "entries"))
        } else if found.container {
            format!("Imports the {}", under(entries, at))
        } else {
            format!("Imports {at}")
        };
        let addresses = if entries == 1 { "address" } else { "addresses" };
        return Ok(vec![(
            format!("{what} at the {addresses} the receiver gives."),
            false,
        )]);
    }
    let request = request(namespace, found, kind);
    let check = qtable_engine::oscquery::check(&namespace.fetched, &request)
        .map_err(|error| sentence(&error.to_string()))?;
    let what = format!(
        "Imports the {} with paths relative to it.",
        under(entries_of(&check.mapping), at)
    );
    let another = "change it to point the Surface at another node.";
    let Some(found) = &check.variable else {
        return Ok(vec![(
            format!("{what} The Surface's Target Path starts as {at}: {another}"),
            false,
        )]);
    };
    let mut lines = match &found.variable {
        Ok(variable) => vec![(
            format!(
                "{what} The Surface's Target Path is {}: {} is {}, and starts on {}.",
                variable_path(at, &variable.name),
                variable.name,
                variable.values.text(),
                variable.current().text(),
            ),
            false,
        )],
        Err(why) => vec![
            (
                format!("{what} The Surface's Target Path starts as {at}: {another}"),
                false,
            ),
            (format!("No variable: {why}"), true),
        ],
    };
    lines.extend(unlike_line(&found.unlike).map(|line| (line, true)));
    Ok(lines)
}

/// The Target Path that `name` makes of the node at `at`: its own name replaced.
pub(super) fn variable_path(at: &str, name: &str) -> String {
    let (parent, _) = at.rsplit_once('/').unwrap_or_default();
    format!("{parent}/{{{name}}}")
}

/// The import of `found` as `kind`, on no track yet.
pub(super) fn request(namespace: &Namespace, found: &Node, kind: ImportKind) -> ImportRequest {
    let at = &found.address;
    ImportRequest {
        pick: (*at != namespace.root().address).then(|| at.clone()),
        relative: kind != ImportKind::Absolute,
        variable: (kind == ImportKind::Variable).then(|| variable_name(at)),
        forms: namespace.ticked_under(at),
        output: OutputChoice::New,
        fetched_at: namespace.fetched_at,
        ..ImportRequest::default()
    }
}

/// How many entries a mapping makes.
pub(super) fn entries_of(mapping: &Mapping) -> usize {
    mapping.definition.events.len() + mapping.definition.parameters.len()
}

fn under(entries: usize, at: &str) -> String {
    match entries {
        1 => format!("entry under {at}"),
        n => format!("{n} entries under {at}"),
    }
}

/// How many siblings an unlike line names before counting the rest.
const SHOWN_SIBLINGS: usize = 12;

/// The siblings a variable left out for being shaped differently, by address; None when
/// there are none.
pub(super) fn unlike_line(unlike: &[String]) -> Option<String> {
    if unlike.is_empty() {
        return None;
    }
    let shown = unlike[..unlike.len().min(SHOWN_SIBLINGS)].join(", ");
    let more = match unlike.len().saturating_sub(SHOWN_SIBLINGS) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    Some(format!(
        "{} left out: {shown}{more}",
        plural(unlike.len(), "unlike sibling", "unlike siblings")
    ))
}

/// The engine's words as a sentence of their own: a capital first.
fn sentence(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + chars.as_str()
    })
}

/// The status line after a relative import: "Imported bopOS /3 relative: 15 entries on Chase, to
/// bopOS", or with a variable "Imported bopOS /seat/3 as /seat/{seat}: seat = 0..53, all; 15
/// entries on Chase; 2 unlike siblings left out".
pub(super) fn imported_text(
    what: &str,
    at: &str,
    entries: usize,
    track: &str,
    output: Option<&str>,
    left_out: usize,
    variable: Option<&ImportVariable>,
) -> String {
    let entries = format!("{} on {track}", plural(entries, "entry", "entries"));
    let to = output
        .map(|name| format!(", to {name}"))
        .unwrap_or_default();
    let mut text = match variable.map(|found| &found.variable) {
        Some(Ok(variable)) => format!(
            "Imported {what} as {}: {} = {}; {entries}",
            variable_path(at, &variable.name),
            variable.name,
            variable.values.text(),
        ),
        _ => format!("Imported {what} relative: {entries}{to}"),
    };
    if left_out > 0 {
        text.push_str(&format!("; {left_out} left out"));
    }
    match variable {
        Some(ImportVariable {
            variable: Err(why), ..
        }) => text.push_str(&format!("; no variable: {why}")),
        Some(found) if !found.unlike.is_empty() => text.push_str(&format!(
            "; {} left out",
            plural(found.unlike.len(), "unlike sibling", "unlike siblings")
        )),
        _ => {}
    }
    text
}
