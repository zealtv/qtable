//! Tests of the generator host: a hung or panicking generator, a full queue, the lead and each
//! tick's parameter read. Loading a set, which goes through the engine, is tested in the engine's
//! `generator_tests`.
//!
//! The first half runs `Hosted`, one stream's hosting, with every instant, value and outlet
//! passed in: no thread and no clock. The second runs the real scheduler and its generator thread
//! with `Pulse` over UDP, through `spawn_hosting` with a factory that can also build a generator
//! that panics or hangs.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::TrySendError;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use proptest::prelude::*;
use qtable_test_support::TestReceiver;
use rosc::{OscMessage, OscType};

use super::host::{Hosted, Pool, Reader};
use super::*;
use super::{Control, Known};
use crate::generator::{Fault, Pulse, Random, RunTime, Tick};
use crate::model::*;
use crate::scheduler::reaper::Reaper;
use crate::scheduler::streams::{self, Streams};
use crate::scheduler::values::Recall;
use crate::scheduler::{SchedulerCommand, SchedulerEvent, SchedulerHandle, measurements, worker};

const MS: fn(u64) -> Duration = Duration::from_millis;
const ID: StreamId = StreamId {
    track: TrackId(1),
    device: DeviceId(10),
};
/// Pulse's outputs: `level` (a value) and `beat` (an event).
const VALUE: u8 = 0;
const EVENT: u8 = 1;

fn pulse(seed: u64) -> DeviceKind {
    DeviceKind::Pulse(PulseDevice {
        seed,
        ..PulseDevice::default()
    })
}

/// Values that never change: Level at `level`.
struct Fixed(f64);

impl Reader for Fixed {
    fn read(&self, _: &[FieldRef], _: Instant, out: &mut [Option<f64>], _: &mut Recall) {
        out.fill(Some(self.0));
    }
}

/// A hosted Pulse whose gate opened at `t0`.
fn hosted(t0: Instant, factory: Factory) -> Hosted {
    let mut hosted = Hosted::new(ID, 3, &pulse(1), factory);
    hosted.clock.open(t0);
    hosted
}

/// Everything a render sends, kept; a send refused while `full` says so.
#[derive(Default)]
struct Outlet {
    blocks: Vec<Block>,
    full: bool,
    refused: usize,
}

impl Outlet {
    fn send(&mut self) -> impl FnMut(Block) -> Result<(), TrySendError<Block>> + '_ {
        |block| {
            if self.full {
                self.refused += 1;
                Err(TrySendError::Full(block))
            } else {
                self.blocks.push(block);
                Ok(())
            }
        }
    }
}

fn render(hosted: &mut Hosted, now: Instant, reader: &dyn Reader, outlet: &mut Outlet) {
    let mut pool = Pool::default();
    assert!(hosted.render_due(now, reader, &mut pool, &mut outlet.send()));
}

/// Each message's output and its first argument, as an integer or a float's bits.
fn args(block: &Block) -> Vec<(u8, OscArgument)> {
    block
        .messages
        .iter()
        .map(|message| (message.output, message.args[0].clone()))
        .collect()
}

/// A test generator: each tick, a value and an event both carrying the tick's number; on
/// farewell, an event carrying -1.
#[derive(Default)]
struct Counter(i32);

impl Generator for Counter {
    fn render(&mut self, tick: &mut Tick<'_>) -> Duration {
        tick.emit(usize::from(VALUE), &[OscArgument::Int(self.0)]);
        tick.emit(usize::from(EVENT), &[OscArgument::Int(self.0)]);
        self.0 += 1;
        MS(40)
    }
    fn farewell(&mut self, tick: &mut Tick<'_>) {
        tick.emit(usize::from(EVENT), &[OscArgument::Int(-1)]);
    }
}

fn counter(_: &DeviceKind, _: Option<Box<dyn Generator>>) -> Option<Box<dyn Generator>> {
    Some(Box::new(Counter::default()))
}

/// A Pulse that panics when asked for tick `at` (its count of renders).
struct Panics {
    pulse: Pulse,
    renders: u64,
    at: u64,
}

impl Generator for Panics {
    fn render(&mut self, tick: &mut Tick<'_>) -> Duration {
        self.renders += 1;
        if self.renders > self.at {
            tick.emit(usize::from(VALUE), &[OscArgument::Float(-1.0)]);
            panic!("a test generator's deliberate panic at tick {}", self.at);
        }
        self.pulse.render(tick)
    }
    fn farewell(&mut self, tick: &mut Tick<'_>) {
        self.pulse.farewell(tick);
    }
}

fn panics_at_tick_2(_: &DeviceKind, _: Option<Box<dyn Generator>>) -> Option<Box<dyn Generator>> {
    Some(Box::new(Panics {
        pulse: Pulse::default(),
        renders: 0,
        at: 2,
    }))
}

// The host, run by hand.

/// The first tick (the empty window at run time zero) renders as the gate opens; each next one
/// renders a lead ahead of its due time, reads the values at that due time, and nothing renders
/// while the gate is closed.
#[test]
fn each_tick_renders_a_lead_ahead_and_none_while_the_gate_is_closed() {
    let t0 = Instant::now();
    let mut hosted = hosted(t0, crate::generator::build);
    let mut outlet = Outlet::default();
    render(&mut hosted, t0, &Fixed(0.25), &mut outlet);
    assert_eq!(outlet.blocks.len(), 1);
    let first = &outlet.blocks[0];
    assert_eq!(
        (first.tick, first.at, first.next),
        (0, RunTime(0), RunTime::from_duration(MS(40)))
    );
    assert_eq!(first.epoch, 3);
    assert_eq!(args(first)[0], (VALUE, OscArgument::Float(0.25)));
    assert_eq!(hosted.wake(t0), Some(t0 + MS(40) - LEAD));
    render(&mut hosted, t0 + MS(39) - LEAD, &Fixed(0.25), &mut outlet);
    assert_eq!(
        outlet.blocks.len(),
        1,
        "tick 1, due at 40 ms, waits until the lead before it"
    );
    render(&mut hosted, t0 + MS(40) - LEAD, &Fixed(0.25), &mut outlet);
    assert_eq!(outlet.blocks.len(), 2);
    assert_eq!(outlet.blocks[1].at, RunTime::from_duration(MS(40)));
    hosted.clock.close(t0 + MS(20));
    render(&mut hosted, t0 + MS(500), &Fixed(0.25), &mut outlet);
    assert_eq!(outlet.blocks.len(), 2, "a closed gate renders nothing");
    assert_eq!(hosted.wake(t0 + MS(500)), None);
}

/// Catching up: a tick more than one period overdue stretches the window to the
/// newest due tick, renders once across the gap, and counts one overrun.
#[test]
fn a_tick_more_than_a_period_overdue_stretches_to_the_newest_due_tick_and_counts_an_overrun() {
    let t0 = Instant::now();
    let mut hosted = hosted(t0, crate::generator::build);
    let mut outlet = Outlet::default();
    render(&mut hosted, t0, &Fixed(0.5), &mut outlet);
    render(&mut hosted, t0 + MS(280) - LEAD, &Fixed(0.5), &mut outlet);
    let blocks = &outlet.blocks;
    // At the lead before 280 ms the newest due tick is at 240 ms; one window covers (0, 240],
    // then the tick at 280 ms falls within the lead.
    let ats: Vec<_> = blocks.iter().map(|b| b.at.as_duration()).collect();
    assert_eq!(ats, [MS(0), MS(240), MS(280)]);
    assert_eq!(blocks[1].tick, 1);
    assert_eq!(blocks[1].faults.count(Fault::Overrun), 1);
    assert!(blocks[2].faults.is_empty());
}

/// With the queue full, a block's values are dropped and its events go at the front of
/// the next block, counted.
#[test]
fn a_full_queue_drops_values_and_carries_events_to_the_front_of_the_next_block() {
    let t0 = Instant::now();
    let mut hosted = hosted(t0, counter);
    let mut outlet = Outlet {
        full: true,
        ..Outlet::default()
    };
    render(&mut hosted, t0, &Fixed(0.5), &mut outlet);
    assert_eq!(outlet.refused, 1);
    outlet.full = false;
    render(&mut hosted, t0 + MS(40) - LEAD, &Fixed(0.5), &mut outlet);
    let block = &outlet.blocks[0];
    assert_eq!(
        args(block),
        [
            (EVENT, OscArgument::Int(0)),
            (VALUE, OscArgument::Int(1)),
            (EVENT, OscArgument::Int(1)),
        ]
    );
    assert_eq!(block.faults.count(Fault::QueueFull), 1);
}

