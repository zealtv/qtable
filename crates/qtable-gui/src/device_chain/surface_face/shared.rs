//! What the Surface editor says and does about a definition that several Surfaces share (decided
//! 2026-12-06). Nothing here owns model state: every change goes through the engine's commands
//! (`EditSurface::{MakeUnique, UseDefinition}`, `EditDefinition`), and every number shown is read
//! from the project each time, so no GUI state keys on a `DefinitionId` that undo could hand to
//! another definition.
use super::{Action, surface};
use crate::app::App;
use crate::context_menu::{Entry, MenuTarget, OpenMenu};
use crate::info::Id;
use crate::messages::Message;
use qtable_engine::edit::{ProjectEdit, SurfaceEdit};
use qtable_engine::engine::Command;
use qtable_engine::model::{DefinitionId, DeviceId};

/// The Surface editor's header: the definition the Surface uses and how many Surfaces use it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Header {
    pub definition: DefinitionId,
    /// The definition's name, as the editor's field holds it.
    pub name: String,
    /// Surfaces using the definition, this one included.
    pub users: usize,
}

impl Header {
    /// Whether other Surfaces use the definition: the editor's Definition row shows only then.
    /// A sole user's definition has nothing to say beside the device's own title.
    pub(super) fn is_shared(&self) -> bool {
        self.users > 1
    }

    /// "Definition · 3 Surfaces", over the field of its name.
    pub(super) fn label(&self) -> String {
        format!("Definition · {} Surfaces", self.users)
    }
}

/// The header for Surface `id`; None when `id` isn't a Surface.
pub(super) fn header(app: &App, id: DeviceId) -> Option<Header> {
    let (_, view) = surface(app, id)?;
    let definition = view.instance.definition;
    Some(Header {
        definition,
        name: view.definition.name.clone(),
        users: app.project().users_of(definition).len(),
    })
}

/// The definition Surface `id` uses.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn definition_of(app: &App, id: DeviceId) -> Option<DefinitionId> {
    header(app, id).map(|h| h.definition)
}

/// The Surface context menu's own rows, after Delete: Make Unique and Use Definition…. None for
/// a device that isn't a Surface.
pub(crate) fn menu_entries(app: &App, id: DeviceId) -> Option<[Entry; 2]> {
    let header = header(app, id)?;
    let others = app
        .project()
        .definitions
        .iter()
        .any(|d| d.id != header.definition);
    let row = |label, action, info, on| {
        crate::context_menu::command(
            label,
            "",
            Message::Device(crate::device_chain::Action::Surface(action)),
            info,
            on,
        )
    };
    Some([
        row(
            "Make Unique",
            Action::MakeUnique(id),
            Id::MakeUnique,
            header.is_shared(),
        ),
        row(
            "Use Definition…",
            Action::ChooseDefinition(id),
            Id::UseDefinition,
            others,
        ),
    ])
}

/// The "Use Definition…" list: every definition but the Surface's own, by name and use count.
pub(crate) fn choice_entries(app: &App, id: DeviceId) -> Vec<Entry> {
    let Some(own) = header(app, id).map(|h| h.definition) else {
        return Vec::new();
    };
    let project = app.project();
    // Shared definitions first (they are the ones worth linking to), then by id.
    let mut others: Vec<_> = project
        .definitions
        .iter()
        .filter(|d| d.id != own)
        .map(|d| (d, project.users_of(d.id)))
        .collect();
    others.sort_by_key(|(d, users)| (users.len() < 2, d.id.0));
    let mut entries = vec![Entry::Heading("Use Definition")];
    entries.extend(others.iter().take(CHOICES).map(|(d, users)| {
        let track = users
            .first()
            .and_then(|(track, _)| project.track(*track))
            .map(|t| t.name.as_str());
        Entry::Choice {
            label: choice_label(&d.name, users.len(), track),
            message: Message::Device(crate::device_chain::Action::Surface(Action::UseDefinition(
                id, d.id,
            ))),
            info: Id::UseDefinitionChoice,
        }
    }));
    if others.len() > CHOICES {
        // A menu has no scrolling; say what it leaves out rather than hide it.
        entries.push(Entry::Choice {
            label: format!("{} more not listed", others.len() - CHOICES),
            message: Message::CloseOverlay,
            info: Id::UseDefinition,
        });
    }
    entries
}

/// Rows the Use Definition… list holds before it says how many it leaves out.
const CHOICES: usize = 14;

/// "Name (3 Surfaces)", or "Name (on Track)" for a definition one Surface uses.
fn choice_label(name: &str, users: usize, track: Option<&str>) -> String {
    let name = if name.is_empty() {
        qtable_engine::model::SURFACE_NAME
    } else {
        name
    };
    match (users, track) {
        (0, _) => format!("{name} (unused)"),
        (1, Some(track)) => format!("{name} (on {track})"),
        (1, None) => format!("{name} (1 Surface)"),
        (n, _) => format!("{name} ({n} Surfaces)"),
    }
}

/// Make Unique: this Surface gets a copy of its definition under a fresh id.
pub(super) fn make_unique(app: &mut App, id: DeviceId) {
    app.close_overlay();
    let edit = ProjectEdit::EditSurface {
        device: id,
        edit: SurfaceEdit::MakeUnique,
    };
    if crate::edit_actions::run_edit_report(app, Command::Edit(edit), None).is_some() {
        app.status.show(
            "This Surface now has a definition of its own",
            crate::status::Severity::Notice,
        );
    }
}

/// Use Definition…: swaps the open menu for the list of definitions, where it stood.
pub(super) fn choose_definition(app: &mut App, id: DeviceId) {
    let at = match &app.overlay {
        Some(crate::overlay::Overlay::Context(open)) => open.at,
        _ => iced::Point::ORIGIN,
    };
    app.open_overlay(crate::overlay::Overlay::Context(OpenMenu {
        at,
        target: MenuTarget::UseDefinition(id),
    }));
}

/// Points Surface `id` at `definition`. The engine conforms its clips, envelopes and values by
/// entry key, and reports what it removed.
pub(super) fn use_definition(app: &mut App, id: DeviceId, definition: DefinitionId) {
    app.close_overlay();
    let edit = ProjectEdit::EditSurface {
        device: id,
        edit: SurfaceEdit::UseDefinition(definition),
    };
    if crate::edit_actions::run_edit_report(app, Command::Edit(edit), None).is_some() {
        // The entry the editor had open may not exist on the new definition.
        super::reconcile(app);
        if app.status.message().is_none() {
            app.status.show(
                "This Surface now uses another definition",
                crate::status::Severity::Notice,
            );
        }
    }
}
