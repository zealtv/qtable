//! The import's commit: a fetched receiver becomes one engine edit and one undo step, and the
//! tree it came from stays with the set. Every receiver here is a stub HTTP server on 127.0.0.1
//! serving fixture files; nothing real is asked. An import sends no OSC (importing is silent,
//! 2026-12-08); the one test whose engine has a destination of its own points it, and Main, at
//! sockets the test binds, so a regression can't reach a receiver running on this machine.

#[path = "support/oscquery_stub.rs"]
mod stub;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use qtable_engine::edit::{self, ProjectEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::file;
use qtable_engine::model::*;
use qtable_engine::oscquery::{
    self, Fetched, FormChoice, FormStatus, ImportError, ImportRequest, ImportTrack, Limits,
    OutputChoice, fetch,
};
use qtable_test_support::TestReceiver;
use stub::Stub;

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/oscquery")
}

/// A fixture's `tree` and `host_info` as the compact text a server would send.
fn fixture(name: &str) -> (String, String) {
    let path = fixture_dir().join(format!("{name}.json"));
    let case = oscquery::json::parse(&fs::read_to_string(path).unwrap(), 64).unwrap();
    (
        case.get("tree").unwrap().to_json_string(),
        case.get("host_info").unwrap().to_json_string(),
    )
}

fn serve(name: &str) -> (Stub, Fetched) {
    let (tree, host_info) = fixture(name);
    let stub = Stub::start();
    stub.serve_server(&tree, &host_info);
    let fetched = fetch(&stub.url(), &Limits::default()).unwrap();
    (stub, fetched)
}

/// Two clip tracks and a scene, no outputs besides Main.
fn project() -> Project {
    let mut project = Project::default();
    for name in ["Lead", "Pad"] {
        edit::apply(&mut project, ProjectEdit::AddTrack { name: name.into() }).unwrap();
    }
    edit::apply(
        &mut project,
        ProjectEdit::AddScene {
            at: 0,
            name: "S".into(),
        },
    )
    .unwrap();
    project
}

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("qtable-import-{name}-{}.ron", std::process::id()))
}

/// The fixture's `HOST_INFO` with its `OSC_PORT` (5552, bopOS's port on this machine as of
/// 2026-12-08) replaced by `receiver`'s.
fn host_info_to(name: &str, port: u16, receiver: &TestReceiver) -> String {
    let (_, host_info) = fixture(name);
    let from = format!("\"OSC_PORT\":{port}");
    assert!(host_info.contains(&from), "{host_info}");
    host_info.replace(&from, &format!("\"OSC_PORT\":{}", receiver.addr().port()))
}

#[test]
fn an_import_of_a_fixture_is_one_undo_step_and_its_snapshot_survives_save_and_load() {
    let (receiver, main) = (TestReceiver::bind().unwrap(), TestReceiver::bind().unwrap());
    let host_info = host_info_to("dashboard-overloads", 5552, &receiver);
    let stub = Stub::start();
    stub.serve_server(&fixture("dashboard-overloads").0, &host_info);
    let fetched = fetch(&stub.url(), &Limits::default()).unwrap();
    let mut project = project();
    project.main.destination_mut().unwrap().port = main.addr().port();
    let mut engine = Engine::new(project).unwrap();
    let silent = |after: &str| {
        for to in [&receiver, &main] {
            if let Ok(sent) = to.wait_for_messages(1, std::time::Duration::from_millis(250)) {
                panic!("{after} sent {:?}", sent[0].1);
            }
        }
    };
    let before = engine.project().clone();
    let (lead, pad) = (before.tracks[0].id, before.tracks[1].id);

    let plan = oscquery::plan(
        engine.project(),
        &fetched,
        &ImportRequest {
            tracks: vec![ImportTrack::new(lead)],
            ..ImportRequest::default()
        },
    )
    .unwrap();
    engine.execute(Command::Edit(plan.edit)).unwrap();

    let after = engine.project().clone();
    after.validate().unwrap();
    // The Output comes from HOST_INFO (a port) and the URL (a host), and the track sends to it.
    let output = after.outputs.last().unwrap();
    assert_eq!(output.name, "Dashboard");
    let destination = &output.output.as_ref().unwrap().destination;
    assert_eq!(
        (destination.host.as_str(), destination.port),
        ("127.0.0.1", receiver.addr().port())
    );
    silent("the import");
    assert_eq!(
        after.track(lead).unwrap().route,
        Route::Outputs(vec![after.main.id, output.id])
    );
    // The Surface uses the one new definition, with the receiver's entries.
    let device = after.track(lead).unwrap().devices.last().unwrap();
    let definition = after.surface_view(device.id).unwrap().definition;
    assert_eq!(definition.name, "Dashboard");
    // What the mapping's stored expectation for this case lists, as adjusted: the value form
    // alone, since nobody ticked an overload.
    let keys =
        |entries: Vec<&EntryKey>| entries.into_iter().map(|k| k.0.clone()).collect::<Vec<_>>();
    assert_eq!(
        keys(definition.parameters.iter().map(|p| &p.key).collect()),
        ["p_x"]
    );
    assert!(definition.events.is_empty());
    // The other track is the same allocation as before.
    assert!(before.track(pad).unwrap().ptr_eq(after.track(pad).unwrap()));

    // One step: Undo puts back everything, Redo everything again.
    assert_eq!(engine.undo_label(), Some("Import Receiver"));
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &before);
    assert!(
        engine.undo_label().is_none(),
        "the import was the only step"
    );
    silent("undoing the import");
    engine.execute(Command::Redo).unwrap();
    assert_eq!(engine.project(), &after);
    silent("redoing the import");

    // The snapshot is what the server sent, and it survives a save and a load.
    let snapshot = definition
        .source
        .as_ref()
        .and_then(|s| s.snapshot.as_deref())
        .expect("an import stores its snapshot");
    assert_eq!(snapshot.url, stub.url());
    assert_eq!(snapshot.tree, fetched.tree_text);
    assert_eq!(snapshot.tree, fixture("dashboard-overloads").0);
    assert_eq!(
        snapshot.host_info.as_deref(),
        Some(host_info.as_str()),
        "HOST_INFO as the server sent it"
    );
    let file = temp("snapshot");
    file::save(&file, &after).unwrap();
    let loaded = file::load(&file).unwrap();
    let _ = fs::remove_file(&file);
    assert_eq!(&loaded, &after);
    let device = loaded.track(lead).unwrap().devices.last().unwrap();
    let kept = loaded
        .surface_view(device.id)
        .unwrap()
        .definition
        .source
        .as_ref()
        .and_then(|s| s.snapshot.clone())
        .unwrap();
    assert_eq!(kept.tree, fetched.tree_text);
}

/// Every address `definition`'s entries resolve to, for each Surface that uses it and each
/// recipient of its track, found through the resolvers playback uses.
fn addresses(p: &Project, definition: DefinitionId) -> BTreeMap<(String, String), String> {
    let mut all = BTreeMap::new();
    for (track, device) in p.users_of(definition) {
        let view = p.surface_view(device).unwrap();
        let name = p.track(track).unwrap().name.clone();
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
                all.insert((name.clone(), event.key.0.clone()), address);
            }
            for parameter in view.parameters() {
                let reference = ParameterRef {
                    track,
                    device: DeviceRef::Chain(device),
                    key: ParameterKey(parameter.key.0.clone()),
                };
                let address = p.parameter_address(&reference, destination.id).unwrap();
                all.insert((name.clone(), parameter.key.0.clone()), address);
            }
        }
    }
    all
}

