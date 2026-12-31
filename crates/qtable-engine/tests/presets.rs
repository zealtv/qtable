//! Device presets (decided 2026-12-21): a Surface, Particles or Triggers device saved to a
//! `.qpreset` file and loaded into a set, and the Output rule a load follows. The library's folder
//! tree is tested beside it, in `src/library/tests.rs`; what a load sends (nothing), in
//! `preset_load_sends.rs`.
use qtable_engine::edit::{self, Preset, ProjectEdit, TriggersEdit};
use qtable_engine::file::{self, FileError};
use qtable_engine::library;
use qtable_engine::model::*;
use std::path::{Path as FilePath, PathBuf};

/// A file in the temporary folder, removed when dropped.
struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        Self(std::env::temp_dir().join(format!(
            "qtable-presets-{name}-{}.qpreset",
            std::process::id()
        )))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn change(set: &mut Project, change: ProjectEdit) {
    edit::apply(set, change).unwrap();
}

fn fixture(name: &str) -> Project {
    file::load(FilePath::new(env!("CARGO_MANIFEST_DIR")).join(name)).unwrap()
}

/// A set with one track, routed to Main as a new track is.
fn one_track() -> (Project, TrackId) {
    let mut set = Project::default();
    change(
        &mut set,
        ProjectEdit::AddTrack {
            name: "Visuals".into(),
        },
    );
    let track = set.tracks[0].id;
    (set, track)
}

fn add(set: &mut Project, track: TrackId, kind: NewDevice) -> DeviceId {
    let id = set.next_device_id();
    let at = None;
    change(set, ProjectEdit::AddDevice { track, kind, at });
    id
}

fn add_output(set: &mut Project, name: &str, host: &str, port: u16) -> TrackId {
    change(
        set,
        ProjectEdit::AddOutput {
            name: name.into(),
            host: host.into(),
            port,
        },
    );
    set.outputs.last().unwrap().id
}

fn load(
    set: &mut Project,
    track: TrackId,
    preset: &Preset,
) -> Result<edit::EditReport, ModelError> {
    edit::apply(
        set,
        ProjectEdit::LoadPreset {
            track,
            preset: Box::new(preset.clone()),
            at: None,
        },
    )
}

/// A Triggers preset that names `outputs`.
fn preset_naming(outputs: &[(&str, &str, u16)]) -> Preset {
    let (mut set, track) = one_track();
    let device = add(&mut set, track, NewDevice::Triggers);
    let ids = outputs
        .iter()
        .map(|(name, host, port)| add_output(&mut set, name, host, *port))
        .collect();
    let routes = vec![(track, Route::Outputs(ids))];
    change(&mut set, ProjectEdit::SetTrackRoutes { routes });
    Preset::of(&set, device).unwrap()
}

/// Save `device` of `set` to a file, load it into an empty set, and check that what landed equals
/// it but for ids.
fn round_trips(set: &Project, device: DeviceId, name: &str) -> Project {
    let scratch = Scratch::new(name);
    let preset = Preset::of(set, device).unwrap();
    library::write(&scratch.0, &preset).unwrap();
    let (mut other, track) = one_track();
    // Ids already taken, so a load that kept the file's would clash.
    add(&mut other, track, NewDevice::Surface);
    load(&mut other, track, &library::read(&scratch.0).unwrap()).unwrap();
    other.validate().unwrap();
    let (_, original) = set.device(device).unwrap();
    let landed = other.tracks[0].devices.last().unwrap();
    let mut expected = original.clone();
    expected.id = landed.id;
    if let (Some(old), Some(new)) = (original.definition_id(), landed.definition_id()) {
        assert_ne!(new, other.tracks[0].devices[0].definition_id().unwrap());
        let mut definition = DefinitionData::clone(set.definitions.get(old).unwrap());
        definition.id = new;
        assert_eq!(
            DefinitionData::clone(other.definitions.get(new).unwrap()),
            definition
        );
        let DeviceKind::Surface(surface) = &mut expected.kind else {
            panic!("only a Surface has a definition");
        };
        surface.definition = new;
    }
    assert_eq!(*landed, expected);
    other
}

