//! Loading a preset is silent (decided 2026-12-22): the load, its undo and its redo send none of
//! the preset's values, stopped or playing, whether its Output is the set's own or a new one. The
//! Surface shows the values, and each goes out when its control next moves, or at Play. What sends
//! by a rule of its own still does: a track turned on, Every Frame, Refresh, an envelope, and the
//! points of a Particles device while playing. Every destination here, Main's included, is a UDP
//! socket of the test's own on 127.0.0.1, so nothing reaches a real receiver.
use std::time::Duration;

use qtable_engine::edit::{self, NewTrackLoad, Preset, ProjectEdit, SurfaceEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use rosc::{OscMessage, OscType};

/// Long enough for several output frames (30 Hz by default) to have gone.
const QUIET: Duration = Duration::from_millis(250);
const SOON: Duration = Duration::from_secs(3);

fn silent(receivers: &[&TestReceiver], after: &str) {
    for (index, receiver) in receivers.iter().enumerate() {
        if let Ok(messages) = receiver.wait_for_messages(1, QUIET) {
            panic!("{after} sent receiver {index} {:?}", messages[0].1);
        }
    }
}

/// The next `count` messages, by address.
fn receive(receiver: &TestReceiver, count: usize, after: &str) -> Vec<(String, Vec<OscType>)> {
    let mut got: Vec<_> = receiver
        .wait_for_messages(count, SOON)
        .unwrap_or_else(|error| panic!("{after}: {error:?}"))
        .into_iter()
        .map(|(_, OscMessage { addr, args })| (addr, args))
        .collect();
    got.sort_by(|a, b| a.0.cmp(&b.0));
    got
}

fn change(set: &mut Project, change: ProjectEdit) {
    edit::apply(set, change).unwrap();
}

fn run(engine: &mut Engine, edit: ProjectEdit) {
    engine.execute(Command::Edit(edit)).unwrap();
}

fn parameter(name: &str, fields: Vec<FieldDef>, send_mode: SendMode) -> ParameterDef {
    ParameterDef {
        key: EntryKey(name.into()),
        name: name.into(),
        path: OscAddress::Relative(format!("/{name}")),
        fields,
        send_mode,
        description: String::new(),
        source: None,
    }
}

fn field(value_type: FieldType) -> FieldDef {
    FieldDef::new(FieldKey("v".into()), value_type, true)
}

/// Put a Surface with `parameters` on `track`, holding `values`.
fn add_surface(
    set: &mut Project,
    track: TrackId,
    parameters: Vec<ParameterDef>,
    values: &[(&str, f64)],
) -> DeviceId {
    let mut surface = SurfaceDevice::new(DefinitionId(0));
    surface.definition = set.definitions.add(DefinitionData {
        parameters,
        ..DefinitionData::new(DefinitionId(0), "Rig")
    });
    for (entry, value) in values {
        surface
            .values
            .set_number(&EntryKey((*entry).into()), &FieldKey("v".into()), *value);
    }
    let id = set.next_device_id();
    set.track_mut(track).unwrap().devices.push(Device {
        id,
        name: "Rig".into(),
        active: true,
        expanded: false,
        kind: DeviceKind::Surface(surface),
    });
    set.seed_values();
    set.validate().unwrap();
    id
}

/// A set with one track, "Visuals", routed to Main as a new track is, and Main at `main`.
fn one_track(main: &TestReceiver) -> (Project, TrackId) {
    let mut set = Project::default();
    let name = "Visuals".to_owned();
    change(&mut set, ProjectEdit::AddTrack { name });
    set.main.destination_mut().unwrap().port = main.addr().port();
    let track = set.tracks[0].id;
    (set, track)
}

fn add_output(set: &mut Project, name: &str, to: &TestReceiver) -> TrackId {
    let edit = ProjectEdit::AddOutput {
        name: name.into(),
        host: "127.0.0.1".into(),
        port: to.addr().port(),
    };
    change(set, edit);
    set.outputs.last().unwrap().id
}

/// The preset `device` makes, its track sending to one Output, "Desk", at `desk`.
fn preset_of(mut set: Project, track: TrackId, device: DeviceId, stage: OutputStage) -> Preset {
    let output = set.outputs[0].id;
    change(&mut set, ProjectEdit::SetOutputStage { output, stage });
    let routes = vec![(track, Route::single(output))];
    change(&mut set, ProjectEdit::SetTrackRoutes { routes });
    Preset::of(&set, device).unwrap()
}

/// A Surface at `/rig/{box}` with a parameter of each kind of value, none at its default.
fn rig(desk: &TestReceiver) -> Preset {
    let (mut set, track) = one_track(desk);
    add_output(&mut set, "Desk", desk);
    let mut steps = field(FieldType::Int);
    steps.range = Some([0.0, 16.0]);
    let device = add_surface(
        &mut set,
        track,
        vec![
            parameter("gain", vec![field(FieldType::Float)], SendMode::Continuous),
            parameter("lit", vec![field(FieldType::Bool)], SendMode::Continuous),
            parameter("look", vec![field(FieldType::String)], SendMode::OnRelease),
            parameter("steps", vec![steps], SendMode::Continuous),
        ],
        &[("gain", 0.3), ("lit", 1.0), ("look", 1.0), ("steps", 5.0)],
    );
    for edit in [
        SurfaceEdit::SetPath("/rig".into()),
        SurfaceEdit::AddVariable {
            name: "box".into(),
            values: VariableValues::range(2, 4),
        },
    ] {
        change(&mut set, ProjectEdit::EditSurface { device, edit });
    }
    preset_of(set, track, device, OutputStage::default())
}

/// What every control of `rig` sends, `gain` holding `gain`.
fn rig_sends(gain: f32) -> Vec<(String, Vec<OscType>)> {
    [
        ("gain", OscType::Float(gain)),
        ("lit", OscType::Bool(true)),
        ("look", OscType::String("Two".into())),
        ("steps", OscType::Int(5)),
    ]
    .map(|(name, value)| (format!("/rig/2/{name}"), vec![value]))
    .to_vec()
}

/// A Surface with one Float parameter, `/level` at 0.4.
fn level(desk: &TestReceiver, send_mode: SendMode, stage: OutputStage) -> Preset {
    let (mut set, track) = one_track(desk);
    add_output(&mut set, "Desk", desk);
    let level = parameter("level", vec![field(FieldType::Float)], send_mode);
    let device = add_surface(&mut set, track, vec![level], &[("level", 0.4)]);
    preset_of(set, track, device, stage)
}

fn load(track: TrackId, preset: &Preset) -> ProjectEdit {
    ProjectEdit::LoadPreset {
        track,
        preset: Box::new(preset.clone()),
        at: None,
    }
}

/// Load `preset`, undo it and redo it, hearing nothing from any of them.
fn loads_in_silence(
    engine: &mut Engine,
    track: TrackId,
    preset: &Preset,
    receivers: &[&TestReceiver],
    case: &str,
) {
    steps_in_silence(engine, load(track, preset), receivers, case);
}

fn steps_in_silence(
    engine: &mut Engine,
    edit: ProjectEdit,
    receivers: &[&TestReceiver],
    case: &str,
) {
    let before = engine.project().clone();
    run(engine, edit);
    silent(receivers, &format!("{case}: the load"));
    assert_eq!(engine.undo_label(), Some("Load Preset"), "{case}");
    let loaded = engine.project().clone();
    engine.execute(Command::Undo).unwrap();
    silent(receivers, &format!("{case}: undoing the load"));
    assert_eq!(*engine.project(), before, "{case}: one undo step");
    engine.execute(Command::Redo).unwrap();
    silent(receivers, &format!("{case}: redoing the load"));
    assert_eq!(*engine.project(), loaded, "{case}: the redo");
}

fn set_value(track: TrackId, device: DeviceId, entry: &str, value: f64) -> ProjectEdit {
    ProjectEdit::SetParameter {
        target: ParameterRef {
            track,
            device: DeviceRef::Chain(device),
            key: ParameterKey(entry.into()),
        },
        values: vec![(FieldKey("v".into()), value)],
    }
}

/// The set a case loads into: the track, on or off, with an Output "Desk" already in it or not.
struct Case {
    name: String,
    engine: Engine,
    track: TrackId,
    desk: TestReceiver,
    main: TestReceiver,
}

/// A set with the preset's Output in it and one without, the track as `on` says.
fn cases(on: bool, playing: bool) -> [Case; 2] {
    [true, false].map(|existing| {
        let (desk, main) = (TestReceiver::bind().unwrap(), TestReceiver::bind().unwrap());
        let (mut set, track) = one_track(&main);
        if existing {
            add_output(&mut set, "Desk", &desk);
        }
        let (strips, active) = (vec![track], on);
        change(&mut set, ProjectEdit::SetActive { strips, active });
        let mut engine = Engine::new(set).unwrap();
        if playing {
            engine.execute(Command::Play).unwrap();
        }
        let output = if existing { "its own" } else { "a new" };
        let transport = if playing { "playing" } else { "stopped" };
        Case {
            name: format!("{transport}, {output} Output"),
            engine,
            track,
            desk,
            main,
        }
    })
}

#[test]
fn a_load_its_undo_and_its_redo_send_nothing_until_a_control_moves_or_play() {
    for playing in [false, true] {
        for case in cases(true, playing) {
            let Case {
                name,
                mut engine,
                track,
                desk,
                main,
            } = case;
            let heard = [&desk, &main];
            loads_in_silence(&mut engine, track, &rig(&desk), &heard, &name);
            assert_eq!(engine.project().outputs.len(), 1, "{name}");

            // The control that moves sends, alone, to each Output the track routes to.
            let device = engine.project().tracks[0].devices[0].id;
            run(&mut engine, set_value(track, device, "gain", 0.75));
            for to in heard {
                let sent = receive(to, 1, &name);
                assert_eq!(sent, rig_sends(0.75)[..1], "{name}: the moved control");
            }
            silent(&heard, &format!("{name}: one moved control"));

            // Play sends every value the Surface shows.
            engine.execute(Command::Stop).unwrap();
            engine.execute(Command::Play).unwrap();
            for to in heard {
                assert_eq!(receive(to, 4, &name), rig_sends(0.75), "{name}: Play");
            }
            silent(&heard, &format!("{name}: after Play"));
        }
    }
}

/// As a preset opened from the Finder goes: the track and what is on it are one silent step, and the route it
/// was said to have (`outputs_in`) is the one it gets.
#[test]
fn a_load_onto_a_track_of_its_own_is_as_silent() {
    for playing in [false, true] {
        for case in cases(true, playing) {
            let Case {
                name,
                mut engine,
                desk,
                main,
                ..
            } = case;
            let preset = rig(&desk);
            let found = preset.outputs_in(engine.project(), None);
            let edit = ProjectEdit::LoadOnNewTrack {
                name: "Rig".into(),
                load: NewTrackLoad::Preset(Box::new(preset)),
            };
            steps_in_silence(&mut engine, edit, &[&desk, &main], &name);
            let set = engine.project();
            let added = set.tracks.last().unwrap();
            assert_eq!((set.tracks.len(), added.name.as_str()), (2, "Rig"));
            assert_eq!(added.devices.len(), 1);
            let output = found[0].unwrap_or(set.outputs.last().unwrap().id);
            assert_eq!(set.outputs.len(), 1, "{name}");
            assert_eq!(set.resolved_route(added.id), [set.main.id, output]);
        }
    }
}

/// Turning a track on sends what every control on it holds, as it did before presets; the load
/// itself, onto the track while it was off, sent nothing.
#[test]
fn a_load_onto_a_track_that_is_off_sends_nothing_until_the_track_is_turned_on() {
    for playing in [false, true] {
        for case in cases(false, playing) {
            let Case {
                name,
                mut engine,
                track,
                desk,
                main,
            } = case;
            let heard = [&desk, &main];
            loads_in_silence(&mut engine, track, &rig(&desk), &heard, &name);
            let (strips, active) = (vec![track], true);
            run(&mut engine, ProjectEdit::SetActive { strips, active });
            for to in heard {
                assert_eq!(receive(to, 4, &name), rig_sends(0.3), "{name}: turned on");
            }
            silent(&heard, &format!("{name}: after the track was turned on"));
        }
    }
}

/// On an Output at one frame a second, two values wait for their frame: one a control moved to, and
/// one that a track just turned on brought in. A preset loaded meanwhile, or loaded and undone, holds
/// back neither, and sends none of its own.
#[test]
fn a_load_and_its_undo_leave_the_values_other_edits_owed_to_go() {
    for undo in [false, true] {
        let step = if undo { "a load undone" } else { "a load" };
        let (desk, main) = (TestReceiver::bind().unwrap(), TestReceiver::bind().unwrap());
        let (mut set, track) = one_track(&main);
        let output = add_output(&mut set, "Desk", &desk);
        let stage = OutputStage {
            frame_rate: 1.0,
            ..OutputStage::default()
        };
        change(&mut set, ProjectEdit::SetOutputStage { output, stage });
        let name = "Lights".to_owned();
        change(&mut set, ProjectEdit::AddTrack { name });
        let lights = set.tracks[1].id;
        let routes = [track, lights].map(|id| (id, Route::single(output)));
        let routes = routes.to_vec();
        change(&mut set, ProjectEdit::SetTrackRoutes { routes });
        let [moved, _] = [(track, "moved"), (lights, "woken")].map(|(on, name)| {
            let entry = parameter(name, vec![field(FieldType::Float)], SendMode::Continuous);
            add_surface(&mut set, on, vec![entry], &[(name, 0.25)])
        });
        let turn = |active| ProjectEdit::SetActive {
            strips: vec![lights],
            active,
        };
        change(&mut set, turn(false));
        let mut engine = Engine::new(set).unwrap();

        // Just after a frame, so nearly a second passes before the next.
        run(&mut engine, set_value(track, moved, "moved", 0.125));
        receive(&desk, 1, "the first frame");
        run(&mut engine, set_value(track, moved, "moved", 0.5));
        run(&mut engine, turn(true));
        run(&mut engine, load(track, &rig(&desk)));
        if undo {
            engine.execute(Command::Undo).unwrap();
        }
        assert_eq!(
            receive(&desk, 2, step),
            [("/moved", 0.5), ("/woken", 0.25)]
                .map(|(address, value)| (address.to_owned(), vec![OscType::Float(value)])),
            "{step}"
        );
        // Past the next frame too.
        std::thread::sleep(Duration::from_secs(1));
        silent(&[&desk, &main], step);
    }
}

/// What sends by a rule of its own does so from a loaded preset as from any device: Every Frame
/// while playing, and an Output's Refresh, playing or stopped.
#[test]
fn a_loaded_presets_every_frame_and_refresh_send_by_their_own_rules() {
    let at = |value| vec![("/level".to_owned(), vec![OscType::Float(value)])];
    let (desk, main) = (TestReceiver::bind().unwrap(), TestReceiver::bind().unwrap());
    let (set, track) = one_track(&main);
    let mut engine = Engine::new(set).unwrap();
    let preset = level(&desk, SendMode::EveryFrame, OutputStage::default());
    loads_in_silence(&mut engine, track, &preset, &[&desk, &main], "stopped");
    engine.execute(Command::Undo).unwrap();
    engine.execute(Command::Play).unwrap();
    run(&mut engine, load(track, &preset));
    for _ in 0..3 {
        assert_eq!(receive(&desk, 1, "Every Frame"), at(0.4));
    }

    let (desk, main) = (TestReceiver::bind().unwrap(), TestReceiver::bind().unwrap());
    let (set, track) = one_track(&main);
    let mut engine = Engine::new(set).unwrap();
    let refresh = OutputStage {
        refresh_on: true,
        refresh: 0.5,
        ..OutputStage::default()
    };
    run(
        &mut engine,
        load(track, &level(&desk, SendMode::Continuous, refresh)),
    );
    for _ in 0..2 {
        assert_eq!(receive(&desk, 1, "Refresh, stopped"), at(0.4));
    }
    silent(&[&main], "a load beside another Output's Refresh");
}

/// An envelope already playing on the track reaches the Output a load routes the track to, and the
/// preset's own values still don't.
#[test]
fn an_envelope_on_the_track_plays_to_the_output_a_load_brings() {
    let (desk, main) = (TestReceiver::bind().unwrap(), TestReceiver::bind().unwrap());
    let (mut set, track) = one_track(&main);
    let entry = parameter("swell", vec![field(FieldType::Float)], SendMode::Continuous);
    let device = add_surface(&mut set, track, vec![entry], &[("swell", 0.25)]);
    change(
        &mut set,
        ProjectEdit::AddScene {
            at: 0,
            name: "One".into(),
        },
    );
    let mut clip = Clip::new(ClipId(1), "Swell", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        region: None,
        target: ArgumentRef {
            device: DeviceRef::Chain(device),
            parameter: ParameterKey("swell".into()),
            field: FieldKey("v".into()),
        },
        points: [(0, 0.0), (3840, 1.0)]
            .map(|(time, value)| Breakpoint::new(BeatTime(time), value))
            .to_vec(),
    }));
    set.track_mut(track).unwrap().slots[0].clip = Some(clip);
    set.validate().unwrap();
    let mut engine = Engine::new(set).unwrap();
    engine
        .execute(Command::LaunchClip { track, slot: 0 })
        .unwrap();
    receive(&main, 1, "the envelope");
    run(&mut engine, load(track, &rig(&desk)));
    let heard = desk.wait_for_messages(6, SOON).unwrap();
    assert!(
        heard.iter().all(|(_, message)| message.addr == "/swell"),
        "{heard:?}"
    );
}