fn names(p: &Project, names: &[&str]) -> Vec<TrackId> {
    names
        .iter()
        .map(|n| p.tracks.iter().find(|t| t.name == *n).unwrap().id)
        .collect()
}

/// Three tracks for a fleet of targets, each routed to Main as `AddTrack` leaves it.
fn fleet() -> Project {
    let mut project = Project::default();
    for name in ["Strings", "Brass", "All", "Other"] {
        edit::apply(&mut project, ProjectEdit::AddTrack { name: name.into() }).unwrap();
    }
    project
}

fn request(tracks: &[(TrackId, &str)]) -> ImportRequest {
    ImportRequest {
        tracks: tracks
            .iter()
            .map(|(track, path)| ImportTrack::at(*track, *path))
            .collect(),
        pick: Some("/strings".into()),
        relative: true,
        ..ImportRequest::default()
    }
}

#[test]
fn a_picked_subtree_used_as_a_template_serves_each_track_under_its_own_target_path() {
    let (_stub, fetched) = serve("import/bopos-like");
    let mut engine = Engine::new(fleet()).unwrap();
    let before = engine.project().clone();
    let ids = names(&before, &["Strings", "Brass", "All", "Other"]);

    let plan = oscquery::plan(
        &before,
        &fetched,
        &request(&[(ids[0], "/strings"), (ids[1], "/brass"), (ids[2], "/all")]),
    )
    .unwrap();
    engine.execute(Command::Edit(plan.edit)).unwrap();
    let after = engine.project().clone();
    after.validate().unwrap();

    // One definition, relative, keyed by the shape (`p_gain`, not `strings_p_gain`), used by three.
    assert_eq!(after.definitions.len(), 1);
    let id = after.definitions.iter().next().unwrap().id;
    assert_eq!(after.users_of(id).len(), 3);
    let definition = after.definitions.get(id).unwrap();
    let source = definition.source.as_ref().unwrap();
    assert_eq!(source.mount.as_str(), "/strings");
    assert_eq!(source.snapshot.as_ref().unwrap().pick, "/strings");
    assert_eq!(
        definition
            .parameters
            .iter()
            .map(|p| (p.key.0.as_str(), p.path.clone()))
            .collect::<Vec<_>>(),
        [
            ("p_gain", OscAddress::Relative("/p/gain".into())),
            (
                "p_voice_cutoff",
                OscAddress::Relative("/p/voice/cutoff".into())
            ),
        ]
    );
    // Each entry's origin is kept under the mount, so a sibling subtree can be read the same way.
    assert_eq!(
        definition.parameters[0]
            .source
            .as_ref()
            .unwrap()
            .origin
            .full_path,
        "/p/gain"
    );
    assert_eq!(definition.events[0].key.0, "e_note");

    // Each track drives its own target; the resolved addresses are the ones the receiver published.
    let resolved = addresses(&after, id);
    for (track, prefix) in [
        ("Strings", "/strings"),
        ("Brass", "/brass"),
        ("All", "/all"),
    ] {
        for (key, rest) in [
            ("p_gain", "/p/gain"),
            ("p_voice_cutoff", "/p/voice/cutoff"),
            ("e_note", "/e/note"),
        ] {
            assert_eq!(
                resolved[&(track.to_owned(), key.to_owned())],
                format!("{prefix}{rest}"),
                "{track} {key}"
            );
        }
    }
    // A track not chosen is untouched: the same allocation, not a copy.
    assert!(
        before
            .track(ids[3])
            .unwrap()
            .ptr_eq(after.track(ids[3]).unwrap())
    );
    // One step.
    assert_eq!(engine.undo_label(), Some("Import Receiver"));
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &before);
    assert!(engine.undo_label().is_none());
}

#[test]
fn a_template_import_addresses_what_the_absolute_import_of_the_same_subtree_does() {
    let (_stub, fetched) = serve("import/bopos-like");
    let resolved = |template: bool| {
        let mut project = fleet();
        let strings = names(&project, &["Strings"])[0];
        let mut asked = request(&[(strings, "")]);
        asked.relative = template;
        let plan = oscquery::plan(&project, &fetched, &asked).unwrap();
        edit::apply(&mut project, plan.edit).unwrap();
        let id = project.definitions.iter().next().unwrap().id;
        let mut all: Vec<String> = addresses(&project, id).into_values().collect();
        all.sort();
        all
    };
    // The keys differ (`p_gain` against `strings_p_gain`); the addresses sent don't.
    let template = resolved(true);
    assert_eq!(template, resolved(false));
    assert_eq!(
        template,
        [
            "/strings/e/note",
            "/strings/p/gain",
            "/strings/p/voice/cutoff"
        ]
    );
}

#[test]
fn a_refused_import_leaves_no_output_no_definition_and_no_undo_step() {
    let (_stub, fetched) = serve("import/bopos-like");
    let mut project = fleet();
    let ids = names(&project, &["Strings", "Brass"]);
    // A track Path would move the template's addresses, so the template is refused.
    edit::apply(
        &mut project,
        ProjectEdit::SetTrackPath {
            track: ids[0],
            path: "/x".into(),
        },
    )
    .unwrap();
    let mut engine = Engine::new(project).unwrap();
    let before = engine.project().clone();
    let steps = engine.undo_label().map(str::to_owned);

    let plan = oscquery::plan(
        &before,
        &fetched,
        &request(&[(ids[0], "/strings"), (ids[1], "/brass")]),
    )
    .unwrap();
    let error = engine.execute(Command::Edit(plan.edit)).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Strings's Path (/x) would move "),
        "{error}"
    );
    // Applied straight to a set, the refusal leaves that set whole too.
    let mut direct = before.clone();
    let plan = oscquery::plan(
        &before,
        &fetched,
        &request(&[(ids[0], "/strings"), (ids[1], "/brass")]),
    )
    .unwrap();
    edit::apply(&mut direct, plan.edit).unwrap_err();
    assert_eq!(direct, before);
    // Everything the edit would have added is gone with it: the Output (added first), the
    // definition and the Surfaces, and no step was recorded.
    assert_eq!(engine.project(), &before);
    assert!(before.outputs.is_empty() && before.definitions.is_empty());
    assert_eq!(engine.undo_label().map(str::to_owned), steps);

    // The same import without the template is accepted: its absolute entries ignore the Path.
    let mut asked = request(&[(ids[0], ""), (ids[1], "")]);
    asked.relative = false;
    let plan = oscquery::plan(&before, &fetched, &asked).unwrap();
    engine.execute(Command::Edit(plan.edit)).unwrap();
    assert_eq!(engine.project().outputs.len(), 1);
}