#[test]
fn a_surface_saved_and_loaded_into_another_set_is_the_same_but_for_ids() {
    let set = fixture("tests/fixtures/format-28/path-variables.ron");
    let surfaces: Vec<&Device> = set
        .tracks
        .iter()
        .flat_map(|track| &track.devices)
        .filter(|device| device.definition_id().is_some())
        .collect();
    assert!(
        surfaces.iter().any(|device| matches!(&device.kind,
            DeviceKind::Surface(s) if !s.variables.is_empty() && !s.path.is_empty())),
        "the fixture lost its variables"
    );
    for surface in surfaces {
        round_trips(&set, surface.id, "surface");
    }
}

#[test]
fn particles_saved_and_loaded_into_another_set_are_the_same_but_for_ids() {
    let mut set = fixture("../../examples/particles-small-groups.qtable");
    let device = set
        .tracks
        .iter()
        .flat_map(|track| &track.devices)
        .find(|device| device.particles().is_some())
        .unwrap()
        .id;
    let (track, _) = set.device(device).unwrap();
    let track = track.id;
    let stored = set.track_mut(track).unwrap().device_mut(device).unwrap();
    // The whole stored device: its switch, its name and whether its editor shows too.
    stored.active = false;
    stored.expanded = !stored.expanded;
    stored.name = "Slow drift".into();
    assert_ne!(
        stored.kind,
        NewDevice::Particles.kind(),
        "the example holds a default device"
    );
    round_trips(&set, device, "particles");
}

#[test]
fn triggers_saved_and_loaded_into_another_set_are_the_same_but_for_ids() {
    let mut set = fixture("tests/fixtures/v28-triggers.ron");
    let device = set
        .tracks
        .iter()
        .flat_map(|track| &track.devices)
        .find(|d| matches!(&d.kind, DeviceKind::Triggers(t) if !t.entries.is_empty()))
        .unwrap()
        .id;
    change(
        &mut set,
        ProjectEdit::EditTriggers {
            device,
            edit: TriggersEdit::SetPath("/cues".into()),
        },
    );
    round_trips(&set, device, "triggers");
}

#[test]
fn a_monitor_has_no_preset_to_save_or_to_read() {
    let (mut set, track) = one_track();
    let monitor = add(&mut set, track, NewDevice::Monitor);
    let refused = Preset::of(&set, monitor).unwrap_err();
    assert_eq!(refused.to_string(), "Monitor has no presets");
    // A file someone made by hand, and one with nothing in it.
    let scratch = Scratch::new("monitor");
    file::save(&scratch.0, &set).unwrap();
    let error = library::read(&scratch.0).unwrap_err().to_string();
    assert!(error.contains("Monitor has no presets"), "{error}");
    file::save(&scratch.0, &Project::default()).unwrap();
    let error = library::read(&scratch.0).unwrap_err().to_string();
    assert!(error.contains("first track holds no device"), "{error}");
    std::fs::write(&scratch.0, "(version: 9999, project: ())").unwrap();
    assert!(matches!(
        library::read(&scratch.0),
        Err(FileError::UnsupportedVersion(9999))
    ));
}

#[test]
fn a_file_with_more_in_it_still_offers_its_first_tracks_first_device() {
    let mut set = fixture("tests/fixtures/v28-triggers.ron");
    let first = set.tracks[0].devices[0].id;
    let track = set.tracks[0].id;
    add(&mut set, track, NewDevice::Particles);
    let scratch = Scratch::new("more");
    file::save(&scratch.0, &set).unwrap();
    assert_eq!(
        library::read(&scratch.0).unwrap(),
        Preset::of(&set, first).unwrap()
    );
}

