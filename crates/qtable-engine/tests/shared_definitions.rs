//! Shared Target definitions (decided 2026-12-06): several Targets may use one definition, but
//! only by a deliberate action (Use Definition, placing one definition on
//! several tracks). A change to a shared definition is one edit and one undo step that conforms
//! every Target using it, and leaves every track it doesn't change shared with the snapshot.
use qtable_engine::edit::{
    self, DefinitionEdit, NewTarget, PlacedDefinition, ProjectEdit, TargetEdit,
};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;

fn key(text: &str) -> EntryKey {
    EntryKey(text.into())
}

fn field(text: &str) -> FieldKey {
    FieldKey(text.into())
}

fn definition(p: &Project, device: DeviceId) -> DefinitionId {
    p.device(device).unwrap().1.definition_id().unwrap()
}

fn target(p: &mut Project, device: DeviceId, edit: TargetEdit) {
    edit::apply(p, ProjectEdit::EditTarget { device, edit }).unwrap();
}

fn define(p: &mut Project, device: DeviceId, edit: DefinitionEdit) {
    let edit = ProjectEdit::edit_definition_of(p, device, edit).unwrap();
    edit::apply(p, edit).unwrap();
}

fn add_target(p: &mut Project, track: TrackId) -> DeviceId {
    edit::apply(
        p,
        ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Target,
            before: None,
        },
    )
    .unwrap();
    p.track(track).unwrap().devices.last().unwrap().id
}

/// A clip in slot 0 of `track` with one hit of `/cue` holding `argument`.
fn cue_clip(p: &mut Project, track: TrackId, id: u64, argument: OscArgument) {
    let mut clip = Clip::new(ClipId(id), "C", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.events.push(
        p.hit(
            track,
            BeatTime(0),
            OscAddress::Relative("/cue".into()),
            vec![argument],
        )
        .unwrap(),
    );
    p.track_mut(track).unwrap().slots[0].clip = Some(clip);
}

/// Strings and Brass share one definition (Brass took it with Use Definition); Other has a
/// definition of its own with the same entries. Each track has a clip with one hit of `/cue`.
struct Shared {
    p: Project,
    strings: (TrackId, DeviceId),
    brass: (TrackId, DeviceId),
    other: (TrackId, DeviceId),
    shared: DefinitionId,
}

fn shared() -> Shared {
    let mut p = Project::default();
    for (id, name) in [(1, "Strings"), (2, "Brass"), (3, "Other")] {
        p.tracks.push(Track::new(TrackId(id), name, 0));
    }
    edit::apply(
        &mut p,
        ProjectEdit::AddScene {
            at: 0,
            name: "S".into(),
        },
    )
    .unwrap();
    let mut devices = vec![];
    for track in [TrackId(1), TrackId(3)] {
        let device = add_target(&mut p, track);
        define(
            &mut p,
            device,
            DefinitionEdit::AddEvent {
                path: OscAddress::Relative("/cue".into()),
                name: "Cue".into(),
            },
        );
        define(
            &mut p,
            device,
            DefinitionEdit::AddField {
                entry: key("cue"),
                value_type: FieldType::Int,
            },
        );
        define(
            &mut p,
            device,
            DefinitionEdit::AddParameter {
                path: OscAddress::Relative("/gain".into()),
                name: "Gain".into(),
            },
        );
        devices.push(device);
    }
    let shared = definition(&p, devices[0]);
    let brass = add_target(&mut p, TrackId(2));
    target(&mut p, brass, TargetEdit::UseDefinition(shared));
    for (track, clip) in [(1, 1), (2, 2), (3, 3)] {
        cue_clip(&mut p, TrackId(track), clip, OscArgument::Int(5));
    }
    p.validate().unwrap();
    Shared {
        p,
        strings: (TrackId(1), devices[0]),
        brass: (TrackId(2), brass),
        other: (TrackId(3), devices[1]),
        shared,
    }
}

fn hits(p: &Project, track: TrackId) -> Vec<Vec<OscArgument>> {
    p.track(track).unwrap().slots[0]
        .clip
        .as_ref()
        .unwrap()
        .events
        .iter()
        .map(|e| e.arguments.clone())
        .collect()
}

#[test]
fn replacing_a_shared_definition_conforms_hits_on_every_user_track_in_one_step() {
    let s = shared();
    assert_eq!(definition(&s.p, s.brass.1), s.shared);
    let mut engine = Engine::new(s.p.clone()).unwrap();
    let before = engine.project().clone();
    // The new definition: `cue` takes a Float and gains a String argument; `gain` goes.
    let mut with = DefinitionData::clone(before.definitions.get(s.shared).unwrap());
    let cue = with
        .events
        .iter_mut()
        .find(|e| e.key == key("cue"))
        .unwrap();
    let f1 = cue.fields[0].key.clone();
    cue.fields[0] = FieldDef::new(f1, FieldType::Float, false);
    cue.fields
        .push(FieldDef::new(field("f2"), FieldType::String, false));
    let text_default = cue.fields[1].default.clone();
    with.parameters.clear();

    let report = engine
        .execute(Command::Edit(ProjectEdit::ReplaceDefinition {
            definition: s.shared,
            with,
        }))
        .unwrap();
    let p = engine.project();
    // Every user track's hits conform, by argument key, in the one edit...
    for track in [s.strings.0, s.brass.0] {
        assert_eq!(
            hits(p, track),
            [vec![OscArgument::Float(5.0), text_default.clone()]],
            "{track:?}"
        );
        let view = p.target_view(if track == s.strings.0 {
            s.strings.1
        } else {
            s.brass.1
        });
        // ...and their values drop the entry that went.
        assert!(view.unwrap().instance.values.entry(&key("gain")).is_none());
    }
    assert_eq!(report.converted_hits, 2);
    // A track that uses another definition is not touched: it stays shared with the snapshot.
    assert_eq!(hits(p, s.other.0), [vec![OscArgument::Int(5)]]);
    assert!(
        p.track(s.other.0)
            .unwrap()
            .ptr_eq(before.track(s.other.0).unwrap())
    );
    p.validate().unwrap();
    // One undo step takes it all back.
    assert_eq!(engine.undo_label(), Some("Replace Definition"));
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &before);
    assert!(!engine.can_undo());
}

fn shares(p: &Project, before: &Project, track: TrackId) -> bool {
    p.track(track).unwrap().ptr_eq(before.track(track).unwrap())
}

fn values(p: &Project, device: DeviceId) -> TargetValues {
    p.target_view(device).unwrap().instance.values.clone()
}

