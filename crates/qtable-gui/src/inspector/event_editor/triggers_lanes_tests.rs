//! A clip on a track with a Surface, a Triggers list and a message lane of its own. The message
//! line's set (track `/point` to output A `/all`, the Surface's Path `/one`, the clip's message
//! lane `/trig/gain lfo 0.2`) gains, after the Surface, a list under `/lx` of three rows: `t1`
//! `/par/1/flash`, `t2` "Blackout" `abs /lx/blackout 1` and `t3` `/preset/load intro`, hit
//! between the clip's own hits. The lanes come in chain order and then the clip's; the clip
//! plays every hit in time order; the Message row and the Info View read each row as it sends.
use crate::inspector::lane_model::{LaneModel, RowKind};
use crate::inspector::message_line::{self, Source, Value, tests::project_on};
use qtable_engine::model::*;

const TRACK: TrackId = TrackId(1);
const LIST: DeviceId = DeviceId(50);
const A: TrackId = TrackId(201);

fn row(key: &str) -> EventRef {
    EventRef {
        device: LIST,
        key: EntryKey(key.into()),
    }
}

/// `at` in sixteenths.
fn hit(at: u64, reference: EventRef) -> Event {
    Event {
        position: BeatTime(at * TICKS_PER_BEAT / 4),
        definition: reference.into(),
        arguments: Vec::new(),
        variables: Default::default(),
        chance: Default::default(),
    }
}

/// The set above, output A on `port`. The clip's hits by index: 0 `start` at beat 0, 1 `start`
/// at 1, 2 the message lane at 2, 3 `go` at 3, then the rows: 4 `t1` at 0.5, 5 `t3` at 1.5 and 6
/// `t2` at 3.5.
fn set(port: u16) -> Project {
    let mut project = project_on(&[A], port);
    let mut list = TriggersDevice {
        path: Path::new("/lx").unwrap(),
        ..TriggersDevice::default()
    };
    for (name, text) in [
        ("", "/par/1/flash"),
        ("Blackout", "abs /lx/blackout 1"),
        ("", "/preset/load intro"),
    ] {
        let row = TriggerRow::parse(list.fresh_key(), name, text).unwrap();
        list.entries.push(row);
    }
    let track = &mut project.tracks[0];
    track
        .devices
        .push(Device::new(LIST, DeviceKind::Triggers(list)));
    track.slots[0].clip.as_mut().unwrap().events.extend([
        hit(2, row("t1")),
        hit(6, row("t3")),
        hit(14, row("t2")),
    ]);
    project.validate().unwrap();
    project
}

fn lane(reference: EventRef, items: Vec<usize>) -> Source {
    Source {
        track: TRACK,
        slot: 0,
        lane: super::lanes::Identity::Event(reference),
        items,
    }
}

