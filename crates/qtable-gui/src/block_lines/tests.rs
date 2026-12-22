use super::*;

fn block(text: &str) -> MessageBlock {
    MessageBlock::parse(text).expect("a valid block")
}

#[test]
fn a_stack_shows_each_line_of_its_block_and_keeps_a_quoted_newline_on_its_line() {
    let typed = block("-- cue\n/a 0.5\nabs /b {step(1..3)}");
    assert_eq!(text(&typed), "-- cue\n/a 0.5\nabs /b {step(1..3)}");
    // A String may hold a literal newline (a hand-edited set): it stays on its line, as `␊`.
    let quoted = block("/say \"one\ntwo\"\n/b 1");
    assert_eq!(lines(&text(&quoted)), ["/say \"one␊two\"", "/b 1"]);
}

#[test]
fn shift_return_adds_an_empty_line_below_and_backspace_removes_one() {
    assert_eq!(added("/a\n/b", 0), Some(("/a\n\n/b".into(), 1)));
    assert_eq!(added("/a", 0), Some(("/a\n".into(), 1)));
    assert_eq!(removed("/a\n\n/b", 1), Some(("/a\n/b".into(), 0)));
    assert_eq!(
        removed("/a\n", 0),
        Some(("".into(), 0)),
        "the first line, empty, goes too"
    );
    assert_eq!(removed("", 0), None, "the only line stays");
    let full = vec!["/a"; MAX_MESSAGE_LINES].join("\n");
    assert_eq!(added(&full, 3), None, "a block takes at most 16 lines");
    assert_eq!(replaced("/a\n/b", 1, "/c 1"), "/a\n/c 1");
}

/// A paste of several lines goes in at the caret as lines, its first joined to what stands before
/// the caret and its last to what stands after; blank lines and the spaces round a line go.
#[test]
fn a_paste_of_several_lines_goes_in_as_lines_at_the_caret() {
    for (text, at, before, clip, after, made) in [
        ("", 0, "", "/a 1\n/b 2", "", ("/a 1\n/b 2", 1)),
        (
            "",
            0,
            "",
            "  /a 1  \r\n\r\n\t-- b\r\n",
            "",
            ("/a 1\n-- b", 1),
        ),
        ("/x\n/y\n/z", 1, "", "/a\n/b", "", ("/x\n/a\n/b\n/z", 2)),
        // At the end of a line, in the middle of one, and whole lines before one.
        ("/x", 0, "/x", " 1\n/b", "", ("/x 1\n/b", 1)),
        ("/x 1 2", 0, "/x 1", " 5\n/b", " 2", ("/x 1 5\n/b 2", 1)),
        ("/x", 0, "", "/a\n/b\n", "/x", ("/a\n/b\n/x", 1)),
        ("/x", 0, "/x", "\n/a\n/b", "", ("/x\n/a\n/b", 2)),
    ] {
        assert_eq!(
            pasted(text, at, (before, clip, after)),
            Some((made.0.to_owned(), made.1)),
            "{clip:?} between {before:?} and {after:?}"
        );
    }
    // One line is the field's own paste, a line break after it or not.
    for clip in ["/a 1", "/a 1\n", "\n\n/a 1\r\n", ""] {
        assert_eq!(pasted("", 0, ("", clip, "")), None, "{clip:?}");
    }
}

#[test]
fn a_line_key_moves_only_where_there_is_a_line() {
    let lines = |text: String, at: usize| (text, at);
    let first = keys("/a\n/b", 0, lines);
    assert_eq!(first.up, None);
    assert_eq!(first.down, Some(("/a\n/b".into(), 1)));
    assert_eq!(first.add, Some(("/a\n\n/b".into(), 1)));
    let last = keys("/a\n/b", 1, lines);
    assert_eq!(last.up, Some(("/a\n/b".into(), 0)));
    assert_eq!(last.down, None);
    assert_eq!(keys("/a", 0, lines).remove, None);
}

#[test]
fn a_refusal_marks_the_line_it_names_or_every_line() {
    let error = "Message: Line 2: a message starts with its address: /path";
    assert_eq!(refused_line(error), Some(1));
    assert!(refuses(Some(error), 1));
    assert!(!refuses(Some(error), 0));
    assert!(refuses(Some("Message: a block takes at most 16 lines"), 0));
    assert!(!refuses(None, 0));
    // Only the refusal's own opening names a line, not text it quotes.
    let quoting = "Message: Line 1: put a space after \"Line 3: go\"";
    assert_eq!(refused_line(quoting), Some(0));
    assert_eq!(refused_line("Message: \"Line 3: go\" is not a value"), None);
}

