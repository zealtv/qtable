//! Undo and redo: put a snapshot back and tell the scheduler as an ordinary edit would.
//!
//! The scheduler learns of a restore through the commands it already has:
//!
//! 1. `SetTempo` and `SetTimeSignature`, because a project update does not change the clock.
//! 2. A full project update holding the restored set, with the *current* stored value kept for
//!    every argument that exists on both sides with an unchanged definition. It is checked here,
//!    against the set it replaces, and its send controls are built here, as an edit's are, so the
//!    scheduler only merges what changed. `automation::sync`
//!    keeps an old override value across a full update, so a stored value that changed must not
//!    travel this way (`override_tests` pins that reading).
//! 3. The value-only `UpdateParameters` for those arguments, which reaches receivers as a manual
//!    change and overrides any envelope that drives it, as a hand edit does.
use super::*;
use crate::history::Step;
use crate::model::{FieldInfo, FieldRef, RemoteMapping, describe_control};

#[derive(Clone, Copy)]
pub(super) enum Direction {
    Undo,
    Redo,
}

impl Engine {
    pub(super) fn step_history(&mut self, direction: Direction) -> Result<EditReport, EngineError> {
        let step = match direction {
            Direction::Undo => self.history.peek_undo(),
            Direction::Redo => self.history.peek_redo(),
        };
        let Some(step) = step else {
            return Ok(EditReport::default());
        };
        let label = step.label;
        let mut restored = (*step.before).clone();
        restored.definitions.skip_issued(&self.project.definitions);
        restored.skip_issued_devices(&self.project);
        let mut restored_id = step.before_id;
        let brought_back = step.dropped.clone();
        let speeds: Vec<_> = step.speeds.iter().map(ClipSpeed::undone).collect();
        // An undo or a redo ends the open run: a step it uncovers takes no more commands.
        self.history.close_open_run();
        let (mut carried, dropped) =
            carry_outside_history(&self.project, &mut restored, brought_back);
        carried |= carry_transport(&self.project, &mut restored, label);
        if carried {
            // The file would differ from the snapshot's, so this is a state of its own.
            restored_id = self.fresh_content_id();
        }
        // Taking back or bringing back an import or a preset's load is as silent as the step
        // itself (`edit::silent`).
        self.send_restore(&restored, crate::edit::silent(label), speeds.clone())?;
        // A step that leaves message lanes reading a Surface value their track no longer has
        // says so, as the edit that first left them so did.
        let stranded_messages = crate::edit::stranded_messages(&self.project, &restored);
        let step = match direction {
            Direction::Undo => self.history.pop_undo(),
            Direction::Redo => self.history.pop_redo(),
        }
        .expect("the step peeked above");
        debug_assert_eq!(step.label, label);
        let taken_back = Step {
            label,
            before: Arc::new(std::mem::replace(&mut self.project, restored)),
            before_id: self.content_id,
            gesture: None,
            dropped,
            speeds,
        };
        match direction {
            Direction::Undo => self.history.push_redo(taken_back),
            Direction::Redo => self.history.push_undo(taken_back),
        }
        self.content_id = restored_id;
        self.bump_revision();
        self.meter_moved.edited(&self.project, Instant::now());
        Ok(EditReport {
            history_step: Some(label),
            stranded_messages,
            ..EditReport::default()
        })
    }

    fn send_restore(
        &mut self,
        restored: &Project,
        quiet: bool,
        speeds: Vec<ClipSpeed>,
    ) -> Result<(), EngineError> {
        let current = &self.project;
        let tempo_changed = restored.tempo != current.tempo;
        if tempo_changed {
            self.send(scheduler::SchedulerCommand::SetTempo(restored.tempo))?;
        }
        let signature_changed = restored.time_signature != current.time_signature;
        if signature_changed {
            self.send(scheduler::SchedulerCommand::SetTimeSignature(
                restored.time_signature,
            ))?;
        }
        let (mut kept, moved) = keep_current_values(current, restored);
        // The transport commands keep the scheduler's project copy in step, so a restore
        // differing only in tempo or signature needs no full update.
        let tempo = std::mem::replace(&mut kept.tempo, current.tempo);
        let signature = std::mem::replace(&mut kept.time_signature, current.time_signature);
        let differs = kept != *current;
        kept.tempo = tempo;
        kept.time_signature = signature;
        if differs {
            self.forget_reissued(&kept);
            // The current set passed the stored checks, so only what the restore changed is
            // walked again.
            kept.validate_stored_since(current)
                .map_err(EngineError::Project)?;
            let update = ValidatedProject::from_edit(kept).with_speeds(speeds);
            let command = self.scheduler.prepare(update, quiet);
            self.send(command)?;
        }
        if !moved.is_empty() {
            self.send(scheduler::SchedulerCommand::UpdateParameters(
                ValueEdit::new(restored.clone(), moved),
            ))?;
        }
        Ok(())
    }

