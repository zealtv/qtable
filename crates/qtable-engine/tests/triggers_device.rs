//! The Triggers device: a track's own list of whole OSC messages, each row fired by a clip hit, a
//! hand or a mapping. Its rows answer as events through the event seam, so these tests show a
//! row playing from a clip and firing by hand through the track's and the device's Paths and
//! Device On, the edits to its list, what it refuses, and what a clip moved off its track keeps.
use qtable_engine::{
    edit::{self, Carried, EditReport, MappingEdit, NewTriggerRow, ProjectEdit, TriggersEdit},
    engine::{Command, Engine},
    file,
    model::*,
};
use qtable_test_support::TestReceiver;
use rosc::{OscMessage, OscType};
use std::time::{Duration, Instant};

const ONE: TrackId = TrackId(1);
const TWO: TrackId = TrackId(2);
const GROUP: TrackId = TrackId(100);
const OUT: TrackId = TrackId(201);
const LIST: DeviceId = DeviceId(7);
const BEAT: u64 = TICKS_PER_BEAT;

fn key(text: &str) -> EntryKey {
    EntryKey(text.into())
}

fn row(text: &str) -> EventRef {
    EventRef {
        device: LIST,
        key: key(text),
    }
}

fn hit(at: u64, reference: &EventRef) -> Event {
    Event {
        position: BeatTime(at),
        definition: reference.clone().into(),
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    }
}

/// A list under `path` holding `rows` (name, message text), keyed `t1`, `t2`... in order.
fn list(path: &str, rows: &[(&str, &str)]) -> TriggersDevice {
    let mut list = TriggersDevice {
        path: Path::new(path).unwrap(),
        ..TriggersDevice::default()
    };
    for (name, text) in rows {
        let row = TriggerRow::parse(list.fresh_key(), *name, text).unwrap();
        list.entries.push(row);
    }
    list
}

/// At 480 BPM (a beat is 125 ms): track One, "/one", routed to an output "/out" on `port`, holds a
/// Triggers list with Path "/debug" and three rows: `/id 3` (t1), "Blackout" `abs /lx/blackout 1`
/// (t2) and a bare `/bang` (t3). Slot 0 holds an unlooped one-beat clip hitting t1, t2 and t3 a
/// sixteenth apart from its second sixteenth. Track Two, "/two", has no device. Two scenes.
fn set(port: u16) -> Project {
    let mut one = Track::new(ONE, "One", 2).with_path("/one");
    one.route = Route::Outputs(vec![OUT]);
    one.devices.push(Device::new(
        LIST,
        DeviceKind::Triggers(list(
            "/debug",
            &[
                ("", "/id 3"),
                ("Blackout", "abs /lx/blackout 1"),
                ("", "/bang"),
            ],
        )),
    ));
    let mut clip = Clip::new(ClipId(1), "Cues", BeatTime(BEAT), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = false;
    clip.events = ["t1", "t2", "t3"]
        .iter()
        .enumerate()
        .map(|(i, k)| hit((i as u64 + 1) * BEAT / 4, &row(k)))
        .collect();
    one.slots[0].clip = Some(clip);
    let mut two = Track::new(TWO, "Two", 2).with_path("/two");
    two.route = Route::Outputs(vec![OUT]);
    let project = Project {
        tempo: Tempo::new(480.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
        tracks: vec![one, two],
        outputs: vec![Track::new_output(OUT, "Out", "127.0.0.1", port).with_path("/out")],
        scenes: vec![Scene::new(SceneId(1), "A"), Scene::new(SceneId(2), "B")],
        ..Project::default()
    };
    project.validate().unwrap();
    project
}

fn triggers(project: &Project) -> &TriggersDevice {
    project.device(LIST).unwrap().1.triggers().unwrap()
}

fn texts(project: &Project) -> Vec<(String, String, String)> {
    triggers(project)
        .entries
        .iter()
        .map(|r| (r.key.0.clone(), r.name.clone(), r.text()))
        .collect()
}

fn edit_list(project: &mut Project, edit: TriggersEdit) -> Result<EditReport, ModelError> {
    edit::apply(project, ProjectEdit::EditTriggers { device: LIST, edit })
}

/// What a hit of `reference` in slot 0 of `track` sends: its piece and its arguments.
fn sends(project: &Project, track: TrackId, reference: &HitRef) -> (OscAddress, Vec<OscArgument>) {
    let track = &project[track];
    let clip = track.slots[0].clip.as_ref().unwrap();
    let message = track
        .hit_message(
            &project.definitions,
            clip,
            reference,
            &NO_PINS,
            Draw::default,
            &no_references,
        )
        .unwrap();
    let arguments = message
        .arguments(&[], &Draw::default(), &no_references)
        .unwrap()
        .into_owned();
    (message.piece.into_owned(), arguments)
}

fn relative(text: &str) -> OscAddress {
    OscAddress::Relative(text.into())
}

#[test]
fn a_row_answers_as_an_event_under_the_device_path() {
    let p = set(9000);
    let device = p.device(LIST).unwrap().1;
    let capabilities = device.kind.capabilities();
    assert_eq!(
        (
            capabilities.role,
            capabilities.needs_clips,
            capabilities.has_events,
            capabilities.has_parameters
        ),
        (DeviceRole::Source, true, true, false)
    );
    assert_eq!(device.name, "Triggers");
    let labels: Vec<_> = p[ONE]
        .event_refs(&p.definitions)
        .map(|r| p[ONE].event_label(&p.definitions, &r).into_owned())
        .collect();
    // A row shows its name, else its path.
    assert_eq!(labels, ["/id", "Blackout", "/bang"]);
    assert_eq!(
        sends(&p, ONE, &row("t1").into()),
        (relative("/debug/id"), vec![OscArgument::Int(3)])
    );
    // An absolute row ignores the device's Path, as every other Path.
    assert_eq!(
        sends(&p, ONE, &row("t2").into()),
        (
            OscAddress::Absolute("/lx/blackout".into()),
            vec![OscArgument::Int(1)]
        )
    );
    assert_eq!(
        sends(&p, ONE, &row("t3").into()),
        (relative("/debug/bang"), vec![])
    );
    // Device On is the one parameter it lists, and the device gates each row's send.
    let host = DeviceHost::new(device, &p.definitions);
    let parameters: Vec<_> = host.parameters().iter().map(|i| i.key.0.clone()).collect();
    assert_eq!(parameters, [DEVICE_ON]);
    let clip = p[ONE].slots[0].clip.as_ref().unwrap();
    let message = p[ONE]
        .hit_message(
            &p.definitions,
            clip,
            &row("t1").into(),
            &NO_PINS,
            Draw::default,
            &no_references,
        )
        .unwrap();
    assert_eq!(message.switch, Some(LIST));
    // The Info View path level of the device gives its Path.
    assert_eq!(
        p.inherited_path(ONE, OUT, PathLevel::Device(LIST)),
        Some("/out/one/debug".into())
    );
    // A mapping to a row's fire button describes it by its label: its name, else its whole
    // message, as the face reads it (not its path alone, which brace-filled rows share).
    for (key, label) in [("t2", "Blackout"), ("t1", "/id 3")] {
        let control = ControlRef::Event {
            track: ONE,
            event: row(key),
        };
        let described = describe_control(&p, &control).unwrap();
        assert_eq!(
            (described.label.as_str(), described.kind),
            (label, ControlKind::Bang)
        );
    }
}

#[test]
fn a_hit_of_a_row_holds_no_values() {
    let mut p = set(9000);
    p.tracks[0].slots[0].clip.as_mut().unwrap().events[0].arguments = vec![OscArgument::Int(1)];
    let error = p.validate().unwrap_err().to_string();
    assert!(error.contains("carries no arguments"), "{error}");
}

/// What the receiver heard, in order, over the next `span`.
fn heard(receiver: &TestReceiver, span: Duration) -> Vec<OscMessage> {
    let until = Instant::now() + span;
    let mut all = Vec::new();
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        if let Ok(mut more) = receiver.wait_for_messages(1, left) {
            all.extend(more.drain(..).map(|(_, message)| message));
        }
    }
    all
}

fn wire(messages: &[OscMessage]) -> Vec<(String, Vec<OscType>)> {
    messages
        .iter()
        .map(|m| (m.addr.clone(), m.args.clone()))
        .collect()
}

#[test]
fn rows_play_from_a_clip_and_fire_by_hand_through_the_paths_and_device_on() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(set(receiver.addr().port())).unwrap();
    let played = || {
        vec![
            ("/out/one/debug/id".to_string(), vec![OscType::Int(3)]),
            ("/lx/blackout".to_string(), vec![OscType::Int(1)]),
            ("/out/one/debug/bang".to_string(), vec![]),
        ]
    };
    engine
        .execute(Command::LaunchClip {
            track: ONE,
            slot: 0,
        })
        .unwrap();
    assert_eq!(
        wire(&heard(&receiver, Duration::from_millis(600))),
        played()
    );

    // A fire sends at once, while stopped too, and changes nothing in the set.
    engine.execute(Command::Stop).unwrap();
    let revision = engine.project_revision();
    engine
        .execute(Command::FireEvent {
            track: ONE,
            event: row("t2"),
        })
        .unwrap();
    assert_eq!(engine.project_revision(), revision);
    assert_eq!(
        wire(&heard(&receiver, Duration::from_millis(300))),
        [played()[1].clone()]
    );

    // Edit the row: the next hit and fire send what it holds now.
    engine
        .execute(Command::Edit(ProjectEdit::EditTriggers {
            device: LIST,
            edit: TriggersEdit::Change {
                row: key("t1"),
                text: "/id 9 x".into(),
            },
        }))
        .unwrap();
    engine
        .execute(Command::FireEvent {
            track: ONE,
            event: row("t1"),
        })
        .unwrap();
    assert_eq!(
        wire(&heard(&receiver, Duration::from_millis(300))),
        [(
            "/out/one/debug/id".to_string(),
            vec![OscType::Int(9), OscType::String("x".into())]
        )]
    );

    // Device On off: neither the clip nor a fire sends.
    engine
        .execute(Command::Edit(ProjectEdit::SetDevicesActive {
            devices: vec![LIST],
            active: false,
        }))
        .unwrap();
    engine
        .execute(Command::LaunchClip {
            track: ONE,
            slot: 0,
        })
        .unwrap();
    engine
        .execute(Command::FireEvent {
            track: ONE,
            event: row("t3"),
        })
        .unwrap();
    assert_eq!(wire(&heard(&receiver, Duration::from_millis(600))), []);
}

