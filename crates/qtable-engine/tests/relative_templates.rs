//! Relative templates (decided 2026-12-06): an imported definition holds absolute addresses, and
//! `MakeRelative` turns the entries under a mount into relative ones while each user Surface's
//! Path takes the mount, so every address a recipient receives stays byte for byte what it was.
//! It refuses, and says why, when a track, group or destination Path (or a Target Path already
//! set) would move one.
use qtable_engine::edit::{self, DefinitionEdit, ProjectEdit, SurfaceEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::file;
use qtable_engine::model::*;
use std::collections::BTreeMap;

fn key(text: &str) -> EntryKey {
    EntryKey(text.into())
}

fn path(text: &str) -> Path {
    Path::new(text).unwrap()
}

fn absolute(text: &str) -> OscAddress {
    OscAddress::Absolute(text.into())
}

fn relative(text: &str) -> OscAddress {
    OscAddress::Relative(text.into())
}

/// Every address `definition`'s entries resolve to, for each Surface that uses it and each
/// recipient of its track, found through the resolvers playback uses (`event_path` and
/// `resolve_event_address` for events, `parameter_address` for parameters).
fn addresses(p: &Project, definition: DefinitionId) -> BTreeMap<(u64, u64, String), String> {
    let mut all = BTreeMap::new();
    for (track, device) in p.users_of(definition) {
        let view = p.surface_view(device).unwrap();
        for destination in p.path_destinations(track) {
            for event in view.events() {
                let reference = EventRef {
                    device,
                    key: event.key.clone(),
                };
                let piece = p.event_path(track, &reference).unwrap();
                let address = p
                    .resolve_event_address(track, destination.id, &piece)
                    .unwrap();
                all.insert((track.0, destination.id.0, event.key.0.clone()), address);
            }
            for parameter in view.parameters() {
                let reference = ParameterRef {
                    track,
                    device: DeviceRef::Chain(device),
                    key: ParameterKey(parameter.key.0.clone()),
                };
                let address = p.parameter_address(&reference, destination.id).unwrap();
                all.insert(
                    (track.0, destination.id.0, parameter.key.0.clone()),
                    address,
                );
            }
        }
    }
    all
}

fn define(p: &mut Project, definition: DefinitionId, edit: DefinitionEdit) {
    edit::apply(p, ProjectEdit::EditDefinition { definition, edit }).unwrap();
}

struct Imported {
    p: Project,
    /// Strings and Brass use the one definition.
    definition: DefinitionId,
    strings: (TrackId, DeviceId),
    brass: (TrackId, DeviceId),
}

/// What an import of a receiver's whole tree leaves: one definition of absolute entries, two
/// Surfaces on two tracks (the second took the definition with Use Definition), each track routed
/// to two Outputs, "Stage" and "Viz", whose Paths are empty. The parameter `gain` and the event
/// `note` sit under `/strings`; `other` sits outside it.
fn imported() -> Imported {
    let mut p = Project::default();
    p.outputs
        .push(Track::new_output(TrackId(201), "Stage", "127.0.0.1", 9000));
    p.outputs
        .push(Track::new_output(TrackId(202), "Viz", "127.0.0.1", 9001));
    for (id, name) in [(1, "Strings"), (2, "Brass")] {
        let mut track = Track::new(TrackId(id), name, 0);
        track.route = Route::Outputs(vec![TrackId(201), TrackId(202)]);
        p.tracks.push(track);
    }
    let mut devices = vec![];
    for track in [TrackId(1), TrackId(2)] {
        edit::apply(
            &mut p,
            ProjectEdit::AddDevice {
                track,
                kind: NewDevice::Surface,
                at: None,
            },
        )
        .unwrap();
        devices.push(p.track(track).unwrap().devices.last().unwrap().id);
    }
    let definition = p.device(devices[0]).unwrap().1.definition_id().unwrap();
    for (piece, parameter) in [
        ("/strings/p/gain", true),
        ("/strings/p/voice/cutoff", true),
        ("/strings/e/note", false),
        ("/other/p/x", true),
    ] {
        define(
            &mut p,
            definition,
            if parameter {
                DefinitionEdit::AddParameter {
                    path: absolute(piece),
                    name: String::new(),
                }
            } else {
                DefinitionEdit::AddEvent {
                    path: absolute(piece),
                    name: String::new(),
                }
            },
        );
    }
    // Each entry remembers the FULL_PATH it came from.
    let data = p.definitions.get_mut(definition).unwrap();
    for parameter in &mut data.parameters {
        parameter.source = Some(origin(parameter.path.text(), "f"));
    }
    for event in &mut data.events {
        event.source = Some(origin(event.path.text(), "i"));
    }
    edit::apply(
        &mut p,
        ProjectEdit::EditSurface {
            device: devices[1],
            edit: SurfaceEdit::UseDefinition(definition),
        },
    )
    .unwrap();
    p.validate().unwrap();
    Imported {
        p,
        definition,
        strings: (TrackId(1), devices[0]),
        brass: (TrackId(2), devices[1]),
    }
}

fn origin(full_path: &str, form: &str) -> EntrySource {
    EntrySource {
        origin: SourceOrigin {
            full_path: full_path.into(),
            form: form.into(),
        },
        source_type: form.into(),
        category: CategorySource::Import,
    }
}

fn origin_of(p: &Project, definition: DefinitionId, entry: &str) -> String {
    let definition = p.definitions.get(definition).unwrap();
    let entry = key(entry);
    let source = match definition.event(&entry) {
        Some(event) => event.source.clone(),
        None => definition
            .parameters
            .iter()
            .find(|q| q.key == entry)
            .unwrap()
            .source
            .clone(),
    };
    source.unwrap().origin.full_path
}

fn make_relative(mount: &str) -> DefinitionEdit {
    DefinitionEdit::MakeRelative { mount: path(mount) }
}

fn entry_path(p: &Project, definition: DefinitionId, entry: &str) -> OscAddress {
    let definition = p.definitions.get(definition).unwrap();
    let entry = key(entry);
    match definition.event(&entry) {
        Some(event) => event.path.clone(),
        None => definition
            .parameters
            .iter()
            .find(|q| q.key == entry)
            .unwrap()
            .path
            .clone(),
    }
}

#[test]
fn making_a_definition_relative_keeps_every_resolved_address() {
    let s = imported();
    let before = addresses(&s.p, s.definition);
    // Two users, two recipients each, four entries.
    assert_eq!(before.len(), 2 * 2 * 4);
    assert_eq!(
        before[&(1, 201, "gain".to_string())],
        "/strings/p/gain",
        "the fixture's keys: {:?}",
        before.keys().collect::<Vec<_>>()
    );

    let mut p = s.p.clone();
    define(
        &mut p,
        s.definition,
        DefinitionEdit::MakeRelative {
            mount: path("/strings"),
        },
    );

    assert_eq!(addresses(&p, s.definition), before);
    // The entries under the mount are relative now; the one outside stays absolute.
    assert_eq!(entry_path(&p, s.definition, "gain"), relative("/p/gain"));
    assert_eq!(
        entry_path(&p, s.definition, "cutoff"),
        relative("/p/voice/cutoff")
    );
    assert_eq!(entry_path(&p, s.definition, "note"), relative("/e/note"));
    assert_eq!(entry_path(&p, s.definition, "x"), absolute("/other/p/x"));
    // Every user took the mount as its Target Path.
    for (_, device) in [s.strings, s.brass] {
        assert_eq!(p.surface_view(device).unwrap().path().as_str(), "/strings");
    }
    p.validate().unwrap();
}

#[test]
fn the_mount_is_stored_and_each_origin_is_kept_relative_to_it() {
    let s = imported();
    let mut p = s.p.clone();
    define(&mut p, s.definition, make_relative("/strings"));
    let definition = p.definitions.get(s.definition).unwrap();
    assert_eq!(definition.source.as_ref().unwrap().mount, path("/strings"));
    // What the receiver said, relative to the mount: a refresh can read a sibling subtree.
    assert_eq!(origin_of(&p, s.definition, "gain"), "/p/gain");
    assert_eq!(origin_of(&p, s.definition, "cutoff"), "/p/voice/cutoff");
    assert_eq!(origin_of(&p, s.definition, "note"), "/e/note");
    // An entry outside the mount keeps its address and its full origin.
    assert_eq!(origin_of(&p, s.definition, "x"), "/other/p/x");
    // The type form is untouched.
    let gain = definition.parameters.iter().find(|q| q.key == key("gain"));
    assert_eq!(gain.unwrap().source.as_ref().unwrap().origin.form, "f");
}

#[test]
fn an_entry_moved_away_from_where_it_came_from_stays_absolute() {
    let s = imported();
    let mut p = s.p.clone();
    // Someone retyped `x`'s address to a spot under the mount, but it came from outside it: its
    // origin can't be kept relative to the mount, so the entry stays as it is.
    define(
        &mut p,
        s.definition,
        DefinitionEdit::SetEntryPath {
            key: key("x"),
            path: absolute("/strings/x"),
        },
    );
    let before = addresses(&p, s.definition);
    let report = edit::apply(
        &mut p,
        ProjectEdit::EditDefinition {
            definition: s.definition,
            edit: make_relative("/strings"),
        },
    )
    .unwrap();
    assert_eq!(report.made_relative, 3);
    assert_eq!(entry_path(&p, s.definition, "x"), absolute("/strings/x"));
    assert_eq!(origin_of(&p, s.definition, "x"), "/other/p/x");
    assert_eq!(entry_path(&p, s.definition, "gain"), relative("/p/gain"));
    assert_eq!(addresses(&p, s.definition), before);
}

/// The project after `edit` is refused, and the message.
fn refused(p: &Project, definition: DefinitionId, mount: &str) -> String {
    let edit = ProjectEdit::EditDefinition {
        definition,
        edit: make_relative(mount),
    };
    let mut copy = p.clone();
    let error = edit::apply(&mut copy, edit.clone()).unwrap_err().0;
    // The refused edit changed nothing, and the dry run says the same thing.
    assert_eq!(&copy, p);
    assert_eq!(edit::preview(p, edit).unwrap_err().0, error);
    error
}

#[test]
fn a_destination_group_or_track_path_refuses_the_edit_and_says_which_addresses_would_move() {
    let s = imported();
    // The destination's Path would prefix every relative address.
    let mut p = s.p.clone();
    p.outputs[0].path = path("/stage");
    let error = refused(&p, s.definition, "/strings");
    // The refusal names the Path that causes it and says how to clear it, short enough for the
    // status bar (decided 2026-12-08).
    assert_eq!(
        error,
        "Stage's Path (/stage) would move 6 addresses. Clear it to use relative paths."
    );
    assert!(error.len() < 80, "{error}");

    // The track's own Path.
    let mut p = s.p.clone();
    p[TrackId(1)].path = path("/t");
    let error = refused(&p, s.definition, "/strings");
    assert!(
        error.starts_with("Strings's Path (/t) would move "),
        "{error}"
    );

    // A group's Path.
    let mut p = s.p.clone();
    let mut group = Track::new_group(TrackId(10), "Ensemble", 0);
    group.route = Route::Outputs(vec![TrackId(201)]);
    group = group.with_path("/ensemble");
    p[TrackId(2)].group = Some(group.id);
    p[TrackId(2)].route = Route::Group;
    p.tracks.push(group);
    let error = refused(&p, s.definition, "/strings");
    assert!(
        error.starts_with("Ensemble's Path (/ensemble) would move "),
        "{error}"
    );
}

#[test]
fn a_target_path_already_set_refuses_the_edit() {
    let s = imported();
    let mut p = s.p.clone();
    // Absolute entries ignore the Target Path, so this is fine until the definition is relative.
    // Brass's Target Path is `/old`, and the relative entries would move from `/old` to the mount
    // only for an entry that was relative already.
    define(
        &mut p,
        s.definition,
        DefinitionEdit::AddParameter {
            path: relative("/local"),
            name: String::new(),
        },
    );
    edit::apply(
        &mut p,
        ProjectEdit::EditSurface {
            device: s.brass.1,
            edit: SurfaceEdit::SetPath("/old".into()),
        },
    )
    .unwrap();
    let error = refused(&p, s.definition, "/strings");
    assert!(
        error.starts_with("The Surfaces' own Paths would move "),
        "{error}"
    );
}

#[test]
fn a_mount_no_entry_lies_under_and_a_second_mount_are_refused() {
    let s = imported();
    for mount in ["/winds", "/strings/p/gain", "/string"] {
        let error = refused(&s.p, s.definition, mount);
        assert!(
            error.contains("no entry of the definition lies under"),
            "{error}"
        );
    }
    let error = refused(&s.p, s.definition, "");
    assert!(error.contains("needs a mount path"), "{error}");

    let mut p = s.p.clone();
    define(&mut p, s.definition, make_relative("/strings"));
    let error = refused(&p, s.definition, "/other");
    assert!(error.contains("already relative to /strings"), "{error}");
    // The same mount again has nothing left to rewrite, and says so.
    let error = refused(&p, s.definition, "/strings");
    assert!(
        error.contains("no entry of the definition lies under"),
        "{error}"
    );
}

#[test]
fn making_relative_is_one_undo_step_and_writes_only_the_tracks_whose_path_changes() {
    let mut s = imported();
    // Brass's Target Path is the mount already, so its track needs no write.
    edit::apply(
        &mut s.p,
        ProjectEdit::EditSurface {
            device: s.brass.1,
            edit: SurfaceEdit::SetPath("/strings".into()),
        },
    )
    .unwrap();
    let mut engine = Engine::new(s.p.clone()).unwrap();
    let before = engine.project().clone();
    let report = engine
        .execute(Command::Edit(ProjectEdit::EditDefinition {
            definition: s.definition,
            edit: make_relative("/strings"),
        }))
        .unwrap();
    assert_eq!(report.made_relative, 3);
    assert_eq!(engine.undo_label(), Some("Edit Definition"));
    let p = engine.project();
    assert!(
        p.track(s.brass.0)
            .unwrap()
            .ptr_eq(before.track(s.brass.0).unwrap())
    );
    assert!(
        !p.track(s.strings.0)
            .unwrap()
            .ptr_eq(before.track(s.strings.0).unwrap())
    );
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &before);
    assert!(!engine.can_undo());
    engine.execute(Command::Redo).unwrap();
    assert_eq!(
        engine
            .project()
            .definitions
            .get(s.definition)
            .unwrap()
            .source
            .as_ref()
            .unwrap()
            .mount,
        path("/strings")
    );
}