    fn send(&self, command: scheduler::SchedulerCommand) -> Result<(), EngineError> {
        self.scheduler.send(command).map_err(EngineError::Scheduler)
    }
}

/// Give `restored` the current tempo and signature unless the step set that field by hand: a
/// scene launch changes them outside the history (as in Live, decided 2026-12-10), so an undo
/// of an unrelated edit leaves the transport alone. Returns whether that changed anything.
fn carry_transport(current: &Project, restored: &mut Project, label: &str) -> bool {
    let before = (restored.tempo, restored.time_signature);
    if label != SET_TEMPO {
        restored.tempo = current.tempo;
    }
    if label != SET_TIME_SIGNATURE {
        restored.time_signature = current.time_signature;
    }
    before != (restored.tempo, restored.time_signature)
}

/// Give `restored` what the history doesn't hold: the fold of every group, the column width of
/// every track and the expanded flag of every device that also exists in `current`, the set's
/// lane-name column width, and the mappings (2026-11-12: mapping isn't part of the undo steps).
/// Returns whether that changed anything, and the mappings the restore dropped with their
/// control, for the step that takes this one back.
fn carry_outside_history(
    current: &Project,
    restored: &mut Project,
    brought_back: Vec<RemoteMapping>,
) -> (bool, Vec<RemoteMapping>) {
    let (mut changed, dropped) = carry_mappings(current, restored, brought_back);
    if restored.lane_label_width != current.lane_label_width {
        restored.lane_label_width = current.lane_label_width;
        changed = true;
    }
    let strips = restored
        .tracks
        .iter_mut()
        .chain(restored.outputs.iter_mut())
        .chain(std::iter::once(&mut restored.main));
    for strip in strips {
        if strip.is_group()
            && let Some(now) = current.track(strip.id).filter(|t| t.is_group())
            && strip.fold_state != now.fold_state
        {
            strip.fold_state = now.fold_state;
            changed = true;
        }
        if let Some(width) = current
            .track(strip.id)
            .and_then(|now| (strip.width != now.width).then_some(now.width))
        {
            strip.width = width;
            changed = true;
        }
        // Read before requesting mutable access: a shared track must detach only when
        // one of its view flags actually changed.
        for index in 0..strip.devices.len() {
            let device = &strip.devices[index];
            let expanded = current
                .device(device.id)
                .and_then(|(_, now)| (device.expanded != now.expanded).then_some(now.expanded));
            if let Some(expanded) = expanded {
                strip.devices[index].expanded = expanded;
                changed = true;
            }
        }
    }
    (changed, dropped)
}

/// The restored set takes the current mappings, less those whose control the restore removes
/// (as when an edit deletes the control; they are returned for the step that undoes this
/// one), plus `brought_back`: the mappings that went with their control when the step's change
/// was made, now that the control is back. A row on a path variable whose values the step changed
/// takes the Min and Max it had, or moves with the values if they were set since
/// (`edit::restore_ranges`).
///
/// Only a cheap guard decides a clash (2026-11-12): a row is skipped when the control
/// already holds a binding of its source kind (the rule `MappingEdit::Add` and
/// `validate_mappings` enforce) or a current mapping holds its id. The same source on other
/// controls fans out, so it isn't one.
fn carry_mappings(
    current: &Project,
    restored: &mut Project,
    brought_back: Vec<RemoteMapping>,
) -> (bool, Vec<RemoteMapping>) {
    let snapshot = std::mem::replace(&mut restored.mappings, current.mappings.clone());
    let dropped = crate::edit::deleted_mappings(current, restored);
    crate::edit::remove_deleted_controls(current, restored, &mut EditReport::default());
    crate::edit::restore_ranges(current, restored, &snapshot);
    let mut returned = false;
    for row in brought_back {
        let held = restored.mappings.iter().any(|m| {
            m.id == row.id || (m.control == row.control && m.source.kind() == row.source.kind())
        });
        if held || describe_control(restored, &row.control).is_none() {
            continue;
        }
        restored.mappings.push(row);
        returned = true;
    }
    if returned {
        // `Add` appends with the next id, so the list stays in id order.
        restored.mappings.sort_by_key(|m| m.id.0);
    }
    (restored.mappings != snapshot, dropped)
}