#[test]
fn a_field_edit_on_a_shared_definition_conforms_every_user_in_one_undo_step() {
    let s = shared();
    let mut engine = Engine::new(s.p.clone()).unwrap();
    let before = engine.project().clone();
    let retype = DefinitionEdit::SetFieldType {
        entry: key("cue"),
        field: field("f1"),
        value_type: FieldType::Float,
    };
    let report = engine
        .execute(Command::Edit(ProjectEdit::EditDefinition {
            definition: s.shared,
            edit: retype,
        }))
        .unwrap();
    let p = engine.project();
    for (track, device) in [s.strings, s.brass] {
        assert_eq!(hits(p, track), [vec![OscArgument::Float(5.0)]]);
        assert_eq!(
            p.target_view(device)
                .unwrap()
                .value(&key("cue"), &field("f1")),
            Some(0.0)
        );
    }
    assert_eq!(report.converted_hits, 2);
    assert_eq!(hits(p, s.other.0), [vec![OscArgument::Int(5)]]);
    assert!(shares(p, &before, s.other.0));
    p.validate().unwrap();
    assert_eq!(engine.undo_label(), Some("Edit Definition"));
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &before);
    assert!(!engine.can_undo());
}

/// The edits a set with two Targets on one definition refused before (each complained about the
/// other user) now conform both.
#[test]
fn removing_adding_and_retyping_on_a_shared_definition_conforms_the_other_user_too() {
    let edits = [
        DefinitionEdit::RemoveEntries {
            keys: vec![key("cue")],
        },
        DefinitionEdit::RemoveEntries {
            keys: vec![key("gain")],
        },
        DefinitionEdit::RemoveField {
            entry: key("cue"),
            field: field("f1"),
        },
        DefinitionEdit::AddField {
            entry: key("cue"),
            value_type: FieldType::String,
        },
        DefinitionEdit::AddField {
            entry: key("gain"),
            value_type: FieldType::Int,
        },
        DefinitionEdit::SetFieldType {
            entry: key("gain"),
            field: field("f1"),
            value_type: FieldType::Int,
        },
    ];
    for edit in edits {
        let s = shared();
        let mut p = s.p.clone();
        let report = edit::apply(
            &mut p,
            ProjectEdit::EditDefinition {
                definition: s.shared,
                edit: edit.clone(),
            },
        )
        .unwrap_or_else(|e| panic!("{edit:?}: {e:?}"));
        p.validate().unwrap();
        assert!(shares(&p, &s.p, s.other.0), "{edit:?}");
        let definition = p.definitions.get(s.shared).unwrap();
        for (track, device) in [s.strings, s.brass] {
            let held = values(&p, device);
            match &edit {
                DefinitionEdit::RemoveEntries { keys } => {
                    assert!(held.entry(&keys[0]).is_none(), "{edit:?}");
                    if keys[0] == key("cue") {
                        assert_eq!(hits(&p, track), Vec::<Vec<OscArgument>>::new());
                        assert_eq!(report.removed_hits, 2);
                    }
                }
                DefinitionEdit::RemoveField { .. } => {
                    assert_eq!(hits(&p, track), [Vec::<OscArgument>::new()]);
                    assert_eq!(held.entry(&key("cue")), None);
                }
                DefinitionEdit::AddField { entry, .. } => {
                    let (fields, _) = definition.entry_fields(entry).unwrap();
                    let added = fields.last().unwrap();
                    assert!(held.get(entry, &added.key).is_some(), "{edit:?} {track:?}");
                    if *entry == key("cue") {
                        assert_eq!(
                            hits(&p, track),
                            [vec![OscArgument::Int(5), added.default.clone()]]
                        );
                    }
                }
                _ => assert!(held.get(&key("gain"), &field("f1")).is_some()),
            }
        }
    }
}

#[test]
fn renaming_a_shared_definition_or_its_entries_writes_no_track() {
    let s = shared();
    for edit in [
        DefinitionEdit::Rename("bopOS".into()),
        DefinitionEdit::SetName {
            key: key("cue"),
            name: "Go".into(),
        },
        DefinitionEdit::SetParameterSendMode {
            key: key("gain"),
            mode: SendMode::OnRelease,
        },
        DefinitionEdit::SetFieldThreshold {
            entry: key("gain"),
            field: field("f1"),
            threshold: 0.1,
        },
    ] {
        let mut p = s.p.clone();
        edit::apply(
            &mut p,
            ProjectEdit::EditDefinition {
                definition: s.shared,
                edit: edit.clone(),
            },
        )
        .unwrap();
        assert_ne!(p, s.p, "{edit:?} changed nothing");
        for track in [s.strings.0, s.brass.0, s.other.0] {
            assert!(shares(&p, &s.p, track), "{edit:?} wrote {track:?}");
        }
        assert!(
            !p.definitions
                .get(s.shared)
                .unwrap()
                .ptr_eq(s.p.definitions.get(s.shared).unwrap())
        );
    }
    let mut p = s.p.clone();
    define(&mut p, s.brass.1, DefinitionEdit::Rename("bopOS".into()));
    assert_eq!(p.definitions.get(s.shared).unwrap().name, "bopOS");
}

#[test]
fn use_definition_conforms_the_target_and_its_old_definition_goes_with_it() {
    let s = shared();
    let mut p = s.p.clone();
    let own = definition(&p, s.other.1);
    // Other's own value for `gain` carries across: the keys match.
    edit::apply(
        &mut p,
        ProjectEdit::SetParameter {
            target: ParameterRef {
                track: s.other.0,
                device: DeviceRef::Chain(s.other.1),
                key: ParameterKey("gain".into()),
            },
            values: vec![(field("f1"), 0.25)],
        },
    )
    .unwrap();
    let before = p.clone();
    target(&mut p, s.other.1, TargetEdit::UseDefinition(s.shared));
    assert_eq!(definition(&p, s.other.1), s.shared);
    assert!(p.definitions.get(own).is_none());
    assert_eq!(p.users_of(s.shared).len(), 3);
    assert_eq!(hits(&p, s.other.0), [vec![OscArgument::Int(5)]]);
    assert_eq!(
        p.target_view(s.other.1)
            .unwrap()
            .value(&key("gain"), &field("f1")),
        Some(0.25)
    );
    assert!(shares(&p, &before, s.strings.0) && shares(&p, &before, s.brass.0));
    p.validate().unwrap();
    // Already using it is refused, as is a definition that isn't there.
    for id in [s.shared, DefinitionId(99)] {
        let refused = p.clone();
        let edit = TargetEdit::UseDefinition(id);
        assert!(
            edit::apply(
                &mut p,
                ProjectEdit::EditTarget {
                    device: s.other.1,
                    edit
                }
            )
            .is_err()
        );
        assert_eq!(p, refused);
    }
}

