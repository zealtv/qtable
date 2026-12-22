//! The particle simulation through the synchronous driver: the same seed gives the same stream (a property, and a golden stream per motion mode,
//! recorded here and so identical on every platform), and the simulation keeps its own rules
//! (one property each, over random parameter timelines): points stay in bounds under each Edges
//! mode, ids are the offset plus the slot and unique, sizes are never negative, Start precedes a
//! point's first Update and End follows its last, Clear on ends every point once and then sends
//! nothing, and a still field sends at Keep-alive.
//!
//! Catch-up across a window and the smaller rules sit with the simulation, in `generator::particles`.
//! To record the goldens again after a change to the simulation, run with `QTABLE_BLESS=1`.
use proptest::prelude::*;
use qtable_engine::generator::driver::{Driver, Timeline};
use qtable_engine::generator::{Block, RunTime, StreamId};
use qtable_engine::model::{
    DeviceId, DeviceKind, FieldType, MessageTemplate, OscAddress, OscArgument, ParticleBounds,
    ParticleParameter as P, ParticleValues, ParticlesDevice, PointField, TemplateArgument, TrackId,
};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;

const STREAM: StreamId = StreamId {
    track: TrackId(1),
    device: DeviceId(1),
};
const UPDATE: usize = 0;
const START: usize = 1;
const END: usize = 2;

/// The device these tests drive: the defaults, with a Start template added so all three outputs
/// are on (Update 0, Start 1, End 2).
fn device(seed: u64, id_offset: i32, bounds: ParticleBounds) -> ParticlesDevice {
    let mut device = ParticlesDevice::default();
    device.settings.seed = seed;
    device.settings.id_offset = id_offset;
    device.settings.bounds = bounds;
    device.values = ParticleValues::for_bounds(&bounds);
    device.settings.start = Some(MessageTemplate {
        address: OscAddress::Relative("/start".into()),
        arguments: [
            PointField::Id,
            PointField::X,
            PointField::Y,
            PointField::Size,
        ]
        .into_iter()
        .map(TemplateArgument::point)
        .collect(),
    });
    device
}

fn initial(values: &ParticleValues) -> Vec<f64> {
    P::ALL
        .iter()
        .map(|parameter| values.get(*parameter))
        .collect()
}

fn ms(millis: u64) -> RunTime {
    RunTime(millis * 1_000_000)
}

fn run(device: &ParticlesDevice, timeline: &Timeline, until_ms: u64) -> Vec<Block> {
    let kind = DeviceKind::Particles(Box::new(device.clone()));
    let (mut driver, mut generator) = Driver::start(STREAM, &kind).expect("a generator");
    driver.run_until(generator.as_mut(), timeline, ms(until_ms))
}

// ---- A stream, read back ----

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Start,
    Update,
    End,
}

#[derive(Clone, Copy, Debug)]
struct Event {
    kind: Kind,
    /// The tick's time in run time, in nanoseconds.
    at: u64,
    id: i32,
    x: f32,
    y: f32,
    size: f32,
}

fn int(arg: &OscArgument) -> i32 {
    match arg {
        OscArgument::Int(v) => *v,
        other => panic!("expected an Int, got {other:?}"),
    }
}

fn float(arg: &OscArgument) -> f32 {
    match arg {
        OscArgument::Float(v) => *v,
        other => panic!("expected a Float, got {other:?}"),
    }
}

/// Every message of every block, as an event (the default Update `id x y size 1`, the Start
/// `id x y size`, the End `id`).
fn events(blocks: &[Block]) -> Vec<Event> {
    let mut out = Vec::new();
    for block in blocks {
        for message in &block.messages {
            let args = &message.args;
            let (kind, event) = match message.output as usize {
                UPDATE => (Kind::Update, true),
                START => (Kind::Start, true),
                END => (Kind::End, false),
                other => panic!("an undeclared output {other}"),
            };
            out.push(if event {
                Event {
                    kind,
                    at: block.at.0,
                    id: int(&args[0]),
                    x: float(&args[1]),
                    y: float(&args[2]),
                    size: float(&args[3]),
                }
            } else {
                Event {
                    kind,
                    at: block.at.0,
                    id: int(&args[0]),
                    x: 0.0,
                    y: 0.0,
                    size: 0.0,
                }
            });
        }
    }
    out
}

// ---- Random scenarios ----