fn explodes(_: &DeviceKind, _: Option<Box<dyn Generator>>) -> Option<Box<dyn Generator>> {
    panic!("a factory that fails");
}

/// A factory that panics fails the stream as a panicking render does: one block carries the
/// fault, with no next tick, so the scheduler doesn't also report the stream stalled.
#[test]
fn a_panicking_factory_fails_its_stream_with_no_next_tick() {
    let t0 = Instant::now();
    let mut hosted = hosted(t0, explodes);
    let mut outlet = Outlet::default();
    render(&mut hosted, t0, &Fixed(0.5), &mut outlet);
    render(&mut hosted, t0 + MS(500), &Fixed(0.5), &mut outlet);
    assert_eq!(outlet.blocks.len(), 1, "one block, then nothing");
    let failed = &outlet.blocks[0];
    assert_eq!(failed.faults.count(Fault::Panicked), 1);
    assert!(failed.messages.is_empty());
    assert_eq!(failed.next, RunTime(u64::MAX));
}

/// A generator that panics stops: one block carries the fault and nothing it emitted in that
/// tick, with no next tick, so the scheduler's watchdog doesn't call it stalled as well; it renders
/// nothing more until a rebuild, which starts it again from the next window.
#[test]
fn a_panicking_generator_stops_with_one_fault_and_a_rebuild_restarts_it() {
    let t0 = Instant::now();
    let mut hosted = hosted(t0, panics_at_tick_2);
    let mut outlet = Outlet::default();
    render(&mut hosted, t0 + MS(500), &Fixed(0.5), &mut outlet);
    let faulted = outlet.blocks.last().unwrap().clone();
    assert_eq!(outlet.blocks.len(), 3, "two ticks, then the fault");
    assert_eq!(faulted.faults.count(Fault::Panicked), 1);
    assert!(
        faulted.messages.is_empty(),
        "nothing of the panicking tick goes"
    );
    assert_eq!(faulted.next, RunTime(u64::MAX));
    assert_eq!(hosted.wake(t0), None);
    render(&mut hosted, t0 + MS(900), &Fixed(0.5), &mut outlet);
    assert_eq!(outlet.blocks.len(), 3);
    hosted.build(3, &pulse(1), crate::generator::build);
    render(&mut hosted, t0 + MS(900), &Fixed(0.5), &mut outlet);
    // Run time went on while it was silent: it resumes at the newest due tick, and the gap, which
    // its failure explains, counts no overrun.
    let restarted = &outlet.blocks[3];
    assert_eq!(restarted.tick, faulted.tick + 1);
    assert_eq!(restarted.at.as_duration(), MS(880));
    assert!(restarted.faults.is_empty());
}

/// The farewell goes as the last block: events a full queue refused first, then the generator's
/// Ends; a stream that never had a generator says nothing.
#[test]
fn the_farewell_follows_owed_events_as_the_last_block() {
    let t0 = Instant::now();
    let mut hosted = hosted(t0, counter);
    let mut outlet = Outlet {
        full: true,
        ..Outlet::default()
    };
    render(&mut hosted, t0, &Fixed(0.5), &mut outlet);
    let last = hosted.farewell(&mut Pool::default()).unwrap();
    assert!(last.last);
    assert_eq!(last.epoch, 3);
    assert_eq!(
        args(&last),
        [(EVENT, OscArgument::Int(0)), (EVENT, OscArgument::Int(-1))]
    );
    let mut nothing = Hosted::new(ID, 0, &pulse(1), |_, _| None);
    assert!(nothing.farewell(&mut Pool::default()).is_none());
}

/// Events a full queue refused before a declaration edit (a new epoch) go as a block of the old
/// epoch, which the scheduler sends through the old shape's routes, ahead of anything of the new
/// one: retried while the queue stays full, and on removal sent ahead of the farewell.
#[test]
fn events_owed_across_a_declaration_edit_go_first_under_the_old_epoch() {
    let t0 = Instant::now();
    let mut edited = hosted(t0, counter);
    let mut outlet = Outlet {
        full: true,
        ..Outlet::default()
    };
    render(&mut edited, t0, &Fixed(0.5), &mut outlet);
    edited.build(4, &pulse(2), counter);
    assert_eq!(edited.wake(t0 + MS(1)), Some(t0 + MS(6)), "retries soon");
    render(&mut edited, t0 + MS(10), &Fixed(0.5), &mut outlet);
    assert_eq!(
        outlet.refused, 2,
        "still owed: nothing of epoch 4 went ahead"
    );
    outlet.full = false;
    render(&mut edited, t0 + MS(20), &Fixed(0.5), &mut outlet);
    let blocks: Vec<_> = outlet
        .blocks
        .iter()
        .map(|block| (block.epoch, block.last, args(block)))
        .collect();
    assert_eq!(
        blocks,
        [
            (3, false, vec![(EVENT, OscArgument::Int(0))]),
            (
                4,
                false,
                vec![(VALUE, OscArgument::Int(0)), (EVENT, OscArgument::Int(0))]
            ),
        ]
    );
    let mut removed = hosted(t0, counter);
    let mut outlet = Outlet {
        full: true,
        ..Outlet::default()
    };
    render(&mut removed, t0, &Fixed(0.5), &mut outlet);
    removed.build(4, &pulse(2), counter);
    let former = removed.take_former();
    let last = removed.farewell(&mut Pool::default()).unwrap();
    assert_eq!(
        (former.len(), former[0].epoch, args(&former[0])),
        (1, 3, vec![(EVENT, OscArgument::Int(0))])
    );
    assert_eq!(
        (last.epoch, args(&last)),
        (4, vec![(EVENT, OscArgument::Int(-1))])
    );
}

/// Rebuilding a stream (its device edited) keeps its windows, run clock and random source going:
/// the generator's carried state assumes run time continues. Pulse carries its beat count.
#[test]
fn a_rebuild_keeps_the_streams_windows_and_clock() {
    let t0 = Instant::now();
    let mut hosted = hosted(t0, crate::generator::build);
    let mut outlet = Outlet::default();
    render(&mut hosted, t0 + MS(1000), &Fixed(0.5), &mut outlet);
    hosted.build(4, &pulse(1), crate::generator::build);
    render(&mut hosted, t0 + MS(1050), &Fixed(0.5), &mut outlet);
    let before = &outlet.blocks[outlet.blocks.len() - 2];
    let after = outlet.blocks.last().unwrap();
    assert_eq!(after.tick, before.tick + 1);
    assert_eq!(after.at, before.next);
    assert_eq!(after.epoch, 4);
    let mut draws = Random::new(1);
    for block in &outlet.blocks {
        let OscArgument::Float(draw) = block.messages[0].args[1] else {
            panic!("a draw");
        };
        assert_eq!(draw, draws.next_f64() as f32, "one draw a tick, unbroken");
    }
}

/// A value snapshot of the scheduler tests' project with a Pulse whose Level is stored at
/// `level`, synced at `t0`; if `enveloped`, its clip (one beat, looping) plays from `t0` with
/// Level ramping 0 to 1 over the beat.
fn snapshot(level: f64, enveloped: bool, t0: Instant) -> Arc<Values> {
    let mut project = crate::scheduler::tests::project(0.0, true);
    project.tracks[0].devices.insert(
        0,
        Device {
            id: ID.device,
            name: "Pulse".into(),
            active: true,
            expanded: false,
            kind: DeviceKind::Pulse(PulseDevice { level, seed: 1 }),
        },
    );
    if enveloped {
        project.tracks[0].slots[0]
            .clip
            .as_mut()
            .unwrap()
            .lanes
            .push(Lane::Envelope(AutomationEnvelope {
                region: None,
                target: ArgumentRef {
                    device: DeviceRef::Chain(ID.device),
                    parameter: ParameterKey("level".into()),
                    field: FieldKey("value".into()),
                },
                points: [(0, 0.0), (960, 1.0)]
                    .map(|(time, value)| Breakpoint::new(BeatTime(time), value))
                    .to_vec(),
            }));
    }
    let mut planner = crate::scheduler::Planner::new(project, MS(20)).unwrap();
    let mut clock =
        crate::clock::InternalClock::new(planner.project.tempo, planner.project.time_signature);
    if enveloped {
        planner.launch(ID.track, 0, &mut clock, t0).unwrap();
    }
    let mut stages = crate::scheduler::output_stage::OutputStages::new(
        &planner.project,
        crate::scheduler::parameter_controls::controls(&planner.project),
        t0,
    );
    stages.sync_automation(&planner, &clock, t0);
    Arc::clone(stages.values())
}