#[test]
fn use_definition_drops_what_the_new_definition_lacks() {
    let s = shared();
    let mut p = s.p.clone();
    // Other's definition loses `gain`, then Strings takes it: Strings' `gain` value goes.
    define(
        &mut p,
        s.other.1,
        DefinitionEdit::RemoveEntries {
            keys: vec![key("gain")],
        },
    );
    let theirs = definition(&p, s.other.1);
    target(&mut p, s.strings.1, TargetEdit::UseDefinition(theirs));
    assert!(values(&p, s.strings.1).entry(&key("gain")).is_none());
    assert!(values(&p, s.strings.1).entry(&key("cue")).is_some());
    // Brass keeps the shared definition, which keeps its `gain`.
    assert!(p.definitions.get(s.shared).unwrap().parameters.len() == 1);
    p.validate().unwrap();
}

#[test]
fn make_unique_copies_a_shared_definition_under_a_fresh_id_with_the_same_keys() {
    let s = shared();
    let mut p = s.p.clone();
    target(&mut p, s.brass.1, TargetEdit::MakeUnique);
    let copy = definition(&p, s.brass.1);
    assert_ne!(copy, s.shared);
    let (a, b) = (
        p.definitions.get(copy).unwrap(),
        p.definitions.get(s.shared).unwrap(),
    );
    assert_eq!(
        DefinitionData {
            id: a.id,
            ..DefinitionData::clone(b)
        },
        DefinitionData::clone(a)
    );
    // Its clips stay valid untouched, and editing it leaves Strings alone.
    assert!(p.track(s.brass.0).unwrap().slots[0] == s.p.track(s.brass.0).unwrap().slots[0]);
    define(
        &mut p,
        s.brass.1,
        DefinitionEdit::AddEvent {
            path: OscAddress::Relative("/stop".into()),
            name: String::new(),
        },
    );
    assert_eq!(p.definitions.get(s.shared).unwrap().events.len(), 1);
    assert_eq!(p.definitions.get(copy).unwrap().events.len(), 2);
    p.validate().unwrap();
    // A Target that already has its definition to itself has nothing to make unique.
    let refused = p.clone();
    let edit = TargetEdit::MakeUnique;
    let error = edit::apply(
        &mut p,
        ProjectEdit::EditTarget {
            device: s.strings.1,
            edit,
        },
    );
    assert_eq!(error.unwrap_err().0, "no other Target uses this definition");
    assert_eq!(p, refused);
}

/// A receiver template: one relative event `/level` with a Float, and one parameter `/gain`.
fn template() -> DefinitionData {
    let mut data = DefinitionData::new(DefinitionId(0), "bopOS target");
    data.events.push(EventDef {
        key: key("level"),
        path: OscAddress::Relative("/level".into()),
        name: String::new(),
        fields: vec![FieldDef::new(field("f1"), FieldType::Float, false)],
        description: String::new(),
        source: None,
        trigger_encoding: Default::default(),
    });
    data.parameters.push(ParameterDef {
        key: key("gain"),
        path: OscAddress::Relative("/gain".into()),
        name: "Gain".into(),
        fields: vec![FieldDef::new(field("f1"), FieldType::Float, true)],
        send_mode: SendMode::Continuous,
        description: String::new(),
        source: None,
    });
    data
}

fn place(track: u64, definition: PlacedDefinition, path: &str) -> NewTarget {
    NewTarget {
        track: TrackId(track),
        definition,
        path: Path::new(path.to_owned()).unwrap(),
        before: None,
    }
}

#[test]
fn placing_one_definition_on_several_tracks_shares_it_with_a_target_path_each() {
    let s = shared();
    let mut engine = Engine::new(s.p.clone()).unwrap();
    let before = engine.project().clone();
    engine
        .execute(Command::Edit(ProjectEdit::PlaceTargets {
            definitions: vec![template()],
            targets: vec![
                place(1, PlacedDefinition::New(0), "/strings"),
                place(2, PlacedDefinition::New(0), "/brass"),
                place(3, PlacedDefinition::Existing(s.shared), "/all"),
            ],
        }))
        .unwrap();
    let p = engine.project();
    p.validate().unwrap();
    let placed: Vec<_> = [1, 2, 3]
        .map(|t| p.track(TrackId(t)).unwrap().devices.last().unwrap().id)
        .into();
    let id = definition(p, placed[0]);
    assert!(before.definitions.get(id).is_none(), "a fresh id");
    assert_eq!(definition(p, placed[1]), id);
    assert_eq!(definition(p, placed[2]), s.shared);
    assert_eq!(p.users_of(id).len(), 2);
    let data = p.definitions.get(id).unwrap();
    assert_eq!((data.name.as_str(), data.events.len()), ("bopOS target", 1));
    for (device, path, name) in [
        (placed[0], "/strings", "bopOS target"),
        (placed[1], "/brass", "bopOS target"),
        (placed[2], "/all", "Target"),
    ] {
        let view = p.target_view(device).unwrap();
        assert_eq!(view.path().as_str(), path);
        assert_eq!(view.device.name, name);
        // Seeded with the defaults.
        assert!(view.current(&key("gain"), &field("f1")).is_some());
    }
    // Each Target's events resolve under its own Target Path.
    assert_eq!(
        p.event_path(
            TrackId(2),
            &EventRef {
                device: placed[1],
                key: key("level")
            }
        ),
        Some(OscAddress::Relative("/brass/level".into()))
    );
    // One step.
    assert_eq!(engine.undo_label(), Some("Place Targets"));
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &before);
}

#[test]
fn placing_refuses_an_unplaced_definition_or_an_unknown_one() {
    let s = shared();
    for (definitions, targets) in [
        (vec![template()], vec![]),
        (
            vec![template(), template()],
            vec![place(1, PlacedDefinition::New(0), "/a")],
        ),
        (
            vec![template()],
            vec![
                place(1, PlacedDefinition::New(0), "/a"),
                place(2, PlacedDefinition::New(1), "/b"),
            ],
        ),
        (
            vec![],
            vec![place(1, PlacedDefinition::Existing(DefinitionId(99)), "/a")],
        ),
    ] {
        let mut p = s.p.clone();
        let edit = ProjectEdit::PlaceTargets {
            definitions,
            targets,
        };
        assert!(edit::apply(&mut p, edit.clone()).is_err(), "{edit:?}");
        assert_eq!(p, s.p);
    }
}