#[test]
fn adding_rows_is_one_step_with_keys_that_a_removed_row_left_unused() {
    let mut p = set(9000);
    edit_list(&mut p, TriggersEdit::Remove(vec![key("t2")])).unwrap();
    let add = TriggersEdit::Add {
        before: Some(key("t3")),
        rows: vec![
            NewTriggerRow::message("/a 1"),
            NewTriggerRow {
                name: "Go".into(),
                text: "abs /go".into(),
            },
        ],
    };
    assert_eq!(
        ProjectEdit::EditTriggers {
            device: LIST,
            edit: add.clone()
        }
        .label(),
        "Add Triggers"
    );
    edit_list(&mut p, add).unwrap();
    edit_list(
        &mut p,
        TriggersEdit::Add {
            before: None,
            rows: vec![NewTriggerRow::message("/z")],
        },
    )
    .unwrap();
    let s = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
    assert_eq!(
        texts(&p),
        [
            s("t1", "", "/id 3"),
            s("t4", "", "/a 1"),
            s("t5", "Go", "abs /go"),
            s("t3", "", "/bang"),
            s("t6", "", "/z"),
        ]
    );
    // A row that doesn't read refuses the whole addition.
    let before = p.clone();
    let error = edit_list(
        &mut p,
        TriggersEdit::Add {
            before: None,
            rows: vec![
                NewTriggerRow::message("/ok"),
                NewTriggerRow::message("id 3"),
            ],
        },
    )
    .unwrap_err();
    assert!(error.0.contains("starts with its address"), "{error}");
    assert_eq!(p, before);
}

/// A hand-edited key at the last number leaves no "one past the highest": the search starts
/// again from `t1`, taking the first key free, rather than overflowing.
#[test]
fn a_key_at_the_last_number_leaves_the_next_row_a_low_free_key() {
    let mut list = list("/x", &[("", "/a"), ("", "/b")]);
    list.entries[0].key = key(&format!("t{}", u64::MAX));
    assert_eq!(list.fresh_key(), key("t1"));
    list.entries[1].key = key("t1");
    assert_eq!(list.fresh_key(), key("t2"));
}