/// A device and a parameter timeline, made from fractions so every value lies in its range.
#[derive(Clone, Debug)]
struct Scenario {
    seed: u64,
    id_offset: i32,
    bounds: ParticleBounds,
    start: Vec<f64>,
    /// (time in ms, parameter index, fraction of its range)
    changes: Vec<(u64, usize, f64)>,
    until_ms: u64,
}

fn value_at(parameter: P, bounds: &ParticleBounds, fraction: f64) -> f64 {
    let spec = parameter.spec(bounds);
    let value = spec.min + fraction * (spec.max - spec.min);
    match parameter.axis() {
        qtable_engine::model::Axis::Continuous => value,
        _ => value.round(),
    }
}

impl Scenario {
    fn device(&self) -> ParticlesDevice {
        let mut device = device(self.seed, self.id_offset, self.bounds);
        for (parameter, fraction) in P::ALL.iter().zip(&self.start) {
            device
                .values
                .set(*parameter, value_at(*parameter, &self.bounds, *fraction));
        }
        device
    }

    fn timeline(&self, device: &ParticlesDevice) -> Timeline {
        let mut timeline = Timeline::new(initial(&device.values));
        for (at, index, fraction) in &self.changes {
            let parameter = P::ALL[*index];
            timeline = timeline.set(
                ms(*at),
                parameter.index(),
                value_at(parameter, &self.bounds, *fraction),
            );
        }
        timeline
    }

    fn run(&self) -> (ParticlesDevice, Vec<Block>) {
        let device = self.device();
        let timeline = self.timeline(&device);
        let blocks = run(&device, &timeline, self.until_ms);
        (device, blocks)
    }
}

fn bounds() -> impl Strategy<Value = ParticleBounds> {
    (-50.0..50.0f64, 1.0..100.0f64, -50.0..50.0f64, 1.0..100.0f64).prop_map(|(x, w, y, h)| {
        ParticleBounds {
            x_min: x,
            x_max: x + w,
            y_min: y,
            y_max: y + h,
        }
    })
}

fn scenario() -> impl Strategy<Value = Scenario> {
    let random = proptest::collection::vec((0..2500u64, 0..P::ALL.len(), 0.0..=1.0f64), 0..10);
    // Points coming and going is what most rules are about: always change the Count a few
    // times, and turn Clear on or off now and then.
    let counts =
        proptest::collection::vec((0..2500u64, Just(P::Count.index()), 0.0..=1.0f64), 2..5);
    let clears =
        proptest::collection::vec((0..2500u64, Just(P::Clear.index()), 0.0..=1.0f64), 0..3);
    (
        any::<u64>(),
        0..1000i32,
        bounds(),
        proptest::collection::vec(0.0..=1.0f64, P::ALL.len()),
        (random, counts, clears),
        500..3000u64,
    )
        .prop_map(
            |(seed, id_offset, bounds, start, (random, counts, clears), until_ms)| Scenario {
                seed,
                id_offset,
                bounds,
                start,
                changes: random.into_iter().chain(counts).chain(clears).collect(),
                until_ms,
            },
        )
}