#[test]
fn an_untouched_line_commits_as_stored_and_a_line_with_an_open_quote_is_refused() {
    let stored = block("/say \"one\ntwo\"\n/b 1");
    let draft = text(&stored);
    let typed = |draft: &str| typed(draft, Some(&stored)).map_err(|e| e.0);
    // Another line edited, and a line put above: the newline stays a newline.
    assert_eq!(
        typed(&replaced(&draft, 1, "/b 2")).unwrap(),
        "/say \"one\ntwo\"\n/b 2"
    );
    assert_eq!(
        typed(&format!("/a\n{draft}")).unwrap(),
        "/a\n/say \"one\ntwo\"\n/b 1"
    );
    // Retyped, the line is what the field shows.
    assert_eq!(
        typed(&replaced(&draft, 0, "/say \"one␊three\"")).unwrap(),
        "/say \"one␊three\"\n/b 1"
    );
    assert_eq!(
        typed("/say \"hello\nworld\" 3"),
        Err("Line 1: the quote before hello is never closed".into())
    );
}

/// A setter shows the quotes its text needs, so a line added below leaves it as it was.
#[test]
fn an_untouched_setter_keeps_its_quotes() {
    for quoted in ["1/4", "a=b", "hit.n", "a(b"] {
        let stored = block(&format!("surface.blend = \"{quoted}\""));
        let draft = text(&stored);
        assert_eq!(draft, format!("surface.blend = \"{quoted}\""));
        let typed = typed(&format!("{draft}\n/a 1"), Some(&stored)).unwrap();
        let block = MessageBlock::parse(&typed).unwrap();
        assert_eq!(block.lines[..1], stored.lines[..], "{quoted}");
        assert_eq!(block.lines.len(), 2, "{quoted}");
    }
}

#[test]
fn a_compact_view_reads_the_first_line_and_a_count() {
    let three = block("/cue/go {step(1..3)}\n/log cue\n-- done");
    assert_eq!(compact_text(&three), "/cue/go {step(1..3)}  +2");
    assert_eq!(compact_text(&block("/a 1")), "/a 1");
    assert_eq!(more(0), "");
}

#[test]
fn the_info_view_counts_a_blocks_lines_by_kind() {
    let three = block("-- cue\n/a 0.5\n/b 1");
    assert_eq!(
        summary(&three).as_deref(),
        Some("3 lines: 2 messages, 1 comment. Each hit runs them top to bottom.")
    );
    assert_eq!(summary(&block("/a 1")), None);
    assert_eq!(line_info(&three, 1).as_deref(), Some("Line 2 of 3: /a 0.5"));
    assert_eq!(line_info(&block("/a 1"), 0).as_deref(), Some("/a 1"));
}

#[test]
fn every_line_of_a_block_field_counts_as_the_field() {
    let key = DraftKey::Triggers(qtable_engine::model::DeviceId(1), TriggersField::Message);
    let ids = input_ids(key);
    assert_eq!(ids.len(), MAX_MESSAGE_LINES);
    assert_eq!(ids[0], key.input_id());
    assert_ne!(ids[1], key.input_id());
    let name = DraftKey::Triggers(qtable_engine::model::DeviceId(1), TriggersField::Name);
    assert_eq!(input_ids(name), [name.input_id()]);
}

/// The set the engine keeps for blocks: a lane `m1` of a comment and two messages, and a
/// Triggers row `t1` of a comment and two messages.
fn blocks() -> qtable_engine::model::Project {
    qtable_engine::file::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../qtable-engine/tests/fixtures/v29-message-blocks.ron"),
    )
    .unwrap()
}

#[test]
fn a_blocks_header_reads_its_first_line_and_the_count_in_the_arguments_ink() {
    use crate::inspector::lane_model::block_parts;
    assert_eq!(
        block_parts(&block("/cue/go 1\n/log 1\n/b 2")),
        ("/cue/go".to_owned(), "1  +2".to_owned())
    );
    assert_eq!(
        block_parts(&block("-- cue\n/a 1")),
        ("/a".to_owned(), "1  +1".to_owned())
    );
    assert_eq!(
        block_parts(&block("abs /bang")),
        ("abs /bang".to_owned(), String::new())
    );
}

