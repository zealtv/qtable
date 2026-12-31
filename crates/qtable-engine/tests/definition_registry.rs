//! Format 17's definition registry (decided 2026-12-06): a Surface
//! device is an instance (`definition`, Target Path, current values) of a definition the project
//! keeps once in `Project.definitions`. A new Surface gets a definition of its own, a copied
//! Surface's definition is its own copy (copies are unique, decided 2026-12-06), and a definition
//! no Surface uses any longer leaves the registry.
use qtable_engine::edit::{self, DefinitionEdit, ProjectEdit, SurfaceEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::file;
use qtable_engine::model::*;
use std::{fs, path::PathBuf};

fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("qtable-definition-registry-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn surface_on_new_track(p: &mut Project, name: &str) -> (TrackId, DeviceId) {
    edit::apply(p, ProjectEdit::AddTrack { name: name.into() }).unwrap();
    let track = p.tracks.last().unwrap().id;
    edit::apply(
        p,
        ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Surface,
            at: None,
        },
    )
    .unwrap();
    let device = p.tracks.last().unwrap().devices[0].id;
    (track, device)
}

fn change(p: &mut Project, device: DeviceId, edit: DefinitionEdit) {
    let edit = ProjectEdit::edit_definition_of(p, device, edit).unwrap();
    edit::apply(p, edit).unwrap();
}
fn instance_edit(p: &mut Project, device: DeviceId, edit: SurfaceEdit) {
    edit::apply(p, ProjectEdit::EditSurface { device, edit }).unwrap();
}

/// One Surface with a parameter and an event, its Target Path set and its values moved off the
/// defaults.
fn fixture() -> (Project, TrackId, DeviceId) {
    let mut p = Project::default();
    let (track, device) = surface_on_new_track(&mut p, "Strings");
    instance_edit(&mut p, device, SurfaceEdit::SetPath("/strings".into()));
    change(
        &mut p,
        device,
        DefinitionEdit::AddParameter {
            path: OscAddress::Relative("/gain".into()),
            name: "Gain".into(),
        },
    );
    change(
        &mut p,
        device,
        DefinitionEdit::AddEvent {
            path: OscAddress::Relative("/note".into()),
            name: "Note".into(),
        },
    );
    change(
        &mut p,
        device,
        DefinitionEdit::AddField {
            entry: EntryKey("note".into()),
            value_type: FieldType::Float,
        },
    );
    edit::apply(
        &mut p,
        ProjectEdit::SetParameter {
            target: ParameterRef {
                track,
                device: DeviceRef::Chain(device),
                key: ParameterKey("gain".into()),
            },
            values: vec![(FieldKey("f1".into()), 0.75)],
        },
    )
    .unwrap();
    instance_edit(
        &mut p,
        device,
        SurfaceEdit::SetFieldValue {
            entry: EntryKey("note".into()),
            field: FieldKey("f1".into()),
            value: OscArgument::Float(60.0),
        },
    );
    (p, track, device)
}

#[test]
fn a_surface_round_trips_as_a_definition_and_an_instance_with_its_values() {
    let (p, _, device) = fixture();
    let path = scratch("round-trip.ron");
    file::save(&path, &p).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("version: 33,"), "{text}");
    assert!(text.contains("definitions: ["), "{text}");

    let loaded = file::load(&path).unwrap();
    assert_eq!(loaded, p);
    assert_eq!(loaded.definitions.len(), 1);
    let view = loaded.surface_view(device).unwrap();
    // The instance keeps the Target Path and the current values...
    assert_eq!(view.instance.path.as_str(), "/strings");
    assert_eq!(
        view.value(&EntryKey("gain".into()), &FieldKey("f1".into())),
        Some(0.75)
    );
    assert_eq!(
        view.value(&EntryKey("note".into()), &FieldKey("f1".into())),
        Some(60.0)
    );
    // ...and the registry the entries, without values.
    let definition = loaded.definitions.get(view.instance.definition).unwrap();
    assert_eq!(definition.name, "Control Surface");
    assert_eq!(
        definition
            .parameters
            .iter()
            .map(|e| &e.key.0)
            .collect::<Vec<_>>(),
        ["gain"]
    );
    assert_eq!(
        definition
            .events
            .iter()
            .map(|e| &e.key.0)
            .collect::<Vec<_>>(),
        ["note"]
    );
    // A second save writes the same bytes.
    file::save(&path, &loaded).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
}

fn project() -> Project {
    let p = Project {
        tracks: vec![
            Track::new(TrackId(1), "One", 0),
            Track::new(TrackId(2), "Two", 0),
        ],
        ..Project::default()
    };
    p.validate().unwrap();
    p
}