#[test]
fn a_dry_run_reports_the_entries_it_would_rewrite_and_changes_nothing() {
    let s = imported();
    let report = edit::preview(
        &s.p,
        ProjectEdit::EditDefinition {
            definition: s.definition,
            edit: make_relative("/strings"),
        },
    )
    .unwrap();
    assert_eq!(report.made_relative, 3);
    assert_eq!(
        entry_path(&s.p, s.definition, "gain"),
        absolute("/strings/p/gain")
    );
}

#[test]
fn after_the_edit_a_targets_path_picks_which_subtree_it_drives() {
    let s = imported();
    let mut p = s.p.clone();
    define(&mut p, s.definition, make_relative("/strings"));
    edit::apply(
        &mut p,
        ProjectEdit::EditSurface {
            device: s.brass.1,
            edit: SurfaceEdit::SetPath("/winds".into()),
        },
    )
    .unwrap();
    let now = addresses(&p, s.definition);
    for recipient in [201, 202] {
        assert_eq!(now[&(1, recipient, "gain".to_string())], "/strings/p/gain");
        assert_eq!(now[&(2, recipient, "gain".to_string())], "/winds/p/gain");
        assert_eq!(now[&(2, recipient, "note".to_string())], "/winds/e/note");
        // The entry outside the mount ignores the Target Path, as an absolute address does.
        assert_eq!(now[&(2, recipient, "x".to_string())], "/other/p/x");
    }
}

