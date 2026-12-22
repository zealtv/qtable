//! The generator contract's own guarantees, as properties over generated cases: the emitter's
//! limits hold for any emits, run time is monotonic and freezes while the gate is closed, and the
//! synchronous driver is deterministic. The generator host and the scheduler's stream ingress
//! rest on these.
use proptest::prelude::*;
use qtable_engine::generator::{
    Block, Generator, MAX_ARGS, MAX_MESSAGES, RunClock, RunTime, StreamId, Tick,
    driver::{Driver, Timeline},
};
use qtable_engine::model::{
    DefinitionId, Definitions, Device, DeviceHost, DeviceId, DeviceKind, MonitorDevice, OscAddress,
    OscArgument, ProbeDevice, PulseDevice, StreamClass, StreamDecl, StreamOutput, SurfaceDevice,
    TrackId,
};
use std::time::{Duration, Instant};

const STREAM: StreamId = StreamId {
    track: TrackId(3),
    device: DeviceId(4),
};

#[test]
fn only_a_generating_kind_declares_a_stream() {
    assert_eq!(
        DeviceKind::Surface(SurfaceDevice::new(DefinitionId(1))).stream(),
        None
    );
    assert_eq!(DeviceKind::Monitor(MonitorDevice::default()).stream(), None);
    assert_eq!(DeviceKind::Probe(ProbeDevice::default()).stream(), None);
    let pulse = DeviceKind::Pulse(PulseDevice {
        seed: 99,
        ..PulseDevice::default()
    });
    let decl = pulse.stream().expect("Pulse declares a stream");
    assert_eq!(decl.seed, 99);
    assert_eq!(
        decl.outputs
            .iter()
            .map(|o| (o.key.as_ref(), o.address.text(), o.class))
            .collect::<Vec<_>>(),
        [
            ("level", "/pulse/level", StreamClass::Value),
            ("beat", "/pulse/beat", StreamClass::Event),
        ]
    );
    // A generator's parameters send nothing themselves.
    let device = Device::new(DeviceId(4), pulse);
    assert!(
        DeviceHost::new(&device, &Definitions::default())
            .address_piece(&qtable_engine::model::ParameterKey("level".into()))
            .is_none()
    );
}

// ---- The emitter's limits hold for any sequence of emits. ----

/// One emit a test generator makes: an output index (2 are declared), a number of arguments
/// (mostly few, sometimes either side of the cap) and maybe one bad float among them.
#[derive(Clone, Debug)]
struct Emit {
    output: usize,
    len: usize,
    bad: Option<(usize, f32)>,
}

impl Emit {
    fn args(&self) -> Vec<OscArgument> {
        let mut args: Vec<_> = (0..self.len)
            .map(|i| match i % 4 {
                0 => OscArgument::Int(i as i32),
                1 => OscArgument::Float(i as f32 * 0.5),
                2 => OscArgument::Bool(i % 8 == 2),
                _ => OscArgument::String("s".into()),
            })
            .collect();
        if let (Some((at, value)), false) = (self.bad, args.is_empty()) {
            let at = at % args.len();
            args[at] = OscArgument::Float(value);
        }
        args
    }
}

fn emit() -> impl Strategy<Value = Emit> {
    let len = prop_oneof![9 => 0..8usize, 1 => (MAX_ARGS - 3)..(MAX_ARGS + 3)];
    let bad = prop_oneof![
        9 => Just(None),
        1 => (any::<usize>(), prop_oneof![Just(f32::NAN), Just(f32::INFINITY), Just(f32::NEG_INFINITY)])
            .prop_map(Some),
    ];
    (prop_oneof![9 => 0..2usize, 1 => 2..5usize], len, bad).prop_map(|(output, len, bad)| Emit {
        output,
        len,
        bad,
    })
}

/// One tick's emits: often few, often enough that the good ones pass the message cap.
fn emits() -> impl Strategy<Value = Vec<Emit>> {
    prop_oneof![
        prop::collection::vec(emit(), 0..40),
        prop::collection::vec(emit(), 380..460),
    ]
}

/// A generator that emits a given list each tick.
struct Scripted(Vec<Vec<Emit>>);

impl Generator for Scripted {
    fn render(&mut self, tick: &mut Tick<'_>) -> Duration {
        let index = tick.window().index as usize;
        for emit in self.0.get(index).into_iter().flatten() {
            tick.emit(emit.output, &emit.args());
        }
        Duration::from_millis(40)
    }
}

fn two_outputs() -> StreamDecl {
    let output = |key: &'static str, class| StreamOutput {
        key: key.into(),
        name: key.into(),
        address: OscAddress::Relative(format!("/{key}")),
        class,
        ends: false,
    };
    StreamDecl {
        outputs: vec![
            output("value", StreamClass::Value),
            output("event", StreamClass::Event),
        ],
        seed: 0,
    }
}

