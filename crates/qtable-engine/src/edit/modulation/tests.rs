use super::super::{DefinitionEdit, EnvelopeEdit, MappingEdit, ProjectEdit, apply};
use super::*;

const TRACK: TrackId = TrackId(1);
const OTHER: TrackId = TrackId(2);

/// Tracks 1 and 2, each with a Surface that holds a Float from 0 to 1 and an Int from 0 to 100, and a
/// clip in each first slot.
fn set() -> Project {
    let mut project = Project::default();
    edit(
        &mut project,
        ProjectEdit::AddScene {
            at: 0,
            name: "1".into(),
        },
    );
    for (track, name) in [(TRACK, "one"), (OTHER, "two")] {
        edit(&mut project, ProjectEdit::AddTrack { name: name.into() });
        assert_eq!(project.tracks.last().unwrap().id, track);
        let device = project.next_device_id();
        let mut surface = Vec::new();
        for (key, kind, most) in [
            ("level", FieldType::Float, 1.0),
            ("count", FieldType::Int, 100.0),
        ] {
            let mut field = FieldDef::new(FieldKey("value".into()), kind, true);
            field.range = Some([0.0, most]);
            surface.push(ParameterDef {
                key: EntryKey(key.into()),
                name: String::new(),
                path: OscAddress::Relative(format!("/{key}")),
                send_mode: SendMode::Continuous,
                fields: vec![field],
                description: String::new(),
                source: None,
            });
        }
        let mut tracks = project.tracks.iter_mut();
        let found = tracks.find(|t| t.id == track).unwrap();
        let found = found.first_surface_mut_or_insert(&mut project.definitions, || device);
        found.into_definition().parameters = surface;
        project.seed_values();
        let end = BeatTime(3840);
        edit(
            &mut project,
            ProjectEdit::CreateClip {
                track,
                slot: 0,
                length: end,
            },
        );
    }
    project.validate().unwrap();
    project
}

#[track_caller]
fn edit(project: &mut Project, edit: ProjectEdit) -> EditReport {
    apply(project, edit).unwrap()
}

/// `key` of the first Surface on `track`.
fn number(project: &Project, track: TrackId, key: &str) -> FieldRef {
    let mut devices = project.track(track).unwrap().devices.iter();
    let device = devices.find(|d| d.is_surface()).unwrap().id;
    FieldRef {
        parameter: ParameterRef {
            track,
            device: DeviceRef::Chain(device),
            key: ParameterKey(key.into()),
        },
        field: FieldKey("value".into()),
    }
}

fn new_lfo(project: &mut Project, target: FieldRef) -> DeviceId {
    let before: Vec<_> = project.modulators().map(|(_, d)| d.id).collect();
    edit(
        project,
        ProjectEdit::AddModulator {
            target,
            kind: NewDevice::Lfo,
        },
    );
    let mut all = project.modulators().map(|(_, d)| d.id);
    all.find(|id| !before.contains(id)).unwrap()
}

fn rows(project: &Project, device: DeviceId) -> &[ModulationRow] {
    project.device(device).unwrap().1.kind.modulation()
}

fn depth(project: &Project, device: DeviceId, row: usize) -> FieldRef {
    FieldRef {
        parameter: ParameterRef {
            track: project.device(device).unwrap().0.id,
            device: DeviceRef::Chain(device),
            key: rows(project, device)[row].depth_key(),
        },
        field: FieldKey("value".into()),
    }
}

fn argument(field: &FieldRef) -> ArgumentRef {
    ArgumentRef {
        device: field.parameter.device,
        parameter: field.parameter.key.clone(),
        field: field.field.clone(),
    }
}

fn lane(project: &mut Project, field: &FieldRef, points: &[(u64, f64)]) {
    let (track, slot, target) = (field.parameter.track, 0, argument(field));
    let points = points
        .iter()
        .map(|&(at, value)| Breakpoint::new(BeatTime(at), value))
        .collect();
    for change in [
        EnvelopeEdit::Add {
            target: target.clone(),
        },
        EnvelopeEdit::SetPoints { target, points },
    ] {
        edit(
            project,
            ProjectEdit::EditEnvelope {
                track,
                slot,
                edit: change,
            },
        );
    }
}