#[test]
fn the_output_is_new_or_chosen_and_an_existing_one_keeps_its_destination() {
    let (_stub, fetched) = serve("import/bopos-like");
    let mut project = fleet();
    edit::apply(
        &mut project,
        ProjectEdit::AddOutput {
            name: "bopOS".into(),
            host: "10.1.1.1".into(),
            port: 7000,
        },
    )
    .unwrap();
    let ids = names(&project, &["Strings", "Brass", "All"]);
    let existing = project.outputs[0].id;
    let destination = |p: &Project, id: TrackId| {
        let d = &p.output(id).unwrap().output.as_ref().unwrap().destination;
        (d.host.clone(), d.port)
    };
    let import = |project: &mut Project, track: TrackId, output: OutputChoice| {
        let mut asked = request(&[(track, "")]);
        asked.relative = false;
        asked.pick = None;
        asked.output = output;
        let plan = oscquery::plan(project, &fetched, &asked).unwrap();
        edit::apply(project, plan.edit).unwrap();
    };

    // A new Output named like one already there gets a number, and the tracks send to it.
    import(&mut project, ids[0], OutputChoice::New);
    assert_eq!(
        project
            .outputs
            .iter()
            .map(|o| o.name.as_str())
            .collect::<Vec<_>>(),
        ["bopOS", "bopOS 2"]
    );
    let new = project.outputs[1].id;
    assert_eq!(destination(&project, new), ("127.0.0.1".to_owned(), 9000));
    assert_eq!(
        project.track(ids[0]).unwrap().route,
        Route::Outputs(vec![project.main.id, new])
    );

    // An existing Output keeps its destination: an import never overwrites one.
    import(&mut project, ids[1], OutputChoice::Existing(existing));
    assert_eq!(
        destination(&project, existing),
        ("10.1.1.1".to_owned(), 7000)
    );
    assert_eq!(project.outputs.len(), 2);
    assert_eq!(
        project.track(ids[1]).unwrap().route,
        Route::Outputs(vec![project.main.id, existing])
    );
    import(&mut project, ids[2], OutputChoice::Existing(existing));
    assert_eq!(
        destination(&project, existing),
        ("10.1.1.1".to_owned(), 7000)
    );

    // No Output: no route changes.
    let other = names(&project, &["Other"])[0];
    let route = project.track(other).unwrap().route.clone();
    import(&mut project, other, OutputChoice::None);
    assert_eq!(project.track(other).unwrap().route, route);
    assert_eq!(project.outputs.len(), 2);
    project.validate().unwrap();
}

#[test]
fn a_receiver_with_no_usable_destination_still_imports_its_definition() {
    // TCP only: the mapping proposes no Output, says so, and the definition is placed.
    let (tree, _) = fixture("import/bopos-like");
    let stub = Stub::start();
    stub.serve_server(
        &tree,
        r#"{"NAME":"tcp only","OSC_TRANSPORT":"TCP","OSC_PORT":9000}"#,
    );
    let fetched = fetch(&stub.url(), &Limits::default()).unwrap();
    let mut project = fleet();
    let strings = names(&project, &["Strings"])[0];
    let route = project.track(strings).unwrap().route.clone();
    let plan = oscquery::plan(
        &project,
        &fetched,
        &ImportRequest {
            tracks: vec![ImportTrack::new(strings)],
            ..ImportRequest::default()
        },
    )
    .unwrap();
    assert!(
        plan.mapping
            .notices
            .iter()
            .any(|n| n.code.code() == "tcp_unsupported")
    );
    edit::apply(&mut project, plan.edit).unwrap();
    assert!(project.outputs.is_empty());
    assert_eq!(project.track(strings).unwrap().route, route);
    assert_eq!(project.definitions.len(), 1);
}

