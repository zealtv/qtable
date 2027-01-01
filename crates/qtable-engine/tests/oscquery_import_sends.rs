//! Importing is silent (decided 2026-12-08, after the first live import sent a receiver 388 values
//! at once): an import, its undo and its redo send no OSC, whatever else the track already sends,
//! and opening or loading the set it made sends none either. A value the user then changes goes
//! out as before. Every destination here, Main's included, is a UDP socket of the test's own on
//! 127.0.0.1, so nothing reaches a real receiver.

#[path = "support/oscquery_stub.rs"]
mod stub;

use std::time::Duration;

use qtable_engine::edit::{self, NewTrackLoad, ProjectEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::file;
use qtable_engine::model::*;
use qtable_engine::oscquery::{self, ImportRequest, ImportTrack, Limits, OutputChoice, fetch};
use qtable_test_support::TestReceiver;
use rosc::OscType;
use stub::Stub;

/// A parameter the receiver reported, one it didn't, an Int, and an event.
const TREE: &str = r#"{"FULL_PATH":"/","CONTENTS":{
  "gain":{"FULL_PATH":"/gain","TYPE":"f","ACCESS":3,"VALUE":[0.8],"RANGE":[{"MIN":0.0,"MAX":1.0}]},
  "level":{"FULL_PATH":"/level","TYPE":"f","ACCESS":3,"RANGE":[{"MIN":0.0,"MAX":1.0}]},
  "voices":{"FULL_PATH":"/voices","TYPE":"i","ACCESS":3,"VALUE":[4],"RANGE":[{"MIN":1,"MAX":16}]},
  "note":{"FULL_PATH":"/note","TYPE":"ii","ACCESS":2,"RANGE":[{"MIN":0,"MAX":127},{"MIN":0,"MAX":127}]}
}}"#;

/// Long enough for several output frames (60 Hz by default) to have gone.
const QUIET: Duration = Duration::from_millis(250);

fn silent(receivers: &[&TestReceiver], after: &str) {
    for (index, receiver) in receivers.iter().enumerate() {
        if let Ok(messages) = receiver.wait_for_messages(1, QUIET) {
            panic!("{after} sent receiver {index} {:?}", messages[0].1);
        }
    }
}

fn receive(receiver: &TestReceiver) -> rosc::OscMessage {
    receiver
        .wait_for_messages(1, Duration::from_secs(2))
        .unwrap()
        .remove(0)
        .1
}

fn undo_and_redo(engine: &mut Engine, receivers: &[&TestReceiver], what: &str) {
    engine.execute(Command::Undo).unwrap();
    silent(receivers, &format!("undoing {what}"));
    engine.execute(Command::Redo).unwrap();
    silent(receivers, &format!("redoing {what}"));
}

/// The served receiver, its OSC port the test receiver's.
fn serve(receiver: &TestReceiver) -> (Stub, oscquery::Fetched) {
    let host_info = format!(
        r#"{{"NAME":"Synth","OSC_PORT":{},"OSC_TRANSPORT":"UDP"}}"#,
        receiver.addr().port()
    );
    let stub = Stub::start();
    stub.serve_server(TREE, &host_info);
    let fetched = fetch(&stub.url(), &Limits::default()).unwrap();
    (stub, fetched)
}

/// Main sends to `main`, not to the default 127.0.0.1:9000.
fn main_to(project: &mut Project, main: &TestReceiver) {
    project.main.destination_mut().unwrap().port = main.addr().port();
}

fn import(engine: &mut Engine, fetched: &oscquery::Fetched, track: TrackId, output: OutputChoice) {
    let plan = oscquery::plan(
        engine.project(),
        fetched,
        &ImportRequest {
            tracks: vec![ImportTrack::new(track)],
            output,
            ..ImportRequest::default()
        },
    )
    .unwrap();
    engine.execute(Command::Edit(plan.edit)).unwrap();
}

/// The last Surface's parameter at `key` on `track`.
fn parameter(project: &Project, track: TrackId, key: &str) -> ParameterRef {
    let device = project.track(track).unwrap().devices.last().unwrap().id;
    ParameterRef {
        track,
        device: DeviceRef::Chain(device),
        key: ParameterKey(key.into()),
    }
}

fn set(engine: &mut Engine, target: ParameterRef, value: f64) {
    engine
        .execute(Command::Edit(ProjectEdit::SetParameter {
            target,
            values: vec![(FieldKey("arg_1".into()), value)],
        }))
        .unwrap();
}