#[test]
fn a_preset_leaves_the_receivers_snapshot_behind_and_keeps_the_mount_and_the_origins() {
    let set = fixture("tests/fixtures/v20-imported.ron");
    let device = set
        .tracks
        .iter()
        .flat_map(|track| &track.devices)
        .find(|device| {
            device
                .definition_id()
                .and_then(|id| set.definitions.get(id)?.source.as_ref())
                .is_some_and(|source| source.snapshot.is_some() && !source.mount.is_empty())
        })
        .expect("the fixture holds an imported template with its snapshot");
    let mut expected = DefinitionData::clone(
        set.definitions
            .get(device.definition_id().unwrap())
            .unwrap(),
    );
    expected.source.as_mut().unwrap().snapshot = None;
    let origins = |definition: &DefinitionData| {
        let parameters = definition.parameters.iter().map(|p| p.source.is_some());
        parameters.filter(|known| *known).count()
    };
    assert_ne!(origins(&expected), 0);

    let scratch = Scratch::new("snapshot");
    let preset = Preset::of(&set, device.id).unwrap();
    library::write(&scratch.0, &preset).unwrap();
    let text = std::fs::read_to_string(&scratch.0).unwrap();
    assert!(!text.contains("snapshot"), "{text}");
    let read = library::read(&scratch.0).unwrap();
    let definition = read.definitions.iter().next().unwrap();
    expected.id = definition.id;
    assert_eq!(DefinitionData::clone(definition), expected);
    // The set it came from keeps its own.
    let kept = set.definitions.get(device.definition_id().unwrap());
    assert!(kept.unwrap().source.as_ref().unwrap().snapshot.is_some());
}

#[test]
fn a_load_reuses_the_output_with_the_presets_name_whatever_its_destination() {
    let preset = preset_naming(&[("Resolume", "127.0.0.1", 7000)]);
    let (mut set, track) = one_track();
    // One that sends where the preset does comes first; the name still wins.
    add_output(&mut set, "Other", "127.0.0.1", 7000);
    let moved = add_output(&mut set, "Resolume", "10.0.0.9", 7001);
    let outputs = set.outputs.clone();
    load(&mut set, track, &preset).unwrap();
    assert_eq!(set.outputs, outputs, "an Output changed or was added");
    // Added to what the track already sends to.
    assert_eq!(
        set.tracks[0].route,
        Route::Outputs(vec![set.main.id, moved])
    );
}

#[test]
fn a_load_reuses_the_output_with_the_presets_destination_when_no_name_matches() {
    let preset = preset_naming(&[("Resolume", "LocalHost", 7000)]);
    let (mut set, track) = one_track();
    add_output(&mut set, "Near", "localhost", 7001);
    let same = add_output(&mut set, "Video", "localhost", 7000);
    let outputs = set.outputs.clone();
    load(&mut set, track, &preset).unwrap();
    assert_eq!(set.outputs, outputs, "an Output changed or was added");
    assert_eq!(set.tracks[0].route, Route::Outputs(vec![set.main.id, same]));
}

#[test]
fn main_stands_for_an_output_that_sends_where_main_does_if_the_track_sends_to_main() {
    let preset = preset_naming(&[("bopOS", "LocalHost", 9000)]);
    let (mut set, track) = one_track();
    set.main.destination_mut().unwrap().host = "localhost".into();
    let main = set.main.id;
    // Even beside an Output that sends there too.
    let same = add_output(&mut set, "Video", "localhost", 9000);
    let before = set.clone();
    assert_eq!(preset.outputs_in(&set, Some(track)), [Some(main)]);
    load(&mut set, track, &preset).unwrap();
    assert_eq!(set.outputs, before.outputs);
    assert_eq!(set.tracks[0].route, Route::single(main));

    // The name still goes first.
    let mut named = before.clone();
    let bopos = add_output(&mut named, "bopOS", "10.0.0.9", 7000);
    assert_eq!(preset.outputs_in(&named, Some(track)), [Some(bopos)]);
    load(&mut named, track, &preset).unwrap();
    assert_eq!(named.tracks[0].route, Route::Outputs(vec![main, bopos]));

    // A track that doesn't send to Main takes the Output.
    let mut elsewhere = before.clone();
    let desk = add_output(&mut elsewhere, "Desk", "127.0.0.1", 7100);
    let routes = vec![(track, Route::single(desk))];
    change(&mut elsewhere, ProjectEdit::SetTrackRoutes { routes });
    assert_eq!(preset.outputs_in(&elsewhere, Some(track)), [Some(same)]);
    load(&mut elsewhere, track, &preset).unwrap();
    assert_eq!(elsewhere.tracks[0].route, Route::Outputs(vec![same, desk]));

    // One Main stands for beside one it doesn't: the first adds nothing.
    let two = preset_naming(&[("bopOS", "localhost", 9000), ("Wall", "10.0.0.1", 7000)]);
    let mut both = before;
    assert_eq!(two.outputs_in(&both, Some(track)), [Some(main), None]);
    load(&mut both, track, &two).unwrap();
    let wall = both.outputs.last().unwrap();
    assert_eq!((both.outputs.len(), wall.name.as_str()), (2, "Wall"));
    assert_eq!(both.tracks[0].route, Route::Outputs(vec![main, wall.id]));
}