/// `restored` with the current stored value kept for every argument whose definition is the
/// same on both sides, and every argument whose restored value still has to be sent by the
/// value path: those it replaced, and those whose definition changed.
fn keep_current_values(current: &Project, restored: &Project) -> (Project, Vec<FieldRef>) {
    let mut kept = restored.clone();
    let mut moved = Vec::new();
    // A strip the current set holds as the very same `Arc`, whose Surfaces' definitions are the
    // very same on both sides, has every value the same on both: skip it without reading one
    // by key. The definitions count because an argument with no held value reads its default.
    let strips = restored
        .tracks
        .iter()
        .chain(&restored.outputs)
        .chain(std::iter::once(&restored.main))
        .filter(|strip| !unchanged_strip(current, restored, strip));
    for field in strips.flat_map(|strip| strip.fields(&restored.definitions)) {
        let (Some(now), Some(then)) = (current.field(&field), restored.field(&field)) else {
            continue;
        };
        if now.value == then.value {
            continue;
        }
        if !same_definition(&now, &then) || opens(current, restored, &field) {
            // `kept` already holds the restored value. The full update alone would let `sync`
            // carry the old override (clamped into the restored definition) across it, so the
            // value still goes down the value path.
            moved.push(field);
            continue;
        }
        let set = kept
            .set_parameter_values(&field.parameter, vec![(field.field.clone(), now.value)])
            .is_ok();
        if set && kept.field(&field).is_some_and(|f| f.value == now.value) {
            moved.push(field);
        } else if set {
            // The value snapped to something else; give the restored one back.
            let _ = kept.set_parameter_values(&field.parameter, vec![(field.field, then.value)]);
        }
    }
    (kept, moved)
}

/// Whether `strip` and every definition its Surfaces use are the very `Arc`s `current` holds.
fn unchanged_strip(current: &Project, restored: &Project, strip: &crate::model::Track) -> bool {
    current.track(strip.id).is_some_and(|now| now.ptr_eq(strip))
        && strip
            .devices
            .iter()
            .filter_map(crate::model::Device::definition_id)
            .all(|id| {
                matches!(
                    (current.definitions.get(id), restored.definitions.get(id)),
                    (Some(now), Some(then)) if now.ptr_eq(then)
                )
            })
}

/// Whether the row of a Remap that `field` is a number of is open on one side alone. A value can only set a row,
/// so such a row goes as an argument whose definition changed does.
fn opens(current: &Project, restored: &Project, field: &FieldRef) -> bool {
    let open = |project: &Project| project.is_open_row(&field.parameter);
    open(current) != open(restored)
}