fn add_surface(p: &mut Project, track: TrackId) -> DeviceId {
    edit::apply(
        p,
        ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Surface,
            at: None,
        },
    )
    .unwrap();
    p.track(track).unwrap().devices.last().unwrap().id
}

fn definition(p: &Project, device: DeviceId) -> DefinitionId {
    p.device(device).unwrap().1.definition_id().unwrap()
}

#[test]
fn adding_a_surface_creates_a_definition_of_its_own() {
    let mut p = project();
    assert!(p.definitions.is_empty());
    let first = add_surface(&mut p, TrackId(1));
    let second = add_surface(&mut p, TrackId(2));
    let third = add_surface(&mut p, TrackId(2));
    let ids = [first, second, third].map(|device| definition(&p, device));
    assert!(ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2]);
    assert_eq!(p.definitions.len(), 3);
    for id in ids {
        let data = p.definitions.get(id).unwrap();
        assert_eq!(data.name, "Control Surface");
        assert!(data.events.is_empty() && data.parameters.is_empty());
    }
    p.validate().unwrap();
}

#[test]
fn editing_a_copied_surface_leaves_its_source_unchanged() {
    let mut p = project();
    let source = add_surface(&mut p, TrackId(1));
    change(
        &mut p,
        source,
        DefinitionEdit::AddEvent {
            path: OscAddress::Relative("/cue".into()),
            name: "Cue".into(),
        },
    );
    edit::apply(
        &mut p,
        ProjectEdit::DuplicateDevices {
            devices: vec![source],
        },
    )
    .unwrap();
    let copy = p.tracks[0].devices.last().unwrap().id;
    let pasted = {
        let device = p.device(source).unwrap().1.clone();
        let definitions = p.definitions.used_by([&device]);
        edit::apply(
            &mut p,
            ProjectEdit::PasteDevices {
                track: TrackId(2),
                definitions,
                devices: vec![device],
                at: None,
            },
        )
        .unwrap();
        p.tracks[1].devices.last().unwrap().id
    };
    let before = p.definition_of(source).unwrap().clone();
    for device in [copy, pasted] {
        assert_ne!(definition(&p, device), definition(&p, source));
        change(
            &mut p,
            device,
            DefinitionEdit::AddParameter {
                path: OscAddress::Relative(format!("/level/{}", device.0)),
                name: "Level".into(),
            },
        );
        assert_eq!(p.definition_of(device).unwrap().parameters.len(), 1);
    }
    assert_eq!(p.definition_of(source).unwrap(), &before);
    assert!(p.definition_of(source).unwrap().parameters.is_empty());
    p.validate().unwrap();
}

#[test]
fn removing_the_last_user_removes_the_definition_and_undo_brings_it_back() {
    let mut p = project();
    let kept = add_surface(&mut p, TrackId(1));
    let removed = add_surface(&mut p, TrackId(2));
    let gone = definition(&p, removed);
    let mut engine = Engine::new(p).unwrap();
    let before = engine.project().clone();
    engine
        .execute(Command::Edit(ProjectEdit::RemoveDevices {
            devices: vec![removed],
        }))
        .unwrap();
    let p = engine.project();
    assert!(p.definitions.get(gone).is_none());
    assert!(p.definitions.get(definition(p, kept)).is_some());
    assert_eq!(p.definitions.len(), 1);
    // Removing the track that holds the other Surface empties the registry.
    engine
        .execute(Command::Edit(ProjectEdit::RemoveTracks {
            tracks: vec![TrackId(1)],
        }))
        .unwrap();
    assert!(engine.project().definitions.is_empty());
    engine.execute(Command::Undo).unwrap();
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &before);
}

#[test]
fn a_pasted_track_gives_its_surface_a_definition_of_its_own() {
    let mut p = project();
    let source = add_surface(&mut p, TrackId(1));
    change(
        &mut p,
        source,
        DefinitionEdit::AddEvent {
            path: OscAddress::Relative("/cue".into()),
            name: "Cue".into(),
        },
    );
    let track = p.track(TrackId(1)).unwrap().clone();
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
    let pasted = p.tracks.last().unwrap().devices[0].id;
    assert_ne!(pasted, source);
    assert_ne!(definition(&p, pasted), definition(&p, source));
    assert_eq!(
        p.definition_of(pasted).unwrap().events,
        p.definition_of(source).unwrap().events
    );
    assert_eq!(p.definitions.len(), 2);
    p.validate().unwrap();
}