/// A set whose one track follows its group, and the group's route is `to`.
fn grouped(to: impl FnOnce(&mut Project) -> Route) -> (Project, TrackId) {
    let (mut set, track) = one_track();
    let tracks = vec![track];
    change(&mut set, ProjectEdit::CreateGroup { tracks });
    let group = set.group_of(track).unwrap().id;
    let routes = vec![(group, to(&mut set)), (track, Route::Group)];
    change(&mut set, ProjectEdit::SetTrackRoutes { routes });
    (set, track)
}

#[test]
fn a_track_that_follows_its_group_takes_the_presets_output_alone() {
    let preset = preset_naming(&[("Desk", "127.0.0.1", 7100)]);
    let (mut set, track) =
        grouped(|set| Route::single(add_output(set, "Stage", "127.0.0.1", 7200)));
    load(&mut set, track, &preset).unwrap();
    let desk = set.outputs.last().unwrap();
    assert_eq!(desk.name, "Desk");
    let route = &set.track(track).unwrap().route;
    assert_eq!(*route, Route::single(desk.id));
}

#[test]
fn a_track_that_reaches_main_through_its_group_goes_on_following_it() {
    let (set, track) = grouped(|set| Route::single(set.main.id));
    let route = |set: &Project| set.track(track).unwrap().route.clone();
    let mut one = set.clone();
    load(
        &mut one,
        track,
        &preset_naming(&[("bopOS", "127.0.0.1", 9000)]),
    )
    .unwrap();
    assert_eq!((one.outputs.len(), route(&one)), (0, Route::Group));

    // With an Output to add as well, it takes what the preset names, Main among it.
    let mut two = set;
    let preset = preset_naming(&[("bopOS", "127.0.0.1", 9000), ("Wall", "10.0.0.1", 7000)]);
    load(&mut two, track, &preset).unwrap();
    let wall = two.outputs[0].id;
    assert_eq!(route(&two), Route::Outputs(vec![two.main.id, wall]));
}

#[test]
fn a_load_adds_the_presets_output_as_it_was_when_the_set_has_neither() {
    let (mut source, track) = one_track();
    let device = add(&mut source, track, NewDevice::Triggers);
    let output = add_output(&mut source, "Wall", "10.0.0.255", 7000);
    let stored = source.track_mut(output).unwrap();
    stored.path = Path::new("/wall").unwrap();
    stored.delay_ms = 12.0;
    stored.destination_mut().unwrap().mode = UdpMode::Broadcast;
    stored.output.as_mut().unwrap().stage.bundle = true;
    let routes = vec![(track, Route::single(output))];
    change(&mut source, ProjectEdit::SetTrackRoutes { routes });
    let scratch = Scratch::new("output");
    library::write(&scratch.0, &Preset::of(&source, device).unwrap()).unwrap();
    let preset = library::read(&scratch.0).unwrap();
    // Opened as a set, the file sends where the preset does and nowhere else.
    let opened = file::load(&scratch.0).unwrap();
    assert_eq!(opened.tracks[0].route, Route::single(opened.outputs[0].id));

    let (mut set, track) = one_track();
    load(&mut set, track, &preset).unwrap();
    let [added] = set.outputs.as_slice() else {
        panic!("expected one Output: {:?}", set.outputs);
    };
    let original = source.output(output).unwrap();
    assert_eq!(added.name, "Wall");
    assert_eq!(added.path, original.path);
    assert_eq!(added.delay_ms, 12.0);
    assert_eq!(added.output, original.output);
    assert_eq!(
        set.tracks[0].route,
        Route::Outputs(vec![set.main.id, added.id])
    );
    // A second load finds the one the first added.
    load(&mut set, track, &preset).unwrap();
    assert_eq!(set.outputs.len(), 1);
}

