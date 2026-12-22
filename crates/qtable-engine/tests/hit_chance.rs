//! A hit's chance: whether it fires each time its turn comes, as Live's per-note chance does,
//! drawn as a `pick` is, and stored from format 29.
use qtable_engine::clock::{InternalClock, TempoClock};
use qtable_engine::file;
use qtable_engine::model::*;
use qtable_engine::scheduler::{DueEvent, PlannedAction, Planner};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

const TRACK: TrackId = TrackId(1);
const OUT: TrackId = TrackId(201);
const SECOND: TrackId = TrackId(202);

fn lane(key: &str) -> HitRef {
    HitRef::Message(MessageKey(key.into()))
}

/// A looping one-bar clip with a sixteenth on each of `keys`' lanes, each hit at `chance`.
fn project(keys: &[&str], chance: u8) -> Project {
    let mut clip = Clip::new(ClipId(7), "Chance", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    for key in keys {
        clip.lanes.push(Lane::Message(
            MessageLane::parse(MessageKey((*key).into()), &format!("/{key}")).unwrap(),
        ));
        clip.events.extend((0..16).map(|step| Event {
            position: BeatTime(step * 240),
            definition: lane(key),
            arguments: vec![],
            variables: Default::default(),
            chance: Chance::new(chance).unwrap(),
        }));
    }
    let mut track = Track::new(TRACK, "Track", 1);
    track.route = Route::single(OUT);
    track.slots[0].clip = Some(clip);
    Project {
        tracks: vec![track],
        outputs: vec![Track::new_output(OUT, "Out", "127.0.0.1", 9000)],
        scenes: vec![Scene::new(SceneId(1), "Scene")],
        random_seed: 7,
        ..Project::default()
    }
}

/// What a planned hit did: when, to which output, on which lane's address, and whether it fired.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Hit {
    at: Duration,
    output: TrackId,
    address: Option<String>,
}

fn hits(events: &[DueEvent], start: Instant) -> Vec<Hit> {
    events
        .iter()
        .filter_map(|event| match &event.action {
            PlannedAction::Send { output, packet, .. } => Some(Hit {
                at: event.at - start,
                output: *output,
                address: packet.as_ref().map(|packet| match packet {
                    rosc::OscPacket::Message(message) => message.addr.clone(),
                    rosc::OscPacket::Bundle(_) => panic!("one line, one message"),
                }),
            }),
            _ => None,
        })
        .collect()
}

