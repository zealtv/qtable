//! Reordering on the expanded Surface's face (decided 2026-12-09): dragging an entry by its name
//! moves it among the entries of its kind (events among events, parameters among
//! parameters) under its heading, as one `DefinitionEdit::MoveEntry`. Every Surface sharing the
//! definition shows the new order, in one undo step. Collapsed, nothing drags.
//!
//! The drag's state and widgets are `device_chain::reorder`'s.
use super::{Action, groups, surface};
use crate::app::App;
use crate::device_chain::reorder::{Drag, Landing, Messages};
use crate::style::detail;
use qtable_engine::edit::DefinitionEdit;
use qtable_engine::engine::Command;
use qtable_engine::model::{DeviceId, EntryKey, SurfaceView};

/// A press on a name: selects the entry, as a click always has, and arms a drag.
pub(super) fn grab(app: &mut App, id: DeviceId, key: EntryKey) {
    super::select_entry(app, id, key.clone());
    app.device_chain.entry_drag = Some(Drag::armed(id, key, app.cursor));
}

/// The release: one `MoveEntry`, when the drag has moved and its landing moves the entry.
pub(super) fn drop(app: &mut App) {
    if (app.device_chain.entry_drag.as_ref()).is_some_and(|drag| drag.rename && !drag.moved) {
        // A double click, for `released`.
        return;
    }
    let Some(drag) = app.device_chain.entry_drag.take() else {
        return;
    };
    let Some(landing) = drag.over.filter(|_| drag.moved) else {
        return;
    };
    let landings = surface(app, drag.device).and_then(|(_, t)| Landings::of(t, &drag.key));
    let Some(to) = landings.and_then(|landings| landings.destination(&landing)) else {
        return;
    };
    let edit = DefinitionEdit::MoveEntry {
        key: drag.key.clone(),
        to,
    };
    let Some(edit) = super::define(app, drag.device, edit) else {
        return;
    };
    // Made beside the Definition row, which already says "used by N Surfaces": quiet, like the
    // other edits there (decided 2026-12-09).
    if crate::edit_actions::run_edit_beside_definition(app, Command::Edit(edit), None).is_some() {
        super::collapsed::reset_face(app);
        app.control_focus.clear();
        // Face drafts are keyed by an entry's place in its list, which just changed.
        super::forget_fields(app, drag.device);
    }
}

/// Drops a drag whose Surface folded or whose entry went (an undo mid-gesture, say). A Triggers
/// device's drag is its face's to keep or drop.
pub(super) fn reconcile(app: &mut App) {
    let Some(drag) = &app.device_chain.entry_drag else {
        return;
    };
    if app
        .project()
        .device(drag.device)
        .is_some_and(|(_, d)| d.triggers().is_some())
    {
        return;
    }
    let live = app
        .project()
        .device(drag.device)
        .is_some_and(|(_, d)| d.expanded)
        && surface(app, drag.device).is_some_and(|(_, t)| kind_keys(t, &drag.key).is_some());
    if !live {
        app.device_chain.entry_drag = None;
    }
}

/// The keys of the list `key` sits in (events or parameters), and whether that is parameters.
fn kind_keys<'a>(surface: SurfaceView<'a>, key: &EntryKey) -> Option<(Vec<&'a EntryKey>, bool)> {
    let events: Vec<_> = surface.events().iter().map(|e| &e.key).collect();
    if events.contains(&key) {
        return Some((events, false));
    }
    let parameters: Vec<_> = surface.parameters().iter().map(|p| &p.key).collect();
    parameters.contains(&key).then_some((parameters, true))
}

/// Where one entry may land: beside another of its kind under its heading. The groups are derived once,
/// for a view that asks about every cell.
pub(super) struct Landings<'a> {
    /// The entries of its kind, in the definition's order.
    keys: Vec<&'a EntryKey>,
    /// Its own place among them.
    from: usize,
    /// The places of those under its heading, its own among them.
    under: Vec<usize>,
}

impl<'a> Landings<'a> {
    /// None for an entry the Surface doesn't have.
    pub(super) fn of(surface: SurfaceView<'a>, dragged: &EntryKey) -> Option<Self> {
        let (keys, parameter) = kind_keys(surface, dragged)?;
        let from = keys.iter().position(|key| *key == dragged)?;
        let places = |heading: Vec<groups::Group>| -> Vec<usize> {
            let list = |group: groups::Group| {
                if parameter {
                    group.parameters
                } else {
                    group.events
                }
            };
            heading.into_iter().flat_map(list).collect()
        };
        let under = match groups::derive(surface).map(groups::joined) {
            Some(headings) => (headings.into_iter().map(places)).find(|at| at.contains(&from))?,
            None => (0..keys.len()).collect(),
        };
        Some(Self { keys, from, under })
    }

    /// The place of `beside`, where the entry may land beside it.
    fn place(&self, beside: &EntryKey) -> Option<usize> {
        let at = self.keys.iter().position(|key| *key == beside)?;
        (at != self.from && self.under.contains(&at)).then_some(at)
    }

    pub(super) fn accepts(&self, beside: &EntryKey) -> bool {
        self.place(beside).is_some()
    }

    /// The index in its kind's list that the entry moves to when it lands at `landing`, or None when
    /// the landing isn't allowed or leaves it where it is.
    pub(super) fn destination(&self, landing: &Landing) -> Option<usize> {
        let beside = self.place(&landing.beside)?;
        let before = if beside > self.from {
            beside - 1
        } else {
            beside
        };
        let to = before + usize::from(landing.after);
        (to != self.from).then_some(to)
    }
}

impl Messages {
    /// The Surface face's: its cells sit a control gap apart.
    pub(super) fn surface() -> Self {
        Self {
            over: |landing| super::view::msg(Action::ReorderOver(landing)),
            drop: super::view::msg(Action::ReorderDrop),
            cancel: super::view::msg(Action::ReorderCancel),
            gap: detail::CONTROL_GAP,
        }
    }
}
