//! The time reads (decided 2026-12-21, built 2026-12-22): `clip.phase`, `clip.beat`, `set.beat`
//! and `set.tempo`, each a Float worked out when a send is planned. The first three follow from
//! where the hit sits on the timeline, so look-ahead gets the same number however often it plans
//! the hit; `set.tempo` is the clock's tempo at the hit's beat.
use qtable_engine::clock::{InternalClock, TempoClock};
use qtable_engine::model::*;
use qtable_engine::scheduler::{DueEvent, PlannedAction, Planner};
use rosc::{OscPacket, OscType};
use std::time::{Duration, Instant};

const TRACK: TrackId = TrackId(1);
const OUT: TrackId = TrackId(201);

fn argument(text: &str) -> Expression {
    Expression::parse(text, Place::Argument).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn refused(text: &str, place: Place) -> String {
    match Expression::parse(text, place) {
        Ok(expression) => panic!("{text} parsed: {expression:?}"),
        Err(error) => error.0,
    }
}

fn beats(n: f64) -> BeatTime {
    BeatTime((n * TICKS_PER_BEAT as f64) as u64)
}

/// A send at the set's beat `beat`, at `bpm`, played by a clip at `phase` and `clip_beat`.
fn at(beat: f64, bpm: f64, clip: Option<(f64, f64)>) -> Draw {
    Draw {
        seed: 99,
        session: 5,
        voice: 1,
        beat: beats(beat),
        tie: 0,
        count: 0,
        time: SendTime::at(
            beats(beat),
            bpm,
            clip.map(|(phase, beat)| ClipTime { phase, beat }),
        ),
        row: Default::default(),
    }
}

#[test]
fn each_time_read_is_a_float_worked_out_at_each_send() {
    let draw = at(10.0, 128.0, Some((0.25, 6.0)));
    for (read, text, value) in [
        (TimeRead::ClipPhase, "clip.phase", 0.25),
        (TimeRead::ClipBeat, "clip.beat", 6.0),
        (TimeRead::SetBeat, "set.beat", 10.0),
        (TimeRead::SetTempo, "set.tempo", 128.0),
    ] {
        let expression = argument(text);
        assert_eq!(expression.gives(), Gives::Float, "{text}");
        assert_eq!(expression.summary(), Summary::Time(read), "{text}");
        assert_eq!(read.text(), text);
        assert_eq!(expression.reads_clip(), read.reads_clip(), "{text}");
        assert!(!expression.counts_hits(), "{text}");
        assert_eq!(
            expression.evaluate(&draw),
            Some(OscArgument::Float(value)),
            "{text}"
        );
    }
    // In arithmetic and in calls, never worked out once when typed.
    for (text, sent) in [
        ("60000 / set.tempo", 468.75),
        ("set.tempo / 60", 128.0 / 60.0),
        ("sin(clip.phase)", 1.0),
        ("clip.beat / 4", 1.5),
        ("set.beat - clip.beat", 4.0),
        ("mix(0.2, 0.8, clip.phase)", 0.35),
        ("clip.phase+0.5", 0.75),
    ] {
        assert_eq!(
            argument(text).evaluate(&draw),
            Some(OscArgument::Float(sent as f32)),
            "{text}"
        );
    }
    assert_eq!(
        argument("60000 / set.tempo").evaluate(&at(0.0, 120.0, None)),
        Some(OscArgument::Float(500.0)),
        "one beat in milliseconds at 120"
    );
    assert_eq!(
        argument("sin(clip.phase)").reach(),
        Some(Reach::Float {
            low: -1.0,
            high: 1.0
        })
    );
    assert_eq!(
        argument("clip.phase * 8").reach(),
        Some(Reach::Float {
            low: 0.0,
            high: 8.0
        })
    );
    assert!(argument("round(clip.phase * 8)").reads_clip());
    assert!(!argument("set.beat + set.tempo").reads_clip());
}

#[test]
fn a_clip_read_has_no_value_where_no_clip_plays() {
    let none = at(3.0, 120.0, None);
    for text in [
        "clip.phase",
        "clip.beat",
        "sin(clip.phase)",
        "pick(clip.beat, 1)",
    ] {
        assert_eq!(argument(text).evaluate(&none), None, "{text}");
    }
    assert_eq!(
        argument("set.beat").evaluate(&none),
        Some(OscArgument::Float(3.0))
    );
    assert_eq!(
        argument("set.tempo").evaluate(&none),
        Some(OscArgument::Float(120.0))
    );
}

#[test]
fn a_time_read_sits_in_an_address_once_rounded() {
    let address = |text: &str| {
        Expression::parse(text, Place::Address).unwrap_or_else(|e| panic!("{text}: {e}"))
    };
    let boxes = address("round(3.5 + 3.5 * sin(clip.phase))");
    assert_eq!(boxes.reach(), Some(Reach::Int { low: 0, high: 7 }));
    let mut sent = String::new();
    boxes.write_to(
        &mut sent,
        &at(0.0, 120.0, Some((0.25, 0.0))),
        &qtable_engine::model::no_references,
    );
    assert_eq!(sent, "7");
    address("round(clip.beat) % 16");
    address("floor(set.beat)");
    assert_eq!(
        refused("clip.phase", Place::Address),
        "an address takes a whole number, and clip.phase gives a Float; write round(clip.phase)"
    );
    // As one of a set's values too, where it would have sent a Float now and then.
    for read in ["clip.phase", "clip.beat", "set.beat", "set.tempo"] {
        assert_eq!(
            refused(&format!("pick(0, {read})"), Place::Address),
            format!(
                "an address takes a whole number, and {read} gives a Float; write round({read})"
            )
        );
        address(&format!("pick(0, round({read}))"));
    }
    address("pick(0, hit.n)");
}

#[test]
fn clip_and_set_have_these_reads_and_no_others() {
    for (text, said) in [
        (
            "clip.length",
            "clip.length isn't a read; clip has two, clip.phase and clip.beat",
        ),
        (
            "set.bpm",
            "set.bpm isn't a read; set has two, set.beat and set.tempo",
        ),
        (
            "clip.phase-1",
            "clip.phase-1 isn't a read; to subtract, write clip.phase - 1",
        ),
        (
            "set.tempo-10",
            "set.tempo-10 isn't a read; to subtract, write set.tempo - 10",
        ),
    ] {
        assert_eq!(
            refused(&format!("{text} + 1"), Place::Argument),
            said,
            "{text}"
        );
    }
    assert_eq!(
        refused("pick(clip.name, b)", Place::Argument),
        "clip.name isn't a read; clip has two, clip.phase and clip.beat; quote a name to send it \
         as text: \"clip.name\""
    );
}

#[test]
fn a_phase_counts_over_the_loop_brace_and_is_the_same_on_every_pass() {
    // A 16-beat clip looping over beats 4 to 8.
    let region = |looping| region::Region {
        start: beats(0.0),
        end: beats(16.0),
        loop_start: beats(4.0),
        loop_end: beats(8.0),
        looping,
    };
    let phase = |looping, position| ClipTime::at(region(looping), beats(position), 0).phase;
    assert_eq!(phase(true, 4.0), 0.0);
    assert_eq!(phase(true, 6.0), 0.5);
    assert_eq!(phase(true, 7.0), 0.75);
    // Before the brace, an intro from Start takes its place in the loop's cycle.
    assert_eq!(phase(true, 2.0), 0.5);
    assert_eq!(phase(true, 0.0), 0.0);
    // Loop off: from Start to End.
    assert_eq!(phase(false, 4.0), 0.25);
    assert_eq!(phase(false, 12.0), 0.75);
    assert_eq!(ClipTime::at(region(true), beats(5.0), 9600).beat, 10.0);
}

// ---------------------------------------------------------------------------------------------
// Through the planner.

fn key() -> MessageKey {
    MessageKey("t".into())
}

/// A clip `length` beats long with one lane sending `text`, hit at each of `hits` (beats),
/// routed to an output under `/out`.
fn clip_of(length: u64, text: &str, hits: &[f64]) -> Project {
    let mut clip = Clip::new(
        ClipId(7),
        "Time",
        BeatTime::from_beats(length).unwrap(),
        LIVE_CLIP_PALETTE[0],
    )
    .unwrap();
    clip.lanes = vec![Lane::Message(
        MessageLane::parse(key(), text).unwrap_or_else(|e| panic!("{text}: {e}")),
    )];
    clip.events = hits
        .iter()
        .map(|beat| Event {
            position: beats(*beat),
            definition: HitRef::Message(key()),
            arguments: vec![],
            variables: Default::default(),
            chance: Default::default(),
        })
        .collect();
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

/// Every send's Float arguments, in order.
fn floats(plan: &[DueEvent]) -> Vec<Vec<f32>> {
    plan.iter()
        .filter_map(|event| match &event.action {
            PlannedAction::Send {
                packet: Some(OscPacket::Message(message)),
                ..
            } => Some(
                message
                    .args
                    .iter()
                    .map(|arg| match arg {
                        OscType::Float(value) => *value,
                        other => panic!("{other:?}"),
                    })
                    .collect(),
            ),
            _ => None,
        })
        .collect()
}

const ALL: &str = "/t {clip.phase} {clip.beat} {set.beat} {set.tempo}";

/// `horizon` of planned sends from a launch at `launch` beats.
fn planned(project: Project, horizon: Duration, launch: u64) -> Vec<DueEvent> {
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(project, horizon).unwrap();
    planner
        .launch_at(TRACK, 0, BeatTime::from_beats(launch).unwrap())
        .unwrap();
    planner.plan(&clock, start)
}

#[test]
fn a_clip_s_hits_read_where_they_sit_across_the_loop_wraps() {
    // A one-bar loop hit on each beat, launched on beat 2 at 120: the phase repeats each pass, the
    // clip's beat runs on through the wraps, and the set's beat is two ahead of it.
    let plan = planned(
        clip_of(4, ALL, &[0.0, 1.0, 2.0, 3.0]),
        Duration::from_secs(5),
        2,
    );
    let sent = floats(&plan);
    assert!(sent.len() >= 8, "{}", sent.len());
    for (n, values) in sent.iter().enumerate() {
        let n = n as f32;
        assert_eq!(values, &[(n % 4.0) / 4.0, n, n + 2.0, 120.0], "hit {n}");
    }
}

#[test]
fn a_loop_brace_shorter_than_the_clip_reads_its_own_cycle() {
    // Four beats with Loop over beats 1 to 3: the first pass plays from Start, then the brace
    // repeats. The hit at 0 sits half a cycle before the brace.
    let mut project = clip_of(4, ALL, &[0.0, 1.0, 2.0, 3.0]);
    let clip = project.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.loop_start = beats(1.0);
    clip.loop_end = beats(3.0);
    let sent = floats(&planned(project, Duration::from_secs(4), 0));
    let phases: Vec<f32> = sent.iter().map(|values| values[0]).collect();
    let clip_beats: Vec<f32> = sent.iter().map(|values| values[1]).collect();
    assert!(sent.len() >= 7, "{}", sent.len());
    assert_eq!(phases[..7], [0.5, 0.0, 0.5, 0.0, 0.5, 0.0, 0.5]);
    assert_eq!(clip_beats[..7], [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
}

#[test]
fn look_ahead_gets_the_same_values_however_often_it_plans_a_hit() {
    let project = clip_of(4, ALL, &[0.0, 0.5, 1.75, 3.0]);
    let long = floats(&planned(project.clone(), Duration::from_secs(6), 0));
    let again = floats(&planned(project.clone(), Duration::from_secs(6), 0));
    let short = floats(&planned(project, Duration::from_secs(2), 0));
    assert_eq!(long, again);
    assert!(short.len() < long.len());
    assert_eq!(short[..], long[..short.len()]);
}

#[test]
fn set_tempo_follows_a_change_made_by_hand() {
    // Planned at 120, then the tempo changes a quarter of a second in: what is planned again from
    // there carries the new tempo, and the beats run on unbroken.
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let project = clip_of(4, "/t {set.beat} {set.tempo}", &[0.0, 1.0, 2.0, 3.0]);
    let mut planner = Planner::new(project, Duration::from_secs(3)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    let before = floats(&planner.plan(&clock, start));
    assert!(before.iter().all(|values| values[1] == 120.0), "{before:?}");
    let change = start + Duration::from_millis(250);
    assert!(planner.set_tempo(&mut clock, Tempo::new(150.0).unwrap(), change));
    let after = floats(&planner.plan(&clock, change));
    let later: Vec<_> = after.iter().filter(|values| values[0] >= 1.0).collect();
    assert!(later.len() >= 3, "{after:?}");
    assert!(later.iter().all(|values| values[1] == 150.0), "{after:?}");
}

// ---------------------------------------------------------------------------------------------
// `ms`, `sec` and `beats` (decided 2026-12-21): musical time turned into clock time, or back, at
// the send's tempo, as `set.tempo` reads it.

#[test]
fn ms_sec_and_beats_turn_beats_into_clock_time_at_the_send_s_tempo() {
    for (bpm, text, value) in [
        (120.0, "ms(1)", 500.0),
        (120.0, "ms(0.75)", 375.0),
        (120.0, "sec(4)", 2.0),
        (120.0, "beats(250)", 0.5),
        (128.0, "ms(1)", 468.75),
        (128.0, "sec(0.5)", 0.234375),
        (128.0, "beats(468.75)", 1.0),
        (90.0, "ms(1)", 60_000.0 / 90.0),
        (90.0, "beats(1000)", 1.5),
        (90.0, "ms(0)", 0.0),
        (120.0, "ms(true)", 500.0),
        (120.0, "ms(1) * 2", 1000.0),
        (120.0, "beats(ms(3))", 3.0),
        (120.0, "ms(clip.beat)", 3000.0),
        (120.0, "ms(1 / 3)", 500.0 / 3.0),
    ] {
        let expression = argument(text);
        assert_eq!(expression.gives(), Gives::Float, "{text}");
        assert_eq!(
            expression.evaluate(&at(0.0, bpm, Some((0.0, 6.0)))),
            Some(OscArgument::Float(value as f32)),
            "{text} at {bpm}"
        );
    }
    // Never worked out once when typed: one expression follows the tempo send by send.
    let dotted_eighth = argument("ms(0.75)");
    let sent: Vec<_> = [60.0, 120.0, 150.0]
        .map(|bpm| dotted_eighth.evaluate(&at(0.0, bpm, None)))
        .into();
    assert_eq!(
        sent,
        [750.0, 375.0, 300.0].map(|ms| Some(OscArgument::Float(ms)))
    );
    // A count below 0 has no value, so the send says so and sends nothing; one that can only be
    // below 0 is refused when typed.
    for text in [
        "ms(clip.beat - 10)",
        "sec(clip.beat - 10)",
        "beats(clip.beat - 10)",
    ] {
        assert_eq!(
            argument(text).evaluate(&at(0.0, 120.0, Some((0.0, 6.0)))),
            None,
            "{text}"
        );
    }
    for (text, error) in [
        ("ms(-1)", "ms(-1) has no value: a length can't be below 0"),
        (
            "sec(0 - 0.5)",
            "sec(0 - 0.5) has no value: a length can't be below 0",
        ),
        (
            "beats(pick(-250..-1))",
            "beats(pick(-250..-1)) has no value: a length can't be below 0",
        ),
        ("ms()", "ms takes one number, a count of beats: ms(0.75)"),
        (
            "sec(1, 2)",
            "sec takes one number, a count of beats: sec(0.75)",
        ),
        (
            "beats()",
            "beats takes one number, milliseconds: beats(250)",
        ),
        ("ms(fast)", "ms takes numbers, and fast is text"),
        ("truems(1)", "ms draws nothing, so it has no true form"),
    ] {
        assert_eq!(refused(text, Place::Argument), error, "{text}");
    }
    // Without its brackets each is a name, as `pi` is.
    assert_eq!(argument("pick(ms, sec, beats)").gives(), Gives::String);
}

#[test]
fn ms_sec_and_beats_sit_in_an_address_only_where_the_range_rule_shows_them_safe() {
    // A set's tempo is any above 0, so a count of more than 0 beats has no longest length.
    for (text, error) in [
        (
            "round(ms(1))",
            "an address needs a value at every send, and round(ms(1)) may have none",
        ),
        (
            "round(clamp(sec(4), 0, 10))",
            "an address needs a value at every send, and round(clamp(sec(4), 0, 10)) may have none",
        ),
        // More than a minute could pass the largest Float at the top tempo.
        (
            "round(beats(60001))",
            "an address needs a value at every send, and round(beats(60001)) may have none",
        ),
        (
            "round(ms(clip.beat - 1))",
            "an address needs a value at every send, and round(ms(clip.beat - 1)) may have none",
        ),
        (
            "ms(0)",
            "an address takes a whole number, and ms(0) gives a Float; write round(ms(0))",
        ),
    ] {
        assert_eq!(refused(text, Place::Address), error, "{text}");
    }
    let zero = Expression::parse("round(ms(0))", Place::Address).unwrap();
    assert_eq!(zero.reach(), Some(Reach::Int { low: 0, high: 0 }));
    // A minute or less in beats always has a value, and never one below 0, as `set.tempo` does.
    for text in [
        "round(set.tempo)",
        "round(beats(250))",
        "round(beats(60000))",
    ] {
        let expression = Expression::parse(text, Place::Address).unwrap();
        assert_eq!(
            expression.reach(),
            Some(Reach::Int {
                low: 0,
                high: i32::MAX
            }),
            "{text}"
        );
    }
    // In an argument it is a Float with no top worth saying.
    assert_eq!(argument("ms(0.75)").reach(), Some(Reach::AnyFloat));
}

#[test]
fn ms_follows_the_tempo_at_each_hit_however_often_look_ahead_plans_it() {
    let project = clip_of(
        4,
        "/t {ms(1)} {sec(2)} {beats(1000)}",
        &[0.0, 0.5, 1.75, 3.0],
    );
    let long = floats(&planned(project.clone(), Duration::from_secs(6), 0));
    let again = floats(&planned(project.clone(), Duration::from_secs(6), 0));
    let short = floats(&planned(project, Duration::from_secs(2), 0));
    assert!(
        long.iter().all(|values| values == &[500.0, 1.0, 2.0]),
        "{long:?}"
    );
    assert_eq!(long, again);
    assert!(short.len() < long.len());
    assert_eq!(short[..], long[..short.len()]);
}

#[test]
fn ms_follows_a_tempo_change_made_by_hand() {
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let project = clip_of(
        4,
        "/t {set.beat} {ms(1)} {beats(1000)}",
        &[0.0, 1.0, 2.0, 3.0],
    );
    let mut planner = Planner::new(project, Duration::from_secs(3)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    let before = floats(&planner.plan(&clock, start));
    assert!(
        before.iter().all(|values| values[1..] == [500.0, 2.0]),
        "{before:?}"
    );
    let change = start + Duration::from_millis(250);
    assert!(planner.set_tempo(&mut clock, Tempo::new(150.0).unwrap(), change));
    let after = floats(&planner.plan(&clock, change));
    let later: Vec<_> = after.iter().filter(|values| values[0] >= 1.0).collect();
    assert!(later.len() >= 3, "{after:?}");
    assert!(
        later.iter().all(|values| values[1..] == [400.0, 2.5]),
        "{after:?}"
    );
}