#[test]
fn a_preset_naming_two_outputs_routes_to_both_and_neither_stands_for_the_other() {
    // Two Outputs of one name: the second isn't taken for the first when both are new.
    let preset = preset_naming(&[("Wall", "10.0.0.1", 7000), ("Wall", "10.0.0.2", 7000)]);
    let (mut set, track) = one_track();
    load(&mut set, track, &preset).unwrap();
    let hosts: Vec<_> = set
        .outputs
        .iter()
        .map(|o| o.destination().unwrap().host.as_str())
        .collect();
    assert_eq!(hosts, ["10.0.0.1", "10.0.0.2"]);
    assert_eq!(set.resolved_route(track).len(), 3);
}

#[test]
fn a_preset_from_a_track_that_sends_to_main_names_no_output_and_leaves_the_route_alone() {
    let (mut source, track) = one_track();
    let device = add(&mut source, track, NewDevice::Triggers);
    let preset = Preset::of(&source, device).unwrap();
    assert_eq!(preset.outputs, []);
    let scratch = Scratch::new("main");
    library::write(&scratch.0, &preset).unwrap();
    // Opened as a set, it sends to Main as a new track does; read as a preset, it names nothing.
    let opened = file::load(&scratch.0).unwrap();
    assert_eq!(opened.tracks[0].route, Route::single(opened.main.id));
    assert_eq!(library::read(&scratch.0).unwrap().outputs, []);

    let (mut set, track) = one_track();
    let output = add_output(&mut set, "Desk", "127.0.0.1", 7100);
    let routes = vec![(track, Route::single(output))];
    change(&mut set, ProjectEdit::SetTrackRoutes { routes });
    load(&mut set, track, &preset).unwrap();
    assert_eq!(set.tracks[0].route, Route::single(output));
}

#[test]
fn a_preset_takes_the_outputs_its_track_inherits_from_a_group() {
    let (mut set, track) = one_track();
    let device = add(&mut set, track, NewDevice::Triggers);
    let output = add_output(&mut set, "Desk", "127.0.0.1", 7100);
    let tracks = vec![track];
    change(&mut set, ProjectEdit::CreateGroup { tracks });
    let group = set.group_of(track).unwrap().id;
    let routes = vec![(group, Route::single(output)), (track, Route::Group)];
    change(&mut set, ProjectEdit::SetTrackRoutes { routes });
    let preset = Preset::of(&set, device).unwrap();
    assert_eq!(preset.outputs.len(), 1);
    assert_eq!(preset.outputs[0].name, "Desk");
}

#[test]
fn a_refused_load_says_what_the_device_needs_and_changes_nothing() {
    let preset = preset_naming(&[("Resolume", "127.0.0.1", 7000)]);
    let (mut set, _) = one_track();
    let before = set.clone();
    let main = set.main.id;
    let refused = load(&mut set, main, &preset).unwrap_err();
    assert_eq!(refused.to_string(), "Triggers needs a track with clips");
    assert_eq!(set, before);
}

#[test]
fn a_path_on_the_track_does_not_refuse_a_load() {
    let set = fixture("tests/fixtures/format-28/path-variables.ron");
    let surface = set
        .tracks
        .iter()
        .flat_map(|track| &track.devices)
        .find(|device| device.definition_id().is_some())
        .unwrap();
    let preset = Preset::of(&set, surface.id).unwrap();
    let (mut other, track) = one_track();
    let path = "/above".to_owned();
    change(&mut other, ProjectEdit::SetTrackPath { track, path });
    load(&mut other, track, &preset).unwrap();
    assert_eq!(other.tracks[0].devices.len(), 1);
    assert_eq!(other.tracks[0].path.as_str(), "/above");
}

#[test]
fn two_loads_make_two_definitions_and_the_gap_is_kept() {
    let (mut source, track) = one_track();
    let device = add(&mut source, track, NewDevice::Surface);
    let preset = Preset::of(&source, device).unwrap();
    let (mut set, track) = one_track();
    load(&mut set, track, &preset).unwrap();
    let first = set.tracks[0].devices[0].id;
    change(
        &mut set,
        ProjectEdit::LoadPreset {
            track,
            preset: Box::new(preset),
            at: Some(ChainGap::Before(first)),
        },
    );
    assert_eq!(set.definitions.len(), 2);
    assert_eq!(set.tracks[0].devices[1].id, first);
}
