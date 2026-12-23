//! Several message lines share one hit and keep their types, draws and wire order.
use qtable_engine::{
    engine::{Command, Engine},
    model::*,
};
use qtable_test_support::TestReceiver;
use std::time::Duration;

fn project(text: &str, row: bool, ports: [u16; 2]) -> Project {
    let mut track = Track::new(TrackId(1), "Cues", 1).with_path("/track");
    track.route = Route::Outputs(vec![TrackId(201), TrackId(202)]);
    let mut clip = Clip::new(ClipId(1), "Block", BeatTime(960), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = false;
    let definition = if row {
        let mut device = TriggersDevice {
            path: Path::new("/device").unwrap(),
            ..TriggersDevice::default()
        };
        device
            .entries
            .push(TriggerRow::parse(EntryKey("t1".into()), "", text).unwrap());
        track
            .devices
            .push(Device::new(DeviceId(1), DeviceKind::Triggers(device)));
        HitRef::Event(EventRef {
            device: DeviceId(1),
            key: EntryKey("t1".into()),
        })
    } else {
        clip.lanes.push(Lane::Message(
            MessageLane::parse(MessageKey("m1".into()), text).unwrap(),
        ));
        HitRef::Message(MessageKey("m1".into()))
    };
    clip.events.push(Event {
        position: BeatTime(240),
        definition,
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    });
    track.slots[0].clip = Some(clip);
    Project {
        global_quantisation: GlobalQuantisation::None,
        tracks: vec![track],
        outputs: ports
            .into_iter()
            .enumerate()
            .map(|(i, port)| {
                Track::new_output(TrackId(201 + i as u64), "Out", "127.0.0.1", port)
                    .with_path("/out")
            })
            .collect(),
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        ..Project::default()
    }
}

#[test]
fn blocks_keep_comments_and_report_the_physical_line_of_a_refusal() {
    let text = "-- next cue\n/a 1\n\n/b 2.0\nabs /c true";
    for parsed in [
        MessageLane::parse(MessageKey("m1".into()), text).map(|m| m.text()),
        TriggerRow::parse(EntryKey("t1".into()), "", text).map(|r| r.text()),
    ] {
        assert_eq!(parsed.unwrap(), "-- next cue\n/a 1\n/b 2.0\nabs /c true");
    }
    for error in [
        MessageLane::parse(MessageKey("m1".into()), "/a\nnot-an-address").unwrap_err(),
        TriggerRow::parse(EntryKey("t1".into()), "", "/a\nnot-an-address").unwrap_err(),
    ] {
        assert!(error.0.starts_with("Line 2:"), "{error}");
    }
    let too_many = vec!["/a"; 17].join("\n");
    assert!(
        MessageLane::parse(MessageKey("m1".into()), &too_many)
            .unwrap_err()
            .0
            .contains("16 lines")
    );
    assert!(
        TriggerRow::parse(EntryKey("t1".into()), "", "/a\n/{0..2}/go")
            .unwrap_err()
            .0
            .contains("a fill makes rows; type it in the new-row field")
    );
}

/// Where a block has one line of room, its first line that isn't a comment stands for it (decided
/// 2026-12-22): in the name of a clip that has none, and, with the count of the others, in a row's.
#[test]
fn a_block_goes_by_its_first_line_that_isnt_a_comment() {
    for (text, shown, others) in [
        ("-- cue\n/go 1\n/b 2", "/go 1", "  +2"),
        ("-- cue\npath.box = 2\n/b 2", "path.box = 2", "  +2"),
        ("-- one\n-- two", "-- one", "  +1"),
        ("/go 1", "/go 1", ""),
    ] {
        let mut lane = project(text, false, [9000, 9001]);
        let clip = lane.tracks[0].slots[0].clip.as_mut().unwrap();
        clip.name.clear();
        assert_eq!(clip.label(), shown, "{text}");
        let row = project(text, true, [9000, 9001]);
        let row = &row.tracks[0].devices[0].triggers().unwrap().entries[0];
        assert_eq!(row.block.shown_line(), shown, "{text}");
        assert_eq!(row.display_name(), format!("{shown}{others}"), "{text}");
    }
}

#[test]
fn a_fill_group_is_sent_to_the_new_row_field_only_from_a_rows_block_of_several_lines() {
    let lane = |text: &str| {
        MessageLane::parse(MessageKey("m1".into()), text)
            .unwrap_err()
            .0
    };
    let row = |text: &str| {
        TriggerRow::parse(EntryKey("t1".into()), "", text)
            .unwrap_err()
            .0
    };
    // A clip has no new-row field: its lane's block gets the hint one line gets.
    let hint = lane("/b {1..3}");
    assert!(hint.contains("pick(1..3)"), "{hint}");
    assert_eq!(lane("/a\n/b {1..3}"), format!("Line 2: {hint}"));
    assert_eq!(
        row("/a\n/b {1..3}"),
        "Line 2: a fill makes rows; type it in the new-row field"
    );
    // Blank lines round one message don't make a block of it.
    assert_eq!(row("/b {1..3}\n\n"), format!("Line 1: {hint}"));
}

#[test]
fn a_comment_past_its_length_is_refused_typed_and_stored() {
    let comment = |length: usize| format!("-- {}", "é".repeat(length - 3));
    let parse = |text: &str| MessageLane::parse(MessageKey("m1".into()), text);
    let longest = parse(&format!("/a\n{}", comment(MAX_COMMENT))).unwrap();
    longest.validate().unwrap();
    let refused = "Line 2: a comment takes at most 1024 characters";
    let long = comment(MAX_COMMENT + 1);
    assert_eq!(parse(&format!("/a\n{long}")).unwrap_err().0, refused);
    let mut stored = longest;
    stored.block.lines[1] = MessageLine::Comment(long);
    assert_eq!(stored.validate().unwrap_err().0, refused);
}

#[test]
fn a_line_typed_with_its_quote_left_open_is_refused_by_number_and_a_stored_newline_is_one_line() {
    let typed = |lines: &[&str]| MessageBlock::typed_text(lines).map_err(|e| e.0);
    assert_eq!(
        typed(&["/say \"hello", "world\" 3"]),
        Err("Line 1: the quote before hello is never closed".into())
    );
    assert_eq!(
        typed(&["/say \"hello"]),
        Err("the quote before hello is never closed".into())
    );
    // An escaped quote doesn't close, and a comment's quote opens nothing.
    assert_eq!(
        typed(&["-- it's 5\" wide", "/say \"a\\\"", "/b"]),
        Err("Line 2: the quote before a\" is never closed".into())
    );
    let lines = ["-- 5\" wide", "/say \"one\ntwo\"", "", "/b"];
    let text = typed(&lines).unwrap();
    let block = MessageBlock::parse(&text).unwrap();
    assert_eq!(block.lines.len(), 3);
    assert_eq!(
        block.arguments(),
        [MessageArgument::String("one\ntwo".into())]
    );
    // The String's newline starts no line, so the third line typed is line 3.
    let error = MessageBlock::parse("/a\n/say \"one\ntwo\"\nbad").unwrap_err();
    assert!(error.0.starts_with("Line 3:"), "{error}");
}

#[test]
fn block_storage_is_a_typed_list_and_single_messages_keep_their_bytes() {
    let key = MessageKey("m1".into());
    let one = MessageLane::parse(key.clone(), "/a 1.0").unwrap();
    assert_eq!(
        ron::to_string(&one).unwrap(),
        "(key:(\"m1\"),path:Relative(\"/a\"),arguments:[Float(1.0)])"
    );
    let block = MessageLane::parse(key, "/a 1.0\n/b 2\n-- keep this").unwrap();
    let saved = ron::to_string(&block).unwrap();
    assert!(saved.contains("lines:[Message("), "{saved}");
    let loaded: MessageLane = ron::from_str(&saved).unwrap();
    assert_eq!(loaded, block);
}

#[test]
fn lane_and_row_blocks_send_three_messages_in_order_on_two_outputs() {
    for row in [false, true] {
        let first = TestReceiver::bind().unwrap();
        let second = TestReceiver::bind().unwrap();
        let p = project(
            "/a 1\n/b 2.0\nabs /c true",
            row,
            [first.addr().port(), second.addr().port()],
        );
        let mut engine = Engine::new(p).unwrap();
        engine
            .execute(Command::LaunchClip {
                track: TrackId(1),
                slot: 0,
            })
            .unwrap();
        for receiver in [&first, &second] {
            let received = receiver
                .wait_for_messages(3, Duration::from_secs(3))
                .unwrap();
            let prefix = if row {
                "/out/track/device"
            } else {
                "/out/track"
            };
            assert_eq!(
                received
                    .iter()
                    .map(|(_, m)| m.addr.clone())
                    .collect::<Vec<_>>(),
                [format!("{prefix}/a"), format!("{prefix}/b"), "/c".into()]
            );
            assert_eq!(received[0].1.args, [rosc::OscType::Int(1)]);
            assert_eq!(received[1].1.args, [rosc::OscType::Float(2.0)]);
            assert_eq!(received[2].1.args, [rosc::OscType::Bool(true)]);
        }
        engine.execute(Command::Stop).unwrap();
    }
}

#[test]
fn a_block_uses_one_bundle_when_enabled_and_separate_datagrams_otherwise() {
    use rosc::OscPacket;
    use std::net::UdpSocket;
    for row in [false, true] {
        for bundle in [false, true] {
            let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut p = project(
                "/a 1\n/b 2\n/c 3",
                row,
                [socket.local_addr().unwrap().port(); 2],
            );
            p[TrackId(1)].route = Route::single(TrackId(201));
            p.outputs[0].output.as_mut().unwrap().stage.bundle = bundle;
            let mut engine = Engine::new(p).unwrap();
            engine
                .execute(Command::LaunchClip {
                    track: TrackId(1),
                    slot: 0,
                })
                .unwrap();
            let mut buffer = [0u8; 4096];
            let mut addresses = Vec::new();
            let mut datagrams = 0;
            while addresses.len() < 3 {
                let len = socket.recv(&mut buffer).unwrap();
                let (_, packet) = rosc::decoder::decode_udp(&buffer[..len]).unwrap();
                datagrams += 1;
                match packet {
                    OscPacket::Message(m) => {
                        assert!(!bundle);
                        addresses.push(m.addr);
                    }
                    OscPacket::Bundle(b) => {
                        assert!(bundle);
                        addresses.extend(b.content.into_iter().map(|p| match p {
                            OscPacket::Message(m) => m.addr,
                            _ => panic!("nested bundle"),
                        }));
                    }
                }
            }
            let prefix = if row {
                "/out/track/device"
            } else {
                "/out/track"
            };
            assert_eq!(
                addresses,
                [
                    format!("{prefix}/a"),
                    format!("{prefix}/b"),
                    format!("{prefix}/c")
                ]
            );
            assert_eq!(datagrams, if bundle { 1 } else { 3 });
        }
    }
}

#[test]
fn manual_fires_share_one_step_count_across_lines_and_outputs() {
    let a = TestReceiver::bind().unwrap();
    let b = TestReceiver::bind().unwrap();
    let p = project(
        "/a {step(1..3)}\n/b {step(1..3)}\n/c {step(1..3)}",
        true,
        [a.addr().port(), b.addr().port()],
    );
    let mut engine = Engine::new(p).unwrap();
    for value in [1, 2, 3, 1] {
        engine
            .execute(Command::FireEvent {
                track: TrackId(1),
                event: EventRef {
                    device: DeviceId(1),
                    key: EntryKey("t1".into()),
                },
            })
            .unwrap();
        for receiver in [&a, &b] {
            let messages = receiver
                .wait_for_messages(3, Duration::from_secs(3))
                .unwrap();
            for (_, message) in messages {
                assert_eq!(message.args, [rosc::OscType::Int(value)]);
            }
        }
    }
}

#[test]
fn a_dangling_line_skips_alone_and_reports_once_per_line_per_launch() {
    use qtable_engine::scheduler::{self, SchedulerCommand, SchedulerEvent};
    use std::time::Instant;
    let a = TestReceiver::bind().unwrap();
    let b = TestReceiver::bind().unwrap();
    let mut p = project(
        "/a {pick(0..100000)}\n/b {target.gone}\n/c {pick(0..100000)}\n/d {target.other}",
        false,
        [a.addr().port(), b.addr().port()],
    );
    let clip = p[TrackId(1)].slots[0].clip.as_mut().unwrap();
    clip.looping = true;
    clip.events.push(Event {
        position: BeatTime(480),
        ..clip.events[0].clone()
    });
    let handle = scheduler::spawn(p, Duration::from_millis(5)).unwrap();
    handle
        .send(SchedulerCommand::Launch(TrackId(1), 0))
        .unwrap();
    let first = a.wait_for_messages(4, Duration::from_secs(3)).unwrap();
    let second = b.wait_for_messages(4, Duration::from_secs(3)).unwrap();
    for messages in [&first, &second] {
        assert_eq!(
            messages
                .iter()
                .map(|(_, m)| m.addr.as_str())
                .collect::<Vec<_>>(),
            [
                "/out/track/a",
                "/out/track/c",
                "/out/track/a",
                "/out/track/c"
            ]
        );
        assert_eq!(messages[0].1.args, messages[1].1.args);
        assert_eq!(messages[2].1.args, messages[3].1.args);
    }
    assert_eq!(
        first.iter().map(|(_, m)| &m.args).collect::<Vec<_>>(),
        second.iter().map(|(_, m)| &m.args).collect::<Vec<_>>()
    );
    let until = Instant::now() + Duration::from_millis(650);
    let mut reports = Vec::new();
    while Instant::now() < until {
        if let Ok(SchedulerEvent::SkippedSend(skipped)) =
            handle.events.recv_timeout(Duration::from_millis(20))
        {
            reports.push(skipped.address.clone());
        }
    }
    reports.sort();
    assert_eq!(reports, ["/b", "/d"]);
}

#[test]
fn copying_a_row_block_to_a_track_without_its_device_keeps_every_line() {
    use qtable_engine::edit::{self, Carried, ProjectEdit};
    let mut p = project("-- cue\n/a 1\nabs /b 2\n/c 3", true, [9000, 9001]);
    let clip = p[TrackId(1)].slots[0].clip.as_ref().unwrap().clone();
    let carried = Carried::from_clip(&p.definitions, &p[TrackId(1)], &clip);
    let mut other = Track::new(TrackId(2), "Other", 1);
    other.route = Route::single(TrackId(201));
    p.tracks.push(other);
    edit::apply(
        &mut p,
        ProjectEdit::PasteClip {
            track: TrackId(2),
            slot: 0,
            clip: Box::new(clip),
            carried,
        },
    )
    .unwrap();
    let lane = p[TrackId(2)].slots[0]
        .clip
        .as_ref()
        .unwrap()
        .lanes
        .iter()
        .find_map(Lane::message)
        .unwrap();
    assert_eq!(lane.text(), "-- cue\n/device/a 1\nabs /b 2\n/device/c 3");
}

#[test]
fn a_reference_refusal_names_its_source_line_and_changes_nothing() {
    use qtable_engine::edit::{self, LaneEdit, ProjectEdit};
    let mut p = project("/a", false, [9000, 9001]);
    let before = p.clone();
    let error = edit::apply(
        &mut p,
        ProjectEdit::EditLane {
            track: TrackId(1),
            slot: 0,
            edit: LaneEdit::SetMessage {
                lane: MessageKey("m1".into()),
                text: "/a\n\n/b {target.gone}".into(),
            },
        },
    )
    .unwrap_err();
    assert!(error.0.starts_with("Line 3:"), "{error}");
    assert_eq!(p, before);
}

#[test]
fn current_blocks_load_and_older_formats_refuse_the_new_line_shape() {
    use qtable_engine::file;
    use std::{fs, path::PathBuf};
    let scratch = std::env::temp_dir().join(format!("qtable-line-storage-{}", std::process::id()));
    fs::create_dir(&scratch).unwrap();
    let path = scratch.join("set.ron");
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v29-message-blocks.ron");
    let text = fs::read_to_string(fixture).unwrap();
    let loaded = file::load(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v29-message-blocks.ron"),
    )
    .unwrap();
    assert!(
        loaded
            .tracks
            .iter()
            .flat_map(|t| &t.devices)
            .filter_map(Device::triggers)
            .flat_map(|t| &t.entries)
            .any(|r| r.text() == "-- cue\nsurface.cue += 1\n/id 0\nabs /flash 1.0")
    );
    fs::write(&path, text.replace("version: 30,", "version: 28,")).unwrap();
    let error = file::load(&path).unwrap_err().to_string();
    assert!(
        error.contains("`lines`") && error.contains("field"),
        "{error}"
    );
    // Isolate a clip-owned block, so an older reader must refuse its shape, not its device kind.
    let mut p = project("/a\n/b", false, [9000, 9001]);
    p.outputs.truncate(1);
    p[TrackId(1)].route = Route::single(TrackId(201));
    file::save(&path, &p).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    for version in 25..=28 {
        fs::write(
            &path,
            saved.replace("version: 30,", &format!("version: {version},")),
        )
        .unwrap();
        let error = file::load(&path).unwrap_err().to_string();
        assert!(
            error.contains("`lines`") && error.contains("field"),
            "format {version}: {error}"
        );
    }
    fs::remove_dir_all(scratch).unwrap();
}

/// Paired measurement: identical UDP traffic from sixteen lanes, or one sixteen-line lane.
/// Run explicitly with --ignored --nocapture. Endpoints are the send call and loopback recv_from.
#[test]
#[ignore = "paired loopback delivery measurement"]
fn measure_sixteenth_block_delivery() {
    use qtable_engine::scheduler::{self, SchedulerCommand, SchedulerEvent};
    const HITS: usize = 48;
    for (run, block) in [false, true, true, false].into_iter().enumerate() {
        let a = TestReceiver::bind().unwrap();
        let b = TestReceiver::bind().unwrap();
        let lines: Vec<_> = (0..16)
            .map(|i| format!("/line/{i} {{step(0..47)}}"))
            .collect();
        let mut p = project(&lines[0], false, [a.addr().port(), b.addr().port()]);
        let clip = p[TrackId(1)].slots[0].clip.as_mut().unwrap();
        clip.end = BeatTime((HITS as u64 + 1) * 240);
        clip.loop_end = clip.end;
        clip.lanes.clear();
        clip.events.clear();
        let messages = if block { vec![lines.join("\n")] } else { lines };
        for (index, text) in messages.into_iter().enumerate() {
            let key = MessageKey(format!("m{index}"));
            clip.lanes.push(Lane::Message(
                MessageLane::parse(key.clone(), &text).unwrap(),
            ));
            clip.events.extend((0..HITS).map(|i| Event {
                position: BeatTime((i as u64 + 1) * 240),
                definition: HitRef::Message(key.clone()),
                arguments: vec![],
                variables: Default::default(),
                chance: Default::default(),
            }));
        }
        let handle = scheduler::spawn_with_diagnostics(p, Duration::from_millis(5), true).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        handle
            .send(SchedulerCommand::Launch(TrackId(1), 0))
            .unwrap();
        let mut send_us = Vec::new();
        let mut burst_us = Vec::new();
        let mut phase_us = Vec::new();
        let mut anchors = [None, None];
        for hit in 0..HITS {
            for (output, receiver) in [&a, &b].into_iter().enumerate() {
                let messages = receiver
                    .wait_for_messages(16, Duration::from_secs(3))
                    .unwrap();
                for (line, (_, message)) in messages.iter().enumerate() {
                    assert_eq!(message.addr, format!("/out/track/line/{line}"));
                    assert_eq!(message.args, [rosc::OscType::Int(hit as i32)]);
                }
                let first = messages[0].0;
                let anchor = *anchors[output].get_or_insert(first);
                phase_us
                    .push((first.duration_since(anchor).as_secs_f64() - hit as f64 * 0.125) * 1e6);
                burst_us.push(messages[15].0.duration_since(first).as_secs_f64() * 1e6);
            }
            for event in handle.events.try_iter() {
                match event {
                    SchedulerEvent::Sent { lateness, .. } => {
                        send_us.push(lateness.as_secs_f64() * 1e6)
                    }
                    SchedulerEvent::DroppedLateSends { count } => panic!("{count} late messages"),
                    SchedulerEvent::EventsDropped { count } => panic!("{count} lost diagnostics"),
                    _ => {}
                }
            }
        }
        while send_us.len() < HITS * 16 * 2 {
            match handle.events.recv_timeout(Duration::from_secs(1)).unwrap() {
                SchedulerEvent::Sent { lateness, .. } => send_us.push(lateness.as_secs_f64() * 1e6),
                SchedulerEvent::EventsDropped { count } => panic!("{count} lost diagnostics"),
                _ => {}
            }
        }
        let stats = |mut values: Vec<f64>| {
            values.sort_by(f64::total_cmp);
            [50, 95, 99, 100].map(|p| values[(values.len() * p / 100).min(values.len() - 1)])
        };
        println!(
            "run={} arm={} messages={} send_lateness_us_p50_p95_p99_max={:?} receiver_burst_us_p50_p95_p99_max={:?} receiver_phase_us_p50_p95_p99_max={:?}",
            run + 1,
            if block { "block" } else { "lanes" },
            send_us.len(),
            stats(send_us),
            stats(burst_us),
            stats(phase_us)
        );
    }
}