#[test]
fn a_subtree_served_without_a_root_full_path_is_placed_by_the_url_it_came_from() {
    // `http://host/foo/bar` may answer with the subtree and a bare root.
    let stub = Stub::start();
    stub.reply(
        "/foo/bar",
        stub::Reply::Json(
            r#"{"CONTENTS":{"gain":{"FULL_PATH":"/foo/bar/gain","TYPE":"f","ACCESS":3,"VALUE":0.5,"RANGE":{"MIN":0,"MAX":1}}}}"#.into(),
        ),
    )
    .reply("/?HOST_INFO", stub::Reply::Json(r#"{"OSC_PORT":9000}"#.into()));
    let fetched = fetch(&stub.url_at("/foo/bar"), &Limits::default()).unwrap();
    let mut project = fleet();
    let strings = names(&project, &["Strings"])[0];
    let plan = oscquery::plan(
        &project,
        &fetched,
        &ImportRequest {
            tracks: vec![ImportTrack::new(strings)],
            ..ImportRequest::default()
        },
    )
    .unwrap();
    assert!(
        plan.mapping.skipped.is_empty(),
        "{:?}",
        plan.mapping.skipped
    );
    edit::apply(&mut project, plan.edit).unwrap();
    let definition = project.definitions.iter().next().unwrap();
    assert_eq!(definition.parameters[0].key.0, "foo_bar_gain");
    assert_eq!(
        definition.parameters[0].path,
        OscAddress::Absolute("/foo/bar/gain".into())
    );
    assert_eq!(
        definition
            .source
            .as_ref()
            .unwrap()
            .snapshot
            .as_ref()
            .unwrap()
            .url,
        stub.url_at("/foo/bar")
    );
}

#[test]
fn a_request_the_tree_cannot_serve_is_refused_before_any_edit() {
    let (_stub, fetched) = serve("import/bopos-like");
    let project = fleet();
    let strings = names(&project, &["Strings"])[0];
    let err = |asked: ImportRequest| oscquery::plan(&project, &fetched, &asked).unwrap_err();
    let one = || ImportRequest {
        tracks: vec![ImportTrack::new(strings)],
        ..ImportRequest::default()
    };
    assert_eq!(err(ImportRequest::default()), ImportError::NoTracks);
    assert_eq!(
        err(ImportRequest {
            relative: true,
            ..one()
        }),
        ImportError::RelativeNeedsSubtree
    );
    // The whole tree is no template mount.
    assert_eq!(
        err(ImportRequest {
            relative: true,
            pick: Some("/".into()),
            ..one()
        }),
        ImportError::RelativeNeedsSubtree
    );
    for pick in ["/nowhere", "/strings/p/nothing", "strings", "/strings/"] {
        assert_eq!(
            err(ImportRequest {
                pick: Some(pick.into()),
                ..one()
            }),
            ImportError::NoSuchSubtree(pick.into()),
            "{pick}"
        );
    }
    assert_eq!(
        err(ImportRequest {
            tracks: vec![ImportTrack::new(TrackId(999))],
            ..one()
        }),
        ImportError::UnknownTrack(TrackId(999))
    );
    assert_eq!(
        err(ImportRequest {
            output: OutputChoice::Existing(strings),
            ..one()
        }),
        ImportError::UnknownOutput(strings),
        "a clip track is no Output"
    );
    assert!(matches!(
        err(ImportRequest {
            tracks: vec![ImportTrack::at(
                strings,
                "no slash? fine, but spaces are not"
            )],
            ..one()
        }),
        ImportError::BadPath { .. }
    ));
    // A subtree with no method becomes no definition.
    let (_stub, empty) = {
        let stub = Stub::start();
        stub.serve_server(
            r#"{"FULL_PATH":"/","CONTENTS":{"a":{"FULL_PATH":"/a","TYPE":"f","ACCESS":1}}}"#,
            "{}",
        );
        let fetched = fetch(&stub.url(), &Limits::default()).unwrap();
        (stub, fetched)
    };
    assert_eq!(
        oscquery::plan(&project, &empty, &one()).unwrap_err(),
        ImportError::NothingToImport { skipped: 1 }
    );
}

#[test]
fn a_template_of_unlike_siblings_or_of_one_method_is_refused_naming_the_first_that_differs() {
    // Review 2 (2026-12-09): `/all/trig`, `/all/tilt` and `/all/bg` dropped together made three
    // Surfaces with trig's entries, so tilt's Surface sent `/all/tilt/play`, which bopOS doesn't
    // have, and lacked tilt's own `slope` and `angle`. Several nodes chosen together are taken
    // as like ones (seats), and unlike ones are refused before any edit.
    let (_stub, fetched) = serve("import/bopos-all");
    let project = fleet();
    let ids = names(&project, &["Strings", "Brass", "All"]);
    let fleet_of = |paths: &[&str]| {
        let tracks: Vec<(TrackId, &str)> = ids.iter().copied().zip(paths.iter().copied()).collect();
        let mut asked = request(&tracks);
        asked.pick = Some(paths[0].into());
        oscquery::plan(&project, &fetched, &asked)
    };
    let unlike = |pick: &str, sibling: Option<&str>| ImportError::UnlikeSibling {
        pick: pick.into(),
        sibling: sibling.map(Into::into),
    };

    let refused = fleet_of(&["/all/trig", "/all/tilt", "/all/bg"]).unwrap_err();
    assert_eq!(refused, unlike("/all/trig", Some("/all/tilt")));
    assert_eq!(
        refused.to_string(),
        "/all/tilt isn't shaped like /all/trig: import it by itself"
    );
    // The first that differs, wherever it stands; bg has fewer entries than tilt.
    assert_eq!(
        fleet_of(&["/all/tilt", "/all/tilt", "/all/bg"]).unwrap_err(),
        unlike("/all/tilt", Some("/all/bg"))
    );
    // Methods chosen together have nothing under them to share: the engine refused them only
    // when the edit was applied, in its own words ("no entry of the definition lies under").
    assert_eq!(
        fleet_of(&["/all/trig/play", "/all/trig/stop", "/all/trig/gain"]).unwrap_err(),
        unlike("/all/trig/play", Some("/all/trig/stop"))
    );
    let lone = fleet_of(&["/all/trig/gain"]).unwrap_err();
    assert_eq!(lone, unlike("/all/trig/gain", None));
    assert_eq!(
        lone.to_string(),
        "nothing under /all/trig/gain to be relative to"
    );
    // Like nodes still make a fleet, and a Target Path the fetched tree doesn't list has nothing
    // to compare: it keeps the picked subtree's defaults, as before.
    fleet_of(&["/all/trig", "/all/trig", "/elsewhere"]).unwrap();
}

#[test]
fn an_import_of_a_subtree_without_a_template_keeps_the_whole_address() {
    let (_stub, fetched) = serve("import/bopos-like");
    let mut project = fleet();
    let brass = names(&project, &["Brass"])[0];
    let plan = oscquery::plan(
        &project,
        &fetched,
        &ImportRequest {
            tracks: vec![ImportTrack::new(brass)],
            pick: Some("/brass".into()),
            ..ImportRequest::default()
        },
    )
    .unwrap();
    edit::apply(&mut project, plan.edit).unwrap();
    let id = project.definitions.iter().next().unwrap().id;
    let device = project.users_of(id)[0].1;
    assert!(project.surface_view(device).unwrap().path().is_empty());
    let definition = project.definitions.get(id).unwrap();
    assert!(definition.source.as_ref().unwrap().mount.is_empty());
    assert_eq!(
        definition
            .parameters
            .iter()
            .map(|p| p.key.0.as_str())
            .collect::<Vec<_>>(),
        ["brass_p_gain", "brass_p_voice_cutoff"]
    );
    assert_eq!(
        addresses(&project, id)[&("Brass".to_owned(), "brass_p_gain".to_owned())],
        "/brass/p/gain"
    );
}

#[test]
fn formats_before_24_are_refused_by_their_header() {
    // Format 19 existed only in development builds, and its reader was cut with the rest of
    // the pre-release trim (2026-12-08): a set saved as 19 is refused like any other version.
    // Formats 20 to 23 never shipped either. Format 24 shipped, so a frozen reader opens it;
    // the format 24 tests in `file/v24/tests.rs` cover that.
    let kept = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v19-template.ron");
    let text = fs::read_to_string(&kept).unwrap();
    assert!(text.contains("version: 32,"));
    assert!(file::load(&kept).is_ok());
    for version in [23, 22, 21, 20, 19, 18] {
        let path = temp(&format!("v{version}"));
        fs::write(
            &path,
            text.replace("version: 32,", &format!("version: {version},")),
        )
        .unwrap();
        let loaded = file::load(&path);
        let _ = fs::remove_file(&path);
        assert!(
            matches!(loaded, Err(file::FileError::UnsupportedVersion(v)) if v == version),
            "format {version}: {loaded:?}"
        );
    }
}

#[test]
fn an_entry_typed_in_later_has_no_source_so_a_refresh_can_tell_it_from_an_imported_one() {
    // An event added to the imported, shared definition (what typing a new lane path does)
    // reaches every user Surface, and holds no `source`: a refresh that replaces the definition
    // from a new fetch has to carry such entries across rather than drop them.
    let (_stub, fetched) = serve("import/bopos-like");
    let mut project = fleet();
    let ids = names(&project, &["Strings", "Brass"]);
    let plan = oscquery::plan(
        &project,
        &fetched,
        &request(&[(ids[0], "/strings"), (ids[1], "/brass")]),
    )
    .unwrap();
    edit::apply(&mut project, plan.edit).unwrap();
    let id = project.definitions.iter().next().unwrap().id;
    edit::apply(
        &mut project,
        ProjectEdit::EditDefinition {
            definition: id,
            edit: edit::DefinitionEdit::AddEvent {
                path: OscAddress::Relative("/e/extra".into()),
                name: "Extra".into(),
            },
        },
    )
    .unwrap();
    let definition = project.definitions.get(id).unwrap();
    assert_eq!(definition.events.len(), 2);
    assert!(definition.events[0].source.is_some());
    assert!(definition.events[1].source.is_none());
    assert_eq!(project.users_of(id).len(), 2);
    // The snapshot is still the one allocation.
    assert!(definition.source.as_ref().unwrap().snapshot.is_some());
}

#[test]
fn the_format_20_fixture_of_an_import_keeps_what_the_receiver_sent() {
    // `v20-imported.ron` is the bopOS-like fleet imported as a template onto three tracks
    // (written by this test file's import, its snapshot's URL set to a fixed one).
    let file_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v20-imported.ron");
    assert!(
        fs::read_to_string(&file_path)
            .unwrap()
            .contains("version: 32,")
    );
    let project = file::load(&file_path).unwrap();
    let definition = project.definitions.iter().next().unwrap();
    let source = definition.source.as_ref().unwrap();
    let snapshot = source.snapshot.as_ref().unwrap();
    let (tree, host_info) = fixture("import/bopos-like");
    assert_eq!(
        snapshot.tree, tree,
        "the tree is kept as the server sent it"
    );
    assert_eq!(snapshot.host_info.as_deref(), Some(host_info.as_str()));
    assert_eq!(snapshot.url, "http://127.0.0.1:8080/");
    assert_eq!(
        (snapshot.pick.as_str(), snapshot.fetched_at),
        ("/strings", Some(1_796_700_000))
    );
    assert_eq!(source.mount.as_str(), "/strings");
    assert_eq!(project.users_of(definition.id).len(), 3);
    // Reading the kept text with the importer's own reader gives the tree the mapping saw.
    let kept = oscquery::SourceTree::parse(&snapshot.tree, 64).unwrap();
    assert_eq!(kept.root.contents().unwrap().len(), 3);
}

/// Decided 2026-12-30: nothing trimmed to the part picked, nothing packed.
#[test]
fn an_import_of_one_part_keeps_the_whole_reply_as_readable_text() {
    let (_stub, fetched) = serve("import/bopos-like");
    let mut project = fleet();
    let strings = names(&project, &["Strings"])[0];
    let plan = oscquery::plan(&project, &fetched, &request(&[(strings, "/strings")])).unwrap();
    edit::apply(&mut project, plan.edit).unwrap();
    let definition = project.definitions.iter().next().unwrap();
    let snapshot = (definition.source.as_ref())
        .and_then(|source| source.snapshot.as_deref())
        .unwrap();
    assert_eq!(snapshot.pick.as_str(), "/strings");
    assert_eq!(snapshot.tree, fetched.tree_text);
    assert!(
        snapshot.tree.contains("/brass"),
        "a part that wasn't picked"
    );
    let file = temp("whole-reply");
    file::save(&file, &project).unwrap();
    let saved = fs::read_to_string(&file).unwrap();
    let _ = fs::remove_file(&file);
    let nodes = |text: &str| text.matches("FULL_PATH").count();
    assert_eq!(nodes(&saved), nodes(&fetched.tree_text));
}

/// Three seats of one shape, each reporting its own values: `/0` is picked as the template.
fn seats() -> (Stub, Fetched) {
    let seat = |at: &str, gain: &str, level: &str, top: u8, mode: &str, vals: &str| {
        format!(
            r#"{{"FULL_PATH":"/{at}","CONTENTS":{{
                "gain":{{"FULL_PATH":"/{at}/gain","TYPE":"f","ACCESS":3,{gain}
                    "RANGE":[{{"MIN":0,"MAX":1}}]}},
                "level":{{"FULL_PATH":"/{at}/level","TYPE":"f","ACCESS":3,{level}
                    "RANGE":[{{"MIN":0,"MAX":{top}}}]}},
                "mode":{{"FULL_PATH":"/{at}/mode","TYPE":"s","ACCESS":3,{mode}
                    "RANGE":[{{"VALS":{vals}}}]}}}}}}"#
        )
    };
    let tree = format!(
        r#"{{"FULL_PATH":"/","CONTENTS":{{"0":{},"1":{},"all":{}}}}}"#,
        seat(
            "0",
            r#""VALUE":[0.1],"#,
            r#""VALUE":[0.2],"#,
            1,
            r#""VALUE":["a"],"#,
            r#"["a","b"]"#
        ),
        // A level inside its own range but outside the picked one, which can't hold it.
        seat(
            "1",
            r#""VALUE":[0.9],"#,
            r#""VALUE":[2.0],"#,
            4,
            r#""VALUE":["b"],"#,
            r#"["a","b"]"#
        ),
        // No level reported, and a mode the picked options don't have.
        seat(
            "all",
            r#""VALUE":[0.5],"#,
            "",
            1,
            r#""VALUE":["c"],"#,
            r#"["a","b","c"]"#
        ),
    );
    let host_info = r#"{"NAME":"seats","OSC_IP":"127.0.0.1","OSC_PORT":9,"OSC_TRANSPORT":"UDP"}"#;
    let stub = Stub::start();
    stub.serve_server(&tree, host_info);
    let fetched = fetch(&stub.url(), &Limits::default()).unwrap();
    (stub, fetched)
}

