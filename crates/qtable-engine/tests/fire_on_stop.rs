//! A Triggers row marked to fire on a stop, heard at a receiver: it goes as a press of the row does,
//! wherever a press would and nowhere else. When it fires is the scheduler's own tests' (`on_stop_tests`).
use qtable_engine::{
    edit::ProjectEdit,
    engine::{Command, Engine},
    model::*,
};
use qtable_test_support::TestReceiver;
use rosc::OscType;
use std::time::{Duration, Instant};

const ONE: TrackId = TrackId(1);
const TWO: TrackId = TrackId(2);
const OUT: TrackId = TrackId(201);
const SURFACE: DeviceId = DeviceId(11);
const LIST: DeviceId = DeviceId(21);
const DEFINITION: DefinitionId = DefinitionId(1);

/// At 480 BPM: a track with a Surface whose Float `level` holds 0.25, and a Triggers list with a row for
/// each of `rows` (`t1`, `t2`...), every one marked. Its clip loops one beat, 125 ms, and hits `/hit` on it.
fn project(port: u16, rows: &[&str]) -> Project {
    let mut field = FieldDef::new(FieldKey("f1".into()), FieldType::Float, true);
    field.control = Control::Slider;
    field.range = Some([0.0, 1.0]);
    let mut data = DefinitionData::new(DEFINITION, "Layer");
    data.parameters = vec![ParameterDef {
        key: EntryKey("level".into()),
        name: String::new(),
        path: OscAddress::Relative("/level".into()),
        description: String::new(),
        fields: vec![field],
        send_mode: SendMode::Continuous,
        source: None,
    }];
    let mut definitions = Definitions::default();
    assert_eq!(definitions.add(data), DEFINITION);
    let mut surface = SurfaceDevice::new(DEFINITION);
    let (level, f1) = (EntryKey("level".into()), FieldKey("f1".into()));
    surface.values.set_number(&level, &f1, 0.25);
    let mut list = TriggersDevice::default();
    for text in rows {
        let mut row = TriggerRow::parse(list.fresh_key(), "", text).unwrap();
        row.on_stop = true;
        list.entries.push(row);
    }
    let mut plain = TriggerRow::parse(list.fresh_key(), "", "/hit 1").unwrap();
    plain.on_stop = false;
    let hit = EventRef {
        device: LIST,
        key: plain.key.clone(),
    };
    list.entries.push(plain);
    let one_beat = BeatTime::from_beats(1).unwrap();
    let mut clip = Clip::new(ClipId(7), "Cues", one_beat, LIVE_CLIP_PALETTE[0]).unwrap();
    clip.events = vec![Event {
        position: BeatTime::ZERO,
        definition: hit.into(),
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    }];
    let mut one = Track::new(ONE, "One", 1);
    one.route = Route::single(OUT);
    one.devices
        .push(Device::new_surface(SURFACE, "Layer", surface));
    one.devices
        .push(Device::new(LIST, DeviceKind::Triggers(list)));
    one.slots[0].clip = Some(clip);
    let project = Project {
        tempo: Tempo::new(480.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
        definitions,
        tracks: vec![one, Track::new(TWO, "Two", 1)],
        outputs: vec![Track::new_output(OUT, "Out", "127.0.0.1", port)],
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        ..Project::default()
    };
    project.validate().unwrap();
    project
}

type Heard = Vec<(String, Vec<OscType>)>;

/// What arrives over `span`, in order.
fn heard(receiver: &TestReceiver, span: Duration) -> Heard {
    let until = Instant::now() + span;
    let mut all = Vec::new();
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        if let Ok(more) = receiver.wait_for_messages(1, left) {
            all.extend(more.into_iter().map(|(_, m)| (m.addr, m.args)));
        }
    }
    all
}

/// Of `heard`, what the rows sent: no hit of the clip's and no value of the Surface's.
fn rows(heard: &Heard) -> Vec<&str> {
    let own = heard.iter().map(|(address, _)| address.as_str());
    own.filter(|a| !matches!(*a, "/hit" | "/level")).collect()
}

const PLAYS: Duration = Duration::from_millis(200);

/// What the rows send as the clip plays, and then once the track is stopped.
fn stopped(engine: &mut Engine, receiver: &TestReceiver) -> (Heard, Heard) {
    let (track, slot) = (ONE, 0);
    engine.execute(Command::LaunchClip { track, slot }).unwrap();
    let playing = heard(receiver, PLAYS);
    engine.execute(Command::StopTrack { track: ONE }).unwrap();
    (playing, heard(receiver, PLAYS))
}