#[test]
fn the_message_line_reads_a_blocks_first_message_or_the_line_asked_for() {
    use crate::inspector::event_editor::lanes::Identity;
    use crate::inspector::message_line::{Source, block_of, of_source, of_source_line};
    let project = blocks();
    let track = qtable_engine::model::TrackId(1);
    let lane = Source {
        track,
        slot: 0,
        lane: Identity::Message(qtable_engine::model::MessageKey("m1".into())),
        items: Vec::new(),
    };
    let piece = |line: Option<crate::inspector::message_line::Line>| {
        line.map(|l| {
            (
                l.piece.as_ref().map(|p| p.path.clone()),
                l.arguments_text(),
                l.more_lines,
            )
        })
    };
    assert_eq!(block_of(&project, &lane).map(|b| b.lines.len()), Some(3));
    assert_eq!(
        piece(of_source(&project, &lane)),
        Some((Some("/a".into()), "0.5".into(), 2)),
        "the first message, and two lines after the first"
    );
    assert_eq!(
        piece(of_source_line(&project, &lane, Some(0))),
        None,
        "a comment sends nothing"
    );
    assert_eq!(
        piece(of_source_line(&project, &lane, Some(2))),
        Some((Some("/b".into()), "{step(1..3)}".into(), 2))
    );
    // A Triggers row's block reads the same way where its lane reads it out.
    let row = Source {
        track,
        slot: 0,
        lane: Identity::Event(qtable_engine::model::EventRef {
            device: qtable_engine::model::DeviceId(7),
            key: qtable_engine::model::EntryKey("t1".into()),
        }),
        items: Vec::new(),
    };
    assert_eq!(
        piece(of_source(&project, &row)),
        Some((Some("/id".into()), "0".into(), 3))
    );
    assert_eq!(
        piece(of_source_line(&project, &row, Some(3))).map(|(p, _, _)| p),
        Some(Some("/flash".into()))
    );
}

/// Every one-line view shows the same line of a block (decided 2026-12-22): the first that isn't a
/// comment, a setter's as well as a message's, and the count of the others. A block of comments
/// alone shows its first.
#[test]
fn a_block_shows_by_its_first_line_that_isnt_a_comment_everywhere() {
    use crate::inspector::event_editor::{ClipKey, State, lanes};
    use crate::inspector::lane_model::block_parts;
    use qtable_engine::model::{EntryKey, EventRef, HitRef, Lane, TrackId};
    let mut project = blocks();
    let track = TrackId(1);
    let row = EventRef {
        device: qtable_engine::model::DeviceId(7),
        key: EntryKey("t1".into()),
    };
    let message = project.clip(track, 0).unwrap().lanes.iter();
    let message = message.filter_map(Lane::message).next().unwrap();
    let headers = [
        lanes::Identity::Message(message.key.clone()),
        lanes::Identity::of_hit(&HitRef::Event(row.clone())),
    ];
    for (text, compact, header, line) in [
        (
            "-- first\n-- second\n/go 1\n/b 2",
            "/go 1  +3",
            ("/go", "1  +3"),
            (Some("/go"), "1"),
        ),
        // The setter stands for the block, though a message follows it.
        (
            "-- count up\nsurface.cue += 1\n/go 1",
            "surface.cue += 1  +2",
            ("surface.cue", "+= 1  +2"),
            (None, "surface.cue += 1"),
        ),
        (
            "-- one\n-- two",
            "-- one  +1",
            ("-- one", "+1"),
            (None, "-- one"),
        ),
    ] {
        let block = block(text);
        assert_eq!(compact_text(&block), compact);
        let (address, arguments) = block_parts(&block);
        assert_eq!((address.as_str(), arguments.as_str()), header);
        let slot = &mut project.tracks[0];
        for lane in &mut slot.slots[0].clip.as_mut().unwrap().lanes {
            if let Lane::Message(message) = lane {
                message.block = block.clone();
            }
        }
        slot.devices
            .iter_mut()
            .find_map(|device| device.triggers_mut())
            .unwrap()
            .entries[0]
            .block = block.clone();
        let clip = project.clip(track, 0).unwrap();
        let key = ClipKey {
            track,
            slot: 0,
            id: clip.id,
            epoch: 0,
        };
        for header in &headers {
            let mut state = State::default();
            state.lanes = Some(lanes::Selection {
                key,
                anchor: header.clone(),
                items: vec![header.clone()],
                headers: true,
            });
            let shown = crate::inspector::message_line::of_selection(&project, &state, key, clip)
                .expect("a selected lane has a line");
            assert_eq!(
                (
                    shown.piece.as_ref().map(|piece| piece.path.as_str()),
                    shown.arguments_text().as_str()
                ),
                line,
                "{header:?}: {text}"
            );
            assert_eq!(shown.more_lines, block.lines.len() - 1);
        }
    }
}

