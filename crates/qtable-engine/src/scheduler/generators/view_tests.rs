//! Tests of the points feed on the generator thread (`crate::points`): neither side waits for the
//! other, nothing is written unwatched, a session hides an earlier watch's views, a slot goes with
//! its stream, a generator with no picture shows none, and a watched stream sends exactly what an
//! unwatched one does (the golden streams). `Hosted` and `Host` run with every instant passed in:
//! no thread of their own and no clock.
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, TrySendError};
use std::time::{Duration, Instant};

use super::host::{Host, Hosted, Pool, Reader};
use super::{Control, Queues, returns};
use crate::generator::driver::{self, Timeline};
use crate::generator::{Block, Generator, PointsView, RunClock, RunTime, StreamId, Tick};
use crate::model::*;
use crate::points::{ViewRead, Views};
use crate::scheduler::values::Recall;

const MS: fn(u64) -> Duration = Duration::from_millis;
const ID: StreamId = StreamId {
    track: TrackId(1),
    device: DeviceId(10),
};

/// How long a test waits before deciding a call has blocked.
const BLOCKED: Duration = Duration::from_secs(2);

fn particles() -> DeviceKind {
    DeviceKind::Particles(Box::default())
}

/// Each slot reads its stored value.
struct Stored;

impl Reader for Stored {
    fn read(&self, _: &[FieldRef], _: Instant, out: &mut [Option<f64>], _: &mut Recall) {
        out.fill(None);
    }
}

/// A parameter timeline read at each window's end, through the stream's run clock.
struct Timed {
    clock: RunClock,
    timeline: Timeline,
}

impl Reader for Timed {
    fn read(&self, _: &[FieldRef], at: Instant, out: &mut [Option<f64>], _: &mut Recall) {
        let mut values = vec![0.0; out.len()];
        driver::Values::read(&self.timeline, self.clock.read(at), &mut values);
        for (out, value) in out.iter_mut().zip(values) {
            *out = Some(value);
        }
    }
}

/// A hosted device of `kind` whose gate opened at `t0`.
fn hosted(kind: &DeviceKind, t0: Instant) -> Hosted {
    let mut hosted = Hosted::new(ID, 1, kind, crate::generator::build);
    hosted.clock.open(t0);
    hosted
}

/// Render what is due by `now`, keeping each block delivered.
fn render(hosted: &mut Hosted, now: Instant, reader: &dyn Reader, blocks: &mut Vec<Block>) {
    let mut pool = Pool::default();
    let mut send = |block: Block| -> Result<(), TrySendError<Block>> {
        blocks.push(block);
        Ok(())
    };
    assert!(hosted.render_due(now, reader, &mut pool, &mut send));
}

fn view(views: &Views) -> PointsView {
    match views.read(ID) {
        ViewRead::View(view) => view,
        other => panic!("a view, not {other:?}"),
    }
}

/// With the reader holding the slots, a watched render returns and delivers its blocks without
/// waiting, and skips the view; the next pass, the slots free, writes the newest tick's view.
#[test]
fn a_watched_render_never_waits_for_the_reader() {
    let t0 = Instant::now();
    let views = Arc::new(Views::default());
    views.set_session(1);
    let mut hosted = hosted(&particles(), t0);
    let held = views.hold();
    let (done, finished) = mpsc::channel();
    let thread_views = Arc::clone(&views);
    let worker = std::thread::spawn(move || {
        let (mut blocks, mut scratch, mut gone) = (Vec::new(), PointsView::EMPTY, Vec::new());
        render(&mut hosted, t0 + MS(100), &Stored, &mut blocks);
        hosted.show(&thread_views, 1, &mut scratch, &mut gone);
        let _ = done.send(blocks);
        hosted
    });
    let finished = finished.recv_timeout(BLOCKED);
    drop(held);
    let mut hosted = worker.join().unwrap();
    let blocks = finished.expect("the render waited for the reader's lock");
    assert!(!blocks.is_empty(), "its blocks were delivered");
    assert_eq!(
        views.read(ID),
        ViewRead::Empty,
        "the held slots were skipped"
    );

    let (mut scratch, mut gone) = (PointsView::EMPTY, Vec::new());
    hosted.show(&views, 1, &mut scratch, &mut gone);
    let shown = view(&views);
    assert_eq!(shown.tick(), blocks.last().unwrap().tick);
    assert_eq!(shown.points().len(), 3, "the default three points");
}