#[test]
fn duplicate_gives_the_copy_a_definition_of_its_own_with_the_same_keys() {
    let s = shared();
    let source = s.other.1;
    let own = definition(&s.p, source);
    let mut p = s.p.clone();
    // The copy goes directly after its source.
    edit::apply(
        &mut p,
        ProjectEdit::DuplicateDevices {
            devices: vec![source],
        },
    )
    .unwrap();
    let copy = p.track(s.other.0).unwrap().devices[1].id;
    assert_ne!(copy, source);
    let copied = definition(&p, copy);
    assert_ne!(copied, own);
    let keys = |id| -> Vec<EntryKey> {
        p.definitions
            .get(id)
            .unwrap()
            .entries()
            .map(|(k, _)| k.clone())
            .collect()
    };
    assert_eq!(keys(copied), keys(own));
}

#[test]
fn a_duplicated_track_gives_its_targets_definitions_of_their_own_with_the_same_keys() {
    let s = shared();
    let mut p = s.p.clone();
    let track = p.track(s.strings.0).unwrap().clone();
    let definitions = p.definitions.used_by(&track.devices);
    edit::apply(
        &mut p,
        ProjectEdit::PasteTracks {
            tracks: vec![track],
            definitions,
            before: None,
            group: None,
        },
    )
    .unwrap();
    let copy = p.tracks.last().unwrap();
    let device = copy.devices[0].id;
    let id = definition(&p, device);
    assert_ne!(id, s.shared);
    assert_eq!(
        DefinitionData {
            id,
            ..DefinitionData::clone(p.definitions.get(s.shared).unwrap())
        },
        DefinitionData::clone(p.definitions.get(id).unwrap())
    );
    // The copy's clip plays its own Target, and editing the copy leaves the source alone.
    let copy_track = copy.id;
    assert_eq!(hits(&p, copy_track), [vec![OscArgument::Int(5)]]);
    define(
        &mut p,
        device,
        DefinitionEdit::RemoveEntries {
            keys: vec![key("cue")],
        },
    );
    assert_eq!(hits(&p, s.strings.0), [vec![OscArgument::Int(5)]]);
    assert_eq!(hits(&p, copy_track), Vec::<Vec<OscArgument>>::new());
    p.validate().unwrap();
}

fn set_path(p: &mut Project, track: TrackId, path: &str) -> Result<edit::EditReport, ModelError> {
    edit::apply(
        p,
        ProjectEdit::EditLane {
            track,
            slot: 0,
            edit: edit::LaneEdit::SetPath {
                lane: 0,
                path: path.into(),
            },
        },
    )
}

fn played(p: &Project, track: TrackId) -> OscAddress {
    let clip = p.track(track).unwrap().slots[0].clip.as_ref().unwrap();
    let (_, event) = p.event_def(track, &clip.lane_refs()[0]).unwrap();
    event.path.clone()
}

/// Typing a path into a lane renames its event in place only when no other lane plays it, and
/// lanes on every track that shares the definition count: otherwise the rename would change the
/// event under them too.
#[test]
fn typing_a_lane_path_counts_lanes_on_every_track_that_shares_the_definition() {
    let s = shared();
    let mut p = s.p.clone();
    set_path(&mut p, s.strings.0, "/go").unwrap();
    assert_eq!(played(&p, s.strings.0), OscAddress::Relative("/go".into()));
    assert_eq!(played(&p, s.brass.0), OscAddress::Relative("/cue".into()));
    // The new event joins the shared definition, so Brass can play it too (decided 2026-12-06).
    let shared = p.definitions.get(s.shared).unwrap();
    assert_eq!(shared.events.len(), 2);
    p.validate().unwrap();
    // On a definition of its own, the lane's event is renamed in place, as before.
    set_path(&mut p, s.other.0, "/go").unwrap();
    let own = p.definition_of(s.other.1).unwrap();
    assert_eq!(own.events.len(), 1);
    assert_eq!(own.events[0].path, OscAddress::Relative("/go".into()));
}

/// An unnamed event with no arguments that a re-pathed lane leaves unused on its track is
/// removed, but not while a track sharing its definition still plays it.
#[test]
fn an_event_left_unused_on_one_track_stays_while_another_user_plays_it() {
    let s = shared();
    let mut p = s.p.clone();
    for track in [s.strings.0, s.brass.0] {
        edit::apply(
            &mut p,
            ProjectEdit::EditLane {
                track,
                slot: 0,
                edit: edit::LaneEdit::AddPath("/x".into()),
            },
        )
        .unwrap();
        // Put the `/x` lane first, so lane 0 is the one re-pathed below.
        let lanes = p.track(track).unwrap().slots[0]
            .clip
            .as_ref()
            .unwrap()
            .lanes
            .len();
        edit::apply(
            &mut p,
            ProjectEdit::EditLane {
                track,
                slot: 0,
                edit: edit::LaneEdit::Move {
                    from: lanes - 1..lanes,
                    to: 0,
                },
            },
        )
        .unwrap();
    }
    assert_eq!(played(&p, s.brass.0), OscAddress::Relative("/x".into()));
    set_path(&mut p, s.strings.0, "/y").unwrap();
    assert_eq!(played(&p, s.strings.0), OscAddress::Relative("/y".into()));
    assert_eq!(played(&p, s.brass.0), OscAddress::Relative("/x".into()));
    p.validate().unwrap();
}

/// Shared, with a decoy Target first in Brass's chain: its own definition, with the same `/cue`
/// event and `/gain` parameter. Strings' clip also automates `gain`.
fn shared_with_decoy() -> (Shared, DeviceId) {
    let s = shared();
    let mut p = s.p.clone();
    edit::apply(
        &mut p,
        ProjectEdit::AddDevice {
            track: s.brass.0,
            kind: NewDevice::Target,
            before: Some(s.brass.1),
        },
    )
    .unwrap();
    let decoy = p.track(s.brass.0).unwrap().devices[0].id;
    define(
        &mut p,
        decoy,
        DefinitionEdit::AddEvent {
            path: OscAddress::Relative("/cue".into()),
            name: String::new(),
        },
    );
    define(
        &mut p,
        decoy,
        DefinitionEdit::AddField {
            entry: key("cue"),
            value_type: FieldType::Int,
        },
    );
    define(
        &mut p,
        decoy,
        DefinitionEdit::AddParameter {
            path: OscAddress::Relative("/gain".into()),
            name: String::new(),
        },
    );
    let gain = ArgumentRef {
        device: DeviceRef::Chain(s.strings.1),
        parameter: ParameterKey("gain".into()),
        field: field("f1"),
    };
    for edit in [
        edit::EnvelopeEdit::Add {
            target: gain.clone(),
        },
        edit::EnvelopeEdit::SetPoints {
            target: gain,
            points: vec![Breakpoint {
                time: BeatTime(0),
                value: 0.5,
                curve: 0.0,
            }],
        },
    ] {
        edit::apply(
            &mut p,
            ProjectEdit::EditEnvelope {
                track: s.strings.0,
                slot: 0,
                edit,
            },
        )
        .unwrap();
    }
    p.validate().unwrap();
    (Shared { p, ..s }, decoy)
}