#[test]
fn each_surface_a_template_places_starts_from_its_own_seats_values() {
    let (_stub, fetched) = seats();
    let mut project = fleet();
    let ids = names(&project, &["Strings", "Brass", "All"]);
    let mut asked = request(&[(ids[0], "/0"), (ids[1], "/1"), (ids[2], "/all")]);
    asked.pick = Some("/0".into());
    let plan = oscquery::plan(&project, &fetched, &asked).unwrap();
    edit::apply(&mut project, plan.edit).unwrap();
    project.validate().unwrap();

    let held = |track: TrackId| {
        let device = project.track(track).unwrap().devices.last().unwrap().id;
        let view = project.surface_view(device).unwrap();
        let get = |entry: &str| {
            view.instance
                .values
                .get(&EntryKey(entry.into()), &FieldKey("arg_1".into()))
                .cloned()
                .unwrap()
        };
        (get("gain"), get("level"), get("mode"))
    };
    let n = CurrentValue::Number;
    // The picked seat's values are the definition's defaults.
    assert_eq!(held(ids[0]), (n(0.1f32.into()), n(0.2f32.into()), n(0.0)));
    // Seat 1's own gain and mode ("b", option 1); its level of 2.0 doesn't fit, so seat 0's stays.
    assert_eq!(held(ids[1]), (n(0.9f32.into()), n(0.2f32.into()), n(1.0)));
    // `/all`'s own gain; no level reported and a mode not among the options keep the defaults.
    assert_eq!(held(ids[2]), (n(0.5f32.into()), n(0.2f32.into()), n(0.0)));
}

#[test]
fn a_template_is_refused_when_the_route_the_import_adds_would_move_an_address() {
    let (_stub, fetched) = serve("import/bopos-like");
    let refused = |project: &Project, asked: &ImportRequest| {
        let plan = oscquery::plan(project, &fetched, asked).unwrap();
        let mut tried = project.clone();
        let error = edit::apply(&mut tried, plan.edit).unwrap_err();
        assert_eq!(&tried, project);
        error.to_string()
    };
    let accepted = |project: &Project, asked: &ImportRequest| {
        let plan = oscquery::plan(project, &fetched, asked).unwrap();
        edit::apply(&mut project.clone(), plan.edit).unwrap();
    };
    let path = |project: &mut Project, track: TrackId, path: &str| {
        let path = path.into();
        edit::apply(project, ProjectEdit::SetTrackPath { track, path }).unwrap();
    };

    // An existing Output with a Path, chosen for tracks that route only to Main: the import
    // routes them to it, and its Path would move every address.
    let mut project = fleet();
    edit::apply(
        &mut project,
        ProjectEdit::AddOutput {
            name: "Stage".into(),
            host: "10.0.0.9".into(),
            port: 7000,
        },
    )
    .unwrap();
    let stage = project.outputs[0].id;
    let ids = names(&project, &["Strings", "Brass"]);
    let mut asked = request(&[(ids[0], "/strings"), (ids[1], "/brass")]);
    asked.output = OutputChoice::Existing(stage);
    accepted(&project, &asked);
    path(&mut project, stage, "/stage");
    let error = refused(&project, &asked);
    assert!(error.contains("/stage"), "{error}");

    // A track with a Path and an empty route: the new Output the import adds would carry it.
    let mut project = fleet();
    let strings = names(&project, &["Strings"])[0];
    edit::apply(
        &mut project,
        ProjectEdit::SetTrackRoutes {
            routes: vec![(strings, Route::empty())],
        },
    )
    .unwrap();
    let asked = request(&[(strings, "/strings")]);
    accepted(&project, &asked);
    path(&mut project, strings, "/x");
    let error = refused(&project, &asked);
    assert!(error.contains("/x"), "{error}");
}