/// Every hit planned over `bars` bars of playback at 120 BPM, in look-ahead windows that are
/// consumed as they pass.
fn play(project: Project, bars: u32) -> Vec<Hit> {
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(project, Duration::from_secs(2)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    let mut all = Vec::new();
    // A bar lasts two seconds at 120 BPM: one look-ahead window each.
    for bar in 0..bars {
        let now = start + Duration::from_secs(2 * u64::from(bar));
        let plan: Vec<_> = planner
            .plan(&clock, now)
            .into_iter()
            .filter(|event| event.at < start + Duration::from_secs(2 * u64::from(bar + 1)))
            .collect();
        for event in &plan {
            planner.consume(event);
        }
        all.extend(hits(&plan, start));
    }
    all
}

fn fired(hits: &[Hit]) -> usize {
    hits.iter().filter(|hit| hit.address.is_some()).count()
}

#[test]
fn a_hit_at_100_always_fires_at_0_never_and_is_consumed_on_time_either_way() {
    let always = play(project(&["a"], 100), 4);
    assert_eq!(always.len(), 64);
    assert_eq!(fired(&always), 64);
    let never = play(project(&["a"], 0), 4);
    // The voice keeps its place: every hit is planned and consumed at its time, and sends nothing.
    assert_eq!(never.len(), 64);
    assert_eq!(fired(&never), 0);
    let times = |hits: &[Hit]| hits.iter().map(|hit| hit.at).collect::<Vec<_>>();
    assert_eq!(times(&always), times(&never));
}

#[test]
fn a_hit_fires_about_as_often_as_its_chance_says() {
    // 50 bars of sixteenths: 800 hits a lane.
    for chance in [10, 25, 50, 90] {
        let played = play(project(&["a"], chance), 50);
        assert_eq!(played.len(), 800);
        let rate = fired(&played) as f64 / 800.0;
        let expected = f64::from(chance) / 100.0;
        assert!(
            (rate - expected).abs() < 0.06,
            "chance {chance}: fired {rate:.3} of the hits"
        );
    }
}

#[test]
fn every_pass_draws_afresh_and_the_same_set_draws_the_same_hits_again() {
    let played = play(project(&["a"], 50), 16);
    // Each pass of the bar fires its own pattern: one per pass, sixteen hits each.
    let passes: BTreeSet<Vec<bool>> = played
        .chunks(16)
        .map(|pass| pass.iter().map(|hit| hit.address.is_some()).collect())
        .collect();
    assert!(passes.len() > 8, "{} patterns in 16 passes", passes.len());
    // The draw is the set's: a planner started afresh (a new session seed) fires the same hits,
    // and another seed fires others.
    assert_eq!(play(project(&["a"], 50), 16), played);
    let mut reseeded = project(&["a"], 50);
    reseeded.random_seed = 8;
    assert_ne!(play(reseeded, 16), played);
}

#[test]
fn every_output_and_every_rebuilt_look_ahead_skip_the_same_hits() {
    let mut set = project(&["a"], 50);
    set.outputs
        .push(Track::new_output(SECOND, "Second", "127.0.0.1", 9001));
    set[TRACK].route = Route::Outputs(vec![OUT, SECOND]);
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(set, Duration::from_secs(8)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    let first = hits(&planner.plan(&clock, start), start);
    // Planned again, unconsumed, the look-ahead gives the same answer.
    for _ in 0..10 {
        assert_eq!(hits(&planner.plan(&clock, start), start), first);
    }
    // Four bars: the window's end holds the fifth bar's first hit too.
    let on = |output: TrackId| {
        first
            .iter()
            .filter(|hit| hit.output == output && hit.at < Duration::from_secs(8))
            .map(|hit| (hit.at, hit.address.is_some()))
            .collect::<Vec<_>>()
    };
    assert_eq!(on(OUT).len(), 64);
    assert_eq!(on(OUT), on(SECOND));
    let count = on(OUT).iter().filter(|(_, fired)| *fired).count();
    assert!((16..48).contains(&count), "{count} of 64 fired");
}

#[test]
fn two_lanes_hitting_together_draw_apart() {
    let played = play(project(&["a", "b"], 50), 8);
    let pattern = |address: &str| {
        let mut on: Vec<_> = played
            .iter()
            .filter(|hit| hit.address.as_deref() == Some(address))
            .map(|hit| hit.at)
            .collect();
        on.sort();
        on
    };
    let (a, b) = (pattern("/a"), pattern("/b"));
    assert!(!a.is_empty() && !b.is_empty());
    assert_ne!(a, b, "two lanes on the same beats fire their own hits");
}

#[test]
fn a_device_event_hit_has_a_chance_too() {
    let mut set = project(&[], 100);
    let hit = set
        .hit(
            TRACK,
            BeatTime::ZERO,
            OscAddress::Relative("/target".into()),
            vec![OscArgument::Int(1)],
        )
        .unwrap();
    let clip = set[TRACK].slots[0].clip.as_mut().unwrap();
    clip.events = (0..16)
        .map(|step| Event {
            position: BeatTime(step * 240),
            chance: Chance::NEVER,
            ..hit.clone()
        })
        .collect();
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut planner = Planner::new(set, Duration::from_secs(2)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    let plan = planner.plan(&clock, start);
    let sends: Vec<_> = plan
        .iter()
        .filter_map(|event| match &event.action {
            PlannedAction::Send {
                packet,
                switch,
                follows,
                refers,
                ..
            } => Some((
                packet.is_none(),
                switch.is_none(),
                follows.is_none(),
                refers.is_none(),
            )),
            _ => None,
        })
        .collect();
    assert!(sends.len() >= 16);
    // Passed over, a Surface's hit sends nothing and asks no Device On.
    assert!(
        sends
            .iter()
            .all(|&skipped| skipped == (true, true, true, true))
    );
}

#[test]
fn a_chance_is_stored_on_the_hit_and_left_out_at_100() {
    let mut set = project(&["a"], 100);
    let clip = set[TRACK].slots[0].clip.as_mut().unwrap();
    clip.events[1].chance = Chance::new(25).unwrap();
    clip.events[2].chance = Chance::NEVER;
    let scratch = std::env::temp_dir().join(format!("qtable-hit-chance-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).unwrap();
    let path = scratch.join("set.ron");
    file::save(&path, &set).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.matches("chance: 25").count(), 1, "{text}");
    assert_eq!(text.matches("chance: 0").count(), 1, "{text}");
    // Fourteen hits at 100 store as they did before chance.
    assert_eq!(text.matches("chance:").count(), 2, "{text}");
    let loaded = file::load(&path).unwrap();
    assert_eq!(loaded, set);

    // Above 100 is refused, never clamped.
    let refused = text.replacen("chance: 25", "chance: 101", 1);
    std::fs::write(&path, refused).unwrap();
    let error = file::load(&path).unwrap_err().to_string();
    assert!(
        error.contains("a hit's chance is a percentage from 0 to 100"),
        "{error}"
    );
    let _ = std::fs::remove_dir_all(scratch);
}

#[test]
fn a_chance_is_a_percentage_from_0_to_100() {
    assert_eq!(Chance::default(), Chance::ALWAYS);
    assert_eq!(Chance::ALWAYS.percent(), 100);
    assert_eq!(Chance::NEVER.percent(), 0);
    assert_eq!(Chance::new(37).unwrap().percent(), 37);
    assert!(Chance::new(101).is_err());
}
