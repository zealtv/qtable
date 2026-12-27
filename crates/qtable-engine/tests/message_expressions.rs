//! Expressions in a clip's message text (format 25): parsed when typed, stored as their text,
//! read back as typed, and drawn at each send from a pure key, so look-ahead, outputs and edits
//! agree on every pick.
use qtable_engine::clock::{InternalClock, TempoClock};
use qtable_engine::edit::{self, LaneEdit, ProjectEdit, TriggersEdit};
use qtable_engine::file;
use qtable_engine::model::*;
use qtable_engine::scheduler::{DueEvent, PlannedAction, Planner};
use rosc::{OscPacket, OscType};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const TRACK: TrackId = TrackId(1);
const OUT: TrackId = TrackId(201);
const OTHER: TrackId = TrackId(202);

fn key(k: &str) -> MessageKey {
    MessageKey(k.into())
}

fn lane(k: &str, text: &str) -> Lane {
    Lane::Message(MessageLane::parse(key(k), text).unwrap_or_else(|e| panic!("{text}: {e}")))
}

fn hit(k: &str, sixteenth: u64) -> Event {
    Event {
        position: BeatTime(BeatTime::from_beats(1).unwrap().ticks() * sixteenth / 4),
        definition: HitRef::Message(key(k)),
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    }
}

/// A looping one-bar clip on a track under `/track`, routed to an output under `/out`, whose
/// lane `m1` holds `text` and plays on every eighth note: 16 or 17 sends in the planner's 4 s.
fn project(text: &str) -> Project {
    let mut clip = Clip::new(
        ClipId(7),
        "Expressions",
        BeatTime::from_beats(4).unwrap(),
        LIVE_CLIP_PALETTE[0],
    )
    .unwrap();
    clip.lanes.push(lane("m1", text));
    clip.events = (0..8).map(|n| hit("m1", n * 2)).collect();
    let mut track = Track::new(TRACK, "Track", 1).with_path("/track");
    track.route = Route::single(OUT);
    track.slots[0].clip = Some(clip);
    Project {
        tracks: vec![track],
        outputs: vec![Track::new_output(OUT, "Out", "127.0.0.1", 9000).with_path("/out")],
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        random_seed: 1234,
        ..Project::default()
    }
}

fn clip_mut(project: &mut Project) -> &mut Clip {
    project[TRACK].slots[0].clip.as_mut().unwrap()
}

fn clip(project: &Project) -> &Clip {
    project.track(TRACK).unwrap().slots[0]
        .clip
        .as_ref()
        .unwrap()
}

fn rig(project: Project) -> (Instant, InternalClock, Planner) {
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(project, Duration::from_secs(4)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    (start, clock, planner)
}

/// Each planned send as (when, output, address, arguments).
fn sends(plan: &[DueEvent]) -> Vec<(Instant, TrackId, String, Vec<OscType>)> {
    plan.iter()
        .filter_map(|event| match &event.action {
            PlannedAction::Send {
                output,
                packet: Some(OscPacket::Message(message)),
                ..
            } => Some((
                event.at,
                *output,
                message.addr.clone(),
                message.args.clone(),
            )),
            _ => None,
        })
        .collect()
}

fn played(project: Project) -> Vec<(Instant, TrackId, String, Vec<OscType>)> {
    let (start, clock, planner) = rig(project);
    sends(&planner.plan(&clock, start))
}

fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "qtable-expressions-{name}-{}.ron",
        std::process::id()
    ))
}

/// Save and load again through the set file.
fn through_the_file(project: &Project) -> Project {
    // A name for each call: under `cargo test` the tests of one file share a process.
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = scratch(&format!("roundtrip-{call}"));
    file::save(&path, project).unwrap();
    let loaded = file::load(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    loaded
}

fn int(arg: &OscType) -> i32 {
    match arg {
        OscType::Int(value) => *value,
        other => panic!("expected an Int, got {other:?}"),
    }
}

fn float(arg: &OscType) -> f32 {
    match arg {
        OscType::Float(value) => *value,
        other => panic!("expected a Float, got {other:?}"),
    }
}

fn string(arg: &OscType) -> &str {
    match arg {
        OscType::String(value) => value,
        other => panic!("expected a String, got {other:?}"),
    }
}

/// The address part an expression filled: `address` with `before` and `after` cut off.
fn part<'a>(address: &'a str, before: &str, after: &str) -> &'a str {
    address
        .strip_prefix(before)
        .and_then(|rest| rest.strip_suffix(after))
        .unwrap_or_else(|| panic!("{address} is not {before}…{after}"))
}

type Check = fn(&str, &[OscType]);