/// A Particles preset has no values to send, and its points run while playing, as any Particles
/// device's do: loaded while stopped it is silent, while playing its points start, and undoing the
/// load ends each of them on an Output that stays.
#[test]
fn a_loaded_particles_preset_is_silent_stopped_and_runs_while_playing() {
    let (desk, main) = (TestReceiver::bind().unwrap(), TestReceiver::bind().unwrap());
    let (mut source, track) = one_track(&desk);
    add_output(&mut source, "Desk", &desk);
    let device = source.next_device_id();
    let kind = NewDevice::Particles;
    let at = None;
    change(&mut source, ProjectEdit::AddDevice { track, kind, at });
    let preset = preset_of(source, track, device, OutputStage::default());
    let (mut set, track) = one_track(&main);
    add_output(&mut set, "Desk", &desk);
    let mut engine = Engine::new(set).unwrap();
    loads_in_silence(&mut engine, track, &preset, &[&desk, &main], "stopped");
    engine.execute(Command::Undo).unwrap();

    engine.execute(Command::Play).unwrap();
    run(&mut engine, load(track, &preset));
    let points = receive(&desk, 9, "the points");
    assert!(points.iter().any(|(address, _)| address == "/pt"));
    engine.execute(Command::Undo).unwrap();
    let mut last = points;
    while let Ok(messages) = desk.wait_for_messages(1, QUIET) {
        last.extend(messages.into_iter().map(|(_, m)| (m.addr, m.args)));
    }
    let id = |(_, args): &(String, Vec<OscType>)| args[0].clone().int().unwrap();
    let ids = |address: &str| {
        let of: Vec<_> = last.iter().filter(|(at, _)| at == address).collect();
        of.into_iter()
            .map(id)
            .collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(ids("/pt/clear"), ids("/pt"), "each point's End");
}