fn level_field() -> FieldRef {
    FieldRef {
        parameter: ParameterRef {
            track: ID.track,
            device: DeviceRef::Chain(ID.device),
            key: ParameterKey("level".into()),
        },
        field: FieldKey("value".into()),
    }
}

/// A stored value remembered from one project is never read for another: a new snapshot with an
/// edited project reads its own.
#[test]
fn a_remembered_stored_value_is_read_again_for_another_project() {
    let t0 = Instant::now();
    let mut recall = Recall::default();
    let mut read = [None];
    for level in [0.5, 0.8, 0.8, 0.25] {
        snapshot(level, false, t0).read_recalled(&[level_field()], t0, &mut read, &mut recall);
        assert_eq!(read, [Some(level)]);
    }
}

/// Held by a test that records renders and by one that counts what a render allocates: `renders::record`
/// is for the whole process, and while it is on every render of any test adds to the one list.
fn recording() -> std::sync::MutexGuard<'static, ()> {
    static RECORDING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    // A test that failed holding it left nothing behind that matters here.
    RECORDING
        .lock()
        .unwrap_or_else(|failed| failed.into_inner())
}

/// A render allocates nothing once the buffers handed back from spent blocks have grown: the
/// emitter refills spent messages, and the value read remembers each stored value it looked up.
/// Read through a real value snapshot, with Level stored and with it enveloped.
#[test]
fn rendering_allocates_nothing_once_its_buffers_have_grown() {
    let _nothing_recorded = recording();
    let t0 = Instant::now();
    let level = |values: &Values, at| {
        let mut read = [None];
        values.read_recalled(&[level_field()], at, &mut read, &mut Recall::default());
        read[0].unwrap()
    };
    let stored = snapshot(0.5, false, t0);
    assert_eq!(
        level(&stored, t0 + MS(1_000)),
        0.5,
        "Level reads its stored value"
    );
    renders_allocate_nothing(t0, &stored);
    let enveloped = snapshot(0.5, true, t0);
    assert_ne!(
        level(&enveloped, t0 + MS(100)),
        level(&enveloped, t0 + MS(300)),
        "Level follows its envelope"
    );
    renders_allocate_nothing(t0, &enveloped);
}

fn renders_allocate_nothing(t0: Instant, values: &Arc<Values>) {
    let mut hosted = hosted(t0, crate::generator::build);
    let mut pool = Pool::default();
    let mut spent = Vec::new();
    let mut tick = |at: u64, pool: &mut Pool, spent: &mut Vec<Block>| {
        let now = t0 + MS(at * 40);
        let mut send = |block| {
            spent.push(block);
            Ok(())
        };
        assert!(hosted.render_due(now, values.as_ref(), pool, &mut send));
        for block in spent.drain(..) {
            pool.reclaim(block.messages);
        }
    };
    for at in 0..60 {
        tick(at, &mut pool, &mut spent);
    }
    let allocations = crate::scheduler::plan_cost_tests::allocations(|| {
        for at in 60..260 {
            tick(at, &mut pool, &mut spent);
        }
    });
    assert_eq!(allocations, 0, "200 renders, beats included");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Whatever the queue refuses, every event emitted reaches the scheduler once, in
    /// order (the farewell's last), each refused block counts one QueueFull, and a value goes only
    /// in the block of the tick that emitted it.
    #[test]
    fn events_are_conserved_across_a_full_queue(full in prop::collection::vec(any::<bool>(), 1..60)) {
        let t0 = Instant::now();
        let mut hosted = hosted(t0, counter);
        let mut outlet = Outlet::default();
        for (i, full) in full.iter().enumerate() {
            outlet.full = *full;
            render(&mut hosted, t0 + MS(40 * i as u64), &Fixed(0.5), &mut outlet);
        }
        outlet.blocks.push(hosted.farewell(&mut Pool::default()).unwrap());
        let mut events = Vec::new();
        let mut queue_full = 0;
        for block in &outlet.blocks {
            queue_full += block.faults.count(Fault::QueueFull);
            for (output, arg) in args(block) {
                let OscArgument::Int(n) = arg else { panic!("an Int") };
                match output {
                    EVENT => events.push(n),
                    _ => prop_assert_eq!(i64::from(n), block.tick as i64, "a value of its own tick"),
                }
            }
        }
        let ticks = full.len() as i32;
        let expected: Vec<i32> = (0..ticks).chain([-1]).collect();
        prop_assert_eq!(events, expected);
        prop_assert_eq!(queue_full as usize, outlet.refused);
    }

    /// The host renders the tick due at D no earlier than D − L and reads the value
    /// snapshot as it stands then, at D: so any change published at or before D − L is in the tick
    /// due at D, whatever the thread's wake-up lateness.
    #[test]
    fn a_change_published_a_lead_before_a_tick_is_in_it(
        changes in prop::collection::vec((0u64..2_000, 0u32..1_000), 0..12),
        wakes in prop::collection::vec(0u64..25, 1..200),
    ) {
        let t0 = Instant::now();
        let mut changes: Vec<(Duration, f64)> = changes
            .into_iter()
            .map(|(at, value)| (MS(at), f64::from(value) / 1_000.0))
            .collect();
        changes.sort_by_key(|(at, _)| *at);
        let published = |by: Duration| {
            changes.iter().take_while(|(at, _)| *at <= by).last().map_or(0.5, |(_, v)| *v)
        };
        let mut hosted = hosted(t0, crate::generator::build);
        let mut now = Duration::ZERO;
        let mut checked = 0;
        for wake in wakes {
            now += MS(wake);
            let asked = Mutex::new(Vec::new());
            struct AsOf<'a>(f64, &'a Mutex<Vec<Instant>>);
            impl Reader for AsOf<'_> {
                fn read(&self, _: &[FieldRef], at: Instant, out: &mut [Option<f64>], _: &mut Recall) {
                    self.1.lock().unwrap().push(at);
                    out.fill(Some(self.0));
                }
            }
            let mut outlet = Outlet::default();
            render(&mut hosted, t0 + now, &AsOf(published(now), &asked), &mut outlet);
            let asked = asked.into_inner().unwrap();
            prop_assert_eq!(asked.len(), outlet.blocks.len());
            for (block, at) in outlet.blocks.iter().zip(asked) {
                let due = block.at.as_duration();
                prop_assert_eq!(at, t0 + due, "read at the tick's own instant");
                prop_assert!(now + LEAD >= due, "rendered no earlier than D - L");
                let OscArgument::Float(level) = block.messages[0].args[0] else { panic!("Level") };
                prop_assert_eq!(level, published(now) as f32);
                let by_lead = published(due.saturating_sub(LEAD));
                if changes.iter().all(|(at, _)| *at <= due.saturating_sub(LEAD) || *at > now) {
                    prop_assert_eq!(level, by_lead as f32, "a change by D - L is in the tick");
                }
                checked += 1;
            }
        }
        prop_assert!(checked > 0);
    }
}

/// The status bar's digest: a generator's panic is an error (its stream has stopped); any other
/// fault a warning; each names the device.
#[test]
fn a_generator_panic_is_an_error_and_other_faults_are_warnings() {
    let mut log = crate::status::StatusLog::default();
    let fault = |fault| SchedulerEvent::GeneratorFault {
        track: ID.track,
        device: ID.device,
        name: "Track · Pulse".into(),
        fault,
    };
    log.record(fault(Fault::Overrun));
    log.record(fault(Fault::Panicked));
    let status = log.status(None);
    assert_eq!((status.error_count, status.warning_count), (1, 1));
    assert!(
        status
            .last_error
            .unwrap()
            .starts_with("Track · Pulse: generator failed")
    );
    assert!(
        status
            .last_warning
            .unwrap()
            .starts_with("Track · Pulse: generator fell behind")
    );
}

// The real scheduler and generator thread, with Pulse over UDP.

/// A Pulse that, when asked for tick 3, never returns until its release: asleep in 5 ms steps,
/// or, if it `spins`, busy the whole time, taking a core.
struct Hangs {
    pulse: Pulse,
    renders: u64,
    spins: bool,
}

static RELEASE: AtomicBool = AtomicBool::new(false);
static RELEASE_SPIN: AtomicBool = AtomicBool::new(false);