#[test]
fn a_stop_sends_what_a_press_would_and_where_it_would() {
    type Change = fn(&mut Project);
    let cases: [(&str, Change, bool); 7] = [
        ("as it is", |_| (), true),
        ("Device off", |p| p[ONE].devices[1].active = false, false),
        ("muted", |p| p[ONE].mixer.active = false, false),
        ("another soloed", |p| p[TWO].mixer.solo = true, false),
        ("soloed", |p| p[ONE].mixer.solo = true, true),
        ("Output off", |p| p.outputs[0].mixer.active = false, false),
        (
            "no Output",
            |p| p[ONE].route = Route::Outputs(vec![]),
            false,
        ),
    ];
    for (name, change, sends) in cases {
        let receiver = TestReceiver::bind().unwrap();
        let mut project = project(receiver.addr().port(), &["/dark 1", "/quiet 1"]);
        change(&mut project);
        project.validate().unwrap();
        let mut engine = Engine::new(project).unwrap();
        let (playing, after) = stopped(&mut engine, &receiver);
        assert_eq!(rows(&playing), [""; 0], "{name}");
        let expected: &[&str] = if sends { &["/dark", "/quiet"] } else { &[] };
        assert_eq!(rows(&after), expected, "{name}");
        // A press says the same.
        for key in ["t1", "t2"] {
            let (device, key) = (LIST, EntryKey(key.into()));
            let (track, event) = (ONE, EventRef { device, key });
            engine.execute(Command::FireEvent { track, event }).unwrap();
        }
        assert_eq!(rows(&heard(&receiver, PLAYS)), expected, "{name}, pressed");
    }
}

/// Its pad flashes as at a clip's hit, since nobody pressed it, and is marked when it had nothing to send.
#[test]
fn a_row_that_a_stop_fires_says_when_so_its_pad_lights() {
    let receiver = TestReceiver::bind().unwrap();
    let texts = ["/dark {surface.level}", "/at {clip.phase}"];
    let mut engine = Engine::new(project(receiver.addr().port(), &texts)).unwrap();
    engine.row_fires();
    let (_, after) = stopped(&mut engine, &receiver);
    assert_eq!(after, [("/dark".into(), vec![OscType::Float(0.25)])]);
    let fires = engine.row_fires();
    let mut told: Vec<_> = (fires.iter())
        .filter(|fire| fire.event.key.0 != "t3")
        .map(|fire| (fire.event.key.0.as_str(), fire.failed, fire.hit.is_some()))
        .collect();
    told.sort();
    // No clip plays on the track any more for the second to read.
    assert_eq!(told, [("t1", false, true), ("t2", true, true)]);
}

/// A setter runs once a stop, and the row's own message and the next stop's see what it wrote.
#[test]
fn a_rows_setter_writes_at_each_stop() {
    let receiver = TestReceiver::bind().unwrap();
    let block = "surface.level += 0.25\n/now {surface.level}";
    let mut engine = Engine::new(project(receiver.addr().port(), &[block])).unwrap();
    for level in [0.5, 0.75] {
        let (_, after) = stopped(&mut engine, &receiver);
        let now: Vec<_> = after.iter().filter(|m| m.0 == "/now").collect();
        assert_eq!(now, [&("/now".into(), vec![OscType::Float(level)])]);
        let sent: Vec<_> = after.iter().filter(|m| m.0 == "/level").collect();
        assert_eq!(sent, [&("/level".into(), vec![OscType::Float(level)])]);
    }
}

#[test]
fn a_set_replaced_or_closed_while_it_plays_sends_nothing() {
    for replaced in [true, false] {
        let receiver = TestReceiver::bind().unwrap();
        let set = project(receiver.addr().port(), &["/dark 1"]);
        let mut engine = Engine::new(set.clone()).unwrap();
        let (track, slot) = (ONE, 0);
        engine.execute(Command::LaunchClip { track, slot }).unwrap();
        assert!(!heard(&receiver, PLAYS).is_empty());
        if replaced {
            engine.execute(Command::LoadProject(set)).unwrap();
        } else {
            drop(engine);
        }
        assert_eq!(rows(&heard(&receiver, PLAYS)), [""; 0], "{replaced}");
    }
}

fn edit(engine: &mut Engine, edit: ProjectEdit) {
    engine.execute(Command::Edit(edit)).unwrap();
}

fn mute(engine: &mut Engine, on: bool) {
    let (strips, active) = (vec![ONE], !on);
    edit(engine, ProjectEdit::SetActive { strips, active });
}

fn level(engine: &Engine) -> f64 {
    let field = FieldRef {
        parameter: ParameterRef {
            track: ONE,
            device: DeviceRef::Chain(SURFACE),
            key: ParameterKey("level".into()),
        },
        field: FieldKey("f1".into()),
    };
    engine.value_in_force(&field).unwrap()
}

