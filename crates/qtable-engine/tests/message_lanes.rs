//! Clip-owned messages: syntax, typed round trips, strict storage and validation.
use qtable_engine::{file, model::*};
use std::{fs, path::PathBuf};

fn lane(text: &str) -> MessageLane {
    MessageLane::parse(MessageKey("m1".into()), text).unwrap()
}
fn example() -> Project {
    file::load(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/messages.qtable"))
        .unwrap()
}

#[test]
fn message_syntax_infers_values_and_preserves_forced_strings() {
    use OscArgument::*;
    for (text, expected) in [
        ("/trig/gain 0.5", vec![Float(0.5)]),
        ("/trig/gain 0 1 2000", vec![Int(0), Int(1), Int(2000)]),
        (
            "/trig/gain lfo sine 0 1 4s",
            vec![
                String("lfo".into()),
                String("sine".into()),
                Int(0),
                Int(1),
                String("4s".into()),
            ],
        ),
        ("/strobe true false", vec![Bool(true), Bool(false)]),
        (
            r#"/say "two words" "10" "true" "" "a\"b\\c""#,
            vec![
                String("two words".into()),
                String("10".into()),
                String("true".into()),
                String("".into()),
                String("a\"b\\c".into()),
            ],
        ),
        ("abs /bop/master 0.8", vec![Float(0.8)]),
        (
            "/float 1. .5 2e3 -2E-3 +1.0",
            vec![
                Float(1.0),
                Float(0.5),
                Float(2000.0),
                Float(-0.002),
                Float(1.0),
            ],
        ),
        (
            "/words 250ms c:2 f NaN inf 1e + - .",
            vec![
                String("250ms".into()),
                String("c:2".into()),
                String("f".into()),
                String("NaN".into()),
                String("inf".into()),
                String("1e".into()),
                String("+".into()),
                String("-".into()),
                String(".".into()),
            ],
        ),
    ] {
        let message = lane(text);
        assert_eq!(message.block.arguments(), expected, "{text}");
        assert_eq!(
            matches!(message.block.address(), OscAddress::Absolute(_)),
            text.starts_with("abs ")
        );
        assert_eq!(lane(&message.text()), message);
    }
    assert_eq!(lane("/gain 2e3").text(), "/gain 2000.0");
}

#[test]
fn message_syntax_reports_errors_and_limits() {
    for (text, expected) in [
        ("", "A message starts with its address: /path"),
        ("gain 1", "A message starts with its address: /path"),
        ("abs gain", "A message starts with its address: /path"),
        (
            "/gain 3000000000",
            "3000000000 is too large for an Int; write 3000000000.0",
        ),
        (
            "/gain -2147483649",
            "-2147483649 is too small for an Int; write -2147483649.0",
        ),
        ("/gain 1e99", "too large for a Float"),
        ("/say \"lfo", "the quote before lfo is never closed"),
        (
            "/trig/gain \"lfo sine 0 1",
            "the quote before lfo is never closed",
        ),
        ("/say \"", "the quote at the end is never closed"),
        ("/say \"  ", "the quote at the end is never closed"),
        ("/say\"hi\"", "put a space before a quoted argument"),
        ("abs /say\"hi\"", "put a space before a quoted argument"),
        (r#"/say "a\n""#, "escape only a quote or a backslash"),
        (r#"/say "a"b"#, "put a space after a quoted argument"),
        ("/say a\"b", "a quoted argument starts with its quote"),
        // From format 25 braces in a message hold an expression, and a bare name is refused.
        ("/{n}/cue", "a plain value needs no braces: n"),
        ("/bad*", "path part cannot contain"),
        ("/say \0", "OSC string must not contain NUL"),
    ] {
        let error = parse_message(text).unwrap_err().to_string();
        assert!(error.contains(expected), "{text:?}: {error}");
    }
    assert!(parse_message(&format!("/cue{}", " 1".repeat(16))).is_ok());
    assert!(parse_message(&format!("/cue{}", " 1".repeat(17))).is_err());
    assert_eq!(
        lane("/cue -2147483648 2147483647").block.arguments(),
        vec![OscArgument::Int(i32::MIN), OscArgument::Int(i32::MAX)]
    );
}

#[test]
fn canonical_messages_round_trip_generated_floats_and_strings() {
    let strings = [
        "",
        "true",
        "false",
        "1",
        "3000000000",
        "1.0",
        "1e99",
        "1e-7",
        "two words",
        "a\"b",
        "a\\b",
        "é雪",
        "\t\n",
        "lfo",
        ",fff",
    ];
    let mut bits = 0u32;
    for i in 0..20000 {
        bits = bits.wrapping_mul(1664525).wrapping_add(1013904223);
        let float = f32::from_bits(bits);
        if !float.is_finite() {
            continue;
        }
        let message = MessageLane {
            key: MessageKey("m1".into()),
            block: MessageBlock::single(
                MessagePath::literal(if i % 2 == 0 {
                    OscAddress::Relative("/cue".into())
                } else {
                    OscAddress::Absolute("/cue".into())
                }),
                vec![
                    MessageArgument::Float(float),
                    MessageArgument::Int(bits as i32),
                    MessageArgument::Bool(i % 2 == 0),
                    MessageArgument::String(strings[i % strings.len()].into()),
                ],
            ),
        };
        message.validate().unwrap();
        let reparsed = lane(&message.text());
        assert_eq!(reparsed, message, "{}", message.text());
        let MessageArgument::Float(value) = reparsed.block.arguments()[0] else {
            panic!()
        };
        assert_eq!(value.to_bits(), bits);
    }
    for float in [
        0.0,
        -0.0,
        f32::MIN,
        f32::MAX,
        f32::MIN_POSITIVE,
        f32::from_bits(1),
    ] {
        let mut message = lane("/cue");
        message.block.first_message_mut().unwrap().arguments = vec![MessageArgument::Float(float)];
        let MessageArgument::Float(value) = lane(&message.text()).block.arguments()[0] else {
            panic!()
        };
        assert_eq!(value.to_bits(), float.to_bits());
    }
}

#[test]
fn message_validation_checks_local_identity_bangs_and_message_uniqueness() {
    let project = example();
    project.validate().unwrap();
    assert!(project.tracks[0].devices.is_empty());
    let original = project.clip(TrackId(1), 0).unwrap();
    assert!(original.lane_refs().is_empty());
    let mutate = |change: &dyn Fn(&mut Clip), expected: &str| {
        let mut p = project.clone();
        change(p.clip_mut(TrackId(1), 0).unwrap());
        let error = p.validate().unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    };
    mutate(
        &|c| c.events[0].definition = HitRef::Message(MessageKey("gone".into())),
        "missing message lane",
    );
    mutate(
        &|c| c.events[0].arguments.push(OscArgument::Int(1)),
        "no arguments",
    );
    mutate(
        &|c| {
            c.events[0]
                .variables
                .insert(VariableKey("n".into()), PathValue::Int(1));
        },
        "no variable pins",
    );
    mutate(
        &|c| c.lanes.push(c.lanes[0].clone()),
        "duplicate message lane key",
    );
    mutate(
        &|c| {
            let mut m = c.lanes[0].message().unwrap().clone();
            m.key.0 = "m2".into();
            c.lanes.push(Lane::Message(m));
        },
        "already holds that message",
    );
    mutate(
        &|c| {
            c.lanes = vec![Lane::Message(MessageLane {
                key: MessageKey("".into()),
                ..lane("/cue")
            })]
        },
        "key must not be empty",
    );
    mutate(
        &|c| {
            let mut m = lane("/cue");
            m.block.first_message_mut().unwrap().path =
                MessagePath::literal(OscAddress::Relative("/tab\tpath".into()));
            c.lanes = vec![Lane::Message(m)];
        },
        "must not contain whitespace",
    );
    mutate(
        &|c| {
            let mut m = lane("/cue");
            m.block.first_message_mut().unwrap().path =
                MessagePath::literal(OscAddress::Relative("/say\"hi\"".into()));
            c.lanes = vec![Lane::Message(m)];
        },
        "must not contain a quote",
    );
    for argument in [
        OscArgument::Float(f32::NAN),
        OscArgument::Float(f32::INFINITY),
        OscArgument::String("\0".into()),
    ] {
        mutate(
            &|c| {
                let mut m = lane("/cue");
                m.block.first_message_mut().unwrap().arguments = vec![argument.clone().into()];
                c.lanes = vec![Lane::Message(m)];
            },
            if matches!(argument, OscArgument::String(_)) {
                "NUL"
            } else {
                "finite"
            },
        );
    }
    mutate(
        &|c| {
            c.lanes = vec![Lane::Message(lane("/cue"))];
            if let Lane::Message(m) = &mut c.lanes[0] {
                m.block.first_message_mut().unwrap().arguments = vec![MessageArgument::Int(1); 17];
            }
        },
        "at most 16",
    );
    mutate(
        &|c| {
            c.lanes = vec![Lane::Message(lane("/cue"))];
            if let Lane::Message(m) = &mut c.lanes[0] {
                m.block.first_message_mut().unwrap().path =
                    MessagePath::literal(OscAddress::Relative("/{n}".into()));
            }
        },
        "path part cannot contain '{'; braces in a message hold an expression: {pick(0..48)}",
    );
}

#[test]
fn message_storage_round_trips_and_rejects_ambiguous_or_unknown_hit_fields() {
    let project = example();
    let scratch =
        std::env::temp_dir().join(format!("qtable-message-model-{}.ron", std::process::id()));
    file::save(&scratch, &project).unwrap();
    let loaded = file::load(&scratch).unwrap();
    fs::remove_file(&scratch).unwrap();
    assert_eq!(loaded, project);
    let event = &project.clip(TrackId(1), 0).unwrap().events[0];
    let text = ron::to_string(event).unwrap();
    assert!(text.contains("message:Some((\"m1\"))"), "{text}");
    assert!(!text.contains("definition"));
    assert_eq!(ron::from_str::<Event>(&text).unwrap(), *event);
    for text in [
        r#"(position:0.0,message:Some(("m1")),definition:Some((device:(1),key:("cue"))))"#,
        r#"(position:0.0)"#,
        r#"(position:0.0,message:Some(("m1")),typo:1)"#,
    ] {
        assert!(ron::from_str::<Event>(text).is_err(), "{text}");
    }
    let target = Event {
        position: BeatTime(0),
        definition: EventRef {
            device: DeviceId(1),
            key: EntryKey("cue".into()),
        }
        .into(),
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    };
    let text = ron::to_string(&target).unwrap();
    assert!(text.contains("definition:"));
    assert!(!text.contains("message:"));
    assert_eq!(ron::from_str::<Event>(&text).unwrap(), target);
}

/// `0.0` and `-0.0` send different bytes and read differently, so two lanes may hold them.
#[test]
fn signed_zero_floats_are_two_messages() {
    let positive = lane("/gain 0.0");
    let negative = MessageLane {
        key: MessageKey("m2".into()),
        ..lane("/gain -0.0")
    };
    assert!(!positive.same_message(&negative));
    assert!(positive.same_message(&MessageLane {
        key: MessageKey("m2".into()),
        ..lane("/gain 0.0")
    }));
    let mut p = example();
    p.clip_mut(TrackId(1), 0).unwrap().lanes =
        vec![Lane::Message(positive), Lane::Message(negative)];
    p.clip_mut(TrackId(1), 0).unwrap().events.clear();
    p.validate().unwrap();
}

#[test]
fn fresh_message_keys_follow_the_highest_and_skip_every_key_held() {
    let key = |k: &str| MessageKey(k.into());
    assert_eq!(MessageKey::fresh([]), key("m1"));
    assert_eq!(MessageKey::fresh(&[key("m1"), key("m3")]), key("m4"));
    assert_eq!(MessageKey::fresh(&[key("cue"), key("m2x")]), key("m1"));
    let last = key(&format!("m{}", u64::MAX));
    assert_eq!(MessageKey::fresh(&[last.clone(), key("m1")]), key("m2"));
    let mut clip = example().clip(TrackId(1), 0).unwrap().clone();
    assert_eq!(clip.fresh_message_key(), key("m2"));
    clip.lanes.clear();
    assert_eq!(clip.fresh_message_key(), key("m1"));
}

#[test]
fn a_clip_reads_as_its_name_or_else_its_first_message() {
    let mut clip = Clip::new(
        ClipId(1),
        "",
        BeatTime::from_beats(4).unwrap(),
        Colour::UNSET,
    )
    .unwrap();
    assert_eq!(clip.label(), "", "no name and no message: nothing to show");
    clip.lanes.push(Lane::Message(lane("/trig/gain 0 1 2000")));
    let mut second = lane("abs /bop/master 0.8");
    second.key = MessageKey("m2".into());
    clip.lanes.push(Lane::Message(second));
    assert_eq!(clip.label(), "/trig/gain 0 1 2000");
    // Computed, so a retyped lane shows at once: nothing stored goes stale.
    clip.lanes[0] = Lane::Message(lane("/trig/gain 1.0"));
    assert_eq!(clip.label(), "/trig/gain 1.0");
    clip.name = "Intro".into();
    assert_eq!(clip.label(), "Intro", "a named clip still shows its name");
}