impl Generator for Hangs {
    fn render(&mut self, tick: &mut Tick<'_>) -> Duration {
        self.renders += 1;
        if self.renders > 3 {
            if self.spins {
                while !RELEASE_SPIN.load(Ordering::Relaxed) {
                    std::hint::spin_loop();
                }
            } else {
                while !RELEASE.load(Ordering::Relaxed) {
                    std::thread::sleep(MS(5));
                }
            }
        }
        self.pulse.render(tick)
    }
}

fn hangs(spins: bool) -> Option<Box<dyn Generator>> {
    Some(Box::new(Hangs {
        pulse: Pulse::default(),
        renders: 0,
        spins,
    }))
}

/// Pulse with seed 666 panics at its third tick; with seed 777 hangs at its fourth, asleep, and
/// with 778 spinning; any other device builds as it would.
fn faulty(kind: &DeviceKind, carry: Option<Box<dyn Generator>>) -> Option<Box<dyn Generator>> {
    match kind {
        DeviceKind::Pulse(device) if device.seed == 666 => panics_at_tick_2(kind, carry),
        DeviceKind::Pulse(device) if device.seed == 777 => hangs(false),
        DeviceKind::Pulse(device) if device.seed == 778 => hangs(true),
        _ => crate::generator::build(kind, carry),
    }
}

/// A clip track per seed, each with a Pulse (device 10 + i) and its own path `/g<i>`, routed to
/// an output per latency (ids 100 on), every output the receiver.
fn udp_project(receiver: &TestReceiver, seeds: &[u64], latency_ms: &[f64]) -> Project {
    pulse_project(receiver.addr().port(), seeds, latency_ms)
}

fn pulse_project(port: u16, seeds: &[u64], latency_ms: &[f64]) -> Project {
    let mut tracks = Vec::new();
    for (i, seed) in seeds.iter().enumerate() {
        let mut track = Track::new(TrackId(1 + i as u64), format!("T{i}"), 1);
        track.path = Path::new(format!("/g{i}")).unwrap();
        track.route = Route::Outputs(
            (0..latency_ms.len())
                .map(|o| TrackId(100 + o as u64))
                .collect(),
        );
        track.devices.push(Device {
            id: DeviceId(10 + i as u64),
            name: "Pulse".into(),
            active: true,
            expanded: false,
            kind: pulse(*seed),
        });
        tracks.push(track);
    }
    Project {
        tracks,
        outputs: latency_ms
            .iter()
            .enumerate()
            .map(|(o, latency)| {
                let mut output = Track::new_output(
                    TrackId(100 + o as u64),
                    format!("Out {o}"),
                    "127.0.0.1",
                    port,
                );
                output.delay_ms = *latency;
                output
            })
            .collect(),
        scenes: vec![Scene {
            id: SceneId(1),
            name: "Scene".into(),
            follow_actions: Default::default(),
            tempo: None,
            time_signature: None,
        }],
        ..Project::default()
    }
}

fn spawn(project: Project) -> SchedulerHandle {
    worker::spawn_hosting(
        project,
        MS(20),
        measurements::Diagnostics::packets(false),
        faulty,
    )
    .unwrap()
}

/// Every message received until `quiet` passes with none, or `most` has elapsed.
fn collect(receiver: &TestReceiver, quiet: Duration, most: Duration) -> Vec<(Instant, OscMessage)> {
    let start = Instant::now();
    let mut got = Vec::new();
    while start.elapsed() < most {
        match receiver.wait_for_messages(1, quiet) {
            Ok(mut messages) => got.append(&mut messages),
            Err(_) => break,
        }
    }
    got
}

fn int(message: &OscMessage) -> i32 {
    match message.args[0] {
        OscType::Int(n) => n,
        ref other => panic!("an Int, not {other:?}"),
    }
}

fn floats(message: &OscMessage) -> (f32, f32) {
    match message.args[..] {
        [OscType::Float(level), OscType::Float(draw)] => (level, draw),
        ref other => panic!("Level and a draw, not {other:?}"),
    }
}

/// End to end: Pulse streams Level and its seeded draws at 25 Hz once the transport plays, with
/// a beat each second; Stop holds it (nothing more, no End); removing the device sends its End
/// once, through the route as it stood, and the thread ends with the scheduler.
#[test]
fn pulse_streams_over_udp_holds_on_stop_and_says_goodbye_once_on_removal() {
    let receiver = TestReceiver::bind().unwrap();
    let project = udp_project(&receiver, &[5], &[0.0]);
    let handle = spawn(project.clone());
    let thread = handle.generator_thread();
    handle.send(SchedulerCommand::Play).unwrap();
    std::thread::sleep(MS(1_100));
    handle.send(SchedulerCommand::Stop).unwrap();
    let got = collect(&receiver, MS(150), MS(3_000));
    let levels: Vec<_> = got
        .iter()
        .filter(|(_, m)| m.addr == "/g0/pulse/level")
        .map(|(at, m)| (*at, floats(m)))
        .collect();
    assert!(
        (24..=31).contains(&levels.len()),
        "{} level ticks in 1.1 s",
        levels.len()
    );
    let mut draws = Random::new(5);
    for (_, (level, draw)) in &levels {
        assert_eq!(*level, 0.5);
        assert_eq!(
            *draw,
            draws.next_f64() as f32,
            "the seeded draws, in order, none lost"
        );
    }
    let spans: Vec<_> = levels.windows(2).map(|w| w[1].0 - w[0].0).collect();
    assert!(
        spans.iter().all(|span| *span > MS(30) && *span < MS(50)),
        "25 Hz: {spans:?}"
    );
    let beats: Vec<_> = got
        .iter()
        .filter(|(_, m)| m.addr == "/g0/pulse/beat")
        .map(|(_, m)| int(m))
        .collect();
    assert_eq!(beats, [1]);
    std::thread::sleep(MS(300));
    assert!(
        collect(&receiver, MS(100), MS(500)).is_empty(),
        "Stop holds"
    );
    let mut removed = project;
    removed.tracks[0].devices.clear();
    handle
        .send(SchedulerCommand::UpdateProject(removed))
        .unwrap();
    let goodbye = collect(&receiver, MS(300), MS(2_000));
    let goodbye: Vec<_> = goodbye
        .iter()
        .map(|(_, m)| (m.addr.as_str(), int(m)))
        .collect();
    assert_eq!(
        goodbye,
        [("/g0/pulse/beat", 0)],
        "the End once, nothing else"
    );
    drop(handle);
    assert_eq!(
        thread.strong_count(),
        0,
        "the generator thread ended with its scheduler"
    );
}

/// A generator that panics stops alone: its stream goes silent, a healthy one beside it
/// carries on, the status bar gets one error, the snapshot counts it, and the scheduler still
/// answers commands.
#[test]
fn a_panicking_generator_stops_alone_and_is_reported_once() {
    let receiver = TestReceiver::bind().unwrap();
    let handle = spawn(udp_project(&receiver, &[5, 666], &[0.0]));
    handle.send(SchedulerCommand::Play).unwrap();
    let got = collect(&receiver, MS(200), MS(1_000));
    let count = |addr: &str| got.iter().filter(|(_, m)| m.addr == addr).count();
    assert_eq!(
        count("/g1/pulse/level"),
        2,
        "the failing one: two ticks, then silence"
    );
    assert!(count("/g0/pulse/level") >= 20, "the healthy one carries on");
    let mut faults = Vec::new();
    let mut stalls = 0;
    while let Ok(event) = handle.events.try_recv() {
        match event {
            SchedulerEvent::GeneratorFault { device, fault, .. } => faults.push((device, fault)),
            SchedulerEvent::StreamStalled { .. } => stalls += 1,
            _ => {}
        }
    }
    assert_eq!(faults, [(DeviceId(11), Fault::Panicked)]);
    assert_eq!(stalls, 0, "a failed generator isn't also reported stalled");
    let generators = handle.snapshot.lock().unwrap().generators.clone();
    let failed = generators
        .iter()
        .find(|g| g.device == DeviceId(11))
        .unwrap();
    assert_eq!(failed.faults.count(Fault::Panicked), 1);
    let healthy = generators
        .iter()
        .find(|g| g.device == DeviceId(10))
        .unwrap();
    assert!(healthy.faults.is_empty());
    handle.send(SchedulerCommand::Stop).unwrap();
    std::thread::sleep(MS(100));
    assert!(
        !handle.snapshot.lock().unwrap().playing,
        "the scheduler answers"
    );
}

