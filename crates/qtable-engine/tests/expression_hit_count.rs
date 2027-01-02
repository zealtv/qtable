//! `hit.n` (decided 2026-12-21, built 2026-12-22): an Int, how many hits of its lane have played since
//! the launch, counting from 0. It is the count `shuffle` and `step` use: it runs on through every
//! loop pass, starts again at each launch, and counts stacked hits on. It sits in arithmetic and in an
//! address, bounded from 0 up, so `/{hit.n % 8}/on` reaches boxes 0 to 7.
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

fn address(text: &str) -> Expression {
    Expression::parse(text, Place::Address).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn refused(text: &str, place: Place) -> String {
    match Expression::parse(text, place) {
        Ok(expression) => panic!("{text} parsed: {expression:?}"),
        Err(error) => error.0,
    }
}

fn at(count: u64) -> Draw {
    Draw {
        seed: 99,
        session: 5,
        voice: 1,
        beat: BeatTime(count * 480),
        tie: 0,
        count,
        time: Default::default(),
        row: Default::default(),
    }
}

#[test]
fn hit_n_is_the_count_as_an_int_that_sits_in_arithmetic() {
    let n = argument("hit.n");
    assert_eq!(n.gives(), Gives::Int);
    assert!(n.counts_hits());
    assert_eq!(n.summary(), Summary::HitCount);
    for count in [0, 1, 7, 1000] {
        assert_eq!(n.evaluate(&at(count)), Some(OscArgument::Int(count as i32)));
    }
    // Past the largest Int it holds there.
    assert_eq!(
        n.evaluate(&at(u64::from(u32::MAX))),
        Some(OscArgument::Int(i32::MAX))
    );
    for (text, count, sent) in [
        ("hit.n + 1", 4, OscArgument::Int(5)),
        ("hit.n+1", 4, OscArgument::Int(5)),
        ("hit.n%8", 13, OscArgument::Int(5)),
        ("hit.n -1", 4, OscArgument::Int(3)),
        ("hit.n * 0.5", 3, OscArgument::Float(1.5)),
        ("clamp(hit.n * 0.1, 0, 1)", 30, OscArgument::Float(1.0)),
        ("step(0..3) + hit.n", 2, OscArgument::Int(4)),
        ("pick(hit.n, hit.n)", 6, OscArgument::Int(6)),
    ] {
        let expression = argument(text);
        assert!(expression.counts_hits(), "{text}");
        assert_eq!(expression.evaluate(&at(count)), Some(sent), "{text}");
    }
    assert_eq!(
        argument("hit.n % 8").reach(),
        Some(Reach::Int { low: 0, high: 7 })
    );
    assert_eq!(
        argument("hit.n + 1").reach(),
        Some(Reach::Int {
            low: 1,
            high: i32::MAX
        })
    );
    // The count of a run of numbers stays a count: nothing is worked out once when typed.
    assert_eq!(
        argument("hit.n * 0 + 1").evaluate(&at(9)),
        Some(OscArgument::Int(1))
    );
    assert!(!argument("pick(0..3) + 1").counts_hits());
}

#[test]
fn hit_n_passes_the_address_check_where_it_stays_whole_and_from_0() {
    let boxes = address("hit.n % 8");
    let parts: Vec<String> = (0..10)
        .map(|count| {
            let mut part = String::new();
            boxes.write_to(&mut part, &at(count), &qtable_engine::model::no_references);
            part
        })
        .collect();
    assert_eq!(parts, ["0", "1", "2", "3", "4", "5", "6", "7", "0", "1"]);
    address("hit.n");
    address("hit.n + 1");
    assert_eq!(
        refused("hit.n - 1", Place::Address),
        "an address can't take -1, which hit.n - 1 can reach; write max(0, hit.n - 1)"
    );
    assert_eq!(
        refused("hit.n / 2", Place::Address),
        "an address takes a whole number, and hit.n / 2 gives a Float; write round(hit.n / 2)"
    );
    assert_eq!(
        refused("8 % hit.n", Place::Address),
        "an address needs a value at every send, and hit.n can be 0: % 0 has none"
    );
}

#[test]
fn hit_has_one_read() {
    assert_eq!(
        refused("hit.count", Place::Argument),
        "hit.count isn't a read; hit has one, hit.n; to send it as text, type hit.count without braces"
    );
    assert_eq!(
        refused("hit.n-1", Place::Argument),
        "hit.n-1 isn't a read; to subtract, write hit.n - 1"
    );
    assert_eq!(
        refused("pick(0, hit.wav)", Place::Argument),
        "hit.wav isn't a read; hit has one, hit.n; quote a name to send it as text: \"hit.wav\""
    );
    assert_eq!(
        refused("hit.n.x + 1", Place::Argument),
        "hit.n.x isn't a read; hit has one, hit.n"
    );
    // The other kept scopes still say so.
    assert!(
        refused("track.n", Place::Argument).starts_with("track. is kept for reads"),
        "{}",
        refused("track.n", Place::Argument)
    );
}

// ---------------------------------------------------------------------------------------------
// Through the planner.

fn key(k: &str) -> MessageKey {
    MessageKey(k.into())
}

/// A looping one-beat clip with the lanes `lanes` (key, text) and the hits `hits` (key,
/// sixteenth), routed to an output under `/out`.
fn beat_loop(lanes: &[(&str, &str)], hits: &[(&str, u64)]) -> Project {
    let mut clip = Clip::new(
        ClipId(7),
        "Count",
        BeatTime::from_beats(1).unwrap(),
        LIVE_CLIP_PALETTE[0],
    )
    .unwrap();
    clip.lanes = lanes
        .iter()
        .map(|(k, text)| {
            Lane::Message(
                MessageLane::parse(key(k), text).unwrap_or_else(|e| panic!("{text}: {e}")),
            )
        })
        .collect();
    clip.events = hits
        .iter()
        .map(|(k, sixteenth)| Event {
            position: BeatTime(BeatTime::from_beats(1).unwrap().ticks() * sixteenth / 4),
            definition: HitRef::Message(key(k)),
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

/// What each send whose address ends with `suffix` carried, in order: its first Int argument, or
/// else the address part before the suffix.
fn counted(plan: &[DueEvent], suffix: &str) -> Vec<i32> {
    plan.iter()
        .filter_map(|event| match &event.action {
            PlannedAction::Send {
                packet: Some(OscPacket::Message(message)),
                ..
            } if message.addr.ends_with(suffix) => Some(match message.args.first() {
                Some(OscType::Int(value)) => *value,
                _ => message
                    .addr
                    .trim_end_matches(suffix)
                    .rsplit('/')
                    .next()
                    .unwrap()
                    .parse()
                    .unwrap(),
            }),
            _ => None,
        })
        .collect()
}

/// `seconds` of planned sends from a launch at beat 0, and from another at `relaunch` if given.
fn planned(project: Project, seconds: u64, relaunch: Option<u64>) -> Vec<DueEvent> {
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(project, Duration::from_secs(seconds)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    if let Some(beat) = relaunch {
        planner
            .launch_at(TRACK, 0, BeatTime::from_beats(beat).unwrap())
            .unwrap();
    }
    planner.plan(&clock, start)
}

#[test]
fn hit_n_runs_on_through_every_pass_of_the_loop() {
    // Two hits a pass: the count runs 0, 1, 2, 3 … across the wraps.
    let project = beat_loop(&[("m1", "/count {hit.n}")], &[("m1", 0), ("m1", 2)]);
    let sent = counted(&planned(project, 60, None), "/count");
    assert!(sent.len() >= 200, "{}", sent.len());
    assert_eq!(sent, (0..sent.len() as i32).collect::<Vec<_>>());
}

#[test]
fn hit_n_starts_again_at_each_launch() {
    let project = beat_loop(&[("m1", "/count {hit.n}")], &[("m1", 0)]);
    // The same clip launched again on beat 5 cuts the first voice off there.
    let sent = counted(&planned(project, 10, Some(5)), "/count");
    assert!(sent.len() >= 12, "{}", sent.len());
    let mut expected: Vec<i32> = (0..5).collect();
    expected.extend(0..(sent.len() - 5) as i32);
    assert_eq!(sent, expected);
}

#[test]
fn stacked_hits_count_on_and_each_lane_counts_its_own() {
    // Two hits of m1 stacked on one beat, and m2 hitting between them: m1 counts 0, 1, 2, 3 … with
    // m2's hits left out, and m2 counts its own.
    let project = beat_loop(
        &[("m1", "/{hit.n % 8}/on"), ("m2", "/other {hit.n}")],
        &[("m1", 0), ("m1", 0), ("m2", 1)],
    );
    let plan = planned(project, 30, None);
    let boxes = counted(&plan, "/on");
    assert!(boxes.len() >= 100, "{}", boxes.len());
    assert_eq!(
        boxes,
        (0..boxes.len() as i32).map(|n| n % 8).collect::<Vec<_>>()
    );
    let other = counted(&plan, "/other");
    assert_eq!(other, (0..other.len() as i32).collect::<Vec<_>>());
}