/// A clip moved between two tracks that share a definition plays the same entries there: its refs
/// re-point to the Target that uses that definition, even past an earlier Target with a matching
/// path and signature, and nothing is added to any definition.
#[test]
fn a_clip_moved_to_a_track_that_shares_its_definition_plays_the_shared_target_there() {
    let (s, decoy) = shared_with_decoy();
    let mut p = s.p.clone();
    let report = edit::apply(
        &mut p,
        ProjectEdit::MoveClip {
            from: (s.strings.0, 0),
            to: (s.brass.0, 0),
        },
    )
    .unwrap();
    let clip = p.track(s.brass.0).unwrap().slots[0].clip.clone().unwrap();
    assert_eq!(clip.events[0].definition.event().unwrap().device, s.brass.1);
    assert_eq!(clip.events[0].definition.event().unwrap().key, key("cue"));
    let envelope = clip.lanes.iter().find_map(Lane::envelope).unwrap();
    assert_eq!(envelope.target.device, DeviceRef::Chain(s.brass.1));
    assert_eq!(envelope.target.parameter, ParameterKey("gain".into()));
    assert!(report.adopted_lanes >= 2, "{report:?}");
    for id in [s.shared, definition(&p, decoy)] {
        assert!(
            p.definitions
                .get(id)
                .unwrap()
                .ptr_eq(s.p.definitions.get(id).unwrap()),
            "{id:?} changed"
        );
    }
    p.validate().unwrap();
}

/// A carried definition id is trusted only with its entry: where the Target that uses a
/// definition of that id holds no matching entry (here, as after a paste into another set whose
/// ids name other definitions), today's matching by path and signature applies.
#[test]
fn a_carried_definition_id_is_trusted_only_when_the_entry_matches() {
    let (s, decoy) = shared_with_decoy();
    let mut p = s.p.clone();
    let clip = p.track(s.strings.0).unwrap().slots[0].clip.clone().unwrap();
    let mut carried =
        edit::Carried::from_clip(&p.definitions, p.track(s.strings.0).unwrap(), &clip);
    for c in &mut carried {
        if let edit::Carried::Event { definition, .. } = c {
            definition.path = OscAddress::Relative("/elsewhere".into());
        }
    }
    edit::apply(
        &mut p,
        ProjectEdit::PasteClip {
            track: s.brass.0,
            slot: 0,
            clip: Box::new(clip),
            carried,
        },
    )
    .unwrap();
    let pasted = p.track(s.brass.0).unwrap().slots[0].clip.clone().unwrap();
    let (device, event) = p
        .event_def(s.brass.0, pasted.events[0].definition.event().unwrap())
        .unwrap();
    // Not the shared Target's `cue` (another path): a new `/elsewhere` in the first Target.
    assert_eq!(event.path, OscAddress::Relative("/elsewhere".into()));
    assert_eq!(device.id, decoy);
    p.validate().unwrap();
}

/// A dry run reports what an edit would do, refuses what it would refuse, and changes nothing:
/// what an import's refresh shows before the user confirms its `ReplaceDefinition`.
#[test]
fn a_dry_run_reports_a_replacement_without_making_it() {
    let s = shared();
    let engine = Engine::new(s.p.clone()).unwrap();
    let mut with = DefinitionData::clone(s.p.definitions.get(s.shared).unwrap());
    with.events.clear();
    let replace = ProjectEdit::ReplaceDefinition {
        definition: s.shared,
        with,
    };
    let report = engine.preview(replace.clone()).unwrap();
    assert_eq!(engine.project(), &s.p);
    assert!(!engine.can_undo());
    assert_eq!(report, edit::apply(&mut s.p.clone(), replace).unwrap());
    assert_eq!((report.removed_hits, report.removed_lanes), (2, 2));
    assert_eq!(report.shared_definition_users, 2);
    let refused = ProjectEdit::ReplaceDefinition {
        definition: DefinitionId(99),
        with: template(),
    };
    assert!(engine.preview(refused).is_err());
    assert_eq!(
        edit::preview(&s.p, ProjectEdit::AddTrack { name: "T".into() })
            .unwrap()
            .shared_definition_users,
        0
    );
}

/// An entry added from one track's clip joins a shared definition, so it appears on every track
/// that uses it (decided 2026-12-06); the report counts them, for the notice that says so.
#[test]
fn a_change_to_a_shared_definition_reports_how_many_targets_it_reached() {
    let s = shared();
    let add_path = |track| ProjectEdit::EditLane {
        track,
        slot: 0,
        edit: edit::LaneEdit::AddPath("/new".into()),
    };
    let mut p = s.p.clone();
    let report = edit::apply(&mut p, add_path(s.strings.0)).unwrap();
    assert_eq!(report.shared_definition_users, 2);
    assert!(
        p.definitions
            .get(s.shared)
            .unwrap()
            .events
            .iter()
            .any(|e| e.path == OscAddress::Relative("/new".into()))
    );
    let rename = ProjectEdit::EditDefinition {
        definition: s.shared,
        edit: DefinitionEdit::Rename("Section".into()),
    };
    assert_eq!(
        edit::apply(&mut p, rename).unwrap().shared_definition_users,
        2
    );
    // A definition of its own reports nothing.
    let report = edit::apply(&mut p, add_path(s.other.0)).unwrap();
    assert_eq!(report.shared_definition_users, 0);
    // Nor does an edit that changes no definition.
    let report = edit::apply(
        &mut p,
        ProjectEdit::RenameTrack {
            track: s.brass.0,
            name: "Horns".into(),
        },
    )
    .unwrap();
    assert_eq!(report.shared_definition_users, 0);
}

// Per-user values: each user of the shared definition holds its own value for `gain`, its own
// envelope points, and (where asked) its own mapping, so a test fails if one user's values are
// applied to another.

fn gain_ref(device: DeviceId) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(device),
        parameter: ParameterKey("gain".into()),
        field: field("f1"),
    }
}

fn set_gain(p: &mut Project, (track, device): (TrackId, DeviceId), value: f64) {
    edit::apply(
        p,
        ProjectEdit::SetParameter {
            target: ParameterRef {
                track,
                device: DeviceRef::Chain(device),
                key: ParameterKey("gain".into()),
            },
            values: vec![(field("f1"), value)],
        },
    )
    .unwrap();
}