/// A generator that never returns stops every stream on its thread, but nothing else:
/// clip hits keep their times, its stream is reported stalled, and shutdown waits for the thread
/// only a bounded time.
#[test]
fn a_hung_generator_stalls_its_streams_but_not_the_scheduler() {
    hung_generator(777, &RELEASE);
}

/// A hung generator again, one that truly spins: its thread takes a whole core for as long as it
/// hangs (the process's CPU time keeps pace with the wall clock), and the scheduler still sends
/// every clip hit within the same bound.
#[test]
fn a_spinning_generator_takes_its_own_core_and_the_clip_hits_keep_their_times() {
    hung_generator(778, &RELEASE_SPIN);
}

/// How far a clip hit may land from its time while a generator hangs. The hang lasts over a
/// second, so a scheduler that waited on the generator thread would miss by far more; a debug
/// build sharing the machine with other real-time tests (`check-fast.sh` runs them in parallel)
/// can slip a few milliseconds (3.9 ms seen at load 14 on 2026-12-03).
const HUNG_HIT_BOUND: Duration = Duration::from_millis(10);

/// The process's CPU time so far, every thread's (user and system).
#[cfg(target_os = "macos")]
fn cpu_time() -> Duration {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: getrusage writes the whole struct for RUSAGE_SELF.
    let usage = unsafe {
        assert_eq!(libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()), 0);
        usage.assume_init()
    };
    let time = |t: libc::timeval| {
        Duration::from_secs(t.tv_sec as u64) + Duration::from_micros(t.tv_usec as u64)
    };
    time(usage.ru_utime) + time(usage.ru_stime)
}

fn hung_generator(seed: u64, release: &AtomicBool) {
    let receiver = TestReceiver::bind().unwrap();
    let mut project = udp_project(&receiver, &[seed], &[0.0]);
    let mut clip = Clip::new(ClipId(1), "hits", BeatTime(960), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = true;
    let track = &mut project.tracks[0];
    clip.events = (0..4)
        .map(|i| {
            track.hit(
                &mut project.definitions,
                BeatTime(240 * i),
                OscAddress::Absolute("/hit".into()),
                vec![],
                || DeviceId(1),
            )
        })
        .collect();
    track.slots[0].clip = Some(clip);
    let handle = spawn(project);
    handle
        .send(SchedulerCommand::Launch(TrackId(1), 0))
        .unwrap();
    #[cfg(target_os = "macos")]
    let (cpu, wall) = (cpu_time(), Instant::now());
    let got = collect(&receiver, MS(400), MS(1_600));
    #[cfg(target_os = "macos")]
    if std::ptr::eq(release, &RELEASE_SPIN) {
        let (cpu, wall) = (cpu_time() - cpu, wall.elapsed());
        assert!(
            cpu >= wall.mul_f64(0.8),
            "a spinning generator takes a core: {cpu:?} of CPU in {wall:?}"
        );
    }
    let hits: Vec<Instant> = got
        .iter()
        .filter(|(_, m)| m.addr == "/hit")
        .map(|(at, _)| *at)
        .collect();
    let levels = got
        .iter()
        .filter(|(_, m)| m.addr == "/g0/pulse/level")
        .count();
    assert_eq!(levels, 3, "three ticks, then the hang");
    assert!(hits.len() >= 10, "{} hits", hits.len());
    let first = hits[0];
    for (i, hit) in hits.iter().enumerate() {
        // 120 bpm: a quarter beat every 125 ms.
        let due = first + MS(125) * i as u32;
        let off = if *hit > due { *hit - due } else { due - *hit };
        assert!(
            off < HUNG_HIT_BOUND,
            "hit {i} {off:?} off its time with the generator hung"
        );
    }
    let stalled = std::iter::from_fn(|| handle.events.try_recv().ok()).any(|event| {
        matches!(
            event,
            SchedulerEvent::StreamStalled {
                device: DeviceId(10),
                ..
            }
        )
    });
    assert!(stalled, "its stream reported stalled");
    let thread = handle.generator_thread();
    let start = Instant::now();
    drop(handle);
    assert!(
        start.elapsed() < MS(1_000),
        "shutdown took {:?}",
        start.elapsed()
    );
    assert_eq!(
        thread.strong_count(),
        1,
        "the hung thread was left, not waited for"
    );
    release.store(true, Ordering::Relaxed);
    let start = Instant::now();
    while thread.strong_count() > 0 && start.elapsed() < MS(2_000) {
        std::thread::sleep(MS(10));
    }
    assert_eq!(thread.strong_count(), 0, "released, it ends on its own");
}

/// The tick due at D reads its parameter's envelope at D, whatever an output's delay. A
/// ramp on Level, echoed by Pulse, goes through outputs with latency 0, +600 ms and −600 ms (a
/// stream ignores negative delay). Each tick is known by its payload, not by when it arrived:
/// Pulse draws once a tick from its seeded source, so the k-th draw is tick k, due at run time
/// k × 40 ms (one period). Its Level must be the ramp there, on every output. How late a tick
/// arrives is delivery's business (the hung-generator test and the timing runs), not this test's.
#[test]
fn a_tick_reads_its_parameters_envelope_at_its_own_time_whatever_the_delay() {
    let receiver = TestReceiver::bind().unwrap();
    let mut project = udp_project(&receiver, &[5], &[0.0, 600.0, -600.0]);
    let mut clip = Clip::new(ClipId(1), "ramp", BeatTime(960 * 8), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = false;
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        region: None,
        target: ArgumentRef {
            device: DeviceRef::Chain(DeviceId(10)),
            parameter: ParameterKey("level".into()),
            field: FieldKey("value".into()),
        },
        points: vec![
            Breakpoint::new(BeatTime(0), 0.0),
            Breakpoint::new(BeatTime(960 * 8), 1.0),
        ],
    }));
    project.tracks[0].slots[0].clip = Some(clip);
    let handle = spawn(project);
    handle
        .send(SchedulerCommand::Launch(TrackId(1), 0))
        .unwrap();
    let got = collect(&receiver, MS(200), MS(2_500));
    drop(handle);
    let mut draws = Random::new(5);
    let tick_of: std::collections::HashMap<u32, u64> = (0..1_000)
        .map(|k| ((draws.next_f64() as f32).to_bits(), k))
        .collect();
    let mut by_tick: std::collections::BTreeMap<u64, Vec<f32>> = Default::default();
    for (_, message) in got.iter().filter(|(_, m)| m.addr == "/g0/pulse/level") {
        let (level, draw) = floats(message);
        let tick = tick_of[&draw.to_bits()];
        by_tick.entry(tick).or_default().push(level);
    }
    assert!(by_tick.len() > 40, "{} ticks", by_tick.len());
    // 120 bpm: the ramp rises 0 to 1 over 8 beats (4 s), so 0.01 a 40 ms period.
    for (tick, levels) in &by_tick {
        let ramp = *tick as f32 * 0.01;
        for level in levels {
            assert!(
                (level - ramp).abs() < TICK_TOLERANCE,
                "tick {tick} (due {} ms): Level {level}, the ramp there {ramp}",
                tick * 40
            );
        }
    }
    let complete = by_tick.values().filter(|levels| levels.len() == 3).count();
    assert!(complete > 20, "{complete} ticks reached all three outputs");
}

/// How near a tick's Level must be to the ramp at its due time: f32 rounding only (measured
/// 6e-8 on 2026-12-03). The ramp moves 0.00025 a millisecond, so a read at render time, up to the
/// lead (20 ms) early, would be off by up to 0.005.
const TICK_TOLERANCE: f32 = 1e-6;

/// The scheduler's end owes a full control queue what it couldn't take, the latest values and
/// each stream's latest clock coalesced, and sends it once there is room.
#[test]
fn a_full_control_queue_is_owed_the_latest_state_and_gets_it_later() {
    let (control, rx) = std::sync::mpsc::sync_channel(1);
    let mut generators = Generators {
        control: Some(control),
        outbox: VecDeque::new(),
        values: None,
        values_owed: false,
        known: vec![Known {
            id: ID,
            instance: 0,
            epoch: 0,
            kind: pulse(1),
            clock: RunClock::new(),
        }],
        thread: None,
        alive: std::sync::Weak::new(),
    };
    let t0 = Instant::now();
    let mut open = RunClock::new();
    open.open(t0);
    let reaper = Reaper::spawn().unwrap();
    let first = Arc::new(Values::default());
    let second = Arc::new(Values::default());
    generators.publish(&first, &reaper);
    generators.push(Control::Clock {
        stream: ID,
        clock: open,
    });
    generators.flush();
    let mut closed = open;
    closed.close(t0 + MS(5));
    generators.push(Control::Clock {
        stream: ID,
        clock: closed,
    });
    generators.publish(&second, &reaper);
    assert!(generators.owed());
    assert_eq!(generators.outbox.len(), 1, "the clocks coalesced");
    let received: Vec<_> = std::iter::from_fn(|| {
        let message = rx.try_recv().ok();
        generators.flush();
        message
    })
    .collect();
    assert!(!generators.owed());
    assert!(matches!(&received[0], Control::Values(v) if Arc::ptr_eq(v, &first)));
    assert!(matches!(&received[1], Control::Values(v) if Arc::ptr_eq(v, &second)));
    assert!(matches!(&received[2], Control::Clock { clock, .. } if *clock == closed));
    assert_eq!(received.len(), 3);
}