#[test]
fn an_import_its_undo_and_redo_and_loading_its_set_send_nothing_until_a_value_changes() {
    let (receiver, main) = (TestReceiver::bind().unwrap(), TestReceiver::bind().unwrap());
    let (_stub, fetched) = serve(&receiver);
    let mut project = Project::default();
    edit::apply(
        &mut project,
        ProjectEdit::AddTrack {
            name: "Lead".into(),
        },
    )
    .unwrap();
    main_to(&mut project, &main);
    let mut engine = Engine::new(project).unwrap();
    let lead = engine.project().tracks[0].id;
    import(&mut engine, &fetched, lead, OutputChoice::New);
    let imported = engine.project().clone();
    // The import made an Output at the test receiver and routed the track to it, beside Main.
    let output = imported.outputs.last().unwrap();
    assert_eq!(
        output.output.as_ref().unwrap().destination.port,
        receiver.addr().port()
    );
    assert_eq!(
        imported.track(lead).unwrap().route,
        Route::Outputs(vec![imported.main.id, output.id])
    );
    silent(&[&receiver, &main], "the import");
    undo_and_redo(&mut engine, &[&receiver, &main], "the import");

    // A value the user changes goes out, alone, to each Output the track routes to.
    let gain = parameter(engine.project(), lead, "gain");
    set(&mut engine, gain, 0.25);
    for to in [&receiver, &main] {
        let sent = receive(to);
        assert_eq!(
            (sent.addr.as_str(), sent.args.as_slice()),
            ("/gain", [OscType::Float(0.25)].as_slice())
        );
    }
    silent(&[&receiver, &main], "one changed value");

    // Loading the imported set into the running engine, and opening it in a new one.
    engine
        .execute(Command::LoadProject(imported.clone()))
        .unwrap();
    silent(&[&receiver, &main], "loading the imported set");
    let path = std::env::temp_dir().join(format!("qtable-import-sends-{}.ron", std::process::id()));
    file::save(&path, &imported).unwrap();
    let opened = Engine::new(file::load(&path).unwrap()).unwrap();
    let _ = std::fs::remove_file(&path);
    silent(&[&receiver, &main], "opening the saved set");
    drop(opened);
}

/// A hand-made Surface with one parameter, `/point`, on a new track routed as `route` says.
fn hand_made(project: &mut Project, name: &str, route: impl Fn(&Project) -> Route) -> TrackId {
    edit::apply(project, ProjectEdit::AddTrack { name: name.into() }).unwrap();
    let track = project.tracks.last().unwrap().id;
    let device = project.next_device_id();
    let entry = EntryKey("point".into());
    let mut field = FieldDef::new(FieldKey("arg_1".into()), FieldType::Float, true);
    field.range = Some([0.0, 1.0]);
    let mut instance = SurfaceDevice::new(DefinitionId(0));
    instance.values.set_number(&entry, &field.key, 0.3);
    instance.definition = project.definitions.add(DefinitionData {
        parameters: vec![ParameterDef {
            key: entry,
            name: "Point".into(),
            path: OscAddress::Relative("/point".into()),
            fields: vec![field],
            send_mode: SendMode::Continuous,
            description: String::new(),
            source: None,
        }],
        ..DefinitionData::new(DefinitionId(0), name)
    });
    let route = route(project);
    let strip = project.track_mut(track).unwrap();
    strip.route = route;
    strip.devices.push(Device {
        id: device,
        name: name.into(),
        active: true,
        expanded: false,
        kind: DeviceKind::Surface(instance),
    });
    track
}

/// The case found on 2026-12-08: a track already sending a Surface of its own gains the imported
/// receiver as a recipient, so a send keyed on the imported definition alone would still give
/// that Surface's values to the new receiver; and an import into an Output already in the set
/// routes a track to it that didn't send there.
#[test]
fn an_import_sends_nothing_of_a_surface_already_on_the_track_to_a_new_or_an_existing_output() {
    let [old, new, main] = [(); 3].map(|_| TestReceiver::bind().unwrap());
    let (_stub, fetched) = serve(&new);
    let mut project = Project::default();
    main_to(&mut project, &main);
    let out = TrackId(500);
    project.outputs.push(Track::new_output(
        out,
        "Old",
        "127.0.0.1",
        old.addr().port(),
    ));
    let lead = hand_made(&mut project, "Lead", |_| Route::single(out));
    let pad = hand_made(&mut project, "Pad", |_| Route::empty());
    project.validate().unwrap();
    let mut engine = Engine::new(project).unwrap();
    let receivers = [&old, &new, &main];
    silent(&receivers, "opening the set");

    // Onto the routed track, with a new Output: Lead's /point would newly reach it.
    import(&mut engine, &fetched, lead, OutputChoice::New);
    silent(&receivers, "an import beside a routed Target");
    undo_and_redo(&mut engine, &receivers, "an import beside a routed Target");

    // Onto the unrouted track, into the Output already there: Pad's /point would newly reach it.
    import(&mut engine, &fetched, pad, OutputChoice::Existing(out));
    assert_eq!(
        engine.project().track(pad).unwrap().route,
        Route::single(out)
    );
    silent(&receivers, "an import into an existing Output");
    undo_and_redo(&mut engine, &receivers, "an import into an existing Output");

    // The hand-made Surface on Pad now reaches the old Output: its value goes once it changes.
    let device = engine.project().track(pad).unwrap().devices[0].id;
    set(
        &mut engine,
        ParameterRef {
            track: pad,
            device: DeviceRef::Chain(device),
            key: ParameterKey("point".into()),
        },
        0.6,
    );
    let sent = receive(&old);
    assert_eq!(
        (sent.addr.as_str(), sent.args.as_slice()),
        ("/point", [OscType::Float(0.6)].as_slice())
    );
    silent(&receivers, "one changed value");

    // Only an import's steps are quiet: undoing a route taken away brings it back between ends
    // that were both there, so Pad's /point (and its imported /gain) go again.
    engine
        .execute(Command::Edit(ProjectEdit::ToggleOutputInRoute {
            tracks: vec![pad],
            output: out,
        }))
        .unwrap();
    silent(&receivers, "taking the route away");
    engine.execute(Command::Undo).unwrap();
    let mut again: Vec<String> = old
        .wait_for_messages(2, Duration::from_secs(2))
        .unwrap()
        .into_iter()
        .map(|(_, m)| m.addr)
        .collect();
    again.sort();
    assert_eq!(again, ["/gain", "/point"], "undoing a route's removal");
}