/// With the generator thread holding the slots, a read returns at once, Missed; once they are
/// free it reads the view.
#[test]
fn a_read_never_waits_for_the_generator_thread() {
    let t0 = Instant::now();
    let views = Arc::new(Views::default());
    views.set_session(1);
    let mut hosted = hosted(&particles(), t0);
    let (mut blocks, mut scratch, mut gone) = (Vec::new(), PointsView::EMPTY, Vec::new());
    render(&mut hosted, t0 + MS(100), &Stored, &mut blocks);
    hosted.show(&views, 1, &mut scratch, &mut gone);

    let held = views.hold();
    let (done, finished) = mpsc::channel();
    let reader = Arc::clone(&views);
    let thread = std::thread::spawn(move || {
        let _ = done.send(reader.read(ID));
    });
    let read = finished.recv_timeout(BLOCKED);
    drop(held);
    thread.join().unwrap();
    assert_eq!(
        read.expect("the read waited for the lock"),
        ViewRead::Missed
    );
    assert_eq!(view(&views).tick(), blocks.last().unwrap().tick);
}

/// The generator thread's loop, by hand: unwatched it writes nothing; a watch gets the newest
/// view on the next pass, rendered or not; a new session hides the old one's views until then; a
/// slot goes with its stream, at once or, if the reader held the slots, on a later pass, and
/// before a new stream of the same id (a device restored by undo) writes its own.
#[test]
fn the_feed_writes_only_while_watched_and_a_slot_goes_with_its_stream() {
    let t0 = Instant::now();
    let views = Arc::new(Views::default());
    let (_control, rx) = mpsc::sync_channel(8);
    let (blocks, received) = mpsc::sync_channel(1024);
    let (_returned, returned) = returns();
    let mut host = Host::new(
        rx,
        Queues {
            blocks,
            returns: returned,
            views: Arc::clone(&views),
        },
        crate::generator::build,
    );
    let build = |host: &mut Host, at: Instant| {
        host.apply(Control::Build {
            stream: ID,
            epoch: 1,
            kind: Box::new(particles()),
        });
        host.apply(Control::Clock {
            stream: ID,
            clock: opened(at),
        });
    };
    let last_tick = || received.try_iter().last().map(|block: Block| block.tick);
    build(&mut host, t0);

    assert!(host.render(t0 + MS(100)));
    host.show();
    let tick = last_tick().expect("blocks go unwatched");
    assert_eq!(views.slots(), 0, "unwatched, nothing is written");
    assert_eq!(views.read(ID), ViewRead::Empty);

    views.set_session(1);
    host.show();
    assert_eq!(
        view(&views).tick(),
        tick,
        "a watch gets the newest view at the next pass"
    );
    assert!(host.render(t0 + MS(300)));
    host.show();
    let tick = last_tick().unwrap();
    assert_eq!(view(&views).tick(), tick);

    // The reader holds the slots as a tick renders: the view is owed, and the loop wakes soon to
    // write it, though no tick is due (the clock closed, as at a Stop).
    let held = views.hold();
    assert!(host.render(t0 + MS(400)));
    host.apply(Control::Clock {
        stream: ID,
        clock: closed_at(t0, t0 + MS(400)),
    });
    host.show();
    drop(held);
    let tick = last_tick().unwrap();
    assert!(view(&views).tick() < tick, "skipped while held");
    assert!(
        host.wake(t0 + MS(400)).is_some_and(|at| at <= t0 + MS(405)),
        "a view owed wakes the loop soon"
    );
    host.show();
    assert_eq!(view(&views).tick(), tick, "written on the next pass");
    assert_eq!(host.wake(t0 + MS(400)), None, "stopped, nothing owed");
    host.apply(Control::Clock {
        stream: ID,
        clock: opened(t0),
    });

    views.set_session(2);
    assert_eq!(views.read(ID), ViewRead::Empty, "an earlier watch's view");
    host.show();
    assert_eq!(view(&views).tick(), tick);

    views.set_session(0);
    assert!(host.render(t0 + MS(500)));
    host.show();
    views.set_session(3);
    assert_eq!(
        views.read(ID),
        ViewRead::Empty,
        "nothing written while unwatched"
    );
    host.show();

    host.apply(Control::Remove { stream: ID });
    assert_eq!(views.slots(), 0, "the slot goes with the stream");

    build(&mut host, t0);
    assert!(host.render(t0 + MS(600)));
    host.show();
    assert_eq!(views.slots(), 1);
    let held = views.hold();
    host.apply(Control::Remove { stream: ID });
    drop(held);
    assert_eq!(
        views.slots(),
        1,
        "the reader held it: kept for a later pass"
    );
    assert!(
        host.wake(t0).is_some_and(|at| at <= t0 + MS(5)),
        "the stream gone, the next pass is soon"
    );
    host.show();
    assert_eq!(views.slots(), 0, "gone on the next pass");
    assert_eq!(host.wake(t0), None, "nothing hosted, nothing owed");

    build(&mut host, t0);
    assert!(host.render(t0 + MS(640)));
    host.show();
    assert_eq!(views.slots(), 1);
    let held = views.hold();
    host.apply(Control::Remove { stream: ID });
    build(&mut host, t0 + MS(650));
    drop(held);
    let _ = received.try_iter().count();
    assert!(host.render(t0 + MS(700)));
    host.show();
    assert_eq!(
        views.slots(),
        1,
        "the old slot went before the new stream's"
    );
    let restored = view(&views);
    assert_eq!(restored.tick(), last_tick().unwrap());
    assert!(restored.tick() < tick, "the new stream's own ticks");
}