#[test]
fn each_example_parses_stores_reads_back_as_typed_and_sends_within_its_range_and_type() {
    let examples: [(&str, Check); 20] = [
        ("/{pick(0..48)}/debug/id 1", |address, args| {
            let id: u32 = part(address, "/out/track/", "/debug/id").parse().unwrap();
            assert!(id <= 48, "{id}");
            assert_eq!(args, [OscType::Int(1)]);
        }),
        ("/box{pick(1..4)}/in", |address, args| {
            let n: u32 = part(address, "/out/track/box", "/in").parse().unwrap();
            assert!((1..=4).contains(&n), "{n}");
            assert!(args.is_empty());
        }),
        ("/{pick(strings, brass)}/cue", |address, _| {
            let name = part(address, "/out/track/", "/cue");
            assert!(["strings", "brass"].contains(&name), "{name}");
        }),
        ("/{pick(0..7, all, g1)}/debug/id", |address, _| {
            let name = part(address, "/out/track/", "/debug/id");
            assert!(
                ["all", "g1"].contains(&name) || name.parse::<u32>().is_ok_and(|n| n <= 7),
                "{name}"
            );
        }),
        ("/{pick(a, b)}/x/{rand(0, 3)}", |address, _| {
            let rest = address.strip_prefix("/out/track/").unwrap();
            let (name, n) = rest.split_once("/x/").unwrap();
            assert!(["a", "b"].contains(&name), "{name}");
            assert!(n.parse::<u32>().is_ok_and(|n| n <= 3), "{n}");
        }),
        ("abs /lx/{pick(1..8)}/flash", |address, _| {
            let n: u32 = part(address, "/lx/", "/flash").parse().unwrap();
            assert!((1..=8).contains(&n), "{n}");
        }),
        ("/trig/gain {rand(0.2, 0.8)}", |address, args| {
            assert_eq!(address, "/out/track/trig/gain");
            let [value] = args else { panic!("{args:?}") };
            assert!((0.2..0.8).contains(&float(value)), "{value:?}");
        }),
        ("/cue/go {rand(1, 8)}", |_, args| {
            let [value] = args else { panic!("{args:?}") };
            assert!((1..=8).contains(&int(value)), "{value:?}");
        }),
        ("/preset/load {pick(intro, verse, chorus)}", |_, args| {
            let [value] = args else { panic!("{args:?}") };
            assert!(["intro", "verse", "chorus"].contains(&string(value)));
        }),
        ("/preset/load {pick(intro, \"two words\")}", |_, args| {
            let [value] = args else { panic!("{args:?}") };
            assert!(["intro", "two words"].contains(&string(value)));
        }),
        ("/pan {pick(-4..4)}", |_, args| {
            let [value] = args else { panic!("{args:?}") };
            assert!((-4..=4).contains(&int(value)), "{value:?}");
        }),
        ("/level {pick(0.25, 1)}", |_, args| {
            let [value] = args else { panic!("{args:?}") };
            assert!([0.25, 1.0].contains(&float(value)), "{value:?}");
        }),
        ("/{shuffle(0..48)}/debug/id 1", |address, args| {
            let id: u32 = part(address, "/out/track/", "/debug/id").parse().unwrap();
            assert!(id <= 48, "{id}");
            assert_eq!(args, [OscType::Int(1)]);
        }),
        ("/cue {trueshuffle(intro, verse, chorus)}", |_, args| {
            let [value] = args else { panic!("{args:?}") };
            assert!(["intro", "verse", "chorus"].contains(&string(value)));
        }),
        ("/{step(48..0)}/debug/id 1", |address, args| {
            let id: u32 = part(address, "/out/track/", "/debug/id").parse().unwrap();
            assert!(id <= 48, "{id}");
            assert_eq!(args, [OscType::Int(1)]);
        }),
        ("/cue {step(intro, verse, intro, chorus)}", |_, args| {
            let [value] = args else { panic!("{args:?}") };
            assert!(["intro", "verse", "chorus"].contains(&string(value)));
        }),
        ("/{truepick(0..48)}/debug/id", |address, _| {
            let id: u32 = part(address, "/out/track/", "/debug/id").parse().unwrap();
            assert!(id <= 48, "{id}");
        }),
        (
            "/trig/gain {truerand(0.2, 0.8)} {truepick(a, b)}",
            |_, args| {
                let [gain, name] = args else {
                    panic!("{args:?}")
                };
                assert!((0.2..0.8).contains(&float(gain)), "{gain:?}");
                assert!(["a", "b"].contains(&string(name)));
            },
        ),
        (
            "/mix 1 {pick(1, 2)} \"two words\" {rand(0, 1.0)} true",
            |_, args| {
                let [one, pick, s, rand, flag] = args else {
                    panic!("{args:?}")
                };
                assert_eq!(int(one), 1);
                assert!([1, 2].contains(&int(pick)));
                assert_eq!(string(s), "two words");
                assert!((0.0..1.0).contains(&float(rand)));
                assert_eq!(*flag, OscType::Bool(true));
            },
        ),
        ("/trig/gain 0 1 2000", |address, args| {
            assert_eq!(address, "/out/track/trig/gain");
            assert_eq!(args, [OscType::Int(0), OscType::Int(1), OscType::Int(2000)]);
        }),
    ];
    for (text, check) in examples {
        let project = project(text);
        let loaded = through_the_file(&project);
        assert_eq!(loaded, project, "{text}");
        let lane = clip(&loaded).lanes[0].message().unwrap().clone();
        assert_eq!(lane.text(), text, "reads back as typed");
        let sent = played(loaded);
        assert!(sent.len() >= 16, "{text}: {}", sent.len());
        for (_, _, address, args) in &sent {
            check(address, args);
        }
        // Each send draws again: a set of more than one value doesn't send one value 16 times.
        if lane.has_expressions() {
            let distinct: std::collections::BTreeSet<String> = sent
                .iter()
                .map(|(_, _, address, args)| format!("{address} {args:?}"))
                .collect();
            assert!(distinct.len() > 1, "{text} sent one value: {distinct:?}");
        }
    }
}

#[test]
fn a_constant_message_stores_and_sends_as_before() {
    // Format 24's spelling, byte for byte, and its sends.
    let lane = MessageLane::parse(key("m1"), "/trig/gain 0 1.5 \"two words\" true").unwrap();
    assert!(!lane.has_expressions());
    assert_eq!(
        ron::to_string(&lane).unwrap(),
        r#"(key:("m1"),path:Relative("/trig/gain"),arguments:[Int(0),Float(1.5),String("two words"),Bool(true)])"#
    );
    let sent = played(project("/trig/gain 0 1.5 \"two words\" true"));
    assert!(sent.len() >= 16, "{}", sent.len());
    for (_, output, address, args) in sent {
        assert_eq!((output, address.as_str()), (OUT, "/out/track/trig/gain"));
        assert_eq!(
            args,
            [
                OscType::Int(0),
                OscType::Float(1.5),
                OscType::String("two words".into()),
                OscType::Bool(true)
            ]
        );
    }
}

#[test]
fn an_expression_stores_as_its_text_in_the_path_and_the_arguments() {
    let lane = MessageLane::parse(key("m1"), "/{pick(a, b)}/x {rand(0.2, 0.8)} 1").unwrap();
    assert_eq!(
        ron::to_string(&lane).unwrap(),
        r#"(key:("m1"),path:Relative("/{pick(a, b)}/x"),arguments:[Expr("rand(0.2, 0.8)"),Int(1)])"#
    );
}