/// Two tracks of one slot each, the first with a Surface holding an event `cue` (one Float,
/// current 3) and a parameter `gain` (current 0.75), and a clip playing `cue` and automating
/// `gain`.
fn clip_with_values() -> (Project, EventRef) {
    let mut p = Project {
        tracks: vec![
            Track::new(TrackId(1), "One", 1),
            Track::new(TrackId(2), "Two", 1),
        ],
        scenes: vec![Scene {
            id: SceneId(1),
            name: "Scene".into(),
            follow_actions: Default::default(),
            tempo: None,
            time_signature: None,
        }],
        ..Project::default()
    };
    let hit = p.tracks[0].hit(
        &mut p.definitions,
        BeatTime::ZERO,
        OscAddress::Relative("/cue".into()),
        vec![OscArgument::Float(0.0)],
        || DeviceId(1),
    );
    change(
        &mut p,
        DeviceId(1),
        DefinitionEdit::AddParameter {
            path: OscAddress::Relative("/gain".into()),
            name: "Gain".into(),
        },
    );
    let values = &mut p.tracks[0].devices[0].surface_mut().unwrap().values;
    values.set_number(
        &hit.definition.event().unwrap().key,
        &FieldKey("f1".into()),
        3.0,
    );
    values.set_number(&EntryKey("gain".into()), &FieldKey("f1".into()), 0.75);
    let mut clip = Clip::new(ClipId(1), "Clip", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.lanes = vec![
        Lane::Events(EventLane {
            definition: hit.definition.event().unwrap().clone(),
        }),
        Lane::Envelope(AutomationEnvelope {
            target: ArgumentRef {
                device: DeviceRef::Chain(DeviceId(1)),
                parameter: ParameterKey("gain".into()),
                field: FieldKey("f1".into()),
            },
            points: vec![],
            region: None,
        }),
    ];
    let reference = hit.definition.clone();
    clip.events = vec![hit];
    p.tracks[0].slots[0].clip = Some(clip);
    p.validate().unwrap();
    (p, reference.event().unwrap().clone())
}

#[test]
fn a_clip_moved_to_another_track_brings_its_surfaces_current_values() {
    let (mut p, _) = clip_with_values();
    edit::apply(
        &mut p,
        ProjectEdit::MoveClip {
            from: (TrackId(1), 0),
            to: (TrackId(2), 0),
        },
    )
    .unwrap();
    let track = p.track(TrackId(2)).unwrap();
    let clip = track.slots[0].clip.as_ref().unwrap();
    let event = clip.lane_refs()[0].clone();
    let surface = p.surface_view(event.device).unwrap();
    assert_eq!(surface.value(&event.key, &FieldKey("f1".into())), Some(3.0));
    let parameter = &clip.lanes.iter().find_map(Lane::envelope).unwrap().target;
    assert_eq!(parameter.device, DeviceRef::Chain(event.device));
    assert_eq!(
        surface.value(&EntryKey(parameter.parameter.0.clone()), &parameter.field),
        Some(0.75)
    );
}

/// An edit to a Surface's instance (its Target Path, an event's current value) writes the track
/// and leaves the definition shared with the snapshot before it: nothing copies it.
#[test]
fn an_instance_edit_copies_no_definition() {
    let (mut p, _, device) = fixture();
    let id = definition(&p, device);
    for edit in [
        SurfaceEdit::SetPath("/violas".into()),
        SurfaceEdit::SetFieldValue {
            entry: EntryKey("note".into()),
            field: FieldKey("f1".into()),
            value: OscArgument::Float(62.0),
        },
    ] {
        let before = p.clone();
        instance_edit(&mut p, device, edit.clone());
        assert_ne!(p, before, "{edit:?} changed nothing");
        assert!(
            p.definitions
                .get(id)
                .unwrap()
                .ptr_eq(before.definitions.get(id).unwrap()),
            "{edit:?} copied the definition"
        );
    }
}

/// An edit that changes only a definition's entries (names, paths, send mode, an argument's
/// name, default or threshold) copies the definition alone: the track holding the Surface, whose
/// values don't change, and every other track, clips with envelopes included, stay shared.
/// Removing a Surface copies only its own track.
#[test]
fn a_definition_edit_copies_no_track_it_leaves_unchanged() {
    let (mut p, _) = clip_with_values();
    let device = add_surface(&mut p, TrackId(2));
    change(
        &mut p,
        device,
        DefinitionEdit::AddParameter {
            path: OscAddress::Relative("/level".into()),
            name: "Level".into(),
        },
    );
    let (key, field) = (EntryKey("level".into()), FieldKey("f1".into()));
    for edit in [
        DefinitionEdit::SetName {
            key: key.clone(),
            name: "Master".into(),
        },
        DefinitionEdit::SetEntryPath {
            key: key.clone(),
            path: OscAddress::Relative("/master".into()),
        },
        DefinitionEdit::SetParameterSendMode {
            key: key.clone(),
            mode: SendMode::OnRelease,
        },
        DefinitionEdit::SetFieldName {
            entry: key.clone(),
            field: field.clone(),
            name: "dB".into(),
        },
        DefinitionEdit::SetFieldDefault {
            entry: key.clone(),
            field: field.clone(),
            default: OscArgument::Float(0.5),
        },
        DefinitionEdit::SetFieldThreshold {
            entry: key.clone(),
            field: field.clone(),
            threshold: 0.25,
        },
    ] {
        let before = p.clone();
        change(&mut p, device, edit.clone());
        assert_ne!(p, before, "{edit:?} changed nothing");
        for (now, then) in p.tracks.iter().zip(&before.tracks) {
            assert!(now.ptr_eq(then), "{edit:?} copied track {:?}", now.id);
        }
    }
    let before = p.clone();
    edit::apply(
        &mut p,
        ProjectEdit::RemoveDevices {
            devices: vec![device],
        },
    )
    .unwrap();
    assert!(
        p.tracks[0].ptr_eq(&before.tracks[0]),
        "removing a device copied another track"
    );
}

/// A definition's id is never given to another: removing the newest definition and adding a
/// Surface gives the new one a fresh id, not the removed one's.
#[test]
fn a_removed_definitions_id_is_not_reused() {
    let mut p = project();
    add_surface(&mut p, TrackId(1));
    let removed = add_surface(&mut p, TrackId(2));
    let gone = definition(&p, removed);
    edit::apply(
        &mut p,
        ProjectEdit::RemoveDevices {
            devices: vec![removed],
        },
    )
    .unwrap();
    assert!(p.definitions.get(gone).is_none());
    let added = add_surface(&mut p, TrackId(2));
    assert_ne!(definition(&p, added), gone);
    assert!(definition(&p, added).0 > gone.0);
}

/// The same of a device's id. What was given out is never stored: the file is the one the set would
/// save had the device never been, and a set loaded from it counts from the highest id it holds.
#[test]
fn a_removed_devices_id_is_not_reused_and_the_file_says_nothing_of_it() {
    let mut p = project();
    let kept = add_surface(&mut p, TrackId(1));
    let (before, after) = (scratch("before.qtable"), scratch("after.qtable"));
    file::save(&before, &p).unwrap();
    let unedited = p.clone();
    let removed = add_surface(&mut p, TrackId(2));
    let remove = ProjectEdit::RemoveDevices {
        devices: vec![removed],
    };
    edit::apply(&mut p, remove).unwrap();
    assert_eq!(p.next_device_id(), DeviceId(removed.0 + 1));
    assert_eq!(p, unedited, "the counter is no change to the set");
    file::save(&after, &p).unwrap();
    assert_eq!(
        fs::read_to_string(&after).unwrap(),
        fs::read_to_string(&before).unwrap()
    );
    let loaded = file::load(&after).unwrap();
    assert_eq!(loaded.next_device_id(), DeviceId(kept.0 + 1));
}

/// One track whose Surface uses a definition with a Float event `cue` and a Text event `say`,
/// its values held as the definition's controls use them.
fn valid_registry() -> Project {
    let mut float = FieldDef::new(FieldKey("f1".into()), FieldType::Float, false);
    float.range = Some([0.0, 10.0]);
    let mut text = FieldDef::new(FieldKey("f1".into()), FieldType::String, false);
    text.control = Control::Text;
    let event = |key: &str, field: FieldDef| EventDef {
        key: EntryKey(key.into()),
        name: String::new(),
        path: OscAddress::Relative(format!("/{key}")),
        fields: vec![field],
        description: String::new(),
        source: None,
        trigger_encoding: Default::default(),
    };
    let mut definition = DefinitionData::new(DefinitionId(0), "Target");
    definition.events = vec![event("cue", float), event("say", text)];
    let mut definitions = Definitions::default();
    let mut instance = SurfaceDevice::new(definitions.add(definition));
    instance
        .values
        .set_number(&EntryKey("cue".into()), &FieldKey("f1".into()), 3.0);
    instance.values.set(
        &EntryKey("say".into()),
        &FieldKey("f1".into()),
        CurrentValue::Text("hello".into()),
    );
    let mut track = Track::new(TrackId(1), "One", 0);
    track
        .devices
        .push(Device::new(DeviceId(1), DeviceKind::Surface(instance)));
    let p = Project {
        tracks: vec![track],
        definitions,
        ..Project::default()
    };
    p.validate().unwrap();
    p
}

fn refused(p: &Project, message: &str) {
    let error = p.validate().unwrap_err();
    assert!(
        error.0.contains(message),
        "{error:?} does not say {message:?}"
    );
}

fn instance(p: &mut Project) -> &mut SurfaceDevice {
    p.tracks[0].devices[0].surface_mut().unwrap()
}

#[test]
fn the_registry_refuses_a_definition_no_surface_uses() {
    let mut p = valid_registry();
    p.definitions
        .add(DefinitionData::new(DefinitionId(0), "Orphan"));
    refused(&p, "every definition must be used by a Surface");
}

#[test]
fn the_registry_refuses_a_surface_whose_definition_is_missing() {
    let mut p = valid_registry();
    p.definitions = Definitions::default();
    refused(&p, "a Surface uses a definition the set doesn't have");
}

#[test]
fn the_registry_refuses_duplicate_or_out_of_order_ids() {
    // A second Surface on a second definition, so neither definition is an orphan.
    let mut p = valid_registry();
    let second = p
        .definitions
        .add(DefinitionData::new(DefinitionId(0), "Second"));
    let device = Device::new(DeviceId(2), DeviceKind::Surface(SurfaceDevice::new(second)));
    p.tracks[0].devices.push(device);
    p.validate().unwrap();
    for ids in [[1, 1], [3, 2]] {
        let mut q = p.clone();
        for (id, set) in [DefinitionId(1), second].into_iter().zip(ids) {
            q.definitions.get_mut(id).unwrap().id = DefinitionId(set);
        }
        refused(&q, "definitions must be unique and in id order");
    }
}

#[test]
fn a_surface_refuses_a_value_its_definition_has_no_place_for() {
    let mut p = valid_registry();
    instance(&mut p)
        .values
        .set_number(&EntryKey("ghost".into()), &FieldKey("f1".into()), 1.0);
    refused(&p, "a value for an entry its definition lacks");

    let mut p = valid_registry();
    instance(&mut p)
        .values
        .set_number(&EntryKey("cue".into()), &FieldKey("f9".into()), 1.0);
    refused(&p, "a value for an argument its definition lacks");
}

#[test]
fn a_surface_refuses_a_value_of_the_wrong_kind_for_its_control() {
    let mut p = valid_registry();
    instance(&mut p).values.set(
        &EntryKey("cue".into()),
        &FieldKey("f1".into()),
        CurrentValue::Text("3".into()),
    );
    refused(&p, "holds the current value its control uses");

    let mut p = valid_registry();
    instance(&mut p)
        .values
        .set_number(&EntryKey("say".into()), &FieldKey("f1".into()), 1.0);
    refused(&p, "holds the current value its control uses");
}

#[test]
fn an_argument_with_no_value_reads_as_its_default() {
    let mut p = valid_registry();
    instance(&mut p)
        .values
        .remove(&EntryKey("cue".into()), &FieldKey("f1".into()));
    p.validate().unwrap();
    let surface = p.surface_view(DeviceId(1)).unwrap();
    let cue = surface.event(&EntryKey("cue".into())).unwrap();
    assert_eq!(
        surface.current_argument(&cue.key, &cue.fields[0]),
        OscArgument::Float(0.0)
    );
}

/// Duplicating a Surface copies its instance whole: the copy keeps the Target Path and the
/// current values, on a definition of its own.
#[test]
fn a_duplicated_surface_keeps_its_path_and_values() {
    let (mut p, track, device) = fixture();
    edit::apply(
        &mut p,
        ProjectEdit::DuplicateDevices {
            devices: vec![device],
        },
    )
    .unwrap();
    let copy = p.track(track).unwrap().devices.last().unwrap().id;
    assert_ne!(copy, device);
    assert_ne!(definition(&p, copy), definition(&p, device));
    let (source, duplicate) = (
        p.surface_view(device).unwrap(),
        p.surface_view(copy).unwrap(),
    );
    assert_eq!(duplicate.instance.path, source.instance.path);
    assert_eq!(duplicate.instance.values, source.instance.values);
    assert_eq!(
        duplicate.value(&EntryKey("gain".into()), &FieldKey("f1".into())),
        Some(0.75)
    );
}