fn is_finite(arg: &OscArgument) -> bool {
    !matches!(arg, OscArgument::Float(value) if !value.is_finite())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn emitter_limits_hold(ticks in prop::collection::vec(emits(), 1..4)) {
        let decl = two_outputs();
        let mut driver = Driver::new(STREAM, &decl, 0);
        let mut generator = Scripted(ticks.clone());
        let ends = (0..ticks.len() as u64).map(|n| RunTime(n * 40_000_000));
        let blocks = driver.run_windows(&mut generator, &Timeline::default(), ends);

        for (emits, block) in ticks.iter().zip(&blocks) {
            prop_assert!(block.messages.len() <= MAX_MESSAGES);
            for message in &block.messages {
                prop_assert!(message.args.len() <= MAX_ARGS);
                prop_assert!((message.output as usize) < decl.outputs.len());
                prop_assert!(message.args.iter().all(is_finite));
            }
            // What passes is every acceptable emit, in emitted order, up to the cap; every
            // other emit is counted as a fault.
            let acceptable: Vec<_> = emits
                .iter()
                .filter(|e| e.output < decl.outputs.len())
                .map(Emit::args)
                .filter(|args| args.len() <= MAX_ARGS && args.iter().all(is_finite))
                .take(MAX_MESSAGES)
                .collect();
            let passed: Vec<_> = block.messages.iter().map(|m| m.args.clone()).collect();
            prop_assert_eq!(&passed, &acceptable);
            prop_assert_eq!(passed.len() + block.faults.total() as usize, emits.len());
        }
    }
}

// ---- Run time is monotonic, freezes while closed and is exact across a reopen. ----

#[derive(Clone, Copy, Debug)]
enum Gate {
    Open,
    Close,
    Look,
}

fn gate() -> impl Strategy<Value = Gate> {
    prop_oneof![Just(Gate::Open), Just(Gate::Close), Just(Gate::Look)]
}

proptest! {
    #[test]
    fn run_time_is_monotonic_and_freezes_closed(
        steps in prop::collection::vec((0..3_000_000_000u64, gate()), 1..60),
    ) {
        let t0 = Instant::now();
        let mut clock = RunClock::new();
        // The model: run time is the sum of the spans the gate has been open.
        let mut open_since: Option<u64> = None;
        let mut banked: u64 = 0;
        let mut now: u64 = 0;
        let mut last = RunTime::ZERO;
        for (gap, step) in steps {
            now += gap;
            let instant = t0 + Duration::from_nanos(now);
            match step {
                Gate::Open => {
                    clock.open(instant);
                    open_since.get_or_insert(now);
                }
                Gate::Close => {
                    clock.close(instant);
                    if let Some(since) = open_since.take() {
                        banked += now - since;
                    }
                }
                Gate::Look => {}
            }
            let expected = RunTime(banked + open_since.map_or(0, |since| now - since));
            let read = clock.read(instant);
            prop_assert_eq!(read, expected);
            prop_assert!(read >= last, "run time went back from {:?} to {:?}", last, read);
            prop_assert_eq!(clock.is_open(), open_since.is_some());
            if clock.is_open() {
                // The wall instant of a run time maps back to it exactly.
                let at = clock.instant_of(read).expect("open");
                prop_assert_eq!(clock.read(at), read);
            } else {
                // Frozen: however long it stays closed, it reads the same.
                prop_assert_eq!(clock.read(instant + Duration::from_secs(3600)), read);
                prop_assert_eq!(clock.instant_of(read), None);
            }
            last = read;
        }
    }
}

// ---- The driver is deterministic. ----

fn pulse_run(seed: u64, changes: &[(u64, f64)], gaps: &[u64]) -> Vec<Block> {
    let kind = DeviceKind::Pulse(PulseDevice {
        seed,
        ..PulseDevice::default()
    });
    let timeline = changes
        .iter()
        .fold(Timeline::new(vec![0.5]), |timeline, (at, value)| {
            timeline.set(RunTime(*at), 0, *value)
        });
    let (mut driver, mut generator) = Driver::start(STREAM, &kind).expect("Pulse generates");
    let ends = gaps.iter().scan(0u64, |end, gap| {
        *end += gap;
        Some(RunTime(*end))
    });
    driver.run_windows(generator.as_mut(), &timeline, ends)
}

proptest! {
    #[test]
    fn driver_is_deterministic(
        seed in any::<u64>(),
        changes in prop::collection::vec((0..5_000_000_000u64, 0.0..=1.0f64), 0..10),
        gaps in prop::collection::vec(0..=1_000_000_000u64, 1..80),
    ) {
        let here = pulse_run(seed, &changes, &gaps);
        // The same inputs on another thread, later: neither thread nor timing enters.
        let there = {
            let (changes, gaps) = (changes.clone(), gaps.clone());
            std::thread::spawn(move || pulse_run(seed, &changes, &gaps)).join().unwrap()
        };
        prop_assert_eq!(&here, &there);
        prop_assert_eq!(here.len(), gaps.len());
    }
}

#[test]
fn different_seeds_give_different_streams() {
    let gaps = [0, 40_000_000, 40_000_000];
    assert_ne!(pulse_run(1, &[], &gaps), pulse_run(2, &[], &gaps));
}
