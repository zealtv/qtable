//! An identical-siblings drop: several sibling nodes chosen together (shift- or cmd-click) and dropped on a
//! track import as one definition, shared by one Surface per node on that track and the clip
//! tracks after it, each with its node's address as Target Path and the values its node
//! reports (decided 2026-12-09: it replaces "Use as template", the track ticks and the Target
//! Path fields of the Import pane).
//!
//! The engine does the work, as `qtable import --template --pick <first> --track <t>=<node> …`
//! does: one `oscquery::plan` with the first node as the template's subtree, one edit, one undo
//! step, nothing sent. The drop is refused whole, in the drag's words and the status bar, when
//! the tracks run out; and by the engine, with the set untouched, when a Path set on a track, a
//! group or the Output would move an address the template makes relative.
use super::*;
use crate::browser::Item;

/// The addresses of the nodes beside `node` under its parent, `node`'s own included, in document
/// order; None for a server's root, or a tree not fetched.
fn siblings(state: &State, node: &NodeRef) -> Option<Vec<String>> {
    let (_, namespace, found) = state.node(node)?;
    let at = *namespace.index.get(&found.address)?;
    if found.depth == 0 {
        return None;
    }
    let parent = namespace.nodes[..at]
        .iter()
        .rposition(|above| above.depth + 1 == found.depth)?;
    let mut children = Vec::new();
    let mut child = parent + 1;
    while child < namespace.nodes[parent].end {
        children.push(namespace.nodes[child].address.clone());
        child = namespace.nodes[child].end;
    }
    Some(children)
}

/// A shift- or cmd-click on `node`: shift chooses the siblings from the anchor to it, cmd adds
/// or takes out that one. A node beside none of those already chosen starts again from itself.
/// False, changing nothing, for a row with no siblings to choose with (a server's row), which
/// the click then chooses alone.
pub(crate) fn click(app: &mut App, node: &NodeRef, shift: bool) -> bool {
    let Some(siblings) = siblings(&app.receivers, node) else {
        return false;
    };
    let beside = |other: &NodeRef| other.server == node.server && siblings.contains(&other.address);
    let browser = &mut app.browser;
    let mut chosen: Vec<NodeRef> = if browser.nodes.is_empty() {
        match &browser.selected {
            Some(Item::Node(selected)) => vec![selected.clone()],
            _ => Vec::new(),
        }
    } else {
        browser.nodes.clone()
    };
    chosen.retain(beside);
    if shift {
        let anchor = browser
            .anchor
            .clone()
            .filter(beside)
            .or_else(|| chosen.first().cloned())
            .unwrap_or_else(|| node.clone());
        let at = |n: &NodeRef| siblings.iter().position(|a| *a == n.address);
        let (from, to) = (at(&anchor).unwrap_or(0), at(node).unwrap_or(0));
        chosen = siblings[from.min(to)..=from.max(to)]
            .iter()
            .map(|address| NodeRef {
                server: node.server,
                address: address.clone(),
            })
            .collect();
        browser.anchor = Some(anchor);
    } else {
        match chosen.iter().position(|n| n == node) {
            Some(at) => {
                chosen.remove(at);
            }
            None => chosen.push(node.clone()),
        }
        browser.anchor = Some(node.clone());
    }
    chosen.sort_by_key(|n| siblings.iter().position(|a| *a == n.address));
    browser.selected = if chosen.contains(node) {
        Some(Item::Node(node.clone()))
    } else {
        chosen.last().cloned().map(Item::Node)
    };
    browser.nodes = if chosen.len() > 1 { chosen } else { Vec::new() };
    true
}

/// The clip tracks a set of `count` siblings lands on: `first` and those after it, in the set's order.
fn tracks(project: &Project, first: TrackId, count: usize) -> Result<Vec<TrackId>, String> {
    let clip_tracks: Vec<&qtable_engine::model::Track> = project.clip_tracks().collect();
    let at = clip_tracks
        .iter()
        .position(|track| track.id == first)
        .ok_or_else(|| {
            qtable_engine::model::device_refusal(&qtable_engine::model::NewDevice::Surface.kind())
        })?;
    let from = &clip_tracks[at..];
    if from.len() < count {
        return Err(format!(
            "{count} nodes need {count} tracks from {} on: there {}",
            from[0].name,
            match from.len() {
                1 => "is 1".to_owned(),
                n => format!("are {n}"),
            }
        ));
    }
    Ok(from[..count].iter().map(|track| track.id).collect())
}