#[test]
fn a_string_holding_a_brace_round_trips_in_quotes() {
    for value in ["{pick(a, b)}", "{", "}", "x{y}"] {
        let lane = MessageLane {
            key: key("m1"),
            block: MessageBlock::single(
                MessagePath::parse(OscAddress::Relative("/say".into())).unwrap(),
                vec![MessageArgument::String(value.into())],
            ),
        };
        let text = lane.text();
        assert_eq!(text, format!("/say \"{value}\""));
        let back = MessageLane::parse(key("m1"), &text).unwrap();
        assert_eq!(back, lane, "{text}");
        assert!(!back.has_expressions());
    }
}

#[test]
fn a_brace_outside_a_whole_argument_is_refused_with_a_hint() {
    let error = parse_message("/say x{pick(a, b)}").unwrap_err().to_string();
    assert!(error.contains("quote text that holds a brace"), "{error}");
    let error = parse_message("/say {pick(a, b)}x").unwrap_err().to_string();
    assert!(error.contains("put a space after"), "{error}");
    let error = parse_message("/say {pick(a, b)").unwrap_err().to_string();
    assert_eq!(error, "the brace before pick is never closed");
    let error = parse_message("/{pick(0..48)/x").unwrap_err().to_string();
    assert_eq!(error, "the brace before pick is never closed");
}

#[test]
fn a_stray_brace_in_a_message_says_what_braces_hold_there() {
    let hint = "braces in a message hold an expression: {pick(0..48)}";
    let closes = format!("a '}}' closes no expression; {hint}");
    let ends = format!("the brace at the end is never closed; {hint}");
    let whole = "an expression is a whole argument; quote text that holds a brace: ";
    let whole = |text: &str| format!("{whole}\"{text}\"");
    for (text, error) in [
        ("/a}b 1", closes.clone()),
        ("abs /a}b 1", closes.clone()),
        ("/{pick(a)}} 1", closes.clone()),
        ("/x}/{pick(a, b)}", closes.clone()),
        ("/x {pick(1, 2)}}", closes.clone()),
        ("/a{", ends.clone()),
        ("/x {", ends),
        ("/a{b 1", "the brace before b is never closed".to_owned()),
        ("/x 1 b}", whole("b}")),
        ("/x a{b", whole("a{b")),
        // A name an address can't take has a brace of its own.
        (
            "/{pick(\"a}\", b)}/x",
            "an address can't take \"a}\": path part cannot contain '}'".to_owned(),
        ),
    ] {
        let refused = parse_message(text).expect_err(text).to_string();
        assert_eq!(refused, error, "{text}");
        // A line of a block, a Triggers row's too, says it with its number.
        let block = MessageBlock::parse(&format!("/first\n{text}"));
        let refused = block.expect_err(text).to_string();
        assert_eq!(refused, format!("Line 2: {error}"), "{text}");
    }
    // A Path holds no expression, and keeps its own words.
    for path in ["/a}b", "/a{b", "/{pick(0..3)}"] {
        let refused = validate_address(path).expect_err(path).to_string();
        assert!(
            refused.ends_with(": a variable goes in the Target Path"),
            "{path}: {refused}"
        );
    }
    // The advice is for the brace, not for what is refused before it.
    let refused = validate_address("/a#{").unwrap_err().to_string();
    assert_eq!(refused, "path part cannot contain '#'");
}

#[test]
fn an_invalid_address_is_refused_when_typed_and_when_loaded() {
    for (text, error) in [
        ("/{pick(0.5, 1)}/x", "an address can't take 0.5"),
        ("/{pick(-1..4)}/x", "an address can't take -1"),
        ("/{rand(0, 1.5)}/x", "an address can't take 1.5"),
        (
            "/{pick(a/b, c)}/x",
            "an address can't take a/b: path part cannot contain '/'",
        ),
        (
            "/{pick(a, b*)}/x",
            "an address can't take b*: path part cannot contain '*'",
        ),
        ("/{box}/x", "a plain value needs no braces: box"),
        // A bare set is Fill's spelling: the hint offers the same set inside pick.
        (
            "/{0..7}/x",
            "braces in a message hold an expression: {pick(0..7)}",
        ),
        (
            "/{0..49}/debug/id",
            "braces in a message hold an expression: {pick(0..49)}",
        ),
        (
            "/x {intro, verse}",
            "braces in a message hold an expression: {pick(intro, verse)}",
        ),
    ] {
        let refused = MessageLane::parse(key("m1"), text)
            .map(|lane| lane.text())
            .expect_err(text)
            .to_string();
        assert!(refused.contains(error), "{text}: {refused}");
    }
    // A hand-edited set is refused on load, so no send ever builds the address.
    let path = scratch("bad-address");
    file::save(&path, &project("/{pick(1, 2)}/x")).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let planted = text.replacen("pick(1, 2)", "pick(1, 2.5)", 1);
    assert_ne!(planted, text);
    std::fs::write(&path, planted).unwrap();
    let error = file::load(&path)
        .expect_err("a Float address part")
        .to_string();
    let _ = std::fs::remove_file(&path);
    assert!(error.contains("an address can't take 2.5"), "{error}");
}

#[test]
fn two_planners_from_one_set_draw_the_same_and_true_functions_differ_between_starts() {
    let picks = |text: &str| -> (Vec<String>, Vec<String>) {
        let shown = |sent: Vec<(Instant, TrackId, String, Vec<OscType>)>| {
            sent.into_iter()
                .map(|(_, _, address, args)| format!("{address} {args:?}"))
                .collect::<Vec<_>>()
        };
        (shown(played(project(text))), shown(played(project(text))))
    };
    let (first, second) = picks("/{pick(0..999)}/id {rand(0.0, 1.0)}");
    assert_eq!(first, second, "repeatable functions replay from load");
    let (first, second) = picks("/{truepick(0..999)}/id {truerand(0.0, 1.0)}");
    assert_ne!(first, second, "true functions differ between engine starts");

    // The set's seed moves the repeatable draws.
    let mut reseeded = project("/{pick(0..999)}/id");
    reseeded.random_seed += 1;
    assert_ne!(played(reseeded), played(project("/{pick(0..999)}/id")));
}