#[test]
fn only_a_message_or_an_empty_line_stands_after_the_paths() {
    for line in ["", "  ", "/a 1", "abs /a", "abs"] {
        assert!(takes_paths(line), "{line:?}");
    }
    for line in ["-- cue", "surface.gain += 0.1", "surface", "path.box = 2"] {
        assert!(!takes_paths(line), "{line:?}");
    }
}

/// A block of setters has no message, and no view of it may go blank for that: its header, its
/// compact text and the message line read its first setter.
#[test]
fn a_block_of_setters_alone_reads_its_first_line_everywhere() {
    use crate::inspector::event_editor::lanes::Identity;
    use crate::inspector::lane_model::{HeaderInk, block_parts, header_runs};
    use crate::inspector::message_line::{Source, of_source, of_source_line};
    use qtable_engine::model::{EntryKey, EventRef, HitRef, Lane, MessageKey, TrackId};
    let two = block("surface.gain += 0.1\npath.box = 2");
    assert_eq!(
        block_parts(&two),
        ("surface.gain".to_owned(), "+= 0.1  +1".to_owned())
    );
    assert_eq!(compact_text(&two), "surface.gain += 0.1  +1");
    // A brace in the quoted name opens no expression.
    let (target, rest) = block_parts(&block(r#"surface("a{b} = c").gain = surface.pan * 2"#));
    assert_eq!(
        header_runs(&target, &rest),
        [
            (r#"surface("a{b} = c").gain"#.to_owned(), HeaderInk::Text),
            (" = surface.pan * 2".to_owned(), HeaderInk::Parent),
        ]
    );
    assert_eq!(
        header_runs(r#"/{surface("a}b").box}/on"#, ""),
        [
            ("/".to_owned(), HeaderInk::Text),
            (r#"{surface("a}b").box}"#.to_owned(), HeaderInk::Parent),
            ("/on".to_owned(), HeaderInk::Text),
        ]
    );

    let mut project = blocks();
    let track = TrackId(1);
    let row = EventRef {
        device: qtable_engine::model::DeviceId(7),
        key: EntryKey("t1".into()),
    };
    let slot = &mut project.tracks[0];
    slot.devices[0].kind = match slot.devices[0].kind.clone() {
        qtable_engine::model::DeviceKind::Triggers(mut list) => {
            list.entries[0].block = two.clone();
            qtable_engine::model::DeviceKind::Triggers(list)
        }
        other => panic!("{other:?}"),
    };
    let clip = slot.slots[0].clip.as_mut().unwrap();
    for lane in &mut clip.lanes {
        if let Lane::Message(message) = lane {
            message.block = two.clone();
        }
    }
    for (lane, editable) in [
        (Identity::Message(MessageKey("m1".into())), true),
        (Identity::Event(row.clone()), false),
    ] {
        let source = Source {
            track,
            slot: 0,
            lane,
            items: Vec::new(),
        };
        let line = of_source(&project, &source).expect("a lane with no message still has a line");
        assert_eq!(line.arguments_text(), "surface.gain += 0.1");
        assert_eq!((line.more_lines, line.editable), (1, editable));
        assert!(line.segments().is_empty() && line.addresses().is_empty());
        assert_eq!(of_source_line(&project, &source, Some(1)), None);
    }
    let model = crate::inspector::lane_model::LaneModel::build(
        &project,
        track,
        project.clip(track, 0).unwrap(),
    );
    let lane = model
        .rows
        .iter()
        .find(|lane| {
            matches!(&lane.kind, crate::inspector::lane_model::RowKind::Event {
                reference: HitRef::Message(key),
                ..
            } if key.0 == "m1")
        })
        .expect("the message lane");
    assert_eq!(
        (lane.name.as_str(), lane.device.as_str()),
        ("surface.gain", "+= 0.1  +1")
    );
}