/// The scheduler's end with no thread: the test reads what it is sent from `rx`.
fn detached(
    capacity: usize,
    known: Vec<Known>,
) -> (Generators, std::sync::mpsc::Receiver<Control>) {
    let (control, rx) = std::sync::mpsc::sync_channel(capacity);
    let generators = Generators {
        control: Some(control),
        outbox: VecDeque::new(),
        values: None,
        values_owed: false,
        known,
        thread: None,
        alive: std::sync::Weak::new(),
    };
    (generators, rx)
}

/// What the thread was sent, as (stream, epoch) for a build, the stream for a removal; clocks and
/// values left out.
#[derive(Debug, PartialEq)]
enum Sent {
    Build(StreamId, u32),
    Remove(StreamId),
}

fn sent(rx: &std::sync::mpsc::Receiver<Control>) -> Vec<Sent> {
    rx.try_iter()
        .filter_map(|message| match message {
            Control::Build { stream, epoch, .. } => Some(Sent::Build(stream, epoch)),
            Control::Remove { stream } => Some(Sent::Remove(stream)),
            _ => None,
        })
        .collect()
}

/// The scheduler side of a project: its streams, as `UpdateProject` leaves them.
struct Side {
    streams: Streams,
    blocks: SyncSender<Block>,
    reaper: Reaper,
    values: Arc<Values>,
}

impl Side {
    fn new() -> Self {
        let (blocks, rx) = streams::channel();
        Self {
            streams: Streams::new(rx),
            blocks,
            reaper: Reaper::spawn().unwrap(),
            values: Arc::default(),
        }
    }

    fn sync(&mut self, generators: &mut Generators, project: &Project, structural: bool) {
        if structural {
            self.streams.update(project, Instant::now());
        }
        generators.sync(
            &mut self.streams,
            project,
            &self.values,
            structural,
            &self.reaper,
        );
    }

    /// A block for the stream's current epoch carrying a Panicked fault; the kinds then noted for
    /// the status bar.
    fn panic(&mut self, epoch: u32) -> Vec<Fault> {
        let mut faults = crate::generator::Faults::default();
        faults.add(Fault::Panicked);
        self.blocks
            .try_send(Block {
                stream: ID,
                epoch,
                tick: 0,
                at: RunTime::ZERO,
                next: RunTime(u64::MAX),
                messages: Vec::new(),
                faults,
                last: false,
            })
            .unwrap();
        self.streams.receive(Instant::now());
        self.streams
            .take_unreported()
            .into_iter()
            .map(|(_, fault)| fault)
            .collect()
    }
}

/// A device deleted and restored (undo) is a new stream: the old one's removal, then a fresh
/// build at a new epoch. A declaration change (a new seed) rebuilds at a new epoch, never removes;
/// a change of any other setting (an id offset) rebuilds at the same epoch; a parameter value
/// builds nothing, whether it comes as a value command or with a structural update, and doesn't
/// make the next unrelated update rebuild.
#[test]
fn sync_removes_a_deleted_device_builds_its_restoration_afresh_and_rebuilds_an_edited_one() {
    let (mut generators, rx) = detached(64, Vec::new());
    let mut side = Side::new();
    let project = pulse_project(9, &[1], &[0.0]);
    side.sync(&mut generators, &project, true);
    let [Sent::Build(ID, first)] = sent(&rx)[..] else {
        panic!("one build");
    };
    let mut deleted = project.clone();
    deleted.tracks[0].devices.clear();
    side.sync(&mut generators, &deleted, true);
    assert_eq!(sent(&rx), [Sent::Remove(ID)]);
    side.sync(&mut generators, &project, true);
    let [Sent::Build(ID, restored)] = sent(&rx)[..] else {
        panic!("one build");
    };
    assert_ne!(restored, first, "the restored device is a new stream");
    let mut reseeded = project.clone();
    reseeded.tracks[0].devices[0].kind = pulse(2);
    side.sync(&mut generators, &reseeded, true);
    let [Sent::Build(ID, declared)] = sent(&rx)[..] else {
        panic!("a rebuild, no removal");
    };
    assert_ne!(declared, restored, "a new declaration moves the epoch");
    let mut edited = reseeded.clone();
    edited.tracks[0].devices[0].kind = DeviceKind::Pulse(PulseDevice {
        level: 0.25,
        seed: 2,
    });
    side.sync(&mut generators, &edited, false);
    side.sync(&mut generators, &edited, true);
    assert_eq!(sent(&rx), [], "a parameter value rebuilds nothing");
    let mut particles = edited.clone();
    particles.tracks[0].devices[0].kind = DeviceKind::Particles(Box::default());
    side.sync(&mut generators, &particles, true);
    let [Sent::Build(ID, declared)] = sent(&rx)[..] else {
        panic!("a rebuild");
    };
    let mut offset = particles.clone();
    let DeviceKind::Particles(device) = &mut offset.tracks[0].devices[0].kind else {
        unreachable!()
    };
    device.settings.id_offset = 100;
    side.sync(&mut generators, &offset, true);
    assert_eq!(sent(&rx), [Sent::Build(ID, declared)], "the same epoch");
    let mut counted = offset.clone();
    let DeviceKind::Particles(device) = &mut counted.tracks[0].devices[0].kind else {
        unreachable!()
    };
    device.values.count = 12.0;
    side.sync(&mut generators, &counted, true);
    let mut renamed = counted.clone();
    renamed.tracks[0].name = "Renamed".into();
    side.sync(&mut generators, &renamed, true);
    assert_eq!(sent(&rx), [], "nothing but values and a name changed");
}

/// A removal a full control queue refused is owed, and goes once there is room.
#[test]
fn a_removal_the_full_queue_refused_is_sent_later() {
    let (mut generators, rx) = detached(1, Vec::new());
    let mut side = Side::new();
    let project = pulse_project(9, &[1], &[0.0]);
    side.sync(&mut generators, &project, true);
    assert!(generators.owed(), "the values took the one place");
    let mut deleted = project.clone();
    deleted.tracks[0].devices.clear();
    side.sync(&mut generators, &deleted, true);
    let received: Vec<_> = std::iter::from_fn(|| {
        let message = rx.try_recv().ok();
        generators.flush();
        message
    })
    .filter_map(|message| match message {
        Control::Build { stream, epoch, .. } => Some(Sent::Build(stream, epoch)),
        Control::Remove { stream } => Some(Sent::Remove(stream)),
        _ => None,
    })
    .collect();
    assert!(matches!(
        received[..],
        [Sent::Build(ID, _), Sent::Remove(ID)]
    ));
    assert!(!generators.owed());
}

/// Faults report once per kind per build: a second panic of the same generator says nothing new,
/// nor does one after a parameter edit (which doesn't restart it), but once one of its device's
/// settings changes (rebuilt) or it is restored, a panic reaches the status bar again.
#[test]
fn a_rebuilt_generators_next_fault_is_reported_again() {
    let (mut generators, _rx) = detached(64, Vec::new());
    let mut side = Side::new();
    let project = pulse_project(9, &[1], &[0.0]);
    side.sync(&mut generators, &project, true);
    let epoch = generators.known[0].epoch;
    assert_eq!(side.panic(epoch), [Fault::Panicked]);
    assert_eq!(side.panic(epoch), [], "once per kind");
    assert!(side.streams.status()[0].failed, "failed, and silent");
    let mut edited = project.clone();
    edited.tracks[0].devices[0].kind = DeviceKind::Pulse(PulseDevice {
        level: 0.25,
        ..PulseDevice::default()
    });
    side.sync(&mut generators, &edited, true);
    assert_eq!(side.panic(epoch), [], "a parameter value rebuilds nothing");
    assert!(
        side.streams.status()[0].failed,
        "a parameter value leaves it failed"
    );
    edited.tracks[0].devices[0].kind = DeviceKind::Pulse(PulseDevice {
        level: 0.25,
        seed: 2,
    });
    side.sync(&mut generators, &edited, true);
    assert!(
        !side.streams.status()[0].failed,
        "built again: not failed until it fails again"
    );
    let epoch = generators.known[0].epoch;
    assert_eq!(side.panic(epoch), [Fault::Panicked], "after a rebuild");
    assert!(side.streams.status()[0].failed);
    let mut deleted = edited.clone();
    deleted.tracks[0].devices.clear();
    side.sync(&mut generators, &deleted, true);
    side.sync(&mut generators, &edited, true);
    let epoch = generators.known[0].epoch;
    assert_eq!(side.panic(epoch), [Fault::Panicked], "after a restoration");
    assert_eq!(
        side.streams.status()[0].faults.count(Fault::Panicked),
        5,
        "the counts stand"
    );
}