#[test]
fn a_rebuilt_look_ahead_draws_the_same_values() {
    for text in [
        "/{pick(0..999)}/id",
        "/{truepick(0..999)}/id {truerand(0, 1.0)}",
    ] {
        let (start, clock, mut planner) = rig(project(text));
        let plan = planner.plan(&clock, start);
        assert_eq!(sends(&planner.plan(&clock, start)), sends(&plan), "{text}");
        assert_eq!(sends(&planner.clone().plan(&clock, start)), sends(&plan));
        // Consuming the first sends leaves the rest to be planned again, with the same values.
        let mut sent = sends(&plan);
        let mut events = plan
            .iter()
            .filter(|e| matches!(e.action, PlannedAction::Send { .. }));
        for _ in 0..3 {
            planner.consume(events.next().unwrap());
        }
        sent.drain(..3);
        // The window may now reach further; what it planned before draws the same.
        let again = sends(&planner.plan(&clock, start));
        assert!(again.len() >= sent.len(), "{text}");
        assert_eq!(again[..sent.len()], sent, "{text}");
    }
}

#[test]
fn two_outputs_with_different_delays_send_one_address_per_hit() {
    let mut project = project("/{pick(0..999)}/id {rand(0.0, 1.0)}");
    project.outputs[0].delay_ms = 150.0;
    project
        .outputs
        .push(Track::new_output(OTHER, "Other", "127.0.0.1", 9001).with_path("/out"));
    project.outputs[1].delay_ms = -40.0;
    project[TRACK].route = Route::Outputs(vec![OUT, OTHER]);
    let sent = played(project);
    let on = |output: TrackId| -> Vec<(String, Vec<OscType>)> {
        sent.iter()
            .filter(|(_, o, ..)| *o == output)
            .map(|(_, _, address, args)| (address.clone(), args.clone()))
            .collect()
    };
    let (first, other) = (on(OUT), on(OTHER));
    assert!(first.len() >= 14, "{}", first.len());
    let shared = first.len().min(other.len());
    assert_eq!(first[..shared], other[..shared]);
    // The delays do shift when each output sends.
    let at = |output: TrackId| sent.iter().find(|(_, o, ..)| *o == output).unwrap().0;
    assert_eq!(at(OUT) - at(OTHER), Duration::from_millis(190));
}

#[test]
fn editing_another_hit_mid_play_moves_no_other_pick() {
    // A second lane's hits sit between m1's; editing them, or adding an m1 hit, rebuilds the
    // voice's order and cursors. Each remaining m1 hit keeps its pick, keyed on its beat.
    let text = "/{pick(0..999)}/id {rand(0.0, 1.0)}";
    let mut base = project(text);
    clip_mut(&mut base).lanes.push(lane("m2", "/other"));
    clip_mut(&mut base)
        .events
        .extend([1, 5, 9, 13].map(|n| hit("m2", n)));

    let picks = |sent: &[(Instant, TrackId, String, Vec<OscType>)]| {
        sent.iter()
            .filter(|(_, _, address, _)| address.ends_with("/id"))
            .map(|(at, _, address, args)| (*at, format!("{address} {args:?}")))
            .collect::<Vec<_>>()
    };
    let (start, clock, mut planner) = rig(base.clone());
    let plan = planner.plan(&clock, start);
    let before = picks(&sends(&plan));
    let mut events = plan
        .iter()
        .filter(|e| matches!(e.action, PlannedAction::Send { .. }));
    let mut now = start;
    for _ in 0..4 {
        let event = events.next().unwrap();
        now = event.at;
        planner.consume(event);
    }

    for edit in 0..3 {
        let mut edited = base.clone();
        let events = &mut clip_mut(&mut edited).events;
        match edit {
            // Remove a later hit of the other lane.
            0 => events.retain(|e| e != &hit("m2", 9)),
            // Move one, and add another before every remaining m1 hit.
            1 => {
                events.retain(|e| e != &hit("m2", 13));
                events.extend([hit("m2", 11), hit("m2", 7)]);
            }
            // Add an m1 hit off the eighth-note grid: it draws for itself.
            _ => events.insert(0, hit("m1", 7)),
        }
        let mut replanned = planner.clone();
        replanned.update_project(edited, &clock, now).unwrap();
        let after = picks(&sends(&replanned.plan(&clock, now)));
        let kept: Vec<_> = after
            .iter()
            .filter(|(at, _)| before.iter().any(|(b, _)| b == at))
            .cloned()
            .collect();
        let expected: Vec<_> = before.iter().filter(|(at, _)| *at > now).cloned().collect();
        assert!(expected.len() >= 8, "edit {edit}: {}", expected.len());
        assert_eq!(kept, expected, "edit {edit}");
    }
}

#[test]
fn two_hits_of_one_lane_on_one_beat_draw_apart() {
    let mut project = project("/{pick(0..999999)}/id");
    clip_mut(&mut project).events = vec![hit("m1", 0), hit("m1", 0)];
    let sent = played(project);
    assert_eq!(sent[0].0, sent[1].0, "one beat");
    assert_ne!(sent[0].2, sent[1].2);
}

#[test]
fn the_fixture_loads_draws_and_saves_byte_for_byte() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v25-message-expressions.ron");
    let loaded = file::load(&path).unwrap();
    let lanes: Vec<_> = clip(&loaded)
        .lanes
        .iter()
        .filter_map(Lane::message)
        .map(MessageLane::text)
        .collect();
    assert_eq!(
        lanes,
        [
            "/{pick(0..48)}/debug/id 1",
            "/trig/gain {rand(0.2, 0.8)} {pick(intro, \"two words\")}",
            "/say \"{not an expression}\"",
        ]
    );
    let saved = scratch("fixture");
    file::save(&saved, &loaded).unwrap();
    let written = std::fs::read_to_string(&saved).unwrap();
    let _ = std::fs::remove_file(&saved);
    assert_eq!(written, std::fs::read_to_string(&path).unwrap());
}

/// A looping one-beat clip with the lanes `lanes` (key, text) and the hits `hits` (key,
/// sixteenth), in that order in the clip's events.
fn beat_loop(lanes: &[(&str, &str)], hits: &[(&str, u64)]) -> Project {
    let mut project = project("/unused");
    let mut clip = Clip::new(
        ClipId(7),
        "Shuffle",
        BeatTime::from_beats(1).unwrap(),
        LIVE_CLIP_PALETTE[0],
    )
    .unwrap();
    clip.lanes = lanes.iter().map(|(k, text)| lane(k, text)).collect();
    clip.events = hits.iter().map(|(k, at)| hit(k, *at)).collect();
    *clip_mut(&mut project) = clip;
    project
}