/// A run clock opened at `t0`.
fn opened(t0: Instant) -> RunClock {
    let mut clock = RunClock::new();
    clock.open(t0);
    clock
}

/// A run clock opened at `t0` and closed at `at`.
fn closed_at(t0: Instant, at: Instant) -> RunClock {
    let mut clock = opened(t0);
    clock.close(at);
    clock
}

/// A settings edit while nothing renders (the clock closed, as at a Stop) rebuilds the generator,
/// which is asked for its view again: the points rebased into new, smaller bounds, with no new tick.
#[test]
fn a_rebuild_while_stopped_shows_the_rebased_points() {
    let t0 = Instant::now();
    let views = Views::default();
    views.set_session(1);
    let mut hosted = hosted(&particles(), t0);
    let (mut blocks, mut scratch, mut gone) = (Vec::new(), PointsView::EMPTY, Vec::new());
    render(&mut hosted, t0 + MS(2000), &Stored, &mut blocks);
    hosted.clock = closed_at(t0, t0 + MS(2000));
    hosted.show(&views, 1, &mut scratch, &mut gone);
    let small = ParticleBounds {
        x_min: 0.0,
        x_max: 1.0,
        y_min: 0.0,
        y_max: 1.0,
    };
    let inside = |view: &PointsView| {
        view.points()
            .iter()
            .all(|p| (0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y))
    };
    let before = view(&views);
    assert_eq!(before.points().len(), 3);
    assert!(
        !inside(&before),
        "a point lies outside the smaller bounds before the edit"
    );

    let mut device = ParticlesDevice::default();
    device.settings.bounds = small;
    device.values = ParticleValues::for_bounds(&small);
    hosted.build(
        1,
        &DeviceKind::Particles(Box::new(device)),
        crate::generator::build,
    );
    hosted.show(&views, 1, &mut scratch, &mut gone);
    let after = view(&views);
    assert_eq!(after.tick(), before.tick(), "no new tick");
    assert_eq!(after.points().len(), 3);
    assert!(
        inside(&after),
        "the view shows the rebased points: {:?}",
        after.points()
    );
}

/// A test generator with no picture: one value a tick.
struct Blind;

impl Generator for Blind {
    fn render(&mut self, tick: &mut Tick<'_>) -> Duration {
        tick.emit(0, &[OscArgument::Int(1)]);
        MS(40)
    }
}

/// A generator that keeps the default `view` leaves its stream's slot empty, watched.
#[test]
fn a_generator_without_a_view_leaves_the_slot_empty() {
    let t0 = Instant::now();
    let views = Views::default();
    views.set_session(1);
    let mut hosted = Hosted::new(ID, 1, &particles(), |_, _| Some(Box::new(Blind)));
    hosted.clock.open(t0);
    let (mut blocks, mut scratch, mut gone) = (Vec::new(), PointsView::EMPTY, Vec::new());
    render(&mut hosted, t0 + MS(100), &Stored, &mut blocks);
    hosted.show(&views, 1, &mut scratch, &mut gone);
    assert!(!blocks.is_empty());
    assert_eq!(views.slots(), 0);
    assert_eq!(views.read(ID), ViewRead::Empty);
}