#[test]
fn a_list_holds_at_most_128_rows() {
    let mut p = set(9000);
    let rows = |n: usize| {
        (0..n)
            .map(|i| NewTriggerRow::message(format!("/r {i}")))
            .collect::<Vec<_>>()
    };
    edit_list(
        &mut p,
        TriggersEdit::Add {
            before: None,
            rows: rows(MAX_TRIGGER_ROWS - 3),
        },
    )
    .unwrap();
    assert_eq!(triggers(&p).entries.len(), MAX_TRIGGER_ROWS);
    let error = edit_list(
        &mut p,
        TriggersEdit::Add {
            before: None,
            rows: rows(1),
        },
    )
    .unwrap_err();
    assert!(error.0.contains("at most 128 rows"), "{error}");
    // A set holding more is refused on load.
    let mut over = p.clone();
    let list = over.device_mut(LIST).unwrap().triggers_mut().unwrap();
    let extra = TriggerRow::parse(list.fresh_key(), "", "/r").unwrap();
    list.entries.push(extra);
    let error = over.validate().unwrap_err().to_string();
    assert!(error.contains("at most 128 rows"), "{error}");
}

#[test]
fn a_row_takes_expressions_as_a_message_lane_does() {
    let mut p = set(9000);
    for text in [
        "/id {rand(0, 9)}",
        "/{pick(0..3)}/id",
        "/{step(1..4)}/x {shuffle(a, b)}",
    ] {
        edit_list(
            &mut p,
            TriggersEdit::Change {
                row: key("t1"),
                text: text.into(),
            },
        )
        .unwrap();
        assert_eq!(triggers(&p).row(&key("t1")).unwrap().text(), text);
    }
    // Refused with the message lane's own words.
    let error = edit_list(
        &mut p,
        TriggersEdit::Change {
            row: key("t1"),
            text: "/id {pik(1, 2)}".into(),
        },
    )
    .unwrap_err();
    assert!(error.0.contains("no function 'pik'"), "{error}");
    // Braces inside quotes are text, as in a message lane.
    edit_list(
        &mut p,
        TriggersEdit::Change {
            row: key("t1"),
            text: "/say \"{not an expression}\"".into(),
        },
    )
    .unwrap();
    assert_eq!(
        sends(&p, ONE, &row("t1").into()).1,
        [OscArgument::String("{not an expression}".into())]
    );
    // A stored row with an expression loads, and saves as it was.
    let mut stored = set(9000);
    let list = stored.device_mut(LIST).unwrap().triggers_mut().unwrap();
    list.entries[0] = TriggerRow::parse(key("t1"), "", "/{pick(0..3)}/id {rand(0, 9)}").unwrap();
    stored.validate().unwrap();
    let saved = std::env::temp_dir().join(format!(
        "qtable-triggers-expression-{}.ron",
        std::process::id()
    ));
    file::save(&saved, &stored).unwrap();
    let loaded = file::load(&saved).unwrap();
    let _ = std::fs::remove_file(&saved);
    assert_eq!(
        triggers(&loaded).row(&key("t1")).unwrap().text(),
        "/{pick(0..3)}/id {rand(0, 9)}"
    );
}

/// `/out/one/debug/<0..3>/id <0..9>`, as a row `/{pick(0..3)}/id {rand(0, 9)}` sends: the box
/// and the value.
fn picked(message: &(String, Vec<OscType>)) -> (u32, i32) {
    let part = message
        .0
        .strip_prefix("/out/one/debug/")
        .and_then(|rest| rest.strip_suffix("/id"))
        .unwrap_or_else(|| panic!("{message:?}"));
    let [OscType::Int(value)] = message.1.as_slice() else {
        panic!("{message:?}");
    };
    (part.parse().unwrap(), *value)
}

fn fire(engine: &mut Engine, reference: &str) {
    engine
        .execute(Command::FireEvent {
            track: ONE,
            event: row(reference),
        })
        .unwrap();
}

/// A row's expressions draw at each send: from where a clip hit falls, and, fired by hand, from
/// the row's own fire count, so every fire draws afresh, each value within its range.
#[test]
fn a_row_draws_within_range_from_a_clip_hit_and_from_each_fire() {
    let receiver = TestReceiver::bind().unwrap();
    let mut p = set(receiver.addr().port());
    edit_list(
        &mut p,
        TriggersEdit::Change {
            row: key("t1"),
            text: "/{pick(0..3)}/id {rand(0, 9)}".into(),
        },
    )
    .unwrap();
    // Eight hits of the row, a sixteenth apart.
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.end = BeatTime(2 * BEAT);
    clip.loop_end = BeatTime(2 * BEAT);
    clip.events = (0..8).map(|i| hit(i * BEAT / 4, &row("t1"))).collect();
    let mut engine = Engine::new(p).unwrap();
    engine
        .execute(Command::LaunchClip {
            track: ONE,
            slot: 0,
        })
        .unwrap();
    let played: Vec<_> = wire(&heard(&receiver, Duration::from_millis(1200)))
        .iter()
        .map(picked)
        .collect();
    assert_eq!(played.len(), 8, "{played:?}");
    engine.execute(Command::Stop).unwrap();
    for _ in 0..12 {
        fire(&mut engine, "t1");
    }
    let fired: Vec<_> = wire(&heard(&receiver, Duration::from_millis(400)))
        .iter()
        .map(picked)
        .collect();
    assert_eq!(fired.len(), 12, "{fired:?}");
    for (part, value) in played.iter().chain(&fired) {
        assert!(*part <= 3 && (0..=9).contains(value), "{part} {value}");
    }
    // Drawn afresh: twelve fires of ten values don't all agree (one chance in 10^11).
    assert!(fired.iter().any(|f| f.1 != fired[0].1), "{fired:?}");
    assert!(played.iter().any(|f| f.1 != played[0].1), "{played:?}");
}

/// A fill and an expression share a line: `/{0..7}/fire {rand(0, 127)}` makes eight rows, each
/// keeping the expression and sending a value drawn within its range at each fire.
#[test]
fn a_fill_with_an_expression_makes_rows_that_each_draw_their_value() {
    let receiver = TestReceiver::bind().unwrap();
    let mut engine = Engine::new(set(receiver.addr().port())).unwrap();
    engine
        .execute(Command::Edit(ProjectEdit::EditTriggers {
            device: LIST,
            edit: TriggersEdit::Add {
                before: None,
                rows: fill_messages("/{0..7}/fire {rand(0, 127)}")
                    .unwrap()
                    .into_iter()
                    .map(NewTriggerRow::message)
                    .collect(),
            },
        }))
        .unwrap();
    let filled: Vec<TriggerRow> = triggers(engine.project()).entries[3..].to_vec();
    assert_eq!(
        filled.iter().map(TriggerRow::text).collect::<Vec<_>>(),
        (0..8)
            .map(|i| format!("/{i}/fire {{rand(0, 127)}}"))
            .collect::<Vec<_>>()
    );
    for row in &filled {
        engine
            .execute(Command::FireEvent {
                track: ONE,
                event: EventRef {
                    device: LIST,
                    key: row.key.clone(),
                },
            })
            .unwrap();
    }
    let heard = wire(&heard(&receiver, Duration::from_millis(400)));
    assert_eq!(heard.len(), 8, "{heard:?}");
    for (i, (address, values)) in heard.iter().enumerate() {
        assert_eq!(address, &format!("/out/one/debug/{i}/fire"));
        assert!(
            matches!(values.as_slice(), [OscType::Int(v)] if (0..=127).contains(v)),
            "{values:?}"
        );
    }
}