/// Shutdown with a full control queue keeps taking blocks while it waits to hand over the
/// removals, so the thread is never kept waiting to send a last block; then the queue closes.
#[test]
fn shutdown_takes_blocks_while_a_full_queue_holds_the_removals_back() {
    let known = Known {
        id: ID,
        instance: 0,
        epoch: 0,
        kind: pulse(1),
        clock: RunClock::new(),
    };
    let (mut generators, rx) = detached(1, vec![known]);
    generators
        .control
        .as_ref()
        .unwrap()
        .try_send(Control::Values(Arc::default()))
        .unwrap();
    let thread = std::thread::spawn(move || {
        std::thread::sleep(MS(30));
        rx.iter()
            .filter(|message| matches!(message, Control::Remove { stream } if *stream == ID))
            .count()
    });
    let mut meanwhile = 0;
    generators.shutdown(|| meanwhile += 1);
    assert!(meanwhile > 0, "blocks taken while the queue was full");
    assert_eq!(
        thread.join().unwrap(),
        1,
        "the removal, then the queue closed"
    );
}

/// Measurements (`dev-hooks`): with packet diagnostics on, each Pulse tick sent reports one
/// `StreamTickSent` on its route, in tick order and a period apart, timed from its due instant;
/// and the generator thread records each render a lead ahead of its tick.
#[cfg(feature = "dev-hooks")]
#[test]
fn diagnostics_report_each_stream_tick_and_each_render() {
    let receiver = TestReceiver::bind().unwrap();
    let _alone = recording();
    renders::record(true);
    let handle = worker::spawn_hosting(
        udp_project(&receiver, &[5], &[0.0]),
        MS(20),
        measurements::Diagnostics::packets(true),
        faulty,
    )
    .unwrap();
    handle.send(SchedulerCommand::Play).unwrap();
    let mut ticks = Vec::new();
    let until = Instant::now() + MS(600);
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        if let Ok(SchedulerEvent::StreamTickSent {
            output,
            tick,
            due,
            first,
            last,
            longest,
            packets,
            messages,
        }) = handle.events.recv_timeout(left)
        {
            assert_eq!(output, TrackId(100));
            assert!(
                due <= first && first <= last && longest <= last - first,
                "nothing before its due time, in order: {due:?} {first:?} {last:?} {longest:?}"
            );
            assert!(packets >= 1 && messages >= packets, "{packets} {messages}");
            ticks.push((tick, due));
        }
    }
    handle.send(SchedulerCommand::Stop).unwrap();
    renders::record(false);
    let rendered = renders::take();
    assert!(ticks.len() >= 10, "{} ticks in 0.6 s at 25 Hz", ticks.len());
    for pair in ticks.windows(2) {
        assert_eq!(pair[1].0, pair[0].0 + 1, "every tick, in order: {ticks:?}");
        let span = pair[1].1 - pair[0].1;
        assert!(span > MS(35) && span < MS(45), "25 Hz: {span:?}");
    }
    // Other tests' generators may render while recording is on; this stream's ticks are among
    // what was recorded, each rendered before it fell due, except the first: it falls due as the
    // gate opens, and is rendered then.
    for (_, due) in ticks.iter().skip(1) {
        let render = rendered
            .iter()
            .find(|render| render.due == *due)
            .unwrap_or_else(|| panic!("a render for the tick due at {due:?}"));
        assert_eq!(render.lead, LEAD);
        assert!(render.began < render.due, "{render:?}");
    }
}

// The real Particles generator, hosted by hand, feeding the scheduler's streams: no thread.

/// Values as stored, but Clear on for every tick due at or after `.0`.
struct ClearFrom(Instant);

impl Reader for ClearFrom {
    fn read(&self, fields: &[FieldRef], at: Instant, out: &mut [Option<f64>], _: &mut Recall) {
        for (field, out) in fields.iter().zip(out) {
            *out =
                (field.parameter.key.0 == "clear").then_some(if at >= self.0 { 1.0 } else { 0.0 });
        }
    }
}

/// A Particles device (three points, Update and End on) on the scheduler tests' track 1, routed
/// to output 201 with `delay_ms`, hosted by hand: the generator renders into the block queue,
/// and the streams send what falls due, each message kept as (its output's key, the point id).
struct Bench {
    project: Project,
    streams: Streams,
    stages: crate::scheduler::output_stage::OutputStages,
    hosted: Option<Hosted>,
    blocks: SyncSender<Block>,
    pool: Pool,
    reader: ClearFrom,
    playing: bool,
    /// A block carrying an End has been rendered.
    rendered_end: bool,
    sent: Vec<(&'static str, i64)>,
}

impl Bench {
    fn new(delay_ms: f64, clear: Instant, t0: Instant) -> Self {
        let mut project = crate::scheduler::tests::project(delay_ms, true);
        project.tracks[0].devices.push(Device {
            id: ID.device,
            name: "Particles".into(),
            active: true,
            expanded: false,
            kind: DeviceKind::Particles(Box::default()),
        });
        let (blocks, rx) = streams::channel();
        let mut streams = Streams::new(rx);
        streams.update(&project, t0);
        let stages = crate::scheduler::output_stage::OutputStages::new(
            &project,
            crate::scheduler::parameter_controls::controls(&project),
            t0,
        );
        let (_, _, epoch, _) = streams.live().next().unwrap();
        let kind = project.tracks[0].devices.last().unwrap().kind.clone();
        let mut bench = Self {
            hosted: Some(Hosted::new(ID, epoch, &kind, crate::generator::build)),
            project,
            streams,
            stages,
            blocks,
            pool: Pool::default(),
            reader: ClearFrom(clear),
            playing: false,
            rendered_end: false,
            sent: Vec::new(),
        };
        bench.transport(true, t0);
        bench
    }

    /// Play or Stop at `at`: the stream's gate, and the run clock the generator thread is sent.
    fn transport(&mut self, playing: bool, at: Instant) {
        self.playing = playing;
        self.streams.gate_stored(&self.project, playing, at);
        if let (Some(hosted), Some((_, _, _, clock))) =
            (&mut self.hosted, self.streams.live().next())
        {
            hosted.clock = clock;
        }
    }

    /// Apply a project edit to Device On as an envelope makes it, at the beat `at`: the stream's
    /// gate, and the run clock the generator thread is sent.
    fn beat(&mut self, edit: fn(&mut Project), at: Instant) {
        edit(&mut self.project);
        self.streams.switch_stored(&self.project, at);
        if let (Some(hosted), Some((_, _, _, clock))) =
            (&mut self.hosted, self.streams.live().next())
        {
            hosted.clock = clock;
        }
    }

    /// Delete the device at `at`; the generator thread then sends its farewell.
    fn delete(&mut self, at: Instant) {
        self.remove(
            |project| {
                project.tracks[0]
                    .devices
                    .retain(|device| device.id != ID.device)
            },
            at,
        );
    }

    /// Apply a project edit at `at` as a command does: the streams, their gates, and the run
    /// clock the generator thread is sent.
    fn edit(&mut self, edit: fn(&mut Project), at: Instant) {
        edit(&mut self.project);
        self.streams.update(&self.project, at);
        self.transport(self.playing, at);
    }