/// Why `nodes` can't land on `track`, in the words the drag shows; None when they can (as far
/// as the set's tracks tell: a Path that would move an address is the engine's to find).
pub(crate) fn refusal(app: &App, nodes: &[NodeRef], track: TrackId) -> Option<String> {
    if let Some(empty) = nodes.iter().find(|node| !importable(app, node)) {
        return Some(format!("Nothing to import at {}", super::label(app, empty)));
    }
    tracks(app.project(), track, nodes.len()).err()
}

/// The words dragged siblings show: its server and addresses, the first and the last with how
/// many when there are three or more.
pub(crate) fn label(app: &App, nodes: &[NodeRef]) -> String {
    match nodes.len() {
        n if n > 2 => format!("{} ({n} nodes)", named(app, nodes)),
        _ => named(app, nodes),
    }
}

/// What the status bar names chosen siblings by: its server and addresses, the first and the last when
/// there are three or more (the line counts the Surfaces itself).
pub(crate) fn named(app: &App, nodes: &[NodeRef]) -> String {
    let server = nodes
        .first()
        .and_then(|node| app.receivers.server(node.server))
        .map(|server| server.name().to_owned())
        .unwrap_or_default();
    let addresses: Vec<&str> = nodes.iter().map(|node| node.address.as_str()).collect();
    match addresses.as_slice() {
        [first, .., last] if addresses.len() > 2 => format!("{server} {first} … {last}"),
        _ => format!("{server} {}", addresses.join(", ")),
    }
}

/// The forms ticked on any of `nodes` (or below them), named as the template names them: at the
/// same place under the first node. The siblings share one definition, so a form ticked on one
/// sibling is an event of that definition for every sibling, and the engine moves it to each node's
/// own address for its values.
fn ticked_forms(namespace: &Namespace, nodes: &[NodeRef]) -> Vec<FormChoice> {
    let first = nodes[0].address.as_str();
    let mut forms: Vec<FormChoice> = nodes
        .iter()
        .flat_map(|node| {
            namespace
                .ticked_under(&node.address)
                .into_iter()
                .filter_map(move |form| {
                    let rest = form.full_path.strip_prefix(&node.address)?;
                    Some(FormChoice {
                        full_path: format!("{first}{rest}"),
                        ..form
                    })
                })
        })
        .collect();
    forms.sort_by(|a, b| (&a.full_path, &a.form).cmp(&(&b.full_path, &b.form)));
    forms.dedup();
    forms
}

/// Import `nodes` as one template on `target`'s track and the clip tracks after it: the first
/// node is the subtree the definition is relative to, and each Surface drives its own node. As a
/// single drop does, it asks the receiver again first when the tree is older than [`FRESH`].
pub(crate) fn import(app: &mut App, nodes: &[NodeRef], target: DropTarget) -> Task<Message> {
    let Some(track) = target.track() else {
        return Task::none();
    };
    if let Some(why) = refusal(app, nodes, track) {
        app.status.show_error(why);
        return Task::none();
    }
    let Some(first) = nodes.first() else {
        return Task::none();
    };
    refetch_first(app, first.server, Waiting::Fleet(nodes.to_vec(), target)).unwrap_or_else(|| {
        import_now(app, nodes, target);
        Task::none()
    })
}

/// Import `nodes` from the tree as last fetched.
pub(super) fn import_now(app: &mut App, nodes: &[NodeRef], target: DropTarget) {
    let (track, gap) = match target {
        DropTarget::Column(track) => (track, None),
        DropTarget::Chain { track, before } => (track, Some(ChainGap::before(before))),
        DropTarget::Empty => return,
    };
    if let Some(why) = refusal(app, nodes, track) {
        app.status.show_error(why);
        return;
    }
    let Some((_, namespace, _)) = nodes.first().and_then(|node| app.receivers.node(node)) else {
        return;
    };
    let fetched = namespace.fetched.clone();
    let fetched_at = namespace.fetched_at;
    let Ok(tracks) = tracks(app.project(), track, nodes.len()) else {
        return;
    };
    let request = ImportRequest {
        tracks: tracks
            .iter()
            .zip(nodes)
            .enumerate()
            .map(|(at, (&track, node))| ImportTrack {
                track,
                path: Some(node.address.clone()),
                gap: if at == 0 { gap } else { None },
            })
            .collect(),
        pick: Some(nodes[0].address.clone()),
        template: true,
        forms: ticked_forms(namespace, nodes),
        output: OutputChoice::New,
        fetched_at,
        ..ImportRequest::default()
    };
    let what = named(app, nodes);
    commit(app, &fetched, request, &what);
}