fn automate_gain(p: &mut Project, (track, device): (TrackId, DeviceId), points: [f64; 2]) {
    let points = points
        .iter()
        .enumerate()
        .map(|(i, &value)| Breakpoint {
            time: BeatTime(i as u64 * 960),
            value,
            curve: 0.0,
        })
        .collect();
    for edit in [
        edit::EnvelopeEdit::Add {
            target: gain_ref(device),
        },
        edit::EnvelopeEdit::SetPoints {
            target: gain_ref(device),
            points,
        },
    ] {
        edit::apply(
            p,
            ProjectEdit::EditEnvelope {
                track,
                slot: 0,
                edit,
            },
        )
        .unwrap();
    }
}

fn gain(p: &Project, device: DeviceId) -> Option<f64> {
    p.target_view(device)
        .unwrap()
        .value(&key("gain"), &field("f1"))
}

fn points(p: &Project, track: TrackId) -> Vec<f64> {
    let clip = p.track(track).unwrap().slots[0].clip.as_ref().unwrap();
    clip.lanes
        .iter()
        .filter_map(Lane::envelope)
        .flat_map(|e| e.points.iter().map(|b| b.value))
        .collect()
}

/// Strings holds `gain` 0.25 with points 0.2 and 0.8; Brass holds 0.75 with points 0.3 and 0.9.
fn shared_with_values() -> Shared {
    let mut s = shared();
    set_gain(&mut s.p, s.strings, 0.25);
    set_gain(&mut s.p, s.brass, 0.75);
    automate_gain(&mut s.p, s.strings, [0.2, 0.8]);
    automate_gain(&mut s.p, s.brass, [0.3, 0.9]);
    s.p.validate().unwrap();
    s
}

#[test]
fn a_range_edit_on_a_shared_definition_clamps_each_users_own_values_and_points() {
    let s = shared_with_values();
    let mut p = s.p.clone();
    define(
        &mut p,
        s.brass.1,
        DefinitionEdit::SetFieldRange {
            entry: key("gain"),
            field: field("f1"),
            range: Some([0.0, 0.5]),
        },
    );
    assert_eq!(gain(&p, s.strings.1), Some(0.25));
    assert_eq!(gain(&p, s.brass.1), Some(0.5));
    assert_eq!(points(&p, s.strings.0), [0.2, 0.5]);
    assert_eq!(points(&p, s.brass.0), [0.3, 0.5]);
    assert!(shares(&p, &s.p, s.other.0));
    p.validate().unwrap();
}

/// Removing a parameter that both users map and automate, by a definition edit or by a
/// replacement without it, takes both users' envelopes and mappings with it.
#[test]
fn removing_a_mapped_and_automated_shared_parameter_clears_it_from_every_user() {
    let mut s = shared_with_values();
    for user in [s.strings, s.brass] {
        edit::apply(
            &mut s.p,
            ProjectEdit::EditMapping(edit::MappingEdit::Add {
                source: Source::Key(KeySource {
                    key: KeyName("a".into()),
                }),
                control: ControlRef::Argument(gain_ref(user.1).on(user.0)),
                min: 0.0,
                max: 1.0,
            }),
        )
        .unwrap();
    }
    assert_eq!(s.p.mappings.len(), 2);
    let mut without = DefinitionData::clone(s.p.definitions.get(s.shared).unwrap());
    without.parameters.clear();
    for edit in [
        ProjectEdit::EditDefinition {
            definition: s.shared,
            edit: DefinitionEdit::RemoveEntries {
                keys: vec![key("gain")],
            },
        },
        ProjectEdit::ReplaceDefinition {
            definition: s.shared,
            with: without.clone(),
        },
    ] {
        let mut p = s.p.clone();
        let report = edit::apply(&mut p, edit.clone()).unwrap();
        assert!(p.mappings.is_empty(), "{edit:?}");
        assert_eq!(report.removed_mappings, 2, "{edit:?}");
        for (track, device) in [s.strings, s.brass] {
            assert!(points(&p, track).is_empty(), "{edit:?}");
            assert!(values(&p, device).entry(&key("gain")).is_none(), "{edit:?}");
        }
        assert!(shares(&p, &s.p, s.other.0));
        p.validate().unwrap();
    }
}

/// A replacement that narrows `gain` and retypes `cue`'s argument converts each user's own held
/// values and envelope points, and the hits on every user track.
#[test]
fn replacing_a_shared_definition_converts_each_users_own_values() {
    let mut s = shared_with_values();
    for ((_, device), value) in [(s.strings, 3), (s.brass, 7)] {
        target(
            &mut s.p,
            device,
            TargetEdit::SetFieldValue {
                entry: key("cue"),
                field: field("f1"),
                value: OscArgument::Int(value),
            },
        );
    }
    let mut with = DefinitionData::clone(s.p.definitions.get(s.shared).unwrap());
    with.parameters[0].fields[0].range = Some([0.0, 0.5]);
    with.events[0].fields[0] = FieldDef::new(field("f1"), FieldType::Float, false);
    let mut p = s.p.clone();
    edit::apply(
        &mut p,
        ProjectEdit::ReplaceDefinition {
            definition: s.shared,
            with,
        },
    )
    .unwrap();
    assert_eq!(gain(&p, s.strings.1), Some(0.25));
    assert_eq!(gain(&p, s.brass.1), Some(0.5));
    assert_eq!(points(&p, s.strings.0), [0.2, 0.5]);
    assert_eq!(points(&p, s.brass.0), [0.3, 0.5]);
    for ((track, device), value) in [(s.strings, 3.0), (s.brass, 7.0)] {
        let view = p.target_view(device).unwrap();
        assert_eq!(view.value(&key("cue"), &field("f1")), Some(value));
        assert_eq!(hits(&p, track), [vec![OscArgument::Float(5.0)]]);
    }
    assert!(shares(&p, &s.p, s.other.0));
    p.validate().unwrap();
}

/// A replacement converts a held number the way the equivalent definition edit does, so an
/// import's refresh that changes only a range leaves what the edit would have: no rounding
/// through a 32-bit argument (0.1 stays 0.1).
#[test]
fn a_numeric_change_by_replacement_leaves_what_the_definition_edit_leaves() {
    let mut s = shared();
    set_gain(&mut s.p, s.strings, 0.1);
    set_gain(&mut s.p, s.brass, 0.7);
    for edit in [
        DefinitionEdit::SetFieldRange {
            entry: key("gain"),
            field: field("f1"),
            range: Some([0.0, 0.5]),
        },
        DefinitionEdit::SetFieldControl {
            entry: key("gain"),
            field: field("f1"),
            control: Control::Dial,
        },
    ] {
        let mut edited = s.p.clone();
        define(&mut edited, s.strings.1, edit.clone());
        let with = DefinitionData::clone(edited.definitions.get(s.shared).unwrap());
        let mut replaced = s.p.clone();
        edit::apply(
            &mut replaced,
            ProjectEdit::ReplaceDefinition {
                definition: s.shared,
                with,
            },
        )
        .unwrap();
        assert_eq!(replaced, edited, "{edit:?}");
        assert_eq!(gain(&replaced, s.strings.1), Some(0.1), "{edit:?}");
    }
}