/// A generator whose `view` panics: its stream sends on, it is not asked again, and nothing is
/// written.
#[test]
fn a_view_that_panics_leaves_the_stream_sending() {
    struct Panics;
    impl Generator for Panics {
        fn render(&mut self, tick: &mut Tick<'_>) -> Duration {
            tick.emit(0, &[OscArgument::Int(1)]);
            MS(40)
        }
        fn view(&self, _: &mut PointsView) -> bool {
            panic!("a view that fails");
        }
    }
    let t0 = Instant::now();
    let views = Views::default();
    views.set_session(1);
    let mut hosted = Hosted::new(ID, 1, &particles(), |_, _| Some(Box::new(Panics)));
    hosted.clock.open(t0);
    let (mut blocks, mut scratch, mut gone) = (Vec::new(), PointsView::EMPTY, Vec::new());
    render(&mut hosted, t0 + MS(100), &Stored, &mut blocks);
    hosted.show(&views, 1, &mut scratch, &mut gone);
    let before = blocks.len();
    render(&mut hosted, t0 + MS(300), &Stored, &mut blocks);
    hosted.show(&views, 1, &mut scratch, &mut gone);
    assert!(blocks.len() > before, "the stream sends on");
    assert!(
        blocks
            .iter()
            .all(|block| block.faults.count(crate::generator::Fault::Panicked) == 0),
        "no fault of the stream's"
    );
    assert_eq!(views.slots(), 0);
}

/// The golden scenario of `tests/particles_simulation.rs`, hosted rather than driven: the device
/// and its parameter timeline.
fn golden(motion: usize) -> (DeviceKind, Timeline) {
    let mut device = ParticlesDevice::default();
    device.settings.seed = 7;
    device.settings.id_offset = 100;
    device.settings.bounds = ParticleBounds::default();
    device.values = ParticleValues::for_bounds(&device.settings.bounds);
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
    device.values.motion = motion as f64;
    device.values.edges = [0.0, 1.0, 2.0, 0.0][motion];
    device.values.size_spread = 0.5;
    device.values.expand_in = 0.2;
    device.values.shrink_out = 0.3;
    let initial = ParticleParameter::ALL
        .iter()
        .map(|parameter| device.values.get(*parameter))
        .collect();
    let ms = |millis: u64| RunTime(millis * 1_000_000);
    let timeline = Timeline::new(initial)
        .set(ms(1000), ParticleParameter::Count.index(), 5.0)
        .set(ms(1800), ParticleParameter::Count.index(), 2.0)
        .set(ms(2300), ParticleParameter::Clear.index(), 1.0)
        .set(ms(2900), ParticleParameter::Clear.index(), 0.0);
    (DeviceKind::Particles(Box::new(device)), timeline)
}

/// The golden scenario hosted for 3.5 s of run time in 1 ms passes, watched in `session` (0:
/// unwatched), as the golden files write it; and how many views were written.
fn hosted_golden(motion: usize, session: u64) -> (String, usize) {
    let t0 = Instant::now();
    let (kind, timeline) = golden(motion);
    let mut hosted = hosted(&kind, t0);
    let reader = Timed {
        clock: hosted.clock,
        timeline,
    };
    let views = Views::default();
    views.set_session(session);
    let (mut blocks, mut scratch, mut gone) = (Vec::new(), PointsView::EMPTY, Vec::new());
    let mut written = 0;
    let mut last = None;
    for millis in 0..=3500 {
        render(&mut hosted, t0 + MS(millis), &reader, &mut blocks);
        if session != 0 {
            hosted.show(&views, session, &mut scratch, &mut gone);
            if let ViewRead::View(view) = views.read(ID)
                && last != Some(view.tick())
            {
                last = Some(view.tick());
                written += 1;
            }
        }
    }
    let end = RunTime(3500 * 1_000_000);
    let mut text = String::new();
    for block in blocks.iter().filter(|block| block.at <= end) {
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
    (text, written)
}

/// Each motion mode's golden stream, hosted with the view watched, is the golden file byte for
/// byte, and so is the same stream unwatched: watching changes nothing a receiver gets.
#[test]
fn a_golden_stream_is_unchanged_with_the_view_watched() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/particle-streams");
    for (motion, name) in ["drift", "bounce", "orbit", "flock"]
        .into_iter()
        .enumerate()
    {
        let golden = std::fs::read_to_string(dir.join(format!("{name}.txt"))).unwrap();
        let (watched, written) = hosted_golden(motion, 1);
        assert!(written > 80, "{name}: only {written} views written");
        assert!(
            watched == golden,
            "{name}: the watched stream differs from the golden"
        );
        let (unwatched, none) = hosted_golden(motion, 0);
        assert_eq!(none, 0);
        assert!(
            unwatched == golden,
            "{name}: the unwatched stream differs from the golden"
        );
    }
}