/// On a muted track a row's setters run at the stop, as at a press, and its messages stay silent: when it is
/// stopped by hand, and when its clip ends, at the end and not once the track is heard or plays again.
#[test]
fn a_muted_tracks_setter_writes_at_the_stop() {
    for ends in [false, true] {
        let receiver = TestReceiver::bind().unwrap();
        let block = "surface.level += 0.25\n/now 1";
        let mut set = project(receiver.addr().port(), &[block]);
        set[ONE].slots[0].clip.as_mut().unwrap().looping = !ends;
        let mut engine = Engine::new(set).unwrap();
        mute(&mut engine, true);
        let (track, slot) = (ONE, 0);
        engine.execute(Command::LaunchClip { track, slot }).unwrap();
        if !ends {
            std::thread::sleep(Duration::from_millis(60));
            engine.execute(Command::StopTrack { track }).unwrap();
        }
        assert_eq!(rows(&heard(&receiver, PLAYS)), [""; 0]);
        engine.poll_events();
        assert_eq!(level(&engine), 0.5, "ends {ends}");
        // Nothing is left over for the unmute or the next launch.
        mute(&mut engine, false);
        engine.execute(Command::LaunchClip { track, slot }).unwrap();
        let later = heard(&receiver, Duration::from_millis(60));
        assert_eq!(rows(&later), [""; 0], "ends {ends}");
    }
}

/// A message on its way, 200 ms late, is as a press's: it doesn't go once its row has gone or its track is
/// muted. A row retyped sends what it held at the stop, and a device turned off after the stop was on at it.
#[test]
fn a_message_on_its_way_is_asked_again_as_it_goes() {
    use qtable_engine::edit::TriggersEdit;
    let row = || EntryKey("t1".into());
    let list = |edit| ProjectEdit::EditTriggers { device: LIST, edit };
    let changes = [
        (list(TriggersEdit::Remove(vec![row()])), false),
        (
            list(TriggersEdit::Change {
                row: row(),
                text: "/light 1".into(),
            }),
            true,
        ),
        (
            ProjectEdit::SetActive {
                strips: vec![ONE],
                active: false,
            },
            false,
        ),
        (
            ProjectEdit::SetDevicesActive {
                devices: vec![LIST],
                active: false,
            },
            true,
        ),
    ];
    for (change, sends) in changes {
        let receiver = TestReceiver::bind().unwrap();
        let mut set = project(receiver.addr().port(), &["/dark 1"]);
        set[ONE].delay_ms = 200.0;
        let mut engine = Engine::new(set).unwrap();
        let (track, slot) = (ONE, 0);
        engine.execute(Command::LaunchClip { track, slot }).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        engine.execute(Command::StopTrack { track }).unwrap();
        std::thread::sleep(Duration::from_millis(40));
        edit(&mut engine, change.clone());
        let expected: &[&str] = if sends { &["/dark"] } else { &[] };
        let after = heard(&receiver, Duration::from_millis(300));
        assert_eq!(rows(&after), expected, "{change:?}");
    }
}

/// Deleting the clip that plays is a stop; its undo brings the clip back without playing it, and the redo
/// stops nothing.
#[test]
fn undo_and_redo_of_a_playing_clips_delete_fire_nothing_more() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(project(receiver.addr().port(), &["/dark 1"])).unwrap();
    let (track, slot) = (ONE, 0);
    engine.execute(Command::LaunchClip { track, slot }).unwrap();
    heard(&receiver, PLAYS);
    edit(&mut engine, ProjectEdit::DeleteClip { track, slot });
    assert_eq!(rows(&heard(&receiver, PLAYS)), ["/dark"]);
    for command in [Command::Undo, Command::Redo] {
        engine.execute(command).unwrap();
        assert_eq!(heard(&receiver, PLAYS), []);
    }
}

/// `level` from 0 to 1 over the beat, then the clip ends. What came, from the row's message on, or from
/// the last frame before the end with no message.
fn after_an_envelope(row: &str) -> Heard {
    let receiver = TestReceiver::bind().unwrap();
    let mut set = project(receiver.addr().port(), &[row]);
    let clip = set[ONE].slots[0].clip.as_mut().unwrap();
    clip.looping = false;
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        region: None,
        target: ArgumentRef {
            device: DeviceRef::Chain(SURFACE),
            parameter: ParameterKey("level".into()),
            field: FieldKey("f1".into()),
        },
        points: vec![
            Breakpoint::new(BeatTime::ZERO, 0.0),
            Breakpoint::new(BeatTime(TICKS_PER_BEAT), 1.0),
        ],
    }));
    let mut engine = Engine::new(set).unwrap();
    let (track, slot) = (ONE, 0);
    engine.execute(Command::LaunchClip { track, slot }).unwrap();
    let mut all = heard(&receiver, Duration::from_millis(300));
    println!("{row}: {all:?}");
    let from = all.iter().position(|m| m.0 == "/dark");
    all.split_off(from.unwrap_or(all.len().saturating_sub(2)))
}

/// An envelope's last value goes on its Output's next frame, so it follows the message, as docs/triggers.md
/// says. A setter on the row has the last word.
#[test]
fn an_envelopes_last_value_may_follow_the_message() {
    let after = after_an_envelope("/dark 1");
    let level = |v| ("/level".to_string(), vec![OscType::Float(v)]);
    assert_eq!(after, [("/dark".into(), vec![OscType::Int(1)]), level(1.0)]);
    let after = after_an_envelope("surface.level = 0");
    assert_eq!(after.last(), Some(&level(0.0)));
}