/// A clip copied before an argument was added to its event, pasted onto a track that shares the
/// definition, plays the shared entry there and conforms its hits, adding nothing, as the same
/// paste onto its own track does.
#[test]
fn a_clip_copied_before_an_argument_edit_joins_the_shared_entry_and_conforms() {
    let s = shared();
    let mut p = s.p.clone();
    let clip = p.track(s.strings.0).unwrap().slots[0].clip.clone().unwrap();
    let carried = edit::Carried::from_clip(&p.definitions, p.track(s.strings.0).unwrap(), &clip);
    define(
        &mut p,
        s.strings.1,
        DefinitionEdit::AddField {
            entry: key("cue"),
            value_type: FieldType::Float,
        },
    );
    let events = p.definitions.get(s.shared).unwrap().events.len();
    edit::apply(
        &mut p,
        ProjectEdit::PasteClip {
            track: s.brass.0,
            slot: 0,
            clip: Box::new(clip),
            carried,
        },
    )
    .unwrap();
    assert_eq!(p.definitions.get(s.shared).unwrap().events.len(), events);
    let pasted = p.track(s.brass.0).unwrap().slots[0].clip.clone().unwrap();
    assert_eq!(
        pasted.events[0].definition.event().unwrap().device,
        s.brass.1
    );
    assert_eq!(pasted.events[0].definition.event().unwrap().key, key("cue"));
    assert_eq!(
        hits(&p, s.brass.0),
        [vec![OscArgument::Int(5), OscArgument::Float(0.0)]]
    );
    p.validate().unwrap();
}

/// A carried event the shared Target holds under the same key and path but sent with another
/// trigger encoding is another event: it isn't re-pointed onto the shared entry.
#[test]
fn a_carried_event_with_another_trigger_encoding_is_not_the_shared_entry() {
    let s = shared();
    let mut p = s.p.clone();
    let mut clip = p.track(s.strings.0).unwrap().slots[0].clip.clone().unwrap();
    let mut carried =
        edit::Carried::from_clip(&p.definitions, p.track(s.strings.0).unwrap(), &clip);
    for c in &mut carried {
        if let edit::Carried::Event {
            definition, values, ..
        } = c
        {
            definition.trigger_encoding = TriggerEncoding::Nil;
            definition.fields.clear();
            values.clear();
        }
    }
    clip.events[0].arguments.clear();
    edit::apply(
        &mut p,
        ProjectEdit::PasteClip {
            track: s.brass.0,
            slot: 0,
            clip: Box::new(clip),
            carried,
        },
    )
    .unwrap();
    let pasted = p.track(s.brass.0).unwrap().slots[0].clip.clone().unwrap();
    let (_, event) = p
        .event_def(s.brass.0, pasted.events[0].definition.event().unwrap())
        .unwrap();
    assert_eq!(event.trigger_encoding, TriggerEncoding::Nil);
    assert_ne!(pasted.events[0].definition.event().unwrap().key, key("cue"));
    p.validate().unwrap();
}

/// A carried parameter the shared Target holds under the same key but at another path (as after
/// a paste from another set) isn't the shared entry: the envelope follows the path instead.
#[test]
fn a_carried_parameter_id_is_trusted_only_when_its_path_matches() {
    let s = shared_with_values();
    let mut p = s.p.clone();
    let clip = p.track(s.strings.0).unwrap().slots[0].clip.clone().unwrap();
    let mut carried =
        edit::Carried::from_clip(&p.definitions, p.track(s.strings.0).unwrap(), &clip);
    for c in &mut carried {
        if let edit::Carried::Parameter { definition, .. } = c {
            definition.path = OscAddress::Relative("/elsewhere".into());
        }
    }
    edit::apply(
        &mut p,
        ProjectEdit::PasteClip {
            track: s.brass.0,
            slot: 0,
            clip: Box::new(clip),
            carried,
        },
    )
    .unwrap();
    let pasted = p.track(s.brass.0).unwrap().slots[0].clip.clone().unwrap();
    let envelope = pasted.lanes.iter().find_map(Lane::envelope).unwrap();
    assert_ne!(envelope.target.parameter, ParameterKey("gain".into()));
    let parameter = p
        .definition_of(s.brass.1)
        .unwrap()
        .parameters
        .iter()
        .find(|q| q.key.0 == envelope.target.parameter.0)
        .unwrap()
        .clone();
    assert_eq!(parameter.path, OscAddress::Relative("/elsewhere".into()));
    p.validate().unwrap();
}

/// Two Targets on one track sharing a definition (placed with `PlaceTargets`): typing a path into
/// a lane of one doesn't rename the event while the other's lane on the same track plays it.
#[test]
fn a_lane_path_counts_a_linked_target_on_the_same_track() {
    let s = shared();
    let mut p = s.p.clone();
    let (track, device) = s.other;
    let own = definition(&p, device);
    edit::apply(
        &mut p,
        ProjectEdit::PlaceTargets {
            definitions: vec![],
            targets: vec![NewTarget {
                track,
                definition: PlacedDefinition::Existing(own),
                path: Path::default(),
                before: None,
            }],
        },
    )
    .unwrap();
    let linked = p.track(track).unwrap().devices.last().unwrap().id;
    assert_ne!(linked, device);
    assert_eq!(definition(&p, linked), own);
    let mut hit = p.track(track).unwrap().slots[0]
        .clip
        .as_ref()
        .unwrap()
        .events[0]
        .clone();
    hit.definition.event_mut().unwrap().device = linked;
    hit.position = BeatTime(960);
    edit::apply(
        &mut p,
        ProjectEdit::AddEvent {
            track,
            slot: 0,
            event: hit,
            carried: None,
        },
    )
    .unwrap();
    let lanes = p.track(track).unwrap().slots[0]
        .clip
        .as_ref()
        .unwrap()
        .lane_refs();
    assert_eq!(lanes[0].device, device);
    assert!(lanes.iter().any(|l| l.device == linked));
    set_path(&mut p, track, "/go").unwrap();
    let definition = p.definitions.get(own).unwrap();
    assert_eq!(definition.events.len(), 2);
    assert!(
        definition
            .events
            .iter()
            .any(|e| e.path == OscAddress::Relative("/cue".into()))
    );
    assert_eq!(played(&p, track), OscAddress::Relative("/go".into()));
    p.validate().unwrap();
}

