//! What a client hears of each Triggers row that fires (`Engine::row_fires`), and how: from a clip, by
//! hand, sent or not. A clip's hit is no command of the client's, and the report of a skipped line comes
//! once for each launch, so neither tells it that a row played or that the last fire sent nothing.
use qtable_engine::{
    activity::RowFire,
    engine::{Command, Engine},
    model::*,
};
use qtable_test_support::TestReceiver;
use std::time::{Duration, Instant};

const ONE: TrackId = TrackId(1);
const OUT: TrackId = TrackId(201);
const LIST: DeviceId = DeviceId(21);
const DEFINITION: DefinitionId = DefinitionId(1);
/// A beat at 480 BPM.
const BEAT: Duration = Duration::from_millis(125);

fn row(key: &str) -> EventRef {
    EventRef {
        device: LIST,
        key: EntryKey(key.into()),
    }
}

/// A track with a Surface whose Float `level` holds 0, and a Triggers list with a row for each of `rows`
/// (`t1`, `t2`...). Slot 0 holds a looped four-beat clip that hits row N on beat N.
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
    surface.values.set_number(&level, &f1, 0.0);
    let mut list = TriggersDevice::default();
    for text in rows {
        let row = TriggerRow::parse(list.fresh_key(), "", text).unwrap();
        list.entries.push(row);
    }
    let four = BeatTime::from_beats(4).unwrap();
    let mut clip = Clip::new(ClipId(7), "Cues", four, LIVE_CLIP_PALETTE[0]).unwrap();
    clip.events = (list.entries.iter().enumerate())
        .map(|(beat, entry)| Event {
            position: BeatTime::from_beats(beat as _).unwrap(),
            definition: row(&entry.key.0).into(),
            arguments: vec![],
            variables: Default::default(),
            chance: Default::default(),
        })
        .collect();
    let mut one = Track::new(ONE, "One", 1);
    one.route = Route::single(OUT);
    one.devices
        .push(Device::new_surface(DeviceId(11), "Layer", surface));
    one.devices
        .push(Device::new(LIST, DeviceKind::Triggers(list)));
    one.slots[0].clip = Some(clip);
    let project = Project {
        tempo: Tempo::new(480.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
        definitions,
        tracks: vec![one],
        outputs: vec![Track::new_output(OUT, "Out", "127.0.0.1", port)],
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        ..Project::default()
    };
    project.validate().unwrap();
    project
}

/// What came of each row over `time`, in the order it was heard.
fn heard(engine: &Engine, time: Duration) -> Vec<RowFire> {
    let end = Instant::now() + time;
    let mut fires = Vec::new();
    while Instant::now() < end {
        fires.extend(engine.row_fires());
        std::thread::sleep(Duration::from_millis(5));
    }
    fires
}

fn launch(engine: &mut Engine) {
    let (track, slot) = (ONE, 0);
    engine.execute(Command::LaunchClip { track, slot }).unwrap();
}

fn press(engine: &mut Engine, key: &str) -> Vec<RowFire> {
    let (track, event) = (ONE, row(key));
    engine.execute(Command::FireEvent { track, event }).unwrap();
    heard(engine, Duration::from_millis(80))
}

/// Of `fires`, those of the row `key`: whether each failed.
fn of(fires: &[RowFire], key: &str) -> Vec<bool> {
    (fires.iter())
        .filter(|fire| fire.event == row(key))
        .map(|fire| fire.failed)
        .collect()
}

const NO_VALUE: &str = "/late {1 / surface.level}";

#[test]
fn a_clips_hits_are_told_and_every_one_that_sends_nothing() {
    let receiver = TestReceiver::bind().unwrap();
    let block = "/part {1 / surface.level}\n/part 2";
    let rows = ["/cue 1", NO_VALUE, "/fade {surface.gone}", block];
    let mut engine = Engine::new(project(receiver.addr().port(), &rows)).unwrap();
    launch(&mut engine);
    // Two passes of the clip and a little: the second tells the misses again, where the report of the
    // skipped line comes once.
    let fires = heard(&engine, BEAT * 8 - BEAT / 2);
    assert!(fires.iter().all(|fire| fire.hit.is_some()), "{fires:?}");
    assert_eq!(of(&fires, "t1"), [false, false]);
    assert_eq!(of(&fires, "t2"), [true, true], "read at its beat");
    assert_eq!(of(&fires, "t3"), [true, true], "names nothing");
    assert_eq!(of(&fires, "t4"), [false, false], "one line of two went");
}

#[test]
fn a_hits_setters_tell_whether_they_wrote() {
    let receiver = TestReceiver::bind().unwrap();
    let rows = [
        "surface.level = 0",
        "surface.level = 1 / surface.level",
        "surface.level = 1 / surface.level\n/after 1",
    ];
    let mut engine = Engine::new(project(receiver.addr().port(), &rows)).unwrap();
    launch(&mut engine);
    let fires = heard(&engine, BEAT * 8 - BEAT / 2);
    assert!(fires.iter().all(|fire| fire.hit.is_some()), "{fires:?}");
    assert_eq!(of(&fires, "t1"), [false, false]);
    assert_eq!(of(&fires, "t2"), [true, true]);
    assert_eq!(of(&fires, "t3"), [false, false], "its message went");
}

#[test]
fn a_press_tells_whether_it_did_anything_and_is_no_clips_hit() {
    let receiver = TestReceiver::bind().unwrap();
    let rows = ["/cue 1", NO_VALUE, "/at {clip.phase}", "surface.level = 1"];
    let mut engine = Engine::new(project(receiver.addr().port(), &rows)).unwrap();
    let mut told = |key: &str| {
        let fires = press(&mut engine, key);
        assert!(fires.iter().all(|fire| fire.hit.is_none()), "{fires:?}");
        of(&fires, key)
    };
    assert_eq!(told("t1"), [false]);
    assert_eq!(told("t2"), [true]);
    assert_eq!(told("t2"), [true], "each time");
    assert_eq!(told("t3"), [true], "no clip plays");
    assert_eq!(told("t4"), [false]);
    assert_eq!(told("t2"), [false], "the level has a value now");
}

#[test]
fn a_device_that_is_off_fires_nothing_to_tell() {
    let receiver = TestReceiver::bind().unwrap();
    let mut off = project(
        receiver.addr().port(),
        &["/cue 1", NO_VALUE, "surface.level = 0"],
    );
    off.tracks[0].devices[1].active = false;
    let mut engine = Engine::new(off).unwrap();
    assert_eq!(press(&mut engine, "t1"), []);
    assert_eq!(press(&mut engine, "t2"), []);
    launch(&mut engine);
    assert_eq!(heard(&engine, BEAT * 4), []);
}