#[test]
fn the_lists_grouped_lane_follows_the_surfaces_before_the_clips_own() {
    let project = set(9000);
    let clip = project.clip(TRACK, 0).unwrap();
    let model = LaneModel::build(&project, TRACK, clip);
    let rows: Vec<(String, &str, &str)> = model
        .rows
        .iter()
        .map(|r| {
            let lane = match &r.kind {
                RowKind::Event {
                    reference: HitRef::Event(e),
                    ..
                } => e.key.0.clone(),
                RowKind::Event {
                    reference: HitRef::Message(m),
                    ..
                } => format!("message {}", m.0),
                RowKind::Envelope(e) => format!("envelope {}", e.target.parameter.0),
                RowKind::Group(g) => format!(
                    "group {}",
                    g.entries
                        .iter()
                        .map(|e| e.reference.key.0.as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                ),
            };
            (lane, r.device.as_str(), r.name.as_str())
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("start".to_owned(), "Control Surface", "/start"),
            ("go".to_owned(), "Control Surface", "/abs/go"),
            ("bang".to_owned(), "Control Surface", "/bang"),
            ("group t1 t2 t3".to_owned(), "", ""),
            ("message m1".to_owned(), "lfo 0.2", "/trig/gain"),
            ("envelope opacity".to_owned(), "Control Surface", "opacity"),
            ("envelope pos".to_owned(), "Control Surface", "pos x"),
        ]
    );
    // Every row's hits sit on the group, and it stands for its rows in the complete list.
    for index in [4, 5, 6] {
        assert_eq!(model.event_row(&clip.events[index].definition), Some(3));
    }
    assert_eq!(
        model.rows.iter().map(|r| r.source).collect::<Vec<_>>(),
        [0, 1, 2, 3, 6, 7, 8]
    );
}

/// Opened, the list's group stays where it was and every row of the list follows it in list
/// order, each an ordinary lane of its row at its own place in the complete list; a row the clip
/// doesn't hit gets one too, so its first hit can be drawn there. A row's hits draw on its group
/// and on its lane.
#[test]
fn an_opened_list_shows_a_lane_for_every_row_under_its_group_hit_or_not() {
    let mut project = set(9000);
    // A fourth row, `t4`, that the clip never hits.
    let list = project.tracks[0]
        .devices
        .iter_mut()
        .find_map(|d| match &mut d.kind {
            DeviceKind::Triggers(list) => Some(list),
            _ => None,
        })
        .unwrap();
    let spare = TriggerRow::parse(list.fresh_key(), "", "/spare").unwrap();
    list.entries.push(spare);
    let clip = project.clip(TRACK, 0).unwrap();
    let closed = LaneModel::build(&project, TRACK, clip);
    assert_eq!(closed.opened(clip, |_| false), closed, "nothing open");
    let model = closed.opened(clip, |device| device == LIST);
    let rows: Vec<(usize, Option<usize>, &str)> = model
        .rows
        .iter()
        .map(|r| {
            (
                r.source,
                r.nested.as_ref().map(|e| e.number),
                r.name.as_str(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (0, None, "/start"),
            (1, None, "/abs/go"),
            (2, None, "/bang"),
            (3, None, ""),
            (3, Some(1), "/par/1/flash"),
            (4, Some(2), "Blackout"),
            (5, Some(3), "/preset/load intro"),
            (6, Some(4), "/spare"),
            (7, None, "/trig/gain"),
            (8, None, "opacity"),
            (9, None, "pos x"),
        ]
    );
    assert!(model.is_open(3) && !closed.is_open(3));
    for (row, key) in [(4, "t1"), (5, "t2"), (6, "t3"), (7, "t4")] {
        assert!(
            matches!(&model.rows[row].kind, RowKind::Event { reference: HitRef::Event(e), .. } if e.key.0 == key),
            "{:?}",
            model.rows[row].kind
        );
        assert!(!model.rows[row].holds_values);
        assert_eq!(
            model.rows[row].top,
            model.rows[row - 1].top + model.rows[row - 1].height
        );
    }
    // `t1`'s hit draws on the group and on `t1`'s lane; the group is still the row it plays on.
    let t1 = &clip.events[4].definition;
    assert_eq!(model.event_rows(t1).collect::<Vec<_>>(), [3, 4]);
    assert_eq!(model.event_row(t1), Some(3));
    // The row the clip never hits has a lane too, where its first hit can be drawn.
    assert!(
        matches!(model.rows[7].kind, RowKind::Event { index: None, .. }),
        "{:?}",
        model.rows[7].kind
    );
    assert_eq!(
        model.rows[8].top,
        closed.rows[4].top + 4.0 * crate::inspector::event_timeline_math::EVENT_LANE_HEIGHT
    );
}

/// The Message row for a row's header and for its hit reads what the row sends: the device Path
/// as a parent piece named for the kind, the row's own path, its arguments as sent values. It
/// is a read-out; the row's home is the device.
#[test]
fn the_message_row_reads_each_rows_message_for_its_header_and_its_hit() {
    let project = set(9000);
    for (key, hit, text, prefix) in [
        (
            "t1",
            4,
            "/all/point/lx/par/1/flash",
            Some([("Output", "/all"), ("Track", "/point"), ("Triggers", "/lx")]),
        ),
        ("t2", 6, "/lx/blackout 1", None),
        (
            "t3",
            5,
            "/all/point/lx/preset/load intro",
            Some([("Output", "/all"), ("Track", "/point"), ("Triggers", "/lx")]),
        ),
    ] {
        for items in [Vec::new(), vec![hit]] {
            let line = message_line::of_source(&project, &lane(row(key), items.clone()))
                .expect("a row's lane has a line");
            assert_eq!(line.text(), text, "{key} {items:?}");
            assert!(!line.editable, "{key}");
            assert_eq!(line.trigger, None, "{key}");
            assert_eq!(line.piece.as_ref().unwrap().label, "Event", "{key}");
            assert_eq!(line.absolute, prefix.is_none(), "{key}");
            assert!(
                line.arguments
                    .iter()
                    .all(|a| matches!(a.value, Value::Sent(_))),
                "{key}: {:?}",
                line.arguments
            );
            match prefix {
                Some(prefix) => assert_eq!(
                    line.destinations[0]
                        .prefix
                        .iter()
                        .map(|s| (s.label, s.path.as_str()))
                        .collect::<Vec<_>>(),
                    prefix,
                    "{key}"
                ),
                None => assert!(line.destinations.is_empty(), "{key}"),
            }
        }
    }
}

#[test]
fn the_info_view_reads_each_rows_address_its_pieces_and_what_it_sends() {
    let project = set(9000);
    let info = |key: &str, items: Vec<usize>| {
        crate::info::line_lines(&project, &crate::info::Subject::Line(lane(row(key), items)))
    };
    for (key, hit, lines) in [
        (
            "t1",
            4,
            vec![
                "A: /all/point/lx/par/1/flash",
                "Output /all · Track /point · Triggers /lx · Event /par/1/flash",
                "Sends no values",
            ],
        ),
        (
            "t2",
            6,
            vec![
                "/lx/blackout 1",
                "Event /lx/blackout (Absolute)",
                "Sends i: 1",
            ],
        ),
        (
            "t3",
            5,
            vec![
                "A: /all/point/lx/preset/load intro",
                "Output /all · Track /point · Triggers /lx · Event /preset/load",
                "Sends s: intro",
            ],
        ),
    ] {
        let lines: Vec<String> = lines.into_iter().map(str::to_owned).collect();
        assert_eq!(info(key, Vec::new()), Some(lines.clone()), "{key} header");
        assert_eq!(info(key, vec![hit]), Some(lines), "{key} hit");
    }
}

fn wire_argument(argument: &qtable_engine::sent::OscType) -> OscArgument {
    match argument {
        qtable_engine::sent::OscType::Int(i) => OscArgument::Int(*i),
        qtable_engine::sent::OscType::Float(f) => OscArgument::Float(*f),
        qtable_engine::sent::OscType::String(s) => OscArgument::String(s.clone()),
        other => panic!("{other:?}"),
    }
}

/// Played, the clip sends every hit in time order, Surface, row and message lane alike, each as
/// the Message row reads it for that hit. Loopback UDP: run unsandboxed.
#[test]
fn the_clip_plays_surface_row_and_message_hits_in_time_order_as_the_message_row_reads_them() {
    use qtable_engine::engine::{Command, Engine};
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let mut project = set(receiver.addr().port());
    project.tempo = Tempo::new(480.0).unwrap();
    project.global_quantisation = GlobalQuantisation::None;
    // Only hits: the envelopes would send on every tick.
    project
        .clip_mut(TRACK, 0)
        .unwrap()
        .lanes
        .retain(|l| l.envelope().is_none());
    let clip = project.clip(TRACK, 0).unwrap();
    let mut order: Vec<usize> = (0..clip.events.len()).collect();
    order.sort_by_key(|&i| clip.events[i].position);
    assert_eq!(order, [0, 4, 1, 5, 2, 3, 6]);
    let expected: Vec<(String, Vec<OscArgument>)> = order
        .iter()
        .map(|&index| {
            let lane = super::lanes::Identity::of_hit(&clip.events[index].definition);
            let line = message_line::of_source(
                &project,
                &Source {
                    track: TRACK,
                    slot: 0,
                    lane,
                    items: vec![index],
                },
            )
            .unwrap();
            let arguments = line
                .arguments
                .iter()
                .map(|a| match &a.value {
                    Value::Sent(argument) => argument.clone(),
                    other => panic!("hit {index}: {other:?}"),
                })
                .collect();
            (line.address(), arguments)
        })
        .collect();
    let mut engine = Engine::new(project).unwrap();
    engine
        .execute(Command::LaunchClip {
            track: TRACK,
            slot: 0,
        })
        .unwrap();
    let parameters = ["/all/point/one/opacity", "/all/point/one/pos"];
    // Four beats at 480 BPM take half a second.
    let mut heard = Vec::new();
    let until = std::time::Instant::now() + std::time::Duration::from_millis(1500);
    while heard.len() < expected.len()
        && let Some(left) = until.checked_duration_since(std::time::Instant::now())
    {
        if let Ok(batch) = receiver.wait_for_messages(1, left) {
            // A launch also sends the Surface's parameters their values; only hits are wanted.
            heard.extend(
                batch
                    .into_iter()
                    .filter(|(_, m)| !parameters.contains(&m.addr.as_str()))
                    .map(|(_, m)| {
                        (
                            m.addr.clone(),
                            m.args.iter().map(wire_argument).collect::<Vec<_>>(),
                        )
                    }),
            );
        }
    }
    assert_eq!(heard, expected);
    assert_eq!(
        heard.iter().map(|(a, _)| a.as_str()).collect::<Vec<_>>(),
        [
            "/all/point/one/start",
            "/all/point/lx/par/1/flash",
            "/all/point/one/start",
            "/all/point/lx/preset/load",
            "/all/point/trig/gain",
            "/abs/go",
            "/lx/blackout",
        ]
    );
}

/// The capture fixture (`tests/fixtures/triggers-lanes.ron`, the messages fixture with the same
/// list after its Surface) loads, and its first hit, the one the capture selects, is a row's.
#[test]
fn the_capture_fixture_loads_with_a_row_hit_first() {
    let project = qtable_engine::file::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/triggers-lanes.ron"),
    )
    .unwrap();
    let track = &project.tracks[0];
    let list = track.devices[1].triggers().expect("a Triggers list second");
    assert_eq!(list.path.as_str(), "/lx");
    assert_eq!(
        list.entries
            .iter()
            .map(TriggerRow::text)
            .collect::<Vec<_>>(),
        ["/par/1/flash", "abs /lx/blackout 1", "/preset/load intro"]
    );
    let clip = project.clip(track.id, 0).unwrap();
    assert_eq!(
        clip.events[0].definition,
        HitRef::Event(EventRef {
            device: track.devices[1].id,
            key: EntryKey("t1".into()),
        })
    );
}