fn config() -> ProptestConfig {
    ProptestConfig {
        cases: 48,
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

// ---- The same seed gives the same stream ----

proptest! {
    #![proptest_config(config())]

    /// The blocks are a function of the seed, the values and the windows: a second run, on
    /// another thread, matches the first.
    #[test]
    fn driver_is_deterministic(scenario in scenario()) {
        let (_, first) = scenario.run();
        let second = std::thread::spawn(move || scenario.run().1).join().unwrap();
        prop_assert_eq!(first, second);
    }
}

#[test]
fn different_seeds_give_different_streams() {
    let at = |seed| {
        let device = device(seed, 0, ParticleBounds::default());
        run(&device, &Timeline::new(initial(&device.values)), 500)
    };
    assert_ne!(at(1), at(2));
}

/// The golden stream of each motion mode: three seconds of a scenario that raises and lowers the
/// count, turns Clear on and off and expands and shrinks points, as text.
fn golden_stream(motion: usize) -> String {
    let mut device = device(7, 100, ParticleBounds::default());
    device.values.motion = motion as f64;
    device.values.edges = [0.0, 1.0, 2.0, 0.0][motion];
    device.values.size_spread = 0.5;
    device.values.expand_in = 0.2;
    device.values.shrink_out = 0.3;
    let timeline = Timeline::new(initial(&device.values))
        .set(ms(1000), P::Count.index(), 5.0)
        .set(ms(1800), P::Count.index(), 2.0)
        .set(ms(2300), P::Clear.index(), 1.0)
        .set(ms(2900), P::Clear.index(), 0.0);
    let blocks = run(&device, &timeline, 3500);
    let mut text = String::new();
    for block in &blocks {
        for message in &block.messages {
            let name = ["update", "start", "end"][message.output as usize];
            write!(text, "{:>4} {:>10} {name}", block.tick, block.at.0).unwrap();
            for arg in &message.args {
                match arg {
                    OscArgument::Int(v) => write!(text, " {v}").unwrap(),
                    OscArgument::Float(v) => write!(text, " {v:?}").unwrap(),
                    other => write!(text, " {other:?}").unwrap(),
                }
            }
            text.push('\n');
        }
    }
    text
}

#[test]
fn golden_streams_match_for_every_motion_mode() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/particle-streams");
    let bless = std::env::var_os("QTABLE_BLESS").is_some();
    for (motion, name) in ["drift", "bounce", "orbit", "flock"]
        .into_iter()
        .enumerate()
    {
        let text = golden_stream(motion);
        assert!(
            text.lines().count() > 100,
            "{name}: the stream is too short"
        );
        let path = dir.join(format!("{name}.txt"));
        if bless {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&path, &text).unwrap();
        } else {
            let golden = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("{name}: no golden ({e}); run with QTABLE_BLESS=1"));
            assert!(
                golden == text,
                "{name}: the stream changed; if that is meant, run with QTABLE_BLESS=1"
            );
        }
    }
}

// ---- The simulation keeps its own rules ----

proptest! {
    #![proptest_config(config())]

    /// Under each Edges mode, with any motion, every position sent lies inside the bounds.
    #[test]
    fn points_stay_in_bounds(scenario in scenario(), edges in 0..3usize) {
        let mut scenario = scenario;
        // Pin Edges at the start and drop any change to it, so each mode is exercised whole.
        scenario.start[P::Edges.index()] = edges as f64 / 2.0;
        scenario.changes.retain(|change| change.1 != P::Edges.index());
        let (device, blocks) = scenario.run();
        let bounds = device.settings.bounds;
        let (x_min, x_max) = (bounds.x_min as f32, bounds.x_max as f32);
        let (y_min, y_max) = (bounds.y_min as f32, bounds.y_max as f32);
        for event in events(&blocks).iter().filter(|e| e.kind != Kind::End) {
            prop_assert!(
                (x_min..=x_max).contains(&event.x) && (y_min..=y_max).contains(&event.y),
                "({}, {}) outside {bounds:?} at {} ns", event.x, event.y, event.at
            );
        }
    }

    /// An id is the offset plus the slot: below the Count's reach, and no two points share one in
    /// a tick.
    #[test]
    fn ids_are_the_offset_plus_the_slot_and_unique(scenario in scenario()) {
        let (device, blocks) = scenario.run();
        let offset = device.settings.id_offset;
        for block in &blocks {
            let mut seen = HashMap::new();
            for message in block.messages.iter().filter(|m| m.output as usize == UPDATE) {
                let id = int(&message.args[0]);
                prop_assert!((offset..offset + 64).contains(&id), "id {id} for offset {offset}");
                prop_assert!(seen.insert(id, ()).is_none(), "id {id} twice in tick {}", block.tick);
            }
        }
        for event in events(&blocks) {
            prop_assert!((offset..offset + 64).contains(&event.id));
        }
    }

    /// No size sent is negative, whatever Size, Size Spread, Expand in and Shrink out do.
    #[test]
    fn sizes_are_never_negative(scenario in scenario()) {
        let (_, blocks) = scenario.run();
        for event in events(&blocks).iter().filter(|e| e.kind != Kind::End) {
            prop_assert!(event.size >= 0.0, "size {} at {} ns", event.size, event.at);
        }
    }

    /// Per id: a Start, then Updates, then an End, then nothing until the next Start. A point
    /// that never started never updates or ends; one that ended never updates again.
    #[test]
    fn start_precedes_the_first_update_and_end_follows_the_last(scenario in scenario()) {
        let (_, blocks) = scenario.run();
        let mut alive: HashMap<i32, bool> = HashMap::new();
        for event in events(&blocks) {
            let is_alive = alive.get(&event.id).copied().unwrap_or(false);
            match event.kind {
                Kind::Start => {
                    prop_assert!(!is_alive, "id {} started twice at {}", event.id, event.at);
                    alive.insert(event.id, true);
                }
                Kind::Update => prop_assert!(is_alive, "id {} updated while not alive at {}", event.id, event.at),
                Kind::End => {
                    prop_assert!(is_alive, "id {} ended while not alive at {}", event.id, event.at);
                    alive.insert(event.id, false);
                }
            }
        }
    }

    /// Turning Clear on ends every point once (after Shrink out) and then sends nothing while it
    /// stays on, Keep-alive included.
    #[test]
    fn clear_ends_every_point_once_and_then_sends_nothing(
        scenario in scenario(),
        clear_ms in 200..1500u64,
    ) {
        let mut scenario = scenario;
        scenario.changes.retain(|change| change.1 != P::Clear.index());
        scenario.start[P::Clear.index()] = 0.0;
        scenario.changes.push((clear_ms, P::Clear.index(), 1.0));
        scenario.until_ms = clear_ms + 12_000;
        // Shrink out is at most 10 s, so by now every point is gone.
        let (device, blocks) = scenario.run();
        let timeline_clear = ms(clear_ms).0;
        let all = events(&blocks);
        let mut alive: HashMap<i32, i32> = HashMap::new();
        let mut last_end = 0;
        for event in &all {
            match event.kind {
                Kind::Start => *alive.entry(event.id).or_default() += 1,
                Kind::End => {
                    *alive.entry(event.id).or_default() -= 1;
                    last_end = last_end.max(event.at);
                }
                Kind::Update => {}
            }
        }
        for (id, balance) in &alive {
            prop_assert_eq!(*balance, 0, "id {} not ended once exactly", id);
        }
        prop_assert!(
            !all.iter().any(|e| e.at > last_end.max(timeline_clear)),
            "something was sent after the last End"
        );
        let _ = device;
    }
}