fn lanes(project: &Project, track: TrackId) -> usize {
    project.clip(track, 0).unwrap().lanes.len()
}

#[test]
fn a_new_lfo_lands_straight_after_the_controls_device_with_a_row_on_it() {
    let mut project = set();
    edit(
        &mut project,
        ProjectEdit::AddDevice {
            track: TRACK,
            kind: NewDevice::Monitor,
            at: None,
        },
    );
    let level = number(&project, TRACK, "level");
    let lfo = new_lfo(&mut project, level.clone());
    let names: Vec<_> = project.tracks[0]
        .devices
        .iter()
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(names[1..], ["LFO", "Monitor"], "{names:?}");
    let [row] = rows(&project, lfo) else { panic!() };
    assert_eq!((&row.target, row.depth, row.on), (&level, 0.25, true));
    // A second one goes before it, and both move the control.
    let second = new_lfo(&mut project, level);
    assert_eq!(project.tracks[0].devices[1].id, second);
}

/// Clip time counts from a launch, which no Output has.
#[test]
fn an_lfo_where_no_clip_plays_starts_in_set_time() {
    let mut project = set();
    let main = project.main.id;
    let sync = |project: &Project, track: TrackId| {
        let device = project.track(track).unwrap().devices.last().unwrap();
        let DeviceKind::Lfo(lfo) = &device.kind else {
            panic!()
        };
        lfo.sync
    };
    for (track, starts) in [(TRACK, LfoSync::Clip), (main, LfoSync::Set)] {
        edit(
            &mut project,
            ProjectEdit::AddDevice {
                track,
                kind: NewDevice::Lfo,
                at: None,
            },
        );
        assert_eq!(sync(&project, track), starts);
    }
}

#[test]
fn a_row_joins_any_number_in_the_set_once() {
    let mut project = set();
    let (level, count) = (
        number(&project, TRACK, "level"),
        number(&project, OTHER, "count"),
    );
    let lfo = new_lfo(&mut project, level.clone());
    let add = |target: &FieldRef| ProjectEdit::EditModulation {
        device: lfo,
        edit: ModulationEdit::AddRow(target.clone()),
    };
    edit(&mut project, add(&count));
    let ids: Vec<_> = rows(&project, lfo)
        .iter()
        .map(|row| (row.id, row.depth))
        .collect();
    assert_eq!(ids, [(1, 0.25), (2, 25.0)]);
    // Not twice, not a switch, not a modulator's own number, not what isn't there.
    let on = FieldRef {
        parameter: ParameterRef {
            key: ParameterKey(DEVICE_ON.into()),
            ..level.parameter.clone()
        },
        field: FieldKey(DEVICE_ON_FIELD.into()),
    };
    let own = depth(&project, lfo, 0);
    let gone = number(&project, TRACK, "gone");
    for refused in [&level, &on, &own, &gone] {
        assert!(apply(&mut project, add(refused)).is_err(), "{refused:?}");
    }
    let set = ModulationEdit::SetRow {
        row: 2,
        polarity: Polarity::OneWay,
        curve: 0.5,
        on: false,
    };
    edit(
        &mut project,
        ProjectEdit::EditModulation {
            device: lfo,
            edit: set,
        },
    );
    let row = &rows(&project, lfo)[1];
    assert_eq!(
        (row.polarity, row.curve, row.on, row.depth),
        (Polarity::OneWay, 0.5, false, 25.0)
    );
}

#[test]
fn many_numbers_join_as_one_edit_or_not_at_all() {
    use crate::engine::{Command, Engine};
    let mut project = set();
    let level = number(&project, TRACK, "level");
    let lfo = new_lfo(&mut project, level.clone());
    let far = ["level", "count"].map(|key| number(&project, OTHER, key));
    let join = |targets: Vec<FieldRef>| ProjectEdit::EditModulation {
        device: lfo,
        edit: ModulationEdit::AddRows(targets),
    };
    // One it moves already spoils them all.
    let refused = join(vec![far[0].clone(), level]);
    assert!(apply(&mut project, refused).is_err());
    assert_eq!(rows(&project, lfo).len(), 1);
    let mut engine = Engine::new(project).unwrap();
    engine.execute(Command::Edit(join(far.to_vec()))).unwrap();
    let ids: Vec<_> = (rows(engine.project(), lfo).iter())
        .map(|row| (row.id, row.depth))
        .collect();
    assert_eq!(ids, [(1, 0.25), (2, 0.25), (3, 25.0)]);
    engine.execute(Command::Undo).unwrap();
    assert_eq!(rows(engine.project(), lfo).len(), 1);
}