/// Each entry's argument names, as the Surface editor and the face label them ("Arg 2" when
/// unnamed), by the entry's source TYPE.
fn argument_labels(view: &SurfaceView<'_>) -> BTreeMap<String, Vec<String>> {
    let labels = |fields: &[FieldDef]| -> Vec<String> {
        (fields.iter().enumerate())
            .map(|(position, f)| f.display_name(position).into_owned())
            .collect()
    };
    let source = |source: &Option<EntrySource>| {
        let source = source.as_ref().unwrap();
        format!("{} {}", source.origin.full_path, source.source_type)
    };
    (view.events().iter())
        .map(|e| (source(&e.source), labels(&e.fields)))
        .chain(
            view.parameters()
                .iter()
                .map(|p| (source(&p.source), labels(&p.fields))),
        )
        .collect()
}

#[test]
fn an_import_names_each_argument_as_the_receivers_argument_names_do() {
    // bopOS's `/all/trig` as it served it on 2026-12-09, with ARGUMENT_NAMES added as drafted.
    let (_stub, fetched) = serve("import/bopos-trig-names");
    let mut project = fleet();
    let all = names(&project, &["All"])[0];
    // Every overload of the gain ticked, so each form's names show.
    let forms = ["ff", "fff", "s", "ssfff"]
        .map(|form| FormChoice {
            full_path: "/all/trig/gain".into(),
            form: form.into(),
        })
        .to_vec();
    let plan = oscquery::plan(
        &project,
        &fetched,
        &ImportRequest {
            tracks: vec![ImportTrack::new(all)],
            forms,
            ..ImportRequest::default()
        },
    )
    .unwrap();
    assert!(
        !(plan.mapping.notices.iter()).any(|n| matches!(
            n.code,
            oscquery::NoticeCode::ArgumentNamesShape
                | oscquery::NoticeCode::ExtensionsNotAdvertised
        )),
        "{:?}",
        plan.mapping.notices
    );
    edit::apply(&mut project, plan.edit).unwrap();
    let id = project.definitions.iter().next().unwrap().id;
    let (track, device) = project.users_of(id)[0];
    let view = project.surface_view(device).unwrap();
    let strings = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    let expected: BTreeMap<String, Vec<String>> = [
        (
            "/all/trig/play sfffi",
            strings(&["folder", "density", "gain", "fade", "play2end"]),
        ),
        ("/all/trig/stop ", strings(&[])),
        ("/all/trig/gain f", strings(&["value"])),
        ("/all/trig/gain ff", strings(&["to", "duration_ms"])),
        (
            "/all/trig/gain fff",
            strings(&["from", "to", "duration_ms"]),
        ),
        ("/all/trig/gain s", strings(&["command"])),
        (
            "/all/trig/gain ssfff",
            strings(&["command", "shape", "min", "max", "period_ms"]),
        ),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    assert_eq!(argument_labels(&view), expected);
    // On the device: the parameter's argument as its host lists it.
    let track = project.tracks.iter().find(|t| t.id == track).unwrap();
    let host = track
        .host(&project.definitions, DeviceRef::Chain(device))
        .unwrap();
    let fields: Vec<String> = (host.parameters().iter())
        .filter(|p| p.key.0 != DEVICE_ON)
        .flat_map(|p| p.fields.iter().map(|f| f.name.to_string()))
        .collect();
    assert_eq!(fields, ["value"]);
}

/// The keys of `entries`, in order.
fn keys_of<'a>(entries: impl Iterator<Item = &'a EntryKey>) -> Vec<&'a str> {
    entries.map(|k| k.0.as_str()).collect()
}

#[test]
fn bopos_all_imports_each_nodes_own_form_and_a_ticked_overload_as_an_event() {
    // bopOS's `/all` as it served it on 2026-12-09: 15 methods, 7 of them with 4 overloads each.
    // Each node's own form only: 8 events and 7 parameters, keyed by path alone, where the
    // rules before made 43 entries (an event per command overload, keys suffixed by TYPE).
    let (_stub, fetched) = serve("import/bopos-all");
    let project = fleet();
    let all = names(&project, &["All"])[0];
    let request = ImportRequest {
        tracks: vec![ImportTrack::new(all)],
        ..ImportRequest::default()
    };
    let plan = oscquery::plan(&project, &fetched, &request).unwrap();
    let definition = &plan.mapping.definition;
    assert_eq!(
        keys_of(definition.events.iter().map(|e| &e.key)),
        [
            "all_trig_play",
            "all_trig_stop",
            "all_tilt_start",
            "all_tilt_stop",
            "all_bg_start",
            "all_bg_stop",
            "all_point_start",
            "all_point_stop",
        ]
    );
    assert_eq!(
        keys_of(definition.parameters.iter().map(|p| &p.key)),
        [
            "all_trig_gain",
            "all_tilt_gain",
            "all_tilt_slope",
            "all_tilt_angle",
            "all_bg_gain",
            "all_point_gain0",
            "all_point_gain1",
        ]
    );
    assert!(
        plan.mapping.skipped.is_empty(),
        "{:?}",
        plan.mapping.skipped
    );
    // The overloads are offered, each with the receiver's own description, for a person to tick.
    assert_eq!(plan.mapping.forms.len(), 7);
    let gain = &plan.mapping.forms[0];
    assert_eq!(gain.path, "/all/trig/gain");
    let offered: Vec<(Option<&str>, FormStatus)> = (gain.forms.iter())
        .map(|f| (f.source_type.as_deref(), f.status))
        .collect();
    assert_eq!(
        offered,
        [
            (Some("f"), FormStatus::Imported),
            (Some("ff"), FormStatus::Offered),
            (Some("fff"), FormStatus::Offered),
            (Some("s"), FormStatus::Offered),
            (Some("ssfff"), FormStatus::Offered),
        ]
    );
    assert_eq!(
        gain.forms[4].description,
        "LFO: shape, minimum, maximum, period in milliseconds (above 0)"
    );

    // Ticking the LFO form imports it as an event at the gain's address; only that later entry's
    // key carries the form, so the gain's own key stays what the unticked import made. The
    // snapshot keeps the whole reply either way.
    let ticked = ImportRequest {
        forms: vec![FormChoice {
            full_path: "/all/trig/gain".into(),
            form: "ssfff".into(),
        }],
        ..request
    };
    let plan = oscquery::plan(&project, &fetched, &ticked).unwrap();
    let definition = &plan.mapping.definition;
    assert_eq!(definition.events.len(), 9);
    assert_eq!(definition.parameters.len(), 7);
    let lfo = (definition.events.iter())
        .find(|e| e.key.0 == "all_trig_gain_ssfff")
        .expect("the ticked form is an event");
    assert_eq!(lfo.path, OscAddress::Absolute("/all/trig/gain".into()));
    assert_eq!(lfo.fields.len(), 5);
    assert_eq!(definition.parameters[0].key.0, "all_trig_gain");
    assert_eq!(definition.parameters[1].key.0, "all_tilt_gain");
    let snapshot = (definition.source.as_ref())
        .and_then(|s| s.snapshot.as_deref())
        .unwrap();
    assert_eq!(snapshot.tree, fetched.tree_text);
}

