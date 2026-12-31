//! What the command layer hands the scheduler: a command's receipt and context, the engine's
//! submission record, and the opaque value-edit payload.
//!
//! These types sit below both `engine` and `scheduler`, so that the scheduler names nothing from
//! the engine (dependencies point inwards: the command layer drives the scheduler, never the reverse). `engine` re-exports the public
//! ones, so clients keep writing `engine::Receipt`, `engine::CommandContext`, `engine::Gesture`
//! and `engine::ValueEdit`. `tests/module_boundaries.rs` guards the direction.
use std::time::Instant;

use crate::model::{ClipId, FieldRef, Project, TrackId};

/// Local application receipt, never a sender wall clock or a hardware timestamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub received_at: Instant,
    pub sequence: Option<u64>,
}

/// Names one thing the user is doing: a drag, a held key, a controller's sweep. Commands that
/// carry the same token as the step on top of the history join that step instead of making
/// another. Minted by `Engine::gesture`,
/// so two clients can't collide; a token the top step doesn't carry starts a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Gesture(u64);

impl Gesture {
    /// Only `Engine::gesture` mints tokens, so two clients can't collide.
    pub(crate) fn new(token: u64) -> Self {
        Self(token)
    }
}

/// Receipt bound to this engine's current project generation. Runtime only.
#[derive(Clone, Copy, Debug)]
pub struct CommandContext {
    pub receipt: Receipt,
    pub(crate) generation: Instant,
    /// The gesture this command belongs to, if its client marks one.
    pub gesture: Option<Gesture>,
}

impl CommandContext {
    /// The same context, marked as part of `gesture`.
    pub fn with_gesture(mut self, gesture: Option<Gesture>) -> Self {
        self.gesture = gesture;
        self
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Submission {
    pub context: CommandContext,
    pub submitted_at: Instant,
    // Read only by the launch-admission report, which the `dev-hooks` feature enables.
    #[cfg_attr(not(feature = "dev-hooks"), allow(dead_code))]
    pub identity: u64,
    pub valid_generation: bool,
}

/// An engine-validated snapshot containing only the named stored-value changes.
///
/// The payload is opaque to scheduler clients; edits must enter through `Engine::execute`.
/// ```compile_fail
/// use qtable_engine::{engine::ValueEdit, model::Project};
/// let edit = ValueEdit { project: Project::default(), fields: vec![] };
/// ```
#[derive(Clone, Debug)]
pub struct ValueEdit {
    project: Project,
    fields: Vec<FieldRef>,
}

impl ValueEdit {
    pub(crate) fn new(project: Project, fields: Vec<FieldRef>) -> Self {
        Self { project, fields }
    }

    pub(crate) fn into_parts(self) -> (Project, Vec<FieldRef>) {
        (self.project, self.fields)
    }

    #[cfg(test)]
    pub(crate) fn for_test(project: Project, fields: Vec<FieldRef>) -> Self {
        Self { project, fields }
    }
}

/// A structural snapshot whose stored invariants were checked by the command layer.
///
/// Scheduler clients can still submit raw `UpdateProject` snapshots; those are validated
/// on the scheduler. Only the engine can mark an already checked edit for the fast path.
/// ```compile_fail
/// use qtable_engine::{engine::ValidatedProject, model::Project};
/// let edit = ValidatedProject::from_edit(Project::default());
/// ```
/// ```compile_fail
/// use qtable_engine::{engine::ValidatedProject, model::Project};
/// let edit = ValidatedProject { project: Project::default() };
/// ```
#[derive(Clone, Debug)]
pub struct ValidatedProject {
    project: Project,
    speeds: Vec<ClipSpeed>,
}

/// A clip whose speed an update changes, so that a voice playing it keeps its place. The two sets
/// alone can't say so: a clip with one hit, at its start, looks the same made twice as long by its Length.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ClipSpeed {
    pub track: TrackId,
    pub clip: ClipId,
    /// How many times the clip's times doubled; negative where they halved.
    pub doublings: i32,
}

impl ClipSpeed {
    /// The change that takes this one back.
    pub(crate) fn undone(&self) -> Self {
        Self {
            doublings: -self.doublings,
            ..self.clone()
        }
    }
}

impl ValidatedProject {
    /// Call only after the complete candidate was checked: by `edit::apply`, or for an undo or redo
    /// by `validate_stored_since` against the set it replaces.
    pub(crate) fn from_edit(project: Project) -> Self {
        Self {
            project,
            speeds: Vec::new(),
        }
    }

    /// This update changes the speed of these clips.
    pub(crate) fn with_speeds(self, speeds: Vec<ClipSpeed>) -> Self {
        Self { speeds, ..self }
    }

    pub(crate) fn validate(project: Project) -> Result<Self, crate::model::ModelError> {
        project.validate_stored()?;
        Ok(Self::from_edit(project))
    }

    pub(crate) fn project(&self) -> &Project {
        &self.project
    }

    pub(crate) fn into_parts(self) -> (Project, Vec<ClipSpeed>) {
        (self.project, self.speeds)
    }
}