/// The values of `/s {shuffle(1..4)}` heard, in order.
fn shuffled(receiver: &TestReceiver, span: Duration) -> Vec<i32> {
    wire(&heard(receiver, span))
        .into_iter()
        .map(|(address, values)| {
            assert_eq!(address, "/out/one/debug/s");
            let [OscType::Int(value)] = values.as_slice() else {
                panic!("{values:?}");
            };
            *value
        })
        .collect()
}

fn each_round_holds_every_value(values: &[i32]) {
    for round in values.chunks(4) {
        let mut sorted = round.to_vec();
        sorted.sort_unstable();
        assert_eq!(sorted, [1, 2, 3, 4], "{values:?}");
    }
    assert!(
        values.windows(2).all(|pair| pair[0] != pair[1]),
        "no value twice in a row: {values:?}"
    );
}

/// `shuffle` on a row visits every value once per round, counted by the row's own sends: its
/// hits in a clip, or its fires by hand. The fire count is the engine's, so a load starts it
/// again, and the same set fired the same way plays the same values.
#[test]
fn shuffle_on_a_row_visits_every_value_once_a_round_from_a_clip_and_by_hand() {
    let receiver = TestReceiver::bind().unwrap();
    let mut p = set(receiver.addr().port());
    edit_list(
        &mut p,
        TriggersEdit::Change {
            row: key("t3"),
            text: "/s {shuffle(1..4)}".into(),
        },
    )
    .unwrap();
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.end = BeatTime(2 * BEAT);
    clip.loop_end = BeatTime(2 * BEAT);
    clip.events = (0..8).map(|i| hit(i * BEAT / 4, &row("t3"))).collect();
    let mut engine = Engine::new(p.clone()).unwrap();
    engine
        .execute(Command::LaunchClip {
            track: ONE,
            slot: 0,
        })
        .unwrap();
    let played = shuffled(&receiver, Duration::from_millis(1200));
    assert_eq!(played.len(), 8, "{played:?}");
    each_round_holds_every_value(&played);
    engine.execute(Command::Stop).unwrap();
    let fires = |engine: &mut Engine| {
        for _ in 0..12 {
            fire(engine, "t3");
        }
        shuffled(&receiver, Duration::from_millis(400))
    };
    let fired = fires(&mut engine);
    assert_eq!(fired.len(), 12, "{fired:?}");
    each_round_holds_every_value(&fired);
    engine.execute(Command::LoadProject(p)).unwrap();
    assert_eq!(fires(&mut engine), fired, "a load counts from 0 again");
}

#[test]
fn changing_renaming_and_moving_a_row_keep_its_key() {
    let mut p = set(9000);
    edit_list(
        &mut p,
        TriggersEdit::Rename {
            row: key("t1"),
            name: "Id".into(),
        },
    )
    .unwrap();
    edit_list(
        &mut p,
        TriggersEdit::Change {
            row: key("t1"),
            text: "abs /id 4".into(),
        },
    )
    .unwrap();
    edit_list(
        &mut p,
        TriggersEdit::Move {
            row: key("t1"),
            before: None,
        },
    )
    .unwrap();
    edit_list(
        &mut p,
        TriggersEdit::Move {
            row: key("t3"),
            before: Some(key("t2")),
        },
    )
    .unwrap();
    let s = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
    assert_eq!(
        texts(&p),
        [
            s("t3", "", "/bang"),
            s("t2", "Blackout", "abs /lx/blackout 1"),
            s("t1", "Id", "abs /id 4"),
        ]
    );
    // The hits followed the row: t1's hit sends its new message.
    assert_eq!(
        sends(&p, ONE, &row("t1").into()),
        (
            OscAddress::Absolute("/id".into()),
            vec![OscArgument::Int(4)]
        )
    );
    assert!(
        edit_list(
            &mut p,
            TriggersEdit::Move {
                row: key("t9"),
                before: None
            }
        )
        .is_err()
    );
}

/// Whether a row fires on a stop is its own setting: one undo step, and what else is done to the
/// row leaves it.
#[test]
fn a_row_marked_to_fire_on_a_stop_stays_marked_through_its_other_edits() {
    let marked = |project: &Project| -> Vec<String> {
        let rows = triggers(project).entries.iter();
        rows.filter(|r| r.on_stop)
            .map(|r| r.key.0.clone())
            .collect()
    };
    let set_on = |row: &str, on| ProjectEdit::EditTriggers {
        device: LIST,
        edit: TriggersEdit::SetOnStop { row: key(row), on },
    };
    let mut engine = Engine::new(set(9)).unwrap();
    assert!(marked(engine.project()).is_empty(), "off in a new row");
    let edit = set_on("t2", true);
    assert_eq!(edit.label(), "Fire on Stop");
    engine.execute(Command::Edit(edit)).unwrap();
    assert_eq!(marked(engine.project()), ["t2"]);
    for edit in [
        TriggersEdit::Change {
            row: key("t2"),
            text: "/dark 1".into(),
        },
        TriggersEdit::Rename {
            row: key("t2"),
            name: "Dark".into(),
        },
        TriggersEdit::Move {
            row: key("t2"),
            before: Some(key("t1")),
        },
    ] {
        engine
            .execute(Command::Edit(ProjectEdit::EditTriggers {
                device: LIST,
                edit,
            }))
            .unwrap();
        assert_eq!(marked(engine.project()), ["t2"]);
    }
    for _ in 0..3 {
        engine.execute(Command::Undo).unwrap();
        assert_eq!(marked(engine.project()), ["t2"]);
    }
    engine.execute(Command::Undo).unwrap();
    assert!(marked(engine.project()).is_empty(), "one undo step");
    engine.execute(Command::Redo).unwrap();
    engine.execute(Command::Edit(set_on("t2", false))).unwrap();
    assert!(marked(engine.project()).is_empty());
    let error = engine
        .execute(Command::Edit(set_on("t9", true)))
        .unwrap_err();
    assert!(error.to_string().contains("no such row"), "{error}");
}