/// An import onto a track of its own is one step with the import's name, and as quiet: its undo and redo
/// send nothing either.
#[test]
fn an_import_onto_a_new_track_is_one_step_and_sends_nothing() {
    let (receiver, main) = (TestReceiver::bind().unwrap(), TestReceiver::bind().unwrap());
    let (_stub, fetched) = serve(&receiver);
    let mut project = Project::default();
    let lead = ProjectEdit::AddTrack {
        name: "Lead".into(),
    };
    edit::apply(&mut project, lead).unwrap();
    main_to(&mut project, &main);
    let lead = project.tracks[0].id;
    let mut engine = Engine::new(project.clone()).unwrap();
    let request = ImportRequest {
        tracks: vec![ImportTrack::new(lead)],
        output: OutputChoice::New,
        ..ImportRequest::default()
    };
    let plan = oscquery::plan(engine.project(), &fetched, &request).unwrap();
    let ProjectEdit::ImportReceiver(import) = plan.edit else {
        panic!("an import's edit");
    };
    let load = ProjectEdit::LoadOnNewTrack {
        name: "Synth".into(),
        load: NewTrackLoad::Import(import),
    };
    engine.execute(Command::Edit(load)).unwrap();
    let set = engine.project();
    let [first, added] = &set.tracks[..] else {
        panic!("one track more");
    };
    assert!(first.devices.is_empty(), "the track the plan named");
    assert_eq!((added.name.as_str(), added.devices.len()), ("Synth", 1));
    assert_eq!(
        added.route,
        Route::Outputs(vec![set.main.id, set.outputs[0].id])
    );
    assert_eq!(engine.undo_label(), Some("Import Receiver"));
    let heard = [&receiver, &main];
    silent(&heard, "the import onto a new track");
    undo_and_redo(&mut engine, &heard, "the import onto a new track");
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project().tracks, project.tracks);
    assert!(engine.project().outputs.is_empty(), "one step took it all");
    assert!(!engine.can_undo());
}

/// Routing a track to a receiver by its address makes the Output and the route in one step, and what the
/// track's controls hold goes to it at once, as when an Output is ticked by hand.
#[test]
fn a_track_routed_to_an_address_sends_its_values_there_at_once() {
    let (receiver, main) = (TestReceiver::bind().unwrap(), TestReceiver::bind().unwrap());
    let (_stub, fetched) = serve(&receiver);
    let mut project = Project::default();
    let lead = ProjectEdit::AddTrack {
        name: "Lead".into(),
    };
    edit::apply(&mut project, lead).unwrap();
    main_to(&mut project, &main);
    let mut engine = Engine::new(project).unwrap();
    let lead = engine.project().tracks[0].id;
    import(&mut engine, &fetched, lead, OutputChoice::None);
    let before = engine.project().clone();
    let route = |name: &str| {
        Command::Edit(ProjectEdit::RouteTrackTo {
            track: lead,
            name: name.into(),
            destination: Destination {
                host: "127.0.0.1".into(),
                port: receiver.addr().port(),
                mode: UdpMode::Unicast,
            },
        })
    };
    engine.execute(route("Mixer")).unwrap();
    let set = engine.project();
    assert_eq!(set.outputs.len(), 1);
    assert_eq!(set.outputs[0].name, "Mixer");
    assert_eq!(
        set.resolved_route(lead),
        [set.main.id, set.outputs[0].id],
        "added to the route"
    );
    let mut sent: Vec<String> = receiver
        .wait_for_messages(2, Duration::from_secs(2))
        .unwrap()
        .into_iter()
        .map(|(_, message)| message.addr)
        .collect();
    sent.sort();
    // Not `/level`, whose value the receiver never gave.
    assert_eq!(sent, ["/gain", "/voices"]);
    silent(&[&receiver, &main], "what the route had sent already");

    // Again it changes nothing: the Output is found by its address, whatever it is called.
    let revision = engine.project().clone();
    engine.execute(route("Another")).unwrap();
    assert_eq!(*engine.project(), revision);
    assert_eq!(engine.undo_label(), Some("Route Track"));
    engine.execute(Command::Undo).unwrap();
    assert_eq!(*engine.project(), before, "the Output and the route");
}