/// A tree with a family under `/seat`, each seat `gain` and `trig/note`, its gain its number in
/// hundredths; beside the seats, a master with an entry more, a seat whose gain is a string and a
/// lone method. Outside the family, a mixer with no sibling like it, two bare faders and a
/// container of nothing importable.
fn family(seats: &[&str]) -> (Stub, Fetched) {
    let seat = |at: &str, kind: &str, more: &str| {
        let gain: String = at.chars().filter(char::is_ascii_digit).collect();
        let gain: u32 = gain.parse().unwrap_or(99);
        let value = match kind {
            "f" => format!("{}", f64::from(gain) / 100.0),
            _ => "\"loud\"".to_owned(),
        };
        format!(
            r#""{at}":{{"FULL_PATH":"/seat/{at}","CONTENTS":{{
                "gain":{{"FULL_PATH":"/seat/{at}/gain","TYPE":"{kind}","ACCESS":3,"VALUE":[{value}]}},
                "trig":{{"FULL_PATH":"/seat/{at}/trig","CONTENTS":{{
                    "note":{{"FULL_PATH":"/seat/{at}/trig/note","TYPE":"if","ACCESS":2}}}}}}{more}}}}}"#
        )
    };
    let mut children: Vec<String> = seats.iter().map(|at| seat(at, "f", "")).collect();
    let more = r#","mute":{"FULL_PATH":"/seat/master/mute","TYPE":"T","ACCESS":3,"VALUE":[true]}"#;
    children.insert(1, seat("master", "f", more));
    children.push(seat("text", "s", ""));
    children
        .push(r#""count":{"FULL_PATH":"/seat/count","TYPE":"i","ACCESS":3,"VALUE":[4]}"#.into());
    let tree = format!(
        r#"{{"FULL_PATH":"/","CONTENTS":{{"seat":{{"FULL_PATH":"/seat","CONTENTS":{{{}}}}},
            "mixer":{{"FULL_PATH":"/mixer","CONTENTS":{{
                "level":{{"FULL_PATH":"/mixer/level","TYPE":"f","ACCESS":3,"VALUE":[0.5]}}}}}},
            "fader":{{"FULL_PATH":"/fader","CONTENTS":{{
                "1":{{"FULL_PATH":"/fader/1","TYPE":"f","ACCESS":3,"VALUE":[0.5]}},
                "2":{{"FULL_PATH":"/fader/2","TYPE":"f","ACCESS":3,"VALUE":[0.5]}}}}}},
            "meters":{{"FULL_PATH":"/meters","CONTENTS":{{
                "in":{{"FULL_PATH":"/meters/in","TYPE":"f","ACCESS":1,"VALUE":[0.5]}}}}}}}}}}"#,
        children.join(",")
    );
    let host_info = r#"{"NAME":"seats","OSC_IP":"127.0.0.1","OSC_PORT":9,"OSC_TRANSPORT":"UDP"}"#;
    let stub = Stub::start();
    stub.serve_server(&tree, host_info);
    let fetched = fetch(&stub.url(), &Limits::default()).unwrap();
    (stub, fetched)
}

/// A relative import of `pick` onto `track`, with a variable of the name its parent gives.
fn with_variable(track: TrackId, pick: &str) -> ImportRequest {
    ImportRequest {
        tracks: vec![ImportTrack::new(track)],
        pick: Some(pick.into()),
        relative: true,
        variable: Some(oscquery::variable_name(pick)),
        ..ImportRequest::default()
    }
}

/// Every address the tree publishes, by its `FULL_PATH`s.
fn published(node: &oscquery::SourceNode, all: &mut Vec<String>) {
    all.extend(node.full_path().map(str::to_owned));
    for (_, child) in node.contents().unwrap_or_default() {
        published(child, all);
    }
}

#[test]
fn a_relative_import_with_a_variable_reaches_every_like_sibling_and_rests_on_the_picked_one() {
    let (_stub, fetched) = family(&["0", "1", "2", "3", "all"]);
    let mut engine = Engine::new(fleet()).unwrap();
    let before = engine.project().clone();
    let track = names(&before, &["Strings"])[0];
    let plan = oscquery::plan(&before, &fetched, &with_variable(track, "/seat/3")).unwrap();

    // Unlike siblings are left out and named: one with an entry more, one whose gain takes
    // another type, and a method.
    let found = plan.variable.clone().unwrap();
    assert_eq!(found.unlike, ["/seat/master", "/seat/text", "/seat/count"]);
    let declared = found.variable.unwrap();
    assert_eq!(declared.values.text(), "0..3, all");

    engine.execute(Command::Edit(plan.edit)).unwrap();
    let after = engine.project().clone();
    after.validate().unwrap();
    let id = after.definitions.iter().next().unwrap().id;
    let source = after.definitions.get(id).unwrap().source.clone().unwrap();
    assert_eq!(source.mount.as_str(), "/seat/3");
    let [(_, device)] = after.users_of(id)[..] else {
        panic!("one Surface")
    };
    let view = after.surface_view(device).unwrap();
    assert_eq!(view.path().as_str(), "/seat/{seat}");
    assert_eq!(view.variables(), std::slice::from_ref(&declared));
    // At rest the Surface addresses exactly what was picked, holding the values it reported.
    assert_eq!(declared.current(), PathValue::Int(3));
    let at_rest = addresses(&after, id);
    assert_eq!(
        at_rest.values().map(String::as_str).collect::<Vec<_>>(),
        ["/seat/3/gain", "/seat/3/trig/note"]
    );
    assert_eq!(
        view.instance
            .values
            .get(&EntryKey("gain".into()), &FieldKey("arg_1".into())),
        Some(&CurrentValue::Number(0.03f32.into()))
    );

    // Each value of the control makes addresses the receiver published.
    let mut all = Vec::new();
    published(&fetched.tree.root, &mut all);
    let mut reached = Vec::new();
    for value in declared.values.iter() {
        let mut moved = after.clone();
        let edit = ProjectEdit::SetParameter {
            target: ParameterRef {
                track,
                device: DeviceRef::Chain(device),
                key: ParameterKey(TARGET_PATH.into()),
            },
            values: vec![(
                declared.field_key(),
                declared.values.number(&value).unwrap(),
            )],
        };
        edit::apply(&mut moved, edit).unwrap();
        for address in addresses(&moved, id).into_values() {
            assert!(all.contains(&address), "{address}");
            reached.push(address);
        }
    }
    reached.dedup();
    assert_eq!(reached.len(), 10, "{reached:?}");

    assert_eq!(engine.undo_label(), Some("Import Receiver"));
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &before);
}

#[test]
fn a_variable_over_a_family_at_the_trees_root_holds_the_nodes_names() {
    let (_stub, fetched) = serve("import/bopos-like");
    let mut project = fleet();
    let track = names(&project, &["Other"])[0];
    let plan = oscquery::plan(&project, &fetched, &with_variable(track, "/brass")).unwrap();
    let found = plan.variable.clone().unwrap();
    assert_eq!(found.unlike, Vec::<String>::new());
    edit::apply(&mut project, plan.edit).unwrap();
    let device = project.track(track).unwrap().devices.last().unwrap().id;
    let view = project.surface_view(device).unwrap();
    assert_eq!(view.path().as_str(), "/{var}");
    let [variable] = view.variables() else {
        panic!("one variable")
    };
    assert_eq!(variable.values.text(), "strings, brass, all");
    assert_eq!(variable.current(), PathValue::String("brass".into()));
}