/// What a list offers is what the edit takes, on every device and under the name the number goes by.
#[test]
fn the_numbers_a_device_offers_are_those_a_row_takes() {
    let mut project = set();
    let level = number(&project, TRACK, "level");
    new_lfo(&mut project, level);
    for track in project.every_strip() {
        for device in &track.devices {
            let offered = project.modulation_targets(track, device);
            let taken: Vec<_> = (track.fields(&project.definitions))
                .filter(|field| field.parameter.device == DeviceRef::Chain(device.id))
                .filter(|field| project.is_modulation_target(field))
                .collect();
            assert!(offered.iter().map(|(field, _)| field).eq(&taken));
            for (field, name) in &offered {
                let info = track.argument_info(&project.definitions, &argument(field));
                assert_eq!(*name, info.unwrap().name());
            }
        }
    }
    let track = &project.tracks[0];
    let offers = |device: &Device| project.modulation_targets(track, device).len();
    assert_eq!(track.devices.iter().map(offers).collect::<Vec<_>>(), [2, 0]);
}

/// The rows, and with them the lanes and the mappings of their Depths.
#[test]
fn what_takes_a_control_away_takes_its_rows() {
    let mut project = set();
    let (near, far) = (
        number(&project, TRACK, "level"),
        number(&project, OTHER, "level"),
    );
    let lfo = new_lfo(&mut project, far.clone());
    let add = ModulationEdit::AddRow(near);
    edit(
        &mut project,
        ProjectEdit::EditModulation {
            device: lfo,
            edit: add,
        },
    );
    let lost = depth(&project, lfo, 0);
    // The LFO sits beside the control it moves; its Depth's lane is on that track.
    lane(&mut project, &lost, &[(0, 0.5)]);
    edit(
        &mut project,
        ProjectEdit::EditMapping(MappingEdit::Add {
            source: Source::Midi(MidiSource {
                channel: 1,
                message: MidiMessage::Cc(7),
            }),
            control: ControlRef::Argument(lost.clone()),
            min: 0.0,
            max: 1.0,
        }),
    );
    assert_eq!((lanes(&project, OTHER), project.mappings.len()), (1, 1));
    let DeviceRef::Chain(surface) = far.parameter.device;
    let definition = project.device(surface).unwrap().1.definition_id().unwrap();
    let keys = vec![EntryKey("level".into())];
    for remove in [
        ProjectEdit::EditDefinition {
            definition,
            edit: DefinitionEdit::RemoveEntries { keys },
        },
        ProjectEdit::RemoveDevices {
            devices: vec![surface],
        },
    ] {
        let mut project = project.clone();
        edit(&mut project, remove);
        let [row] = rows(&project, lfo) else {
            panic!("one row stays")
        };
        assert_eq!(row.id, 2);
        assert_eq!((lanes(&project, OTHER), project.mappings.len()), (0, 0));
        project.validate().unwrap();
    }
    // The LFO on another track than the one that goes.
    let mut project = set();
    let near = number(&project, TRACK, "level");
    let lfo = new_lfo(&mut project, near);
    let far = ModulationEdit::AddRow(number(&project, OTHER, "level"));
    edit(
        &mut project,
        ProjectEdit::EditModulation {
            device: lfo,
            edit: far,
        },
    );
    let lost = depth(&project, lfo, 1);
    lane(&mut project, &lost, &[(0, 0.5)]);
    edit(
        &mut project,
        ProjectEdit::RemoveTracks {
            tracks: vec![OTHER],
        },
    );
    assert_eq!(rows(&project, lfo).len(), 1);
    assert_eq!(lanes(&project, TRACK), 0);
}