/// Everything about an argument except its stored value.
fn same_definition(a: &FieldInfo<'_>, b: &FieldInfo<'_>) -> bool {
    a.spec == b.spec
        && a.value_type == b.value_type
        && a.control == b.control
        && a.options == b.options
        && a.threshold == b.threshold
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ControlRef, MappingId, MidiMessage, MidiSource, Source, Track, TrackId};

    fn level() -> ControlRef {
        ControlRef::Argument(FieldRef::probe_level(TrackId(1)))
    }

    fn row(id: u64, number: u8) -> RemoteMapping {
        let source = Source::Midi(MidiSource {
            channel: 1,
            message: MidiMessage::Cc(number),
        });
        RemoteMapping::new(MappingId(id), source, level(), 0.0, 1.0)
    }

    fn scene() -> crate::model::Scene {
        crate::model::Scene {
            id: crate::model::SceneId(1),
            name: "Scene".into(),
            follow_actions: Default::default(),
            tempo: None,
            time_signature: None,
        }
    }

    fn set() -> Project {
        Project {
            tracks: vec![Track::new(TrackId(1), "T1", 1).with_probe()],
            scenes: vec![scene()],
            ..Project::default()
        }
    }

    #[test]
    fn restoring_view_state_keeps_unchanged_tracks_shared() {
        let current = set();
        let mut restored = current.clone();
        assert_eq!(
            current.tracks[0].slots.as_ptr(),
            restored.tracks[0].slots.as_ptr()
        );
        let (changed, _) = carry_outside_history(&current, &mut restored, Vec::new());
        assert!(!changed);
        assert_eq!(
            current.tracks[0].slots.as_ptr(),
            restored.tracks[0].slots.as_ptr()
        );
    }

    /// The guard: one binding per control and source kind, as `MappingEdit::Add` and
    /// `validate_mappings` have it. The current mapping wins and the old row stays gone.
    #[test]
    fn a_brought_back_row_yields_to_the_current_binding_of_its_control_and_source_kind() {
        let mut current = set();
        current.mappings.push(row(2, 5));
        let mut restored = set();
        let (_, dropped) = carry_mappings(&current, &mut restored, vec![row(1, 9)]);
        assert_eq!(restored.mappings, vec![row(2, 5)]);
        assert!(dropped.is_empty());
        restored.validate().unwrap();
    }

    #[test]
    fn a_row_whose_control_stays_absent_stays_gone() {
        let current = set();
        let mut restored = set();
        restored.tracks.clear();
        restored.tracks.push(Track::new(TrackId(7), "T7", 1));
        carry_mappings(&current, &mut restored, vec![row(1, 9)]);
        assert!(restored.mappings.is_empty());
    }

    /// `count` tracks, each with a Surface of its own holding one parameter.
    fn surfaces(count: u64) -> Project {
        use crate::edit::{DefinitionEdit, ProjectEdit, apply};
        let mut p = Project {
            tracks: (1..=count)
                .map(|id| Track::new(TrackId(id), format!("T{id}"), 1))
                .collect(),
            scenes: vec![scene()],
            ..Project::default()
        };
        for id in 1..=count {
            let add = ProjectEdit::AddDevice {
                track: TrackId(id),
                kind: crate::model::NewDevice::Surface,
                at: None,
            };
            apply(&mut p, add).unwrap();
            let device = p.track(TrackId(id)).unwrap().devices[0].id;
            let add = DefinitionEdit::AddParameter {
                path: crate::model::OscAddress::Relative("/gain".into()),
                name: "Gain".into(),
            };
            let add = ProjectEdit::edit_definition_of(&p, device, add).unwrap();
            apply(&mut p, add).unwrap();
        }
        p
    }

    /// A strip that is the very `Arc` on both sides, with its definitions, holds the same values
    /// there: undo reads values by key only on the strips the step changed. Reading every one
    /// cost 123 ms per undo on 32 tracks of 1,000 parameters (measured 2026-12-08).
    #[test]
    fn a_restore_reads_values_only_on_the_strips_it_changes() {
        use crate::model::lookup_counts;
        let current = surfaces(4);
        let mut restored = current.clone();
        restored.tracks[1].name = "Renamed".into();
        lookup_counts::reset();
        let (kept, moved) = keep_current_values(&current, &restored);
        assert!(moved.is_empty());
        assert_eq!(kept, restored);
        // Track 2's one argument, found on each side.
        assert_eq!(lookup_counts::searches(), 2, "keyed searches");
    }

    /// An argument with no held value reads its definition's default, so a strip whose
    /// definition moved is read though the strip itself did not.
    #[test]
    fn a_restore_reads_the_strips_whose_definition_changed() {
        use crate::model::lookup_counts;
        let current = surfaces(2);
        let mut restored = current.clone();
        let id = restored.tracks[0].devices[0].definition_id().unwrap();
        restored.definitions.get_mut(id).unwrap().name = "Renamed".into();
        assert!(restored.tracks[0].ptr_eq(&current.tracks[0]));
        lookup_counts::reset();
        keep_current_values(&current, &restored);
        assert_eq!(lookup_counts::searches(), 2, "keyed searches");
    }
}