#[test]
fn removing_rows_removes_their_lanes_hits_and_mappings_in_one_undo_step() {
    let mut p = set(9000);
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Events(EventLane {
        definition: row("t2"),
    }));
    clip.events.push(hit(BEAT / 8, &row("t2")));
    for (note, reference) in [(60, row("t2")), (61, row("t1"))] {
        edit::apply(
            &mut p,
            ProjectEdit::EditMapping(MappingEdit::Add {
                source: Source::Midi(MidiSource {
                    channel: 1,
                    message: MidiMessage::Note(note),
                }),
                control: ControlRef::Event {
                    track: ONE,
                    event: reference,
                },
                min: 0.0,
                max: 1.0,
            }),
        )
        .unwrap();
    }
    p.validate().unwrap();
    let before = p.clone();
    let mut engine = Engine::new(p).unwrap();
    let report = engine
        .execute(Command::Edit(ProjectEdit::EditTriggers {
            device: LIST,
            edit: TriggersEdit::Remove(vec![key("t2"), key("t3")]),
        }))
        .unwrap();
    assert_eq!(
        (
            report.removed_lanes,
            report.removed_hits,
            report.removed_mappings,
            report.removed_in_clips
        ),
        (2, 3, 1, 1)
    );
    let after = engine.project();
    assert_eq!(texts(after).len(), 1);
    let clip = after.clip(ONE, 0).unwrap();
    assert_eq!(clip.events.len(), 1);
    assert!(clip.lanes.is_empty());
    assert_eq!(after.mappings.len(), 1);
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &before);
}

#[test]
fn the_device_path_takes_a_leading_slash_and_refuses_a_brace() {
    let mut p = set(9000);
    edit_list(&mut p, TriggersEdit::SetPath("lx".into())).unwrap();
    assert_eq!(triggers(&p).path.as_str(), "/lx");
    assert_eq!(sends(&p, ONE, &row("t1").into()).0, relative("/lx/id"));
    let error = edit_list(&mut p, TriggersEdit::SetPath("/{box}".into())).unwrap_err();
    assert!(
        error.0.contains("a variable goes in the Target Path"),
        "{error}"
    );
    edit_list(&mut p, TriggersEdit::SetPath(String::new())).unwrap();
    assert_eq!(sends(&p, ONE, &row("t1").into()).0, relative("/id"));
}

#[test]
fn a_triggers_device_sits_on_clip_tracks_only() {
    // Track One in a group, the list moved from One to the group: refused. Back on One: valid.
    let mut p = set(9000);
    let list = p.tracks[0].devices.remove(0);
    let mut group = Track::new_group(GROUP, "Group", 2);
    group.route = Route::Outputs(vec![OUT]);
    group.devices.push(list);
    p.tracks[0].group = Some(GROUP);
    p.tracks[0].route = Route::Group;
    p.tracks.insert(0, group);
    let error = p.validate().unwrap_err().to_string();
    assert!(
        error.contains("Triggers needs a track with clips"),
        "{error}"
    );
    let list = p.tracks[0].devices.remove(0);
    p.tracks[1].devices.push(list);
    p.validate().unwrap();
}

#[test]
fn the_browser_adds_an_empty_list_under_the_sources_heading() {
    // The catalogue lists it after the Surface, a source as the Surface is, named for its kind.
    let at = NewDevice::ALL
        .iter()
        .position(|k| *k == NewDevice::Triggers);
    assert_eq!(at, Some(1), "{:?}", NewDevice::ALL);
    assert_eq!(NewDevice::Triggers.role(), DeviceRole::Source);
    assert_eq!(NewDevice::Triggers.name(), "Triggers");
    let mut p = set(9000);
    p.tracks[1].devices.clear();
    let mut engine = Engine::new(p).unwrap();
    engine
        .execute(Command::Edit(ProjectEdit::AddDevice {
            track: TWO,
            kind: NewDevice::Triggers,
            at: None,
        }))
        .unwrap();
    let added = &engine.project().track(TWO).unwrap().devices[0];
    assert_eq!(added.name, "Triggers");
    assert_eq!(added.triggers(), Some(&TriggersDevice::default()));
    // A group takes none: the list sits on clip tracks only.
    let mut p = set(9000);
    let mut group = Track::new_group(GROUP, "Group", 2);
    group.route = Route::Outputs(vec![OUT]);
    p.tracks[1].group = Some(GROUP);
    p.tracks[1].route = Route::Group;
    p.tracks.insert(1, group);
    let mut engine = Engine::new(p).unwrap();
    let refused = engine.execute(Command::Edit(ProjectEdit::AddDevice {
        track: GROUP,
        kind: NewDevice::Triggers,
        at: None,
    }));
    assert!(refused.is_err(), "{refused:?}");
}

fn lanes(clip: &Clip) -> Vec<String> {
    clip.lanes
        .iter()
        .map(|lane| match lane {
            Lane::Message(message) => message.text(),
            other => format!("{other:?}"),
        })
        .collect()
}