/// A random still-or-moving field with random counts, Clear, sizes, Rate and Keep-alive, and
/// the Updates it sends.
#[derive(Clone, Debug)]
struct KeepAliveCase {
    seed: u64,
    still: bool,
    speed: f64,
    edges: usize,
    keep_alive: f64,
    rate: f64,
    count: usize,
    expand_in: f64,
    shrink_out: f64,
    /// (time in ms, parameter, fraction): Count, Clear, Size and Size Spread only
    changes: Vec<(u64, usize, f64)>,
    until_ms: u64,
}

fn keep_alive_case() -> impl Strategy<Value = KeepAliveCase> {
    let parameter = prop_oneof![
        Just(P::Count.index()),
        Just(P::Clear.index()),
        Just(P::Size.index()),
        Just(P::SizeSpread.index()),
    ];
    (
        any::<u64>(),
        any::<bool>(),
        0.5..4.0f64,
        0..3usize,
        prop_oneof![Just(0.0), 0.5..8.0f64],
        5.0..60.0f64,
        1..=12usize,
        (0.0..1.0f64, 0.0..1.0f64),
        proptest::collection::vec((0..4000u64, parameter, 0.0..=1.0f64), 0..8),
        1500..5000u64,
    )
        .prop_map(
            |(
                seed,
                still,
                speed,
                edges,
                keep_alive,
                rate,
                count,
                (expand_in, shrink_out),
                changes,
                until_ms,
            )| {
                KeepAliveCase {
                    seed,
                    still,
                    speed,
                    edges,
                    keep_alive,
                    rate,
                    count,
                    expand_in,
                    shrink_out,
                    changes,
                    until_ms,
                }
            },
        )
}