    /// Remove the device by `edit` (deleting it or its track) at `at`; the generator thread then
    /// sends its farewell.
    fn remove(&mut self, edit: fn(&mut Project), at: Instant) {
        edit(&mut self.project);
        self.streams.update(&self.project, at);
        self.streams.gate_stored(&self.project, self.playing, at);
        let mut gone = self.hosted.take().unwrap();
        for block in gone.take_former() {
            self.blocks.try_send(block).unwrap();
        }
        let last = gone.farewell(&mut self.pool).unwrap();
        self.blocks.try_send(last).unwrap();
    }

    /// Run to `until` in 1 ms steps.
    fn run(&mut self, from: Instant, until: Instant) {
        let mut now = from;
        while now <= until {
            if let Some(hosted) = &mut self.hosted {
                let (blocks, rendered_end) = (&self.blocks, &mut self.rendered_end);
                let mut send = |block: Block| {
                    *rendered_end |= block.messages.iter().any(|message| message.output == 1);
                    blocks.try_send(block)
                };
                assert!(hosted.render_due(now, &self.reader, &mut self.pool, &mut send));
            }
            self.streams.receive(now);
            while let Some(packet) =
                self.streams
                    .next_packet(now, &self.project, &mut self.stages, &|_| true)
            {
                let rosc::OscPacket::Message(message) = packet.packet else {
                    panic!("Bundle is off");
                };
                let key = if packet.sources[0]
                    == crate::source::Source::generator(ID.track, ID.device, "end")
                {
                    "end"
                } else {
                    "update"
                };
                let id = match message.args[0] {
                    OscType::Int(id) => i64::from(id),
                    OscType::Float(id) => id as i64,
                    ref other => panic!("an id, not {other:?}"),
                };
                self.sent.push((key, id));
            }
            now += MS(1);
        }
    }

    /// Each point the receiver was told of, and each End it got.
    fn points_and_ends(&self) -> (std::collections::BTreeSet<i64>, Vec<i64>) {
        let points = self
            .sent
            .iter()
            .filter(|(key, _)| *key == "update")
            .map(|(_, id)| *id);
        let mut ends: Vec<_> = self
            .sent
            .iter()
            .filter(|(key, _)| *key == "end")
            .map(|(_, id)| *id)
            .collect();
        ends.sort();
        (points.collect(), ends)
    }
}

/// Clear on, then the device deleted while the tick carrying the Ends waits out the lead (or
/// with the transport stopped inside the lead, then deleted while stopped): the generator counts
/// those Ends sent, so its farewell doesn't repeat them, and the scheduler still sends them.
/// Every point the receiver was told of ends exactly once, at +0 and +200 ms.
#[test]
fn deleting_particles_within_the_lead_after_clear_ends_every_point_once() {
    for delay_ms in [0.0, 200.0] {
        for stopped in [false, true] {
            let case = format!("+{delay_ms} ms, stopped {stopped}");
            let t0 = Instant::now();
            let mut bench = Bench::new(delay_ms, t0 + MS(300), t0);
            let mut now = t0;
            while !bench.rendered_end {
                bench.run(now, now);
                now += MS(1);
                assert!(now < t0 + MS(1_000), "{case}: Clear ends the points");
            }
            if stopped {
                bench.transport(false, now + MS(1));
                bench.run(now + MS(1), now + MS(100));
                now += MS(100);
            }
            assert!(
                bench.sent.iter().all(|(key, _)| *key == "update"),
                "{case}: no End yet"
            );
            bench.delete(now + MS(1));
            bench.run(now + MS(1), now + MS(500));
            let (points, ends) = bench.points_and_ends();
            assert_eq!(points.len(), 3, "{case}");
            assert_eq!(
                ends,
                points.into_iter().collect::<Vec<_>>(),
                "{case}: each End once"
            );
        }
    }
}

fn mute(project: &mut Project) {
    project.tracks[0].mixer.active = false;
}

fn device_off(project: &mut Project) {
    project.tracks[0]
        .devices
        .iter_mut()
        .find(|device| device.id == ID.device)
        .unwrap()
        .active = false;
}

fn delete_device(project: &mut Project) {
    project.tracks[0]
        .devices
        .retain(|device| device.id != ID.device);
}

fn delete_track(project: &mut Project) {
    project.tracks.retain(|track| track.id != ID.track);
}

/// Deleting the device or its track while the track is muted or the device off (decided
/// 2026-12-04): every point the receiver was told of ends exactly once, and after the closing
/// nothing but Ends goes (the points freeze). With the points moving; with Clear's Ends rendered
/// and held when the valve closes; and with them stamped, waiting on the delay, when it closes.
#[test]
fn deleting_particles_while_muted_or_off_ends_every_point_once() {
    type Edit = fn(&mut Project);
    let closes: [(&str, Edit); 2] = [("muted", mute), ("device off", device_off)];
    let removals: [(&str, Edit); 2] = [("device", delete_device), ("track", delete_track)];
    for delay_ms in [0.0, 200.0] {
        for (closed, close) in closes {
            for (removed, remove) in removals {
                for clear in ["no Clear", "Ends held", "Ends stamped"] {
                    let case = format!("+{delay_ms} ms, {closed}, {removed} deleted, {clear}");
                    let t0 = Instant::now();
                    let cleared = if clear == "no Clear" {
                        MS(60_000)
                    } else {
                        MS(300)
                    };
                    let mut bench = Bench::new(delay_ms, t0 + cleared, t0);
                    let mut now = t0;
                    if clear == "no Clear" {
                        bench.run(t0, t0 + MS(300));
                        now = t0 + MS(300);
                    } else {
                        while !bench.rendered_end {
                            bench.run(now, now);
                            now += MS(1);
                            assert!(now < t0 + MS(1_000), "{case}: Clear ends the points");
                        }
                        if clear == "Ends stamped" {
                            // Past their due time: stamped, and on their way (+0 ms) or
                            // waiting on the delay (+200 ms).
                            bench.run(now, now + MS(40));
                            now += MS(40);
                        }
                    }
                    bench.edit(close, now + MS(1));
                    let before = bench.sent.len();
                    bench.run(now + MS(1), now + MS(400));
                    assert!(
                        bench.sent[before..].iter().all(|(key, _)| *key == "end"),
                        "{case}: frozen, nothing but Ends: {:?}",
                        &bench.sent[before..]
                    );
                    bench.remove(remove, now + MS(401));
                    bench.run(now + MS(401), now + MS(900));
                    assert!(
                        bench.sent[before..].iter().all(|(key, _)| *key == "end"),
                        "{case}: nothing but Ends after the closing, the removal included: {:?}",
                        &bench.sent[before..]
                    );
                    let (points, ends) = bench.points_and_ends();
                    assert_eq!(points.len(), 3, "{case}");
                    assert_eq!(
                        ends,
                        points.into_iter().collect::<Vec<_>>(),
                        "{case}: each End once"
                    );
                }
            }
        }
    }
}

/// Deleting the device or its track while an envelope holds it off (decided 2026-12-11): what was
/// stamped before the off beat still goes, the delayed tail included; then the removal, a
/// command, lets nothing but Ends through, and every point the receiver was told of ends exactly
/// once.
#[test]
fn deleting_particles_while_an_envelope_holds_them_off_ends_every_point_once() {
    type Edit = fn(&mut Project);
    let removals: [(&str, Edit); 2] = [("device", delete_device), ("track", delete_track)];
    for delay_ms in [0.0, 200.0] {
        for (removed, remove) in removals {
            let case = format!("+{delay_ms} ms, {removed} deleted");
            let t0 = Instant::now();
            let mut bench = Bench::new(delay_ms, t0 + MS(60_000), t0);
            bench.run(t0, t0 + MS(300));
            let now = t0 + MS(300);
            let at_beat = bench.sent.len();
            bench.beat(device_off, now + MS(1));
            bench.run(now + MS(1), now + MS(400));
            let tail = bench.sent[at_beat..]
                .iter()
                .filter(|(key, _)| *key == "update")
                .count();
            if delay_ms > 0.0 {
                assert!(tail > 0, "{case}: the delayed tail goes");
            } else {
                assert_eq!(tail, 0, "{case}: frozen at the beat");
            }
            let before = bench.sent.len();
            bench.remove(remove, now + MS(401));
            bench.run(now + MS(401), now + MS(900));
            assert!(
                bench.sent[before..].iter().all(|(key, _)| *key == "end"),
                "{case}: nothing but Ends after the removal: {:?}",
                &bench.sent[before..]
            );
            let (points, ends) = bench.points_and_ends();
            assert_eq!(points.len(), 3, "{case}");
            assert_eq!(
                ends,
                points.into_iter().collect::<Vec<_>>(),
                "{case}: each End once"
            );
        }
    }
}