/// Replacing a definition with what it already holds changes nothing: no definition or track is
/// copied, and the report is empty (no shared-change notice).
#[test]
fn replacing_a_definition_with_itself_changes_nothing() {
    let s = shared_with_values();
    let mut p = s.p.clone();
    let with = DefinitionData::clone(p.definitions.get(s.shared).unwrap());
    let report = edit::apply(
        &mut p,
        ProjectEdit::ReplaceDefinition {
            definition: s.shared,
            with,
        },
    )
    .unwrap();
    assert_eq!(report, edit::EditReport::default());
    assert!(
        p.definitions
            .get(s.shared)
            .unwrap()
            .ptr_eq(s.p.definitions.get(s.shared).unwrap())
    );
    for track in [s.strings.0, s.brass.0, s.other.0] {
        assert!(shares(&p, &s.p, track));
    }
}

// Reordering (decided 2026-12-09): a drag on the expanded Target's face moves an event among the
// events or a parameter among the parameters, as one `MoveEntry` on the definition.

fn event_keys(p: &Project, device: DeviceId) -> Vec<String> {
    let view = p.target_view(device).unwrap();
    view.events().iter().map(|e| e.key.0.clone()).collect()
}

fn parameter_keys(p: &Project, device: DeviceId) -> Vec<String> {
    let view = p.target_view(device).unwrap();
    view.parameters().iter().map(|e| e.key.0.clone()).collect()
}

/// `shared_with_values`, with events `cue`, `go`, `stop` and parameters `gain`, `pan` on the
/// shared definition.
fn shared_to_reorder() -> Shared {
    let mut s = shared_with_values();
    for (path, parameter) in [("/go", false), ("/stop", false), ("/pan", true)] {
        let path = OscAddress::Relative(path.into());
        let name = String::new();
        let add = if parameter {
            DefinitionEdit::AddParameter { path, name }
        } else {
            DefinitionEdit::AddEvent { path, name }
        };
        define(&mut s.p, s.strings.1, add);
    }
    assert_eq!(event_keys(&s.p, s.brass.1), ["cue", "go", "stop"]);
    assert_eq!(parameter_keys(&s.p, s.brass.1), ["gain", "pan"]);
    s
}

#[test]
fn moving_an_entry_reorders_it_for_every_user_in_one_undo_step_and_writes_no_track() {
    let s = shared_to_reorder();
    let mut engine = Engine::new(s.p.clone()).unwrap();
    let before = engine.project().clone();
    let report = engine
        .execute(Command::Edit(ProjectEdit::EditDefinition {
            definition: s.shared,
            edit: DefinitionEdit::MoveEntry {
                key: key("stop"),
                to: 0,
            },
        }))
        .unwrap();
    let p = engine.project();
    for (track, device) in [s.strings, s.brass] {
        assert_eq!(event_keys(p, device), ["stop", "cue", "go"], "{track:?}");
        // The clip editor lists a track's events in device order: its rows follow.
        let rows: Vec<_> = p
            .track(track)
            .unwrap()
            .event_refs(&p.definitions)
            .map(|r| r.key.0)
            .collect();
        assert_eq!(rows, ["stop", "cue", "go"], "{track:?}");
    }
    // Clips and envelopes name entries by key: every hit, point and value holds, and no track is
    // even written.
    for (track, _) in [s.strings, s.brass, s.other] {
        assert!(shares(p, &before, track), "{track:?} was written");
        assert_eq!(hits(p, track), hits(&before, track));
        assert_eq!(points(p, track), points(&before, track));
    }
    assert_eq!(gain(p, s.strings.1), Some(0.25));
    assert_eq!(gain(p, s.brass.1), Some(0.75));
    // The other definition keeps its own order.
    assert_eq!(event_keys(p, s.other.1), ["cue"]);
    assert_eq!(report.shared_definition_users, 2);
    p.validate().unwrap();
    assert_eq!(engine.undo_label(), Some("Edit Definition"));
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &before);
}

#[test]
fn a_parameter_moves_among_the_parameters_and_an_event_among_the_events() {
    let s = shared_to_reorder();
    let mut p = s.p.clone();
    define(
        &mut p,
        s.brass.1,
        DefinitionEdit::MoveEntry {
            key: key("pan"),
            to: 0,
        },
    );
    assert_eq!(parameter_keys(&p, s.strings.1), ["pan", "gain"]);
    assert_eq!(event_keys(&p, s.strings.1), ["cue", "go", "stop"]);
    define(
        &mut p,
        s.brass.1,
        DefinitionEdit::MoveEntry {
            key: key("cue"),
            to: 2,
        },
    );
    assert_eq!(event_keys(&p, s.strings.1), ["go", "stop", "cue"]);
    // `to` counts within the entry's own kind: an event can't move past the events.
    for (moved, to) in [("cue", 3), ("gain", 2), ("nothing", 0)] {
        let refused = edit::apply(
            &mut p,
            ProjectEdit::EditDefinition {
                definition: s.shared,
                edit: DefinitionEdit::MoveEntry {
                    key: key(moved),
                    to,
                },
            },
        );
        assert!(refused.is_err(), "{moved} to {to}");
    }
    assert_eq!(event_keys(&p, s.strings.1), ["go", "stop", "cue"]);
}

#[test]
fn a_reordered_set_saves_and_reloads_in_its_new_order_at_format_20() {
    let s = shared_to_reorder();
    let mut p = s.p.clone();
    define(
        &mut p,
        s.strings.1,
        DefinitionEdit::MoveEntry {
            key: key("stop"),
            to: 1,
        },
    );
    define(
        &mut p,
        s.strings.1,
        DefinitionEdit::MoveEntry {
            key: key("pan"),
            to: 0,
        },
    );
    let path =
        std::env::temp_dir().join(format!("qtable-entry-reorder-{}.ron", std::process::id()));
    qtable_engine::file::save(&path, &p).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let loaded = qtable_engine::file::load(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(qtable_engine::file::FORMAT_VERSION, 24);
    assert!(text.contains("version: 24"), "{}", &text[..80]);
    for device in [s.strings.1, s.brass.1] {
        assert_eq!(event_keys(&loaded, device), ["cue", "stop", "go"]);
        assert_eq!(parameter_keys(&loaded, device), ["pan", "gain"]);
    }
    assert_eq!(hits(&loaded, s.strings.0), hits(&p, s.strings.0));
    assert_eq!(points(&loaded, s.brass.0), points(&p, s.brass.0));
}
