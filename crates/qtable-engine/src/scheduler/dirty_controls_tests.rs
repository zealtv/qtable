//! A structural edit rebuilds only what it changed (the scheduler rebuild, designed 2026-12-06): the
//! controls of tracks it didn't touch, and their send slots, stay as they were, prepared samples and
//! all, and send nothing again.
use super::commands::{Io, apply};
use super::*;
use crate::ingress::ValidatedProject;
use crate::model::{
    DeviceId, EntryKey, FieldDef, FieldKey, FieldType, OscAddress, ParameterDef, Path, Route,
    SendMode, Track,
};

/// A named change to a project, for the tables of cases below.
type NamedEdit = (&'static str, Box<dyn Fn(&mut Project)>);
type NamedFnEdit = (&'static str, fn(&mut Project));

/// Parameters on each track's Surface.
const PARAMETERS: usize = 6;
const OUTPUT: TrackId = TrackId(100);

/// Three tracks, each with a Surface of its own under a path of its own, routed to one receiver.
fn project() -> Project {
    let mut p = Project {
        outputs: vec![Track::new_output(OUTPUT, "out", "127.0.0.1", 9).with_path("/out")],
        ..Project::default()
    };
    for id in 1..=3 {
        let mut track = Track::new(TrackId(id), format!("t{id}"), 0);
        track.path = Path::new(format!("/t{id}")).unwrap();
        track.route = Route::single(OUTPUT);
        let (instance, definition) = track
            .first_surface_mut_or_insert(&mut p.definitions, || DeviceId(id))
            .into_split();
        instance.path = Path::new("/device").unwrap();
        for n in 0..PARAMETERS {
            definition.parameters.push(ParameterDef {
                key: EntryKey(format!("p{n}")),
                name: String::new(),
                path: OscAddress::Relative(format!("/p{n}")),
                fields: vec![FieldDef::new(
                    FieldKey("value".into()),
                    FieldType::Float,
                    true,
                )],
                send_mode: SendMode::Continuous,
                description: String::new(),
                source: None,
            });
        }
        instance.values.conform(definition);
        p.tracks.push(track);
    }
    p.seed_values();
    p.validate().unwrap();
    p
}

struct Rig {
    planner: Planner,
    clock: InternalClock,
    stages: output_stage::OutputStages,
    sender: OscSender,
    tx: EventSink,
    resolver: Resolver,
    reaper: reaper::Reaper,
    oneshots: oneshots::Queue,
    streams: streams::Streams,
    anchor: Instant,
    /// The engine side's controls, as `SchedulerHandle` keeps them.
    engine: parameter_controls::Controls,
    _events: Receiver<SchedulerEvent>,
}

impl Rig {
    fn new(project: Project) -> Self {
        let anchor = Instant::now();
        let planner = Planner::new(project, Duration::ZERO).unwrap();
        let engine = parameter_controls::controls(&planner.project);
        let stages = output_stage::OutputStages::new(&planner.project, engine.clone(), anchor);
        let (queue, events) = mpsc::sync_channel(64);
        let (commands, _) = CommandSender::channel();
        Self {
            planner,
            clock: InternalClock::default(),
            stages,
            sender: OscSender::new().unwrap(),
            tx: EventSink::new(queue),
            resolver: Resolver::spawn(commands).unwrap(),
            reaper: reaper::Reaper::spawn().unwrap(),
            oneshots: oneshots::Queue::default(),
            streams: streams::Streams::new(streams::channel().1),
            anchor,
            engine,
            _events: events,
        }
    }

    /// Apply an engine edit, as `Engine::execute` submits one, 10 ms after the anchor: its controls
    /// are built on the engine's side, then the scheduler applies it. Returns the controls built
    /// while the scheduler applied it.
    fn edit(&mut self, edit: impl FnOnce(&mut Project)) -> usize {
        let mut project = (*self.planner.project).clone();
        edit(&mut project);
        project.validate().unwrap();
        let command = SchedulerCommand::UpdateValidatedProject(
            self.engine.prepare(ValidatedProject::from_edit(project)),
        );
        self.apply(command)
    }

    /// Apply a raw project, as a client or an undo restore sends one: the scheduler checks it and
    /// builds its controls. Returns the controls built while the scheduler applied it.
    fn raw(&mut self, edit: impl FnOnce(&mut Project)) -> usize {
        let mut project = (*self.planner.project).clone();
        edit(&mut project);
        self.apply(SchedulerCommand::UpdateProject(project))
    }

    fn apply(&mut self, command: SchedulerCommand) -> usize {
        let before = parameter_controls::built::controls();
        let io = Io {
            sender: &mut self.sender,
            tx: &mut self.tx,
            resolver: &self.resolver,
            reaper: &self.reaper,
            oneshots: &mut self.oneshots,
            streams: &mut self.streams,
            activity: &Default::default(),
        };
        assert!(apply(
            command,
            self.anchor + Duration::from_millis(10),
            &mut self.planner,
            &mut self.clock,
            &mut self.stages,
            io,
        ));
        parameter_controls::built::controls() - before
    }
}

/// The tracks whose parameters have a value waiting to be sent.
fn owed_tracks(stages: &output_stage::OutputStages) -> Vec<TrackId> {
    let mut tracks: Vec<_> = stages.owed().into_iter().map(|t| t.track).collect();
    tracks.dedup();
    tracks
}

#[test]
fn a_rename_rebuilds_no_controls_on_other_tracks() {
    let mut rig = Rig::new(project());
    parameter_controls::built::reset();
    rig.edit(|p| p.tracks[0].name = "renamed".into());
    assert_eq!(
        parameter_controls::built::controls(),
        PARAMETERS,
        "the renamed track's controls, and no others"
    );
}

#[test]
fn a_rename_leaves_other_tracks_slots_as_they_were() {
    let mut rig = Rig::new(project());
    output_stage::merged::reset();
    rig.edit(|p| p.tracks[0].name = "renamed".into());
    assert_eq!(
        output_stage::merged::slots(),
        PARAMETERS,
        "only the renamed track's slots are merged again"
    );
    assert!(
        rig.stages.owed().is_empty(),
        "a rename changes no address or value, so nothing is sent again"
    );
}

#[test]
fn a_target_path_edit_resends_only_its_own_tracks_values() {
    let mut rig = Rig::new(project());
    assert!(rig.stages.owed().is_empty(), "a set opens silently");
    parameter_controls::built::reset();
    output_stage::merged::reset();
    rig.edit(|p| {
        p.tracks[1].devices[0].surface_mut().unwrap().path = Path::new("/moved").unwrap();
    });
    assert_eq!(parameter_controls::built::controls(), PARAMETERS);
    assert_eq!(output_stage::merged::slots(), PARAMETERS);
    assert_eq!(
        owed_tracks(&rig.stages),
        vec![TrackId(2)],
        "track 2's slots are re-addressed and send again; the others owe nothing"
    );
    let addresses = rig.stages.addresses(OUTPUT);
    assert_eq!(addresses.len(), 3 * PARAMETERS);
    assert!(addresses.contains(&"/out/t2/moved/p0".to_string()));
    assert!(addresses.contains(&"/out/t1/device/p0".to_string()));
}

/// After each edit, merging only the changed strips leaves the slots a full merge of the edited
/// set would make: the same parameters, addresses and settings, in the same order, indexed.
#[test]
fn merging_only_changed_strips_leaves_the_slots_a_full_merge_would() {
    let base = parameter_controls::lookups::project(12);
    let edits: Vec<NamedEdit> = vec![
        (
            "a track renamed",
            Box::new(|p| p.track_mut(TrackId(3)).unwrap().name = "r".into()),
        ),
        (
            "a Target Path edited",
            Box::new(|p| {
                p.track_mut(TrackId(1)).unwrap().devices[0]
                    .surface_mut()
                    .unwrap()
                    .path = Path::new("/x").unwrap()
            }),
        ),
        (
            "a group's path",
            Box::new(|p| p.track_mut(TrackId(101)).unwrap().path = Path::new("/h").unwrap()),
        ),
        (
            "a receiver's latency",
            Box::new(|p| p.track_mut(TrackId(1000)).unwrap().delay_ms = 3.0),
        ),
        (
            "a track soloed",
            Box::new(|p| p.track_mut(TrackId(3)).unwrap().mixer.solo = true),
        ),
        (
            "a track unrouted",
            Box::new(|p| p.track_mut(TrackId(1)).unwrap().route = Route::empty()),
        ),
        ("two tracks swap places", Box::new(|p| p.tracks.swap(3, 4))),
        (
            "a track removed",
            Box::new(|p| {
                p.tracks.retain(|t| t.id != TrackId(3));
                p.remove_unused_definitions();
            }),
        ),
        (
            "an entry added to a Target",
            Box::new(|p| {
                let definition = p.definition_of_mut(DeviceId(1)).unwrap();
                let mut entry = definition.parameters[1].clone();
                entry.key = EntryKey("added".into());
                definition.parameters.insert(0, entry);
                p.seed_values();
            }),
        ),
        (
            "a Target's entries reordered",
            Box::new(|p| {
                p.definition_of_mut(DeviceId(3))
                    .unwrap()
                    .parameters
                    .swap(0, 2)
            }),
        ),
        (
            "the last track removed, its slots the last in each stage",
            Box::new(|p| {
                assert_eq!(p.tracks.last().unwrap().id, TrackId(4));
                p.tracks.pop();
                p.remove_unused_definitions();
            }),
        ),
        (
            "a receiver's Activator off",
            Box::new(|p| p.track_mut(TrackId(1001)).unwrap().mixer.active = false),
        ),
    ];
    for (name, edit) in edits {
        let mut edited = base.clone();
        edit(&mut edited);
        edited.validate().unwrap_or_else(|e| panic!("{name}: {e}"));
        let now = Instant::now();
        let mut stages =
            output_stage::OutputStages::new(&base, parameter_controls::controls(&base), now);
        stages.update_project(&edited, now);
        let full =
            output_stage::OutputStages::new(&edited, parameter_controls::controls(&edited), now);
        assert_eq!(stages.layout(), full.layout(), "{name}");
        assert!(
            !full.layout().iter().all(|(_, slots)| slots.is_empty()),
            "{name}: something sends"
        );
    }
}

/// The fixture with every track's Surface using track 1's definition.
fn shared() -> Project {
    let mut p = project();
    let used = p.tracks[0].devices[0].definition_id().unwrap();
    for track in &mut p.tracks[1..] {
        track.devices[0].surface_mut().unwrap().definition = used;
    }
    p.remove_unused_definitions();
    p.validate().unwrap();
    p
}

/// A definition edit (here an entry's path) writes the registry, not the tracks, so a cache keyed on
/// track handles alone would keep every user's stale controls. Every track using the definition
/// still rebuilds its controls: the cache keys on each device's definition handle too (found
/// 2026-12-08).
#[test]
fn a_definition_edit_rebuilds_controls_on_every_user_track() {
    let mut rig = Rig::new(shared());
    let before = rig.planner.project.clone();
    parameter_controls::built::reset();
    let definition = before.tracks[0].devices[0].definition_id().unwrap();
    rig.edit(|p| {
        crate::edit::apply(
            p,
            crate::edit::ProjectEdit::EditDefinition {
                definition,
                edit: crate::edit::DefinitionEdit::SetEntryPath {
                    key: EntryKey("p0".into()),
                    path: OscAddress::Relative("/moved".into()),
                },
            },
        )
        .unwrap();
    });
    for (old, new) in before.tracks.iter().zip(&rig.planner.project.tracks) {
        assert!(old.ptr_eq(new), "the edit wrote no track");
    }
    assert_eq!(
        parameter_controls::built::controls(),
        3 * PARAMETERS,
        "every user track's controls"
    );
    let addresses = rig.stages.addresses(OUTPUT);
    for track in 1..=3 {
        assert!(addresses.contains(&format!("/out/t{track}/device/moved")));
        assert!(!addresses.contains(&format!("/out/t{track}/device/p0")));
    }
    assert_eq!(
        owed_tracks(&rig.stages),
        vec![TrackId(1), TrackId(2), TrackId(3)],
        "each user's re-addressed slot sends again"
    );
}

/// A definition's send templates depend on it alone: its users share one preparation, and an edit
/// that leaves the definition alone prepares nothing again.
#[test]
fn a_shared_definitions_templates_are_prepared_once() {
    use crate::model::lookup_counts;
    let project = shared();
    lookup_counts::reset();
    let controls = parameter_controls::controls(&project);
    assert_eq!(controls.to_vec().len(), 3 * PARAMETERS);
    assert_eq!(
        lookup_counts::infos(),
        PARAMETERS,
        "one ParameterInfo per entry of the one definition, not one per user"
    );
    let mut renamed = project.clone();
    renamed.tracks[1].name = "renamed".into();
    renamed.tracks[1].devices[0].surface_mut().unwrap().path = Path::new("/two").unwrap();
    lookup_counts::reset();
    let rebuilt = controls.rebuild(&renamed);
    assert_eq!(
        lookup_counts::infos(),
        0,
        "the definition's templates are kept"
    );
    assert_eq!(
        rebuilt.to_vec(),
        parameter_controls::lookups::by_key(&renamed)
    );
}

/// An engine edit arrives with its controls built on the engine's thread: the scheduler builds
/// none, and only merges the changed strip's slots.
#[test]
fn an_engine_edit_builds_no_controls_on_the_scheduler_thread() {
    let mut rig = Rig::new(project());
    parameter_controls::built::reset();
    output_stage::merged::reset();
    let on_scheduler = rig.edit(|p| {
        p.tracks[2].devices[0].surface_mut().unwrap().path = Path::new("/moved").unwrap();
    });
    assert_eq!(
        on_scheduler, 0,
        "no controls built while the scheduler applied it"
    );
    assert_eq!(
        parameter_controls::built::controls(),
        PARAMETERS,
        "built before it"
    );
    assert_eq!(output_stage::merged::slots(), PARAMETERS);
    assert_eq!(owed_tracks(&rig.stages), vec![TrackId(3)]);
}

/// A raw project is checked on the scheduler, so its controls are built there, after the check,
/// and still only for the strips it changed.
#[test]
fn a_raw_project_builds_only_its_changed_strips_controls_on_the_scheduler() {
    let mut rig = Rig::new(project());
    let on_scheduler = rig.raw(|p| p.tracks[1].name = "renamed".into());
    assert_eq!(on_scheduler, PARAMETERS);
    // The engine's side didn't see it: its next edit rebuilds that strip again, and the scheduler
    // merges both strips whose controls aren't the ones its slots hold, without building any.
    output_stage::merged::reset();
    let on_scheduler = rig.edit(|p| p.tracks[0].name = "also".into());
    assert_eq!(on_scheduler, 0);
    assert_eq!(output_stage::merged::slots(), 2 * PARAMETERS);
    assert!(rig.stages.owed().is_empty());
}

/// Track `track`'s first parameter's value field.
fn p0(track: u64) -> crate::model::FieldRef {
    crate::model::ArgumentRef {
        device: crate::model::DeviceRef::Chain(DeviceId(track)),
        parameter: crate::model::ParameterKey("p0".into()),
        field: FieldKey("value".into()),
    }
    .on(TrackId(track))
}

impl Rig {
    /// Set `field` to `value` as a value edit does: the narrow command, no structural update.
    fn set(&mut self, field: &crate::model::FieldRef, value: f64) {
        let mut edited = (*self.planner.project).clone();
        edited
            .set_parameter_values(&field.parameter, vec![(field.field.clone(), value)])
            .unwrap();
        self.apply(SchedulerCommand::UpdateParameters(
            crate::ingress::ValueEdit::for_test(edited, vec![field.clone()]),
        ));
    }
}

/// A value edit writes a strip's slots and leaves the controls they were merged from as they were.
/// An update whose project holds the strip as it was before the value edit (an undo snapshot, a
/// client's copy) builds those same controls again; the stages must still merge the strip, so its
/// slot goes back to the stored value and sends it, rather than keep the edited one.
#[test]
fn an_update_after_a_value_edit_merges_the_edited_strip_again() {
    let mut rig = Rig::new(project());
    let before = (*rig.planner.project).clone();
    let field = p0(1);
    let stored = rig.stages.value_of(&field.parameter);
    assert_eq!(stored.len(), 1);
    rig.set(&field, 0.73);
    assert_ne!(
        rig.stages.value_of(&field.parameter),
        stored,
        "the value edit reached the slot"
    );
    rig.raw(|p| *p = before);
    assert_eq!(
        rig.stages.value_of(&field.parameter),
        stored,
        "the slot holds the stored value again"
    );
    assert!(
        owed_tracks(&rig.stages).contains(&TrackId(1)),
        "and sends it"
    );
}

/// Muting a track drops its slots, so every later run moves and the stage's slot list is rebuilt
/// rather than merged in place. The other tracks' runs move whole, history and all, and send
/// nothing again. Unmuting brings the track's slots back, and only they send.
#[test]
fn muting_a_track_leaves_the_other_tracks_slots_as_they_were() {
    let mut rig = Rig::new(project());
    output_stage::merged::reset();
    rig.edit(|p| p.tracks[0].mixer.active = false);
    assert_eq!(
        rig.stages.addresses(OUTPUT).len(),
        2 * PARAMETERS,
        "the muted track's slots are gone"
    );
    assert_eq!(output_stage::merged::slots(), 0, "no slot merged again");
    assert!(
        rig.stages.owed().is_empty(),
        "the other tracks send nothing again"
    );
    output_stage::merged::reset();
    rig.edit(|p| p.tracks[0].mixer.active = true);
    assert_eq!(
        output_stage::merged::slots(),
        PARAMETERS,
        "only the unmuted track's slots are made"
    );
    assert_eq!(
        owed_tracks(&rig.stages),
        vec![TrackId(1)],
        "only the unmuted track sends"
    );
}

/// A value waiting to be sent on a track an edit doesn't touch is still waiting after the edit, on
/// both of the merge's paths: in place (a rename) and rebuilt (a mute moves every later run).
#[test]
fn a_pending_value_on_an_untouched_track_survives_an_edit_elsewhere() {
    type Edit = fn(&mut Rig);
    let pending: [(&str, Edit); 2] = [
        ("track 2's Target Path moved", |rig| {
            rig.edit(|p| {
                p.tracks[1].devices[0].surface_mut().unwrap().path = Path::new("/moved").unwrap()
            });
        }),
        ("a value set on track 2", |rig| rig.set(&p0(2), 0.73)),
    ];
    let edits: [NamedFnEdit; 2] = [
        ("in place: track 1 renamed", |p| {
            p.tracks[0].name = "renamed".into()
        }),
        ("rebuilt: track 1 muted", |p| {
            p.tracks[0].mixer.active = false
        }),
    ];
    for (waiting, make) in pending {
        for (name, edit) in edits {
            let mut rig = Rig::new(project());
            make(&mut rig);
            let owed = rig.stages.owed();
            assert!(!owed.is_empty(), "{waiting}");
            assert_eq!(owed_tracks(&rig.stages), vec![TrackId(2)], "{waiting}");
            let values: Vec<_> = owed.iter().map(|t| rig.stages.value_of(t)).collect();
            rig.edit(edit);
            assert_eq!(rig.stages.owed(), owed, "{waiting}, {name}: still owed");
            let after: Vec<_> = owed.iter().map(|t| rig.stages.value_of(t)).collect();
            assert_eq!(after, values, "{waiting}, {name}: the same values");
        }
    }
}

/// An edit's ways out past the processors come built with its controls, and the ones they replace go
/// back with the old controls, for the reaper to free: the scheduler does neither.
#[test]
fn an_engine_edit_brings_its_chains_built_and_the_old_ones_leave_with_the_old_controls() {
    let mut with = project();
    let monitor = crate::model::NewDevice::Monitor.build(DeviceId(9000), &mut with.definitions);
    with.main.devices.push(monitor);
    let mut rig = Rig::new(with);
    let mut edited = (*rig.planner.project).clone();
    edited.tracks[1].name = "renamed".into();
    let prepared = rig.engine.prepare(ValidatedProject::from_edit(edited));
    let built = stage::built::chains();
    let old = Arc::downgrade(rig.stages.controls().chains().unwrap());
    rig.apply(SchedulerCommand::UpdateValidatedProject(prepared));
    assert_eq!(
        stage::built::chains(),
        built,
        "none worked out while it applied"
    );
    let new = Arc::as_ptr(rig.stages.controls().chains().unwrap());
    assert_ne!(old.as_ptr(), new, "the edit's own");

    // Nor does it free any, whether or not the reaper has let go of the old controls by then.
    for n in 0..200 {
        let mut edited = (*rig.planner.project).clone();
        edited.tracks[1].name = format!("renamed {n}");
        let prepared = rig.engine.prepare(ValidatedProject::from_edit(edited));
        let freed = stage::built::freed();
        rig.apply(SchedulerCommand::UpdateValidatedProject(prepared));
        assert_eq!(stage::built::freed(), freed, "edit {n}");
    }

    // Nothing the stages keep holds the ones an update replaces: only what it hands back does.
    let project = Arc::clone(&rig.planner.project);
    let old = Arc::downgrade(rig.stages.controls().chains().unwrap());
    rig.engine = parameter_controls::controls(&project);
    let back = rig
        .stages
        .update(&project, rig.engine.clone(), rig.anchor, false);
    assert_eq!(old.strong_count(), 1);
    drop(back);
    assert_eq!(old.strong_count(), 0);
}