#[test]
fn the_mount_and_the_relative_origins_survive_a_save_and_load() {
    let s = imported();
    let mut p = s.p.clone();
    define(&mut p, s.definition, make_relative("/strings"));
    let dir = std::env::temp_dir().join(format!("qtable-relative-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file_path = dir.join("template.ron");
    file::save(&file_path, &p).unwrap();
    let text = std::fs::read_to_string(&file_path).unwrap();
    assert!(text.contains("mount: \"/strings\""), "{text}");
    assert!(text.contains("full_path: \"/p/gain\""), "{text}");
    let loaded = file::load(&file_path).unwrap();
    assert_eq!(loaded, p);
    assert_eq!(
        addresses(&loaded, s.definition),
        addresses(&s.p, s.definition)
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_committed_format_19_template_loads_as_the_set_built_here() {
    let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v19-template.ron");
    let s = imported();
    let mut built = s.p.clone();
    define(&mut built, s.definition, make_relative("/strings"));
    if std::env::var_os("QTABLE_WRITE_FIXTURE").is_some() {
        file::save(&fixture, &built).unwrap();
    }
    let loaded = file::load(&fixture).unwrap();
    assert_eq!(loaded, built);
    // It is a template: its mount is stored, and a Target Path picks the subtree.
    let definition = loaded.definitions.get(s.definition).unwrap();
    assert_eq!(definition.source.as_ref().unwrap().mount, path("/strings"));
}