/// A minute of planned sends (about 120 beats at the default tempo).
fn a_minute_of(project: Project) -> Vec<(Instant, TrackId, String, Vec<OscType>)> {
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(project, Duration::from_secs(60)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    sends(&planner.plan(&clock, start))
}

/// The sends whose address ends with `suffix`, each as its address and arguments.
fn values(sent: &[(Instant, TrackId, String, Vec<OscType>)], suffix: &str) -> Vec<String> {
    sent.iter()
        .filter(|(_, _, address, _)| address.ends_with(suffix))
        .map(|(_, _, address, args)| format!("{address} {args:?}"))
        .collect()
}

/// `sent` is a shuffle of `n` values: each value once a round, the same values every round,
/// a new order each round, and no value twice in a row, across a reshuffle too.
fn assert_shuffled(what: &str, sent: &[String], n: usize) {
    assert!(sent.len() >= 4 * n, "{what}: {} sends", sent.len());
    let rounds: Vec<&[String]> = sent.chunks_exact(n).collect();
    let all: std::collections::BTreeSet<&String> = sent.iter().collect();
    assert_eq!(all.len(), n, "{what}: {all:?}");
    for (index, round) in rounds.iter().enumerate() {
        let distinct: std::collections::BTreeSet<&String> = round.iter().collect();
        assert_eq!(distinct.len(), n, "{what}: round {index}: {round:?}");
    }
    for (index, pair) in rounds.windows(2).enumerate() {
        assert_ne!(
            pair[0],
            pair[1],
            "{what}: rounds {index} and {} match",
            index + 1
        );
    }
    let repeat = sent.windows(2).position(|pair| pair[0] == pair[1]);
    assert_eq!(repeat, None, "{what}: a value twice in a row");
}

#[test]
fn a_shuffle_on_a_one_hit_loop_sends_each_value_once_a_round_in_a_new_order() {
    for (text, suffix) in [
        ("/{shuffle(0..7)}/id", "/id"),
        ("/cue {shuffle(a, b, c, d, e, f, g, h)}", "/cue"),
        ("/{trueshuffle(0..7)}/id 1", "/id"),
    ] {
        let sent = values(
            &a_minute_of(beat_loop(&[("m1", text)], &[("m1", 0)])),
            suffix,
        );
        assert_shuffled(text, &sent, 8);
    }
}

#[test]
fn hits_on_other_lanes_leave_a_shuffle_s_rounds_whole() {
    // Another lane's hits sit before and between m1's, and a third lane shuffles the same set
    // on another beat, counting its own hits.
    let project = beat_loop(
        &[
            ("m2", "/other"),
            ("m1", "/{shuffle(0..7)}/id"),
            ("m3", "/{shuffle(0..7)}/also"),
        ],
        &[("m2", 0), ("m2", 1), ("m1", 0), ("m3", 2), ("m2", 3)],
    );
    let sent = a_minute_of(project);
    assert_shuffled("m1", &values(&sent, "/id"), 8);
    assert_shuffled("m3", &values(&sent, "/also"), 8);
    assert!(values(&sent, "/other").len() >= 3 * 100);
}

#[test]
fn two_hits_of_a_shuffle_on_one_beat_take_two_places() {
    let project = beat_loop(&[("m1", "/{shuffle(0..7)}/id")], &[("m1", 0), ("m1", 0)]);
    let sent = a_minute_of(project);
    for [first, second] in sent.as_chunks::<2>().0 {
        assert_eq!(first.0, second.0, "one beat");
        assert_ne!(first.2, second.2);
    }
    assert_shuffled("stacked", &values(&sent, "/id"), 8);
}

#[test]
fn a_shuffle_replays_from_load_through_a_rebuilt_look_ahead_and_an_edit() {
    // m2's hits come first in the clip's events, so removing one moves m1's index.
    let base = beat_loop(
        &[
            ("m2", "/other"),
            ("m1", "/{shuffle(0..7)}/id {shuffle(0..2)}"),
        ],
        &[("m2", 1), ("m2", 3), ("m1", 0), ("m1", 2)],
    );
    let ids = |sent: &[(Instant, TrackId, String, Vec<OscType>)]| {
        sent.iter()
            .filter(|(_, _, address, _)| address.ends_with("/id"))
            .map(|(at, _, address, args)| (*at, format!("{address} {args:?}")))
            .collect::<Vec<_>>()
    };
    let strip = |sent: Vec<(Instant, TrackId, String, Vec<OscType>)>| {
        ids(&sent).into_iter().map(|(_, v)| v).collect::<Vec<_>>()
    };
    // Replay from load: a planner from the loaded set plays the same shuffle.
    let loaded = through_the_file(&base);
    assert_eq!(loaded, base);
    assert_eq!(strip(played(loaded)), strip(played(base.clone())));

    // A rebuilt look-ahead counts the same k.
    let (start, clock, mut planner) = rig(base.clone());
    let plan = planner.plan(&clock, start);
    let before = ids(&sends(&plan));
    assert!(before.len() >= 14, "{}", before.len());
    assert_eq!(ids(&sends(&planner.plan(&clock, start))), before);
    assert_eq!(ids(&sends(&planner.clone().plan(&clock, start))), before);
    let mut events = plan
        .iter()
        .filter(|e| matches!(e.action, PlannedAction::Send { .. }));
    let mut now = start;
    for _ in 0..7 {
        let event = events.next().unwrap();
        now = event.at;
        planner.consume(event);
    }
    let left: Vec<_> = before.iter().filter(|(at, _)| *at > now).cloned().collect();
    let again = ids(&sends(&planner.plan(&clock, now)));
    assert_eq!(again[..left.len()], left);

    // An edit to the other lane rebuilds the voice's orders mid-play; m1 counts the same.
    for edit in 0..2 {
        let mut edited = base.clone();
        let events = &mut clip_mut(&mut edited).events;
        match edit {
            0 => {
                events.remove(0);
            }
            _ => events.insert(0, hit("m2", 2)),
        }
        let mut replanned = planner.clone();
        replanned.update_project(edited, &clock, now).unwrap();
        let after = ids(&sends(&replanned.plan(&clock, now)));
        assert_eq!(after[..left.len()], left, "edit {edit}");
    }
}

/// `project` with lane `m1` retyped as the Message field does: the lane changes, its hits don't.
fn retyped(project: &Project, text: &str) -> Project {
    let mut project = project.clone();
    edit::apply(
        &mut project,
        ProjectEdit::EditLane {
            track: TRACK,
            slot: 0,
            edit: LaneEdit::SetMessage {
                lane: key("m1"),
                text: text.into(),
            },
        },
    )
    .unwrap();
    project
}

#[test]
fn a_lane_retyped_into_a_shuffle_while_it_plays_shuffles_at_once() {
    const PICK: &str = "/{pick(0..7)}/id";
    const SHUFFLE: &str = "/{shuffle(0..7)}/id";
    let launched = beat_loop(&[("m1", PICK)], &[("m1", 0)]);
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(launched.clone(), Duration::from_secs(60)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    // Play one round (eight hits) and return what it sent, so each edit lands on a round's edge.
    let mut now = start;
    let round = |planner: &mut Planner, now: &mut Instant| {
        let plan = planner.plan(&clock, *now);
        let mut sent = Vec::new();
        for event in plan
            .iter()
            .filter(|e| matches!(e.action, PlannedAction::Send { .. }))
            .take(8)
        {
            *now = event.at;
            planner.consume(event);
            sent.extend(values(&sends(std::slice::from_ref(event)), "/id"));
        }
        assert_eq!(sent.len(), 8);
        sent
    };
    round(&mut planner, &mut now);

    // The Message field retypes m1 mid-play: its next eight hits send the eight values.
    let shuffled = retyped(&launched, SHUFFLE);
    planner
        .update_project(shuffled.clone(), &clock, now)
        .unwrap();
    let after = round(&mut planner, &mut now);
    let distinct: std::collections::BTreeSet<&String> = after.iter().collect();
    assert_eq!(distinct.len(), 8, "retyped: {after:?}");

    // Retyped back to pick, then undone: the undo restores the shuffled set mid-play, and it
    // shuffles whole rounds from there on.
    planner
        .update_project(retyped(&shuffled, PICK), &clock, now)
        .unwrap();
    round(&mut planner, &mut now);
    planner.update_project(shuffled, &clock, now).unwrap();
    let rest = values(&sends(&planner.plan(&clock, now)), "/id");
    assert_shuffled("undone", &rest, 8);
}

/// `a_lane_retyped_into_a_shuffle_while_it_plays_shuffles_at_once` on a Triggers row: a row
/// lives on its device, not the clip, and the voice's count of its hits follows the device's
/// edits as it follows the clip's.
#[test]
fn a_row_retyped_into_a_shuffle_while_it_plays_shuffles_at_once() {
    const PICK: &str = "/{pick(0..7)}/id";
    const SHUFFLE: &str = "/{shuffle(0..7)}/id";
    let list = DeviceId(50);
    let row = EntryKey("t1".into());
    let mut launched = beat_loop(&[], &[]);
    launched[TRACK].devices.push(Device::new(
        list,
        DeviceKind::Triggers(TriggersDevice {
            path: qtable_engine::model::Path::default(),
            entries: vec![TriggerRow::parse(row.clone(), "", PICK).unwrap()],
        }),
    ));
    clip_mut(&mut launched).events = vec![Event {
        definition: HitRef::Event(EventRef {
            device: list,
            key: row.clone(),
        }),
        ..hit("unused", 0)
    }];
    launched.validate().unwrap();
    let retyped = |project: &Project, text: &str| {
        let mut project = project.clone();
        edit::apply(
            &mut project,
            ProjectEdit::EditTriggers {
                device: list,
                edit: TriggersEdit::Change {
                    row: row.clone(),
                    text: text.into(),
                },
            },
        )
        .unwrap();
        project
    };
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(launched.clone(), Duration::from_secs(60)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    let mut now = start;
    let round = |planner: &mut Planner, now: &mut Instant| {
        let plan = planner.plan(&clock, *now);
        let mut sent = Vec::new();
        for event in plan
            .iter()
            .filter(|e| matches!(e.action, PlannedAction::Send { .. }))
            .take(8)
        {
            *now = event.at;
            planner.consume(event);
            sent.extend(values(&sends(std::slice::from_ref(event)), "/id"));
        }
        assert_eq!(sent.len(), 8);
        sent
    };
    round(&mut planner, &mut now);

    // The row is retyped mid-play: its next eight hits send the eight values.
    let shuffled = retyped(&launched, SHUFFLE);
    planner
        .update_project(shuffled.clone(), &clock, now)
        .unwrap();
    let after = round(&mut planner, &mut now);
    let distinct: std::collections::BTreeSet<&String> = after.iter().collect();
    assert_eq!(distinct.len(), 8, "retyped: {after:?}");
    planner
        .update_project(retyped(&shuffled, PICK), &clock, now)
        .unwrap();
    round(&mut planner, &mut now);
    planner.update_project(shuffled, &clock, now).unwrap();
    let rest = values(&sends(&planner.plan(&clock, now)), "/id");
    assert_shuffled("undone", &rest, 8);
}

#[test]
fn a_shuffle_over_1024_values_is_refused_when_typed_and_when_loaded() {
    let error = "shuffle takes up to 1024 values; use pick";
    for text in ["/x {shuffle(0..1024)}", "/{shuffle(0..1024)}/x"] {
        let refused = MessageLane::parse(key("m1"), text)
            .map(|lane| lane.text())
            .expect_err(text)
            .to_string();
        assert!(refused.contains(error), "{text}: {refused}");
    }
    // 1024 values are taken.
    assert!(MessageLane::parse(key("m1"), "/{shuffle(0..1023)}/x").is_ok());
    let path = scratch("big-shuffle");
    file::save(&path, &project("/x {shuffle(0..1023)}")).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let planted = text.replacen("0..1023", "0..1024", 1);
    assert_ne!(planted, text);
    std::fs::write(&path, planted).unwrap();
    let loaded = file::load(&path).expect_err("1025 values").to_string();
    let _ = std::fs::remove_file(&path);
    assert!(loaded.contains(error), "{loaded}");
}

/// The example set: a random debug-id lane that lights one of 49 boxes on every beat.
#[test]
fn the_random_debug_id_example_sends_each_beat_to_a_picked_box_and_saves_as_written() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/random-debug-id.qtable");
    let loaded = file::load(&path).unwrap();
    let texts = |slot: usize| -> Vec<String> {
        loaded.track(TRACK).unwrap().slots[slot]
            .clip
            .as_ref()
            .unwrap()
            .lanes
            .iter()
            .filter_map(Lane::message)
            .map(MessageLane::text)
            .collect()
    };
    assert_eq!(texts(0), ["/{pick(0..48)}/debug/id"]);
    assert_eq!(texts(1), ["/{truepick(0..48)}/debug/id"]);

    let sent = played(loaded.clone());
    assert!(sent.len() >= 8, "a hit a beat for four seconds: {sent:?}");
    let boxes: std::collections::BTreeSet<u32> = sent
        .iter()
        .map(|(_, _, address, arguments)| {
            assert!(arguments.is_empty(), "{address}");
            part(address, "/", "/debug/id").parse().unwrap()
        })
        .collect();
    assert!(boxes.iter().all(|b| *b <= 48), "{boxes:?}");
    assert!(boxes.len() > 1, "more than one box: {boxes:?}");

    let saved = scratch("example");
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

/// The box each send of `suffix` went to, by when it was sent.
fn boxes(
    sent: &[(Instant, TrackId, String, Vec<OscType>)],
    suffix: &str,
) -> std::collections::BTreeMap<Instant, String> {
    sent.iter()
        .filter(|(_, _, address, _)| address.ends_with(suffix))
        .map(|(at, _, address, _)| (*at, part(address, "/out/track/", suffix).to_owned()))
        .collect()
}

/// Decided 2026-12-16: the same expression in the same clip on the same beat draws the same
/// value, so two messages reach one random box.
#[test]
fn two_lanes_with_one_expression_on_one_beat_send_to_the_same_box() {
    let project = beat_loop(
        &[
            ("m1", "/{pick(0..48)}/opacity 0.5"),
            ("m2", "/{pick( 0..48 )}/feedback 100"),
        ],
        &[("m1", 0), ("m2", 0), ("m1", 2), ("m2", 2)],
    );
    let sent = a_minute_of(project);
    let opacity = boxes(&sent, "/opacity");
    let feedback = boxes(&sent, "/feedback");
    assert!(opacity.len() >= 200, "{}", opacity.len());
    assert_eq!(opacity, feedback);
    let distinct: std::collections::BTreeSet<_> = opacity.values().collect();
    assert!(
        distinct.len() > 40,
        "each beat draws afresh: {}",
        distinct.len()
    );
}

#[test]
fn another_spelling_or_another_beat_draws_apart() {
    let project = beat_loop(
        &[
            ("m1", "/{pick(0..48)}/a"),
            ("m2", "/{pick(0, 1..48)}/b"),
            ("m3", "/{pick(0..48)}/c"),
        ],
        &[("m1", 0), ("m2", 0), ("m3", 1)],
    );
    let sent = a_minute_of(project);
    let (a, b, c) = (
        boxes(&sent, "/a").into_values().collect::<Vec<_>>(),
        boxes(&sent, "/b").into_values().collect::<Vec<_>>(),
        boxes(&sent, "/c").into_values().collect::<Vec<_>>(),
    );
    // The lane a sixteenth later may fall one send short at the minute's end.
    let n = a.len().min(b.len()).min(c.len());
    assert!(n >= 100, "{n}");
    let same =
        |x: &[String], y: &[String]| x[..n].iter().zip(&y[..n]).filter(|(x, y)| x == y).count();
    assert!(same(&a, &b) < n / 4, "another spelling: {}", same(&a, &b));
    assert!(same(&a, &c) < n / 4, "another beat: {}", same(&a, &c));
}

#[test]
fn the_same_expression_in_another_clip_draws_apart() {
    let mut project = beat_loop(&[("m1", "/{pick(0..48)}/a")], &[("m1", 0)]);
    let mut second = project[TRACK].clone();
    second.id = TrackId(2);
    second.slots[0].clip.as_mut().unwrap().id = ClipId(8);
    project.tracks.push(second);
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(project, Duration::from_secs(60)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    planner.launch_at(TrackId(2), 0, BeatTime::ZERO).unwrap();
    let sent = sends(&planner.plan(&clock, start));
    // Both tracks share a path, so pair the sends at each instant.
    let mut at: std::collections::BTreeMap<Instant, Vec<String>> = Default::default();
    for (when, _, address, _) in &sent {
        at.entry(*when).or_default().push(address.clone());
    }
    let pairs: Vec<_> = at.values().filter(|sends| sends.len() == 2).collect();
    assert!(pairs.len() >= 100, "{} pairs", pairs.len());
    let same = pairs.iter().filter(|sends| sends[0] == sends[1]).count();
    assert!(same < pairs.len() / 4, "{same} of {}", pairs.len());
}

#[test]
fn one_expression_twice_in_a_message_sends_one_value_twice() {
    let project = beat_loop(&[("m1", "/{pick(0..999)}/id {pick(0..999)}")], &[("m1", 0)]);
    let sent = a_minute_of(project);
    assert!(sent.len() >= 100);
    for (_, _, address, args) in &sent {
        assert_eq!(
            part(address, "/out/track/", "/id"),
            int(&args[0]).to_string()
        );
    }
}

#[test]
fn two_lanes_shuffling_one_set_on_one_beat_stay_in_step() {
    let project = beat_loop(
        &[("m1", "/{shuffle(0..7)}/a"), ("m2", "/{shuffle(0..7)}/b")],
        &[("m1", 0), ("m2", 0)],
    );
    let sent = a_minute_of(project);
    let (a, b) = (boxes(&sent, "/a"), boxes(&sent, "/b"));
    assert!(a.len() >= 100);
    assert_eq!(a, b);
    assert_shuffled("m1", &a.into_values().collect::<Vec<_>>(), 8);
}

/// The last address part (or the first argument) of each send whose address ends with `suffix`.
fn stepped(sent: &[(Instant, TrackId, String, Vec<OscType>)], suffix: &str) -> Vec<String> {
    sent.iter()
        .filter(|(_, _, address, _)| address.ends_with(suffix))
        .map(|(_, _, address, args)| match args.first() {
            Some(OscType::Int(value)) => value.to_string(),
            Some(OscType::String(value)) => value.clone(),
            _ => address
                .trim_end_matches(suffix)
                .rsplit('/')
                .next()
                .unwrap()
                .to_owned(),
        })
        .collect()
}

/// `values` repeated over `n` sends.
fn cycled(values: &[&str], n: usize) -> Vec<String> {
    values
        .iter()
        .cycle()
        .take(n)
        .map(|v| v.to_string())
        .collect()
}

#[test]
fn a_step_sends_its_set_in_the_order_typed_and_wraps_at_the_end() {
    for (text, suffix, order) in [
        ("/{step(0..2)}/id", "/id", &["0", "1", "2"][..]),
        ("/cue {step(a, b, c, d)}", "/cue", &["a", "b", "c", "d"]),
        // A range typed high to low walks down.
        ("/{step(3..0)}/id", "/id", &["3", "2", "1", "0"]),
        ("/x {step(10..8, 0)}", "/x", &["10", "9", "8", "0"]),
    ] {
        let sent = stepped(
            &a_minute_of(beat_loop(&[("m1", text)], &[("m1", 0)])),
            suffix,
        );
        assert!(sent.len() >= 100, "{text}: {}", sent.len());
        assert_eq!(sent, cycled(order, sent.len()), "{text}");
    }
}

#[test]
fn a_step_may_repeat_values_to_ping_pong_or_stride() {
    for (text, order) in [
        (
            "/{step(0..3, 2..1)}/id",
            &["0", "1", "2", "3", "2", "1"][..],
        ),
        ("/{step(0, 4, 8, 12)}/id", &["0", "4", "8", "12"]),
        ("/{step(0, 0, 7, 0)}/id", &["0", "0", "7", "0"]),
    ] {
        let sent = stepped(
            &a_minute_of(beat_loop(&[("m1", text)], &[("m1", 0)])),
            "/id",
        );
        assert!(sent.len() >= 100, "{text}: {}", sent.len());
        assert_eq!(sent, cycled(order, sent.len()), "{text}");
    }
}

#[test]
fn a_step_s_count_runs_on_through_the_loop_s_wrap() {
    // Three values on a two-hit loop: the walk drifts against the loop, as a shuffle's count does.
    let project = beat_loop(&[("m1", "/{step(0..2)}/id")], &[("m1", 0), ("m1", 2)]);
    let sent = stepped(&a_minute_of(project), "/id");
    assert!(sent.len() >= 200, "{}", sent.len());
    assert_eq!(sent, cycled(&["0", "1", "2"], sent.len()));
}

#[test]
fn two_hits_of_a_step_on_one_beat_take_the_next_two_values() {
    let project = beat_loop(
        &[("m1", "/{step(0..4)}/id")],
        &[("m1", 0), ("m1", 0), ("m1", 2)],
    );
    let sent = stepped(&a_minute_of(project), "/id");
    assert!(sent.len() >= 300, "{}", sent.len());
    assert_eq!(sent, cycled(&["0", "1", "2", "3", "4"], sent.len()));
}

#[test]
fn a_relaunch_starts_a_step_again_from_its_first_value() {
    let project = beat_loop(&[("m1", "/{step(0..7)}/id")], &[("m1", 0)]);
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(project, Duration::from_secs(10)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    // The same clip launched again on beat 5 cuts the first voice off there.
    planner
        .launch_at(TRACK, 0, BeatTime::from_beats(5).unwrap())
        .unwrap();
    let sent = stepped(&sends(&planner.plan(&clock, start)), "/id");
    assert!(sent.len() >= 12, "{}", sent.len());
    let mut expected = cycled(&["0", "1", "2", "3", "4"], 5);
    expected.extend(cycled(
        &["0", "1", "2", "3", "4", "5", "6", "7"],
        sent.len() - 5,
    ));
    assert_eq!(sent, expected);
}

#[test]
fn same_spelled_steps_on_lanes_with_different_rhythms_count_apart() {
    // A step counts its own lane's hits, as a shuffle does (decided 2026-12-16), so on the
    // sixteenth both lanes hit (2), m1 has reached its third value and m2 its second.
    let project = beat_loop(
        &[("m1", "/{step(0..3)}/a"), ("m2", "/{step(0..3)}/b")],
        &[
            ("m1", 0),
            ("m1", 1),
            ("m1", 2),
            ("m1", 3),
            ("m2", 0),
            ("m2", 2),
        ],
    );
    let sent = a_minute_of(project);
    let (a, b) = (stepped(&sent, "/a"), stepped(&sent, "/b"));
    assert!(a.len() >= 400 && b.len() >= 200, "{} {}", a.len(), b.len());
    assert_eq!(a, cycled(&["0", "1", "2", "3"], a.len()));
    assert_eq!(b, cycled(&["0", "1", "2", "3"], b.len()));
    assert_eq!((&a[2], &b[1]), (&"2".to_owned(), &"1".to_owned()));
}

#[test]
fn a_step_replays_from_load_and_through_a_rebuilt_look_ahead() {
    // Two step spellings in one message read the same lane count: the address walks six
    // values, the argument two.
    let base = beat_loop(
        &[("m2", "/other"), ("m1", "/{step(0..5)}/id {step(0, 1)}")],
        &[("m2", 1), ("m1", 0), ("m1", 2)],
    );
    let sent = values(&played(base.clone()), "/id");
    assert!(sent.len() >= 16, "{}", sent.len());
    let expected: Vec<String> = (0..sent.len())
        .map(|k| format!("/out/track/{}/id [Int({})]", k % 6, k % 2))
        .collect();
    assert_eq!(sent, expected);

    let loaded = through_the_file(&base);
    assert_eq!(loaded, base);
    assert_eq!(values(&played(loaded), "/id"), sent);
    let (start, clock, planner) = rig(base);
    assert_eq!(values(&sends(&planner.plan(&clock, start)), "/id"), sent);
    assert_eq!(values(&sends(&planner.plan(&clock, start)), "/id"), sent);
}