/// A relative import opens with the editor showing, which holds its Target Path; any other opens
/// collapsed.
#[test]
fn only_a_relative_import_opens_with_its_editor_showing() {
    let (_stub, fetched) = family(&["0", "1"]);
    let project = fleet();
    let track = names(&project, &["Strings"])[0];
    let relative = ImportRequest {
        variable: None,
        ..with_variable(track, "/seat/1")
    };
    let absolute = ImportRequest {
        relative: false,
        ..relative.clone()
    };
    for (asked, expanded) in [
        (absolute, false),
        (relative, true),
        (with_variable(track, "/seat/1"), true),
    ] {
        let mut project = project.clone();
        let plan = oscquery::plan(&project, &fetched, &asked).unwrap();
        edit::apply(&mut project, plan.edit).unwrap();
        let [device] = &project.track(track).unwrap().devices[..] else {
            panic!("one Surface")
        };
        assert_eq!(device.expanded, expanded, "{asked:?}");
    }
}

/// `check` answers for a request before a track is chosen, as `plan` would once one is.
#[test]
fn a_check_with_no_track_gives_what_the_plan_gives() {
    let (_stub, fetched) = family(&["0", "1", "all"]);
    let project = fleet();
    let track = names(&project, &["Strings"])[0];
    for pick in ["/", "/seat/1", "/mixer", "/fader/1", "/meters", "/nowhere"] {
        for (template, variable) in [(false, false), (true, false), (true, true), (false, true)] {
            let mut asked = with_variable(track, pick);
            asked.relative = template;
            if !variable {
                asked.variable = None;
            }
            let planned = oscquery::plan(&project, &fetched, &asked);
            asked.tracks.clear();
            let checked = oscquery::check(&fetched, &asked);
            assert_eq!(
                checked.map(|c| (c.mapping, c.variable)),
                planned.map(|p| (p.mapping, p.variable)),
                "{pick} {template} {variable}"
            );
        }
    }
}

#[test]
fn a_relative_import_that_cannot_apply_is_refused_and_says_why() {
    let (_stub, fetched) = family(&["0", "1"]);
    let project = fleet();
    let ids = names(&project, &["Strings", "Brass"]);
    let refused = |asked: &ImportRequest| oscquery::plan(&project, &fetched, asked).unwrap_err();
    let relative = |pick: &str| ImportRequest {
        variable: None,
        ..with_variable(ids[0], pick)
    };
    let variable = |pick: &str| with_variable(ids[0], pick);

    // The whole tree, a method with nothing under it, and a node that makes no entry: refused
    // with a variable or without one.
    for asked in [relative("/"), variable("/")] {
        let error = refused(&asked);
        assert_eq!(error, ImportError::RelativeNeedsSubtree);
        assert_eq!(
            error.to_string(),
            "the whole tree has nothing to be relative to"
        );
    }
    for asked in [relative("/fader/1"), variable("/fader/1")] {
        assert_eq!(
            refused(&asked).to_string(),
            "nothing under /fader/1 to be relative to"
        );
    }
    for asked in [relative("/meters"), variable("/meters")] {
        assert_eq!(refused(&asked), ImportError::NothingToImport { skipped: 1 });
    }
    // A container with no sibling of its shape imports relatively, but not with a variable.
    oscquery::plan(&project, &fetched, &relative("/mixer")).unwrap();
    let error = refused(&variable("/mixer"));
    assert_eq!(error, ImportError::NoLikeSibling("/mixer".into()));
    assert_eq!(error.to_string(), "no sibling is shaped like /mixer");

    // A variable needs a relative import, a name it can hold, and one track whose Target Path
    // it makes.
    assert_eq!(
        refused(&ImportRequest {
            relative: false,
            ..variable("/seat/0")
        }),
        ImportError::VariableNeedsRelative
    );
    for name in ["", "Seat", "a b", "{seat}"] {
        let error = refused(&ImportRequest {
            variable: Some(name.into()),
            ..variable("/seat/0")
        });
        assert!(
            matches!(&error, ImportError::BadVariableName { name: n, .. } if n == name),
            "{error}"
        );
    }
    for tracks in [
        vec![ImportTrack::new(ids[0]), ImportTrack::new(ids[1])],
        vec![ImportTrack::at(ids[0], "/seat/1")],
    ] {
        assert_eq!(
            refused(&ImportRequest {
                tracks,
                ..variable("/seat/0")
            }),
            ImportError::VariableTakesOneTrack
        );
    }
}

#[test]
fn a_sibling_named_like_a_range_is_left_out_and_the_rest_make_the_variable() {
    let (_stub, fetched) = family(&["1", "2", "1..2", "3"]);
    let project = fleet();
    let track = names(&project, &["Strings"])[0];
    let plan = oscquery::plan(&project, &fetched, &with_variable(track, "/seat/1")).unwrap();
    let found = plan.variable.unwrap();
    assert_eq!(found.variable.unwrap().values.text(), "1..3");
    assert!(
        found.unlike.contains(&"/seat/1..2".to_owned()),
        "{:?}",
        found.unlike
    );
}

#[test]
fn a_family_too_large_for_a_variable_imports_relative_without_one_and_says_why() {
    let seats: Vec<String> = (0..257).map(|n| format!("s{n}")).collect();
    let seats: Vec<&str> = seats.iter().map(String::as_str).collect();
    let mut project = fleet();
    let track = names(&project, &["Strings"])[0];
    let import = |project: &mut Project, seats: &[&str]| {
        let (_stub, fetched) = family(seats);
        let plan = oscquery::plan(project, &fetched, &with_variable(track, "/seat/s1")).unwrap();
        edit::apply(project, plan.edit).unwrap();
        let device = project.track(track).unwrap().devices.last().unwrap().id;
        let view = project.surface_view(device).unwrap();
        let path = view.path().as_str().to_owned();
        (path, view.variables().len(), plan.variable.unwrap())
    };
    let (path, declared, found) = import(&mut project, &seats);
    assert_eq!((path.as_str(), declared), ("/seat/s1", 0));
    assert_eq!(
        found.variable.unwrap_err().to_string(),
        "a variable's values hold at most 256 names"
    );
    // One fewer fits.
    let (path, declared, _) = import(&mut project, &seats[..256]);
    assert_eq!((path.as_str(), declared), ("/seat/{seat}", 1));
}

#[test]
fn an_import_edit_refuses_a_brace_without_its_variable_and_a_path_that_would_move_an_address() {
    let (_stub, fetched) = family(&["0", "1"]);
    let mut project = fleet();
    let track = names(&project, &["Strings"])[0];
    let plan = oscquery::plan(&project, &fetched, &with_variable(track, "/seat/0")).unwrap();
    let ProjectEdit::ImportReceiver(import) = &plan.edit else {
        panic!("an import")
    };
    let mut undeclared = import.clone();
    undeclared.surfaces[0].variables.clear();
    let before = project.clone();
    let error = edit::apply(&mut project, ProjectEdit::ImportReceiver(undeclared)).unwrap_err();
    assert!(error.to_string().contains("no variable named seat"));
    assert_eq!(project, before);

    // The variable changes nothing about the refusal a relative import gives.
    edit::apply(
        &mut project,
        ProjectEdit::SetTrackPath {
            track,
            path: "/stage".into(),
        },
    )
    .unwrap();
    let before = project.clone();
    let error = edit::apply(&mut project, plan.edit).unwrap_err();
    assert!(error.to_string().contains("/stage"), "{error}");
    assert_eq!(project, before);
}