#[test]
fn a_clip_moved_to_a_track_without_the_list_keeps_each_row_as_its_own_message_lane() {
    let mut p = set(9000);
    // The clip already holds t1's message as a lane of its own, and a hit of it.
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Message(
        MessageLane::parse(MessageKey("m1".into()), "/debug/id 3").unwrap(),
    ));
    clip.events.push(hit(0, &row("t1")));
    clip.events.push(Event {
        definition: HitRef::Message(MessageKey("m1".into())),
        ..hit(BEAT * 7 / 8, &row("t1"))
    });
    p.validate().unwrap();
    let report = edit::apply(
        &mut p,
        ProjectEdit::MoveClip {
            from: (ONE, 0),
            to: (TWO, 1),
        },
    )
    .unwrap();
    assert_eq!(
        (
            report.adopted_lanes,
            report.removed_lanes,
            report.removed_hits
        ),
        (3, 0, 0)
    );
    let moved = p.clip(TWO, 1).unwrap();
    // t1's hits joined the lane that held its message; the others got lanes of their own,
    // each under the list's Path as it stood.
    assert_eq!(
        lanes(moved),
        ["/debug/id 3", "abs /lx/blackout 1", "/debug/bang"]
    );
    let keys: Vec<_> = moved
        .events
        .iter()
        .map(|e| match &e.definition {
            HitRef::Message(key) => key.0.clone(),
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(keys.len(), 5);
    assert_eq!(keys.iter().filter(|k| *k == "m1").count(), 3);
    for (at, lane) in [(1, "abs /lx/blackout 1"), (2, "/debug/bang")] {
        let hit = moved
            .events
            .iter()
            .find(|e| e.position == BeatTime(at * BEAT / 4 + BEAT / 4))
            .unwrap();
        let HitRef::Message(key) = &hit.definition else {
            panic!("{hit:?}");
        };
        let found = moved
            .lanes
            .iter()
            .filter_map(Lane::message)
            .find(|l| l.key == *key)
            .unwrap();
        assert_eq!(found.text(), lane);
    }
    p.validate().unwrap();
}

#[test]
fn a_row_stays_a_row_where_its_list_answers_it_with_the_same_message() {
    let mut p = set(9000);
    // Another slot of the same track: the list is there, so nothing changes.
    let report = edit::apply(
        &mut p,
        ProjectEdit::MoveClip {
            from: (ONE, 0),
            to: (ONE, 1),
        },
    )
    .unwrap();
    assert_eq!(report, EditReport::default());
    assert_eq!(p.clip(ONE, 1).unwrap().lane_refs().len(), 3);

    // A copy pasted into another set whose list under the same ids holds another message for
    // t1 and the same for t3: t1 becomes a message lane, t3 stays a row, t2 (missing) a lane.
    let source = set(9000);
    let track = &source[ONE];
    let clip = track.clip(0).unwrap().clone();
    let carried = Carried::from_clip(&source.definitions, track, &clip);
    assert!(carried.iter().all(|c| matches!(
        c,
        Carried::Own {
            carry: EventCarry::Message,
            ..
        }
    )));
    let mut other = set(9000);
    let list = other.device_mut(LIST).unwrap().triggers_mut().unwrap();
    list.entries[0] = TriggerRow::parse(key("t1"), "", "/id 4").unwrap();
    list.entries.remove(1);
    other.tracks[0].slots[0].clip = None;
    let report = edit::apply(
        &mut other,
        ProjectEdit::PasteClip {
            track: ONE,
            slot: 1,
            clip: Box::new(clip),
            carried,
        },
    )
    .unwrap();
    assert_eq!(report.adopted_lanes, 2);
    let pasted = other.clip(ONE, 1).unwrap();
    assert_eq!(pasted.lane_refs(), [row("t3")]);
    assert_eq!(lanes(pasted), ["/debug/id 3", "abs /lx/blackout 1"]);
    other.validate().unwrap();
}

#[test]
fn the_fixture_loads_and_saves_byte_for_byte() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v28-triggers.ron");
    let loaded = file::load(&path).unwrap();
    let track = &loaded.tracks[0];
    let list = track.devices[0].triggers().unwrap();
    assert_eq!(list.path.as_str(), "/debug");
    let rows: Vec<_> = list
        .entries
        .iter()
        .map(|r| (r.key.0.as_str(), r.display_name().into_owned()))
        .collect();
    assert_eq!(
        rows,
        [
            ("t1", "/id 0".to_string()),
            ("t2", "Blackout".to_string()),
            ("t3", "/preset/load intro".to_string()),
            ("t4", "/bang".to_string()),
            ("t5", "/mix 1 2.5 true \"two words\"".to_string()),
        ]
    );
    assert_eq!(loaded.mappings.len(), 1);
    let saved = std::env::temp_dir().join(format!("qtable-triggers-{}.ron", std::process::id()));
    file::save(&saved, &loaded).unwrap();
    let written = std::fs::read_to_string(&saved).unwrap();
    let _ = std::fs::remove_file(&saved);
    assert_eq!(written, std::fs::read_to_string(&path).unwrap());
}

/// Fill: one typed line holding a brace group of values makes a row per value, as path variables
/// spell values; several lines make a row each; and the rows go in as one undo step.
#[test]
fn a_brace_group_or_several_lines_fill_rows_in_one_step() {
    let fill = |text: &str| fill_messages(text).unwrap();
    let ids = fill("/{0..48}/debug/id");
    assert_eq!(ids.len(), 49);
    assert_eq!(
        (ids[0].as_str(), ids[48].as_str()),
        ("/0/debug/id", "/48/debug/id")
    );
    assert_eq!(fill("/debug/id {0..48}")[7], "/debug/id 7");
    assert_eq!(
        fill("/preset/load {intro, verse, chorus}"),
        [
            "/preset/load intro",
            "/preset/load verse",
            "/preset/load chorus"
        ]
    );
    assert_eq!(fill("/count {3..1}"), ["/count 3", "/count 2", "/count 1"]);
    assert_eq!(
        fill("/a 1\n\n   /b 2  \r\nabs /{1..2}/c\n"),
        ["/a 1", "/b 2", "abs /1/c", "abs /2/c"]
    );
    // An expression's braces stay for the row to read: a fill and an expression share a line.
    let shared = fill("/{0..7}/fire {rand(0, 127)}");
    assert_eq!(shared.len(), 8);
    assert_eq!(shared[3], "/3/fire {rand(0, 127)}");
    // So do a reference's, for the row to read: taken as a name, they'd send the text.
    assert_eq!(fill("/fade {target.opacity}"), ["/fade {target.opacity}"]);
    assert_eq!(
        fill("/{0..1}/fade { target.pos.y }"),
        ["/0/fade { target.pos.y }", "/1/fade { target.pos.y }"]
    );

    let p = set(9000);
    p.validate().unwrap();
    let before = p.clone();
    let mut engine = Engine::new(p).unwrap();
    for text in ["/debug/id {0..48}", "/preset/load {intro, verse}"] {
        engine
            .execute(Command::Edit(ProjectEdit::EditTriggers {
                device: LIST,
                edit: TriggersEdit::Add {
                    before: None,
                    rows: fill(text).into_iter().map(NewTriggerRow::message).collect(),
                },
            }))
            .unwrap();
    }
    let list = engine.project().track(ONE).unwrap().devices[0]
        .triggers()
        .unwrap()
        .clone();
    assert_eq!(list.entries.len(), 3 + 49 + 2);
    assert_eq!(
        list.entries[3 + 48].block.arguments(),
        [MessageArgument::Int(48)]
    );
    assert_eq!(
        list.entries[3 + 49].block.arguments(),
        [MessageArgument::String("intro".into())]
    );
    engine.execute(Command::Undo).unwrap();
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &before, "each fill is one undo step");
}

#[test]
fn a_fill_leaves_lone_values_for_the_row_to_read() {
    for text in ["/preset/load {intro}", "/{box}/go", "/count {7}", "/{ }/x"] {
        let messages = fill_messages(text).unwrap();
        assert_eq!(messages, [text], "{text}");
        let error = TriggerRow::parse(key("t1"), "", &messages[0]).unwrap_err();
        assert!(
            error
                .0
                .starts_with("braces in a message hold an expression:")
                || error.0.starts_with("a plain value needs no braces:"),
            "{text}: {error}"
        );
    }
}