/// Whichever way it arrives, a new LFO has the lowest number free on its track, in its own name, and keeps it.
#[test]
fn a_new_lfo_is_numbered_when_it_is_made_and_keeps_its_name() {
    let names = |project: &Project, track: TrackId| -> Vec<String> {
        let mut all: Vec<_> = (project.modulators())
            .filter(|(on, _)| on.id == track)
            .map(|(_, device)| (device.id, device.name.clone()))
            .collect();
        all.sort_by_key(|(id, _)| id.0);
        all.into_iter().map(|(_, name)| name).collect()
    };
    let mut project = set();
    let level = number(&project, TRACK, "level");
    let add = |track| ProjectEdit::AddDevice {
        track,
        kind: NewDevice::Lfo,
        at: None,
    };
    // From a control's menu, from the Browser, and as a duplicate.
    let first = new_lfo(&mut project, level.clone());
    let second = new_lfo(&mut project, level);
    edit(&mut project, add(TRACK));
    let devices = vec![first, second];
    edit(&mut project, ProjectEdit::DuplicateDevices { devices });
    let five = ["LFO", "LFO 2", "LFO 3", "LFO 4", "LFO 5"];
    assert_eq!(names(&project, TRACK), five);
    // Another track counts its own.
    edit(&mut project, add(OTHER));
    assert_eq!(names(&project, OTHER), ["LFO"]);
    // One that goes leaves the others' names, and its number to the next.
    let devices = vec![second];
    edit(&mut project, ProjectEdit::RemoveDevices { devices });
    assert_eq!(names(&project, TRACK), ["LFO", "LFO 3", "LFO 4", "LFO 5"]);
    edit(&mut project, add(TRACK));
    let filled = ["LFO", "LFO 3", "LFO 4", "LFO 5", "LFO 2"];
    assert_eq!(names(&project, TRACK), filled);
    // Pasted, a numbered one is numbered anew; a name somebody typed stays, twice over too.
    let copy = |project: &Project, name: &str| {
        let mut device = project.device(first).unwrap().1.clone();
        device.name = name.into();
        ProjectEdit::PasteDevices {
            track: OTHER,
            devices: vec![device],
            definitions: Default::default(),
            at: None,
        }
    };
    for name in ["LFO 7", "Sway", "Sway", "LFO slow", "LFO +2"] {
        let paste = copy(&project, name);
        edit(&mut project, paste);
    }
    let kept = ["LFO", "LFO 2", "Sway", "Sway", "LFO slow", "LFO +2"];
    assert_eq!(names(&project, OTHER), kept);
    project.validate().unwrap();
}

/// Whether the slider goes by itself or with its device, and whatever hung on the row's Depth.
#[test]
fn deleting_the_slider_and_undoing_brings_its_row_back() {
    use crate::engine::{Command, Engine};
    let mut project = set();
    let level = number(&project, OTHER, "level");
    let count = number(&project, OTHER, "count");
    let lfo = new_lfo(&mut project, level.clone());
    let settings = ModulationEdit::SetRow {
        row: 1,
        polarity: Polarity::OneWay,
        curve: 0.5,
        on: false,
    };
    for change in [ModulationEdit::AddRow(count), settings] {
        edit(
            &mut project,
            ProjectEdit::EditModulation {
                device: lfo,
                edit: change,
            },
        );
    }
    let moved = depth(&project, lfo, 0);
    lane(&mut project, &moved, &[(0, 0.5)]);
    let DeviceRef::Chain(surface) = level.parameter.device;
    let definition = project.device(surface).unwrap().1.definition_id().unwrap();
    let keys = vec![EntryKey("level".into())];
    let slider = ProjectEdit::EditDefinition {
        definition,
        edit: DefinitionEdit::RemoveEntries { keys },
    };
    let its_device = ProjectEdit::RemoveDevices {
        devices: vec![surface],
    };
    let mut engine = Engine::new(project).unwrap();
    let before = rows(engine.project(), lfo).to_vec();
    for (remove, left) in [(slider, 1), (its_device, 0)] {
        let report = engine.execute(Command::Edit(remove)).unwrap();
        assert_eq!(rows(engine.project(), lfo).len(), left);
        assert_eq!(report.removed_modulations, before.len() - left);
        assert_eq!(lanes(engine.project(), OTHER), 0);
        engine.execute(Command::Undo).unwrap();
        assert_eq!(rows(engine.project(), lfo), before);
        assert_eq!(lanes(engine.project(), OTHER), 1);
        engine.execute(Command::Redo).unwrap();
        assert_eq!(rows(engine.project(), lfo).len(), left);
        engine.execute(Command::Undo).unwrap();
    }
}