proptest! {
    #![proptest_config(config())]

    /// A field that has not moved since its last Update sends again only at Keep-alive: never at
    /// 0, and otherwise no sooner than the interval and no later than the first tick after it.
    /// Pairs of Updates with nothing between that say the same are the still ones, and the
    /// field is still between them. A field that ends still and has points is heard from again
    /// within the interval too.
    #[test]
    fn a_still_field_sends_at_keep_alive(case in keep_alive_case()) {
        let mut device = device(case.seed, 0, ParticleBounds::default());
        device.values.motion = 1.0;
        device.values.bounce_speed = if case.still { 0.0 } else { case.speed };
        device.values.edges = case.edges as f64;
        device.values.keep_alive = case.keep_alive;
        device.values.rate = case.rate;
        device.values.count = case.count as f64;
        device.values.expand_in = case.expand_in;
        device.values.shrink_out = case.shrink_out;
        let mut timeline = Timeline::new(initial(&device.values));
        for (at, index, fraction) in &case.changes {
            let parameter = P::ALL[*index];
            let value = value_at(parameter, &device.settings.bounds, *fraction);
            timeline = timeline.set(ms(*at), parameter.index(), value);
        }
        let blocks = run(&device, &timeline, case.until_ms);
        let period = 1.0e9 / case.rate;
        let interval = 1.0e9 / case.keep_alive;
        let updates = |block: &Block| -> Vec<_> {
            block.messages.iter().filter(|m| m.output as usize == UPDATE).cloned().collect()
        };
        let has = |block: &Block, output: usize| block.messages.iter().any(|m| m.output as usize == output);
        let sending: Vec<&Block> = blocks.iter().filter(|b| has(b, UPDATE)).collect();
        for pair in sending.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if has(b, START) || has(b, END) || updates(a) != updates(b) {
                continue;
            }
            // Nothing moved between a and b: this was a keep-alive.
            prop_assert!(case.keep_alive > 0.0, "a still field sent at Keep-alive 0, at {} ns", b.at.0);
            let gap = (b.at.0 - a.at.0) as f64;
            prop_assert!(gap >= interval - 1.0, "keep-alive after {gap} ns, wanted {interval}");
            prop_assert!(
                gap <= interval + period + 1.0e6,
                "keep-alive after {gap} ns, wanted {interval} and at most a tick ({period}) more"
            );
        }
        // At the end, with points alive and Keep-alive on, the last Update is recent.
        let alive = blocks.iter().flat_map(|b| &b.messages).fold(0i64, |n, m| match m.output as usize {
            START => n + 1,
            END => n - 1,
            _ => n,
        });
        if let (true, Some(last)) = (alive > 0 && case.keep_alive > 0.0, sending.last()) {
            let end = blocks.last().unwrap().at.0 as f64;
            prop_assert!(
                end - last.at.0 as f64 <= interval + period + 1.0e6,
                "silent for {} ns with {alive} points alive, Keep-alive {}",
                end - last.at.0 as f64, case.keep_alive
            );
        }
    }
}

#[test]
fn a_still_field_at_keep_alive_zero_is_silent_after_its_starts() {
    let mut device = device(3, 0, ParticleBounds::default());
    device.values.motion = 1.0;
    device.values.bounce_speed = 0.0;
    device.values.keep_alive = 0.0;
    let blocks = run(&device, &Timeline::new(initial(&device.values)), 10_000);
    assert!(
        blocks
            .iter()
            .filter(|b| b.at.0 > 0)
            .all(|b| b.messages.is_empty()),
        "a still field at Keep-alive 0 is silent"
    );
}

#[test]
fn a_field_that_moves_sends_every_tick() {
    let mut device = device(3, 0, ParticleBounds::default());
    device.values.motion = 1.0;
    device.values.bounce_speed = 1.0;
    device.values.keep_alive = 0.0;
    let blocks = run(&device, &Timeline::new(initial(&device.values)), 2_000);
    assert!(
        blocks.iter().all(|b| b
            .messages
            .iter()
            .filter(|m| m.output as usize == UPDATE)
            .count()
            == 3),
        "a moving field sends each point each tick"
    );
}

#[test]
fn a_point_field_can_be_sent_as_any_type() {
    // Guards the declared conversion: Int and Bool, as the Surface's table makes them.
    let mut device = device(5, 7, ParticleBounds::default());
    device.settings.update.arguments = vec![
        TemplateArgument::Point {
            field: PointField::Slot,
            value_type: FieldType::Float,
        },
        TemplateArgument::Point {
            field: PointField::X,
            value_type: FieldType::Int,
        },
        TemplateArgument::Point {
            field: PointField::Id,
            value_type: FieldType::Bool,
        },
        TemplateArgument::Constant(OscArgument::String("t".into())),
    ];
    let blocks = run(&device, &Timeline::new(initial(&device.values)), 0);
    let update: Vec<_> = blocks[0]
        .messages
        .iter()
        .filter(|m| m.output as usize == UPDATE)
        .collect();
    assert_eq!(update.len(), 3);
    assert_eq!(update[2].args[0], OscArgument::Float(2.0));
    assert!(matches!(update[2].args[1], OscArgument::Int(_)));
    assert_eq!(update[2].args[2], OscArgument::Bool(true));
    assert_eq!(update[2].args[3], OscArgument::String("t".into()));
}