#[test]
fn a_fill_ignores_list_punctuation_in_brackets_and_quotes() {
    for group in [
        "rand(0, 9)",
        "pick(0..3)",
        "step(0..3, 2..1)",
        r#""intro, verse""#,
        r#""a..b""#,
        r#""a\"b, c""#,
        "[a, b]",
        "[0..3]",
        "{a, b}",
    ] {
        let text = format!("/cue {{{group}}}");
        assert_eq!(fill_messages(&text).unwrap(), [text.as_str()], "{text}");
        // An actual list beside the group still fills, leaving the group for the row parser.
        let text = format!("/{{0..1}}/cue {{{group}}}");
        assert_eq!(
            fill_messages(&text).unwrap(),
            [format!("/0/cue {{{group}}}"), format!("/1/cue {{{group}}}")],
            "{text}"
        );
    }
}

#[test]
fn a_comment_in_the_new_row_field_fills_nothing() {
    assert_eq!(
        fill_messages("-- {1..3}\n  -- {0..3} of {a, b}\n/x {1..2}").unwrap(),
        ["-- {1..3}", "-- {0..3} of {a, b}", "/x 1", "/x 2"]
    );
}

#[test]
fn a_fill_that_cannot_make_its_rows_says_why() {
    let refused = |text: &str| fill_messages(text).unwrap_err().0;
    assert_eq!(
        refused("/{0..3}/{a, b}"),
        "/{0..3}/{a, b} holds more than one brace group; a line fills from one"
    );
    assert_eq!(
        refused("/{0..999}/x"),
        "{0..999} makes 1000 rows; a Triggers device holds at most 128"
    );
    assert!(
        refused("/{x..3}/y").starts_with("{x..3} can't fill rows: x..3 isn't a range"),
        "{}",
        refused("/{x..3}/y")
    );
    // A value a path part can't hold is refused in fill's words, not as a path error, though
    // the braces stand in an argument.
    assert_eq!(
        refused("/color {#f00, #0f0}"),
        "{#f00, #0f0} can't fill rows: #f00 holds '#', which a value to fill can't, even in an \
         argument; type that row by itself"
    );
    assert!(
        TriggerRow::parse(key("t1"), "", "/color #f00").is_ok(),
        "typed by itself"
    );
    assert!(
        refused("/file {a/b, c}").contains("a/b holds '/', which a value to fill can't"),
        "{}",
        refused("/file {a/b, c}")
    );
    // A quoted argument is text, braces and all: it fills nothing, and nothing in it is refused.
    let fill = |text: &str| fill_messages(text).unwrap();
    assert_eq!(fill(r#"/say "{hello}""#), [r#"/say "{hello}""#]);
    assert_eq!(fill(r#"/say "{a, b}""#), [r#"/say "{a, b}""#]);
    assert_eq!(fill(r#"/say "{a b}""#), [r#"/say "{a b}""#]);
    assert_eq!(
        fill(r#"/say "\"{a, b}" {1..2}"#),
        [r#"/say "\"{a, b}" 1"#, r#"/say "\"{a, b}" 2"#],
        "an escaped quote leaves the quote open"
    );
    let lines = vec!["/a"; 129].join("\n");
    assert_eq!(
        refused(&lines),
        "this makes 129 rows; a Triggers device holds at most 128"
    );
    // Within the cap, a fill that passes it with the rows already there is the edit's to refuse.
    let mut p = set(9000);
    let rows: Vec<_> = fill_messages("/{0..125}/x")
        .unwrap()
        .into_iter()
        .map(NewTriggerRow::message)
        .collect();
    assert_eq!(rows.len(), 126);
    let error = edit_list(&mut p, TriggersEdit::Add { before: None, rows }).unwrap_err();
    assert!(
        error
            .0
            .contains("holds at most 128 rows; it has 3, and this adds 126"),
        "{}",
        error.0
    );
}

/// A range learned near the top of the keyboard reaches the rows the notes left reach: it reads
/// as ending at note 127, and the rows past it keep no note.
#[test]
fn a_range_near_the_top_note_ends_at_127() {
    let range = ControlRef::EventList {
        track: ONE,
        device: LIST,
    };
    let played = |number| MidiSource {
        channel: 1,
        message: MidiMessage::Note(number),
    };
    let mut p = set(9000);
    edit::apply(
        &mut p,
        ProjectEdit::EditMapping(MappingEdit::Add {
            source: Source::Midi(played(126)),
            control: range.clone(),
            min: 0.0,
            max: 1.0,
        }),
    )
    .unwrap();
    let mapping = p
        .mappings
        .iter()
        .find(|m| m.control == range)
        .unwrap()
        .clone();
    assert_eq!(triggers(&p).entries.len(), 3);
    assert_eq!(mapping.list_notes(&p), Some((126, Some(127))));
    let fired = |p: &Project, number| match mapping.list_row(p, &played(number)) {
        Some(ControlRef::Event { event, .. }) => Some(event.key.0),
        _ => None,
    };
    assert_eq!(
        (fired(&p, 125), fired(&p, 126), fired(&p, 127)),
        (None, Some("t1".to_owned()), Some("t2".to_owned()))
    );

    // A full list from the top note: one row has a note.
    let rows = (3..MAX_TRIGGER_ROWS)
        .map(|n| NewTriggerRow::message(format!("/r {n}")))
        .collect();
    edit_list(&mut p, TriggersEdit::Add { before: None, rows }).unwrap();
    let mut top = mapping.clone();
    top.source = Source::Midi(played(127));
    assert_eq!(top.list_notes(&p), Some((127, Some(127))));
    assert_eq!(
        top.list_row(&p, &played(127)),
        Some(ControlRef::Event {
            track: ONE,
            event: EventRef {
                device: LIST,
                key: key("t1"),
            },
        })
    );
}

/// A range mapping over the list: its note fires the first row and each note above it the next,
/// in list order now, following a move and an added row; it learns only a MIDI note, describes
/// itself as the device's rows, and goes with the device.
#[test]
fn a_range_of_notes_names_rows_by_position_and_follows_the_list() {
    let note = |channel, number| MidiSource {
        channel,
        message: MidiMessage::Note(number),
    };
    let range = ControlRef::EventList {
        track: ONE,
        device: LIST,
    };
    let fires = |project: &Project, played| {
        let mapping = project
            .mappings
            .iter()
            .find(|m| m.control == range)
            .unwrap();
        match mapping.list_row(project, &played) {
            Some(ControlRef::Event { track, event }) => {
                assert_eq!((track, event.device), (ONE, LIST));
                Some(event.key.0)
            }
            None => None,
            other => panic!("{other:?}"),
        }
    };
    let mut p = set(9000);
    let add = |source| {
        ProjectEdit::EditMapping(MappingEdit::Add {
            source,
            control: range.clone(),
            min: 0.0,
            max: 1.0,
        })
    };
    // Keys and CCs have no order to lay across the list.
    for source in [
        Source::Key(KeySource {
            key: KeyName("a".into()),
        }),
        Source::Midi(MidiSource {
            channel: 1,
            message: MidiMessage::Cc(20),
        }),
    ] {
        let error = edit::apply(&mut p, add(source)).unwrap_err();
        assert_eq!(
            error.0,
            "a range of rows learns a MIDI note: the one for the first row"
        );
    }
    edit::apply(&mut p, add(Source::Midi(note(1, 36)))).unwrap();
    let keys: Vec<_> = (34..=40).map(|n| fires(&p, note(1, n))).collect();
    let t = |k: &str| Some(k.to_owned());
    assert_eq!(keys, [None, None, t("t1"), t("t2"), t("t3"), None, None]);
    assert_eq!(fires(&p, note(2, 36)), None, "another channel");
    let mapping = p.mappings.iter().find(|m| m.control == range).unwrap();
    assert_eq!(mapping.list_notes(&p), Some((36, Some(38))));

    edit_list(
        &mut p,
        TriggersEdit::Move {
            row: key("t3"),
            before: Some(key("t1")),
        },
    )
    .unwrap();
    edit_list(
        &mut p,
        TriggersEdit::Add {
            before: None,
            rows: vec![NewTriggerRow::message("/four")],
        },
    )
    .unwrap();
    let keys: Vec<_> = (36..=40).map(|n| fires(&p, note(1, n))).collect();
    assert_eq!(keys, [t("t3"), t("t1"), t("t2"), t("t4"), None]);

    let described = describe_control(&p, &range).unwrap();
    assert_eq!(
        (described.path.as_str(), described.label.as_str()),
        ("One / Triggers", "Rows")
    );
    assert_eq!(described.kind, ControlKind::Bang);
    let address = control_address(&range);
    assert_eq!(
        address,
        "/qtable/tracks/by-id/1/devices/by-id/7/events/by-note"
    );
    assert_eq!(parse_control_address(&address), Some(range.clone()));

    // An empty list keeps the range, reaching no row; the device's removal takes it.
    let keys: Vec<_> = triggers(&p).entries.iter().map(|r| r.key.clone()).collect();
    edit_list(&mut p, TriggersEdit::Remove(keys)).unwrap();
    let mapping = p.mappings.iter().find(|m| m.control == range).unwrap();
    assert_eq!(mapping.list_notes(&p), Some((36, None)));
    let report = edit::apply(
        &mut p,
        ProjectEdit::RemoveDevices {
            devices: vec![LIST],
        },
    )
    .unwrap();
    assert_eq!(report.removed_mappings, 1);
    assert!(p.mappings.iter().all(|m| m.control != range));
}

/// The example set: a list of 49 debug-id rows and an "Any box" row, two clips that hit it, and a
/// range of notes from C1 learned across it. It loads, plays its clips, fires rows by note, and
/// saves as shipped.
#[test]
fn the_triggers_example_plays_its_clips_and_fires_its_rows_by_note() {
    use qtable_engine::clock::{InternalClock, TempoClock};
    use qtable_engine::scheduler::{PlannedAction, Planner};
    use rosc::OscPacket;

    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/triggers.qtable");
    let loaded = file::load(&path).unwrap();
    let list = match &loaded.track(ONE).unwrap().devices[0].kind {
        DeviceKind::Triggers(list) => list,
        other => panic!("{other:?}"),
    };
    assert_eq!(list.entries.len(), 50);
    assert_eq!(list.entries[0].text(), "/0/debug/id");
    assert_eq!(list.entries[48].text(), "/48/debug/id");
    assert_eq!(list.entries[49].display_name(), "Any box");
    assert_eq!(list.entries[49].text(), "/{pick(0..48)}/debug/id");

    // Each clip, launched alone, sends what its hits name on its four beats, looping.
    let sends = |slot: usize| -> Vec<String> {
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        let mut planner = Planner::new(loaded.clone(), Duration::from_secs(4)).unwrap();
        planner.launch_at(ONE, slot, BeatTime::ZERO).unwrap();
        planner
            .plan(&clock, start)
            .iter()
            .filter_map(|event| match &event.action {
                PlannedAction::Send {
                    packet: Some(OscPacket::Message(message)),
                    ..
                } => Some(message.addr.clone()),
                _ => None,
            })
            .collect()
    };
    let walk = sends(0);
    let expected = ["/0/debug/id", "/1/debug/id", "/2/debug/id", "/3/debug/id"];
    assert!(walk.len() >= 8, "two bars in four seconds: {walk:?}");
    assert!(
        walk.iter()
            .zip(expected.iter().cycle())
            .all(|(a, e)| a == e),
        "{walk:?}"
    );
    let any = sends(1);
    assert!(any.len() >= 8, "{any:?}");
    let boxes: std::collections::BTreeSet<u32> = any
        .iter()
        .map(|a| {
            a.strip_prefix('/')
                .and_then(|a| a.strip_suffix("/debug/id"))
                .and_then(|n| n.parse().ok())
                .unwrap_or_else(|| panic!("{a}"))
        })
        .collect();
    assert!(boxes.iter().all(|b| *b <= 48), "{boxes:?}");
    assert!(boxes.len() > 1, "more than one box: {boxes:?}");

    // The range learned on C1 (note 36) fires the first row, and each note above it the next.
    let range = ControlRef::EventList {
        track: ONE,
        device: DeviceId(1),
    };
    let mapping = loaded.mappings.iter().find(|m| m.control == range).unwrap();
    assert_eq!(mapping.list_notes(&loaded), Some((36, Some(85))));
    let fires = |note| {
        let played = MidiSource {
            channel: 1,
            message: MidiMessage::Note(note),
        };
        match mapping.list_row(&loaded, &played) {
            Some(ControlRef::Event { event, .. }) => Some(event.key.0),
            _ => None,
        }
    };
    let t = |k: &str| Some(k.to_owned());
    assert_eq!(
        [35, 36, 37, 84, 85, 86].map(fires),
        [None, t("t1"), t("t2"), t("t49"), t("t50"), None]
    );

    // It saves as it ships, apart from the notes at the top.
    let saved = std::env::temp_dir().join(format!(
        "qtable-triggers-example-{}.ron",
        std::process::id()
    ));
    file::save(&saved, &loaded).unwrap();
    let written = std::fs::read_to_string(&saved).unwrap();
    let _ = std::fs::remove_file(&saved);
    let shipped = std::fs::read_to_string(&path).unwrap();
    let body = |text: &str| {
        text.lines()
            .skip_while(|l| l.starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(
        body(&written),
        body(&shipped),
        "the example is as the writer saves it"
    );
}