/// A row on a control that becomes a switch moves nothing and stays, since it may be changed back.
#[test]
fn a_row_stays_on_a_control_it_cannot_move() {
    let mut project = set();
    let level = number(&project, TRACK, "level");
    let lfo = new_lfo(&mut project, level.clone());
    let DeviceRef::Chain(surface) = level.parameter.device;
    project.definition_of_mut(surface).unwrap().parameters[0].fields[0].control = Control::Toggle;
    let rename = ProjectEdit::RenameTrack {
        track: TRACK,
        name: "x".into(),
    };
    edit(&mut project, rename);
    assert_eq!(rows(&project, lfo).len(), 1);
    assert!(!project.is_modulation_target(&level));
}

#[test]
fn a_depth_and_its_lane_are_held_to_the_controls_new_range() {
    let mut project = set();
    let count = number(&project, TRACK, "count");
    let lfo = new_lfo(&mut project, count.clone());
    let own = depth(&project, lfo, 0);
    project
        .set_parameter_values(&own.parameter, vec![(own.field.clone(), -80.0)])
        .unwrap();
    lane(&mut project, &own, &[(0, -90.0), (960, 10.0)]);
    let DeviceRef::Chain(surface) = count.parameter.device;
    let definition = project.device(surface).unwrap().1.definition_id().unwrap();
    edit(
        &mut project,
        ProjectEdit::EditDefinition {
            definition,
            edit: DefinitionEdit::SetFieldRange {
                entry: EntryKey("count".into()),
                field: FieldKey("value".into()),
                range: Some([0.0, 20.0]),
            },
        },
    );
    assert_eq!(rows(&project, lfo)[0].depth, -20.0);
    let clip = project.clip(TRACK, 0).unwrap();
    let points: Vec<_> = clip.lanes[0]
        .envelope()
        .unwrap()
        .points
        .iter()
        .map(|p| p.value)
        .collect();
    assert_eq!(points, [-20.0, 10.0]);
    project.validate().unwrap();
}

/// Copied with what it moves, it moves the copies; copied alone, the same controls.
#[test]
fn a_copy_moves_what_was_copied_with_it() {
    let mut project = set();
    let level = number(&project, TRACK, "level");
    let lfo = new_lfo(&mut project, level.clone());
    let far = number(&project, OTHER, "level");
    let add = ModulationEdit::AddRow(far.clone());
    edit(
        &mut project,
        ProjectEdit::EditModulation {
            device: lfo,
            edit: add,
        },
    );
    let targets = |project: &Project, lfo| -> Vec<FieldRef> {
        rows(project, lfo)
            .iter()
            .map(|row| row.target.clone())
            .collect()
    };
    let copy = |project: &Project| {
        let mut all = project
            .modulators()
            .map(|(track, device)| (track.id, device.id));
        all.find(|(_, id)| *id != lfo).unwrap()
    };
    let DeviceRef::Chain(surface) = level.parameter.device;
    let devices = |devices: &[DeviceId]| ProjectEdit::DuplicateDevices {
        devices: devices.to_vec(),
    };
    // The LFO alone.
    let mut alone = project.clone();
    edit(&mut alone, devices(&[lfo]));
    let (_, new) = copy(&alone);
    assert_eq!(targets(&alone, new), [level.clone(), far.clone()]);
    // With the control's device.
    let mut both = project.clone();
    edit(&mut both, devices(&[surface, lfo]));
    let (_, new) = copy(&both);
    let [own, other] = &targets(&both, new)[..] else {
        panic!()
    };
    assert_eq!(other, &far);
    assert_ne!(own, &level);
    assert!(both.contains_field(own));
    assert_eq!(
        targets(&both, lfo),
        [level.clone(), far.clone()],
        "the source stays"
    );
    // Its track, and then both tracks at once.
    for tracks in [vec![TRACK], vec![TRACK, OTHER]] {
        let mut pasted = project.clone();
        let copied: Vec<_> = tracks
            .iter()
            .map(|&id| project.track(id).unwrap().clone())
            .collect();
        let definitions = project
            .definitions
            .used_by(copied.iter().flat_map(|t| &t.devices));
        edit(
            &mut pasted,
            ProjectEdit::PasteTracks {
                tracks: copied,
                definitions,
                before: None,
                group: None,
            },
        );
        let (track, new) = copy(&pasted);
        let [own, other] = &targets(&pasted, new)[..] else {
            panic!()
        };
        assert_eq!(own.parameter.track, track);
        assert!(pasted.contains_field(own) && pasted.contains_field(other));
        assert_eq!(*other == far, tracks.len() == 1);
        pasted.validate().unwrap();
    }
    // The control's device alone is moved by nothing.
    let mut plain = project.clone();
    edit(&mut plain, devices(&[surface]));
    assert_eq!(plain.modulators().count(), 1);
}

#[test]
fn a_copied_row_on_a_control_that_is_gone_goes() {
    let mut project = set();
    let level = number(&project, TRACK, "level");
    let lfo = new_lfo(&mut project, level.clone());
    let copied = project.device(lfo).unwrap().1.clone();
    let DeviceRef::Chain(surface) = level.parameter.device;
    edit(
        &mut project,
        ProjectEdit::RemoveDevices {
            devices: vec![surface, lfo],
        },
    );
    edit(
        &mut project,
        ProjectEdit::PasteDevices {
            track: OTHER,
            devices: vec![copied],
            definitions: Definitions::default(),
            at: None,
        },
    );
    let (_, device) = project.modulators().next().unwrap();
    assert!(device.kind.modulation().is_empty());
}

/// A Remap's row names its Out Start by the argument it takes.
#[test]
fn a_row_follows_a_remaps_number_to_another_argument() {
    let mut project = set();
    edit(
        &mut project,
        ProjectEdit::AddDevice {
            track: TRACK,
            kind: NewDevice::Remap,
            at: None,
        },
    );
    let remap = project.tracks[0].devices.last().unwrap().id;
    let change = |edit| ProjectEdit::EditRemap {
        device: remap,
        edit,
    };
    let number = super::super::PickedNumber {
        argument: 1,
        name: String::new(),
        range: Some([0.0, 1.0]),
        came: None,
    };
    edit(
        &mut project,
        change(super::super::RemapEdit::AddRow(number)),
    );
    let mut fields = project.tracks[0].fields(&project.definitions);
    let target = fields
        .find(|f| {
            f.parameter.device == DeviceRef::Chain(remap)
                && f.parameter.key.0 != DEVICE_ON
                && project.is_modulation_target(f)
        })
        .unwrap();
    drop(fields);
    let lfo = new_lfo(&mut project, target.clone());
    let row = RemapRow {
        argument: 3,
        ..remap_row(&project, remap)
    };
    edit(
        &mut project,
        change(super::super::RemapEdit::SetRow { argument: 1, row }),
    );
    let [row] = rows(&project, lfo) else {
        panic!("the row stays")
    };
    assert_ne!(row.target, target);
    assert!(project.is_modulation_target(&row.target));
}

fn remap_row(project: &Project, device: DeviceId) -> RemapRow {
    let DeviceKind::Remap(remap) = &project.device(device).unwrap().1.kind else {
        panic!()
    };
    remap.rows[0].clone()
}

/// Its place would be the sum of every rate along the lane.
#[test]
fn the_rate_in_hz_takes_no_lane() {
    let mut project = set();
    let level = number(&project, TRACK, "level");
    let lfo = new_lfo(&mut project, level);
    let offered: Vec<_> = super::super::device_arguments(&project, TRACK, lfo)
        .into_iter()
        .map(|argument| argument.parameter.0)
        .collect();
    assert_eq!(offered, [DEVICE_ON, "wave", "rate", "phase", "depth-1"]);
    let mut target = depth(&project, lfo, 0);
    target.parameter.key = ParameterKey("free-rate".into());
    let add = EnvelopeEdit::Add {
        target: argument(&target),
    };
    let refused = apply(
        &mut project,
        ProjectEdit::EditEnvelope {
            track: TRACK,
            slot: 0,
            edit: add,
        },
    );
    assert!(refused.unwrap_err().0.contains("Hz"));
}
