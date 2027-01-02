//! The generator thread (designed and accepted 2026-12-03) and the scheduler's end of its control
//! channel.
//!
//! One thread, `qtable-generators`, is spawned with each scheduler and stops with it, so a load
//! spawns both afresh. It holds every generator and computes each stream's ticks a lead ahead of
//! their due time; the scheduler decides everything about when and whether a tick is sent, and
//! never calls a generator. The two meet only through bounded queues, and the scheduler side of
//! each uses `try_send`, so **the scheduler never waits on the generator thread**:
//!
//! - **Control** (scheduler to thread): a stream's build, its removal, its run clock, and each new
//!   value snapshot. If the queue is full the scheduler keeps what it owes, the latest value
//!   snapshot and each clock coalesced, and sends it on a later pass.
//! - **Blocks** (thread to scheduler): one per tick, read by `Streams::receive`.
//! - **Returns** (scheduler to thread): spent blocks, whose buffers the thread renders into
//!   again, so a render allocates nothing once its buffers have grown.
//!
//! A generator that panics is a fault: it is dropped and never called again until one of its
//! device's settings changes (a parameter edit doesn't rebuild it), the device is restored, or the
//! set reloaded, and the others carry on. One that overruns its period, floods or
//! emits what it may not is cut and counted (`host`). Faults ride on the blocks to the scheduler,
//! which reports the first of each kind per device to the status bar and publishes the counts in
//! the snapshot. A generator that never returns stalls only this thread: the scheduler reports
//! its stream stalled, and on shutdown waits for the thread a bounded time, then leaves it.
//!
//! On removal and on shutdown each stream's generator is asked for its farewell (the End of each
//! live point), which goes as its last block, through the routes as they stood.
//!
//! While a client watches (`crate::points`), the thread also copies each generator's view of its
//! newest tick into a slot the engine reads, after the tick's block has gone and with `try_lock`
//! only; the scheduler thread has no part in it.
mod host;
#[cfg(feature = "dev-hooks")]
pub mod renders;

#[cfg(test)]
mod ends_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod view_tests;

use std::collections::VecDeque;
use std::io;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::reaper::Reaper;
use super::streams::{Spent, Streams};
use super::values::Values;
use crate::generator::{Block, Generator, RunClock, StreamId};
use crate::model::{DeviceKind, Project};

/// How far ahead of its due time a tick is rendered: enough for the generator thread's wake-up
/// lateness plus the longest render. Measured on 2026-12-03 on an M2 on mains power,
/// with a 64-point particle stream at 1, 25 and 60 Hz beside clips, frames and jumps:
/// - The thread's wake-up lateness stopped near 10 ms at every rate: p99.9 8.2-10.05 ms, max
///   10.9 ms. It was the same at every class from default to user-interactive.
/// - The longest render took 3.3 ms.
/// - The two together come to 14.2 ms.
/// - Ten minutes at 20 ms, at 60 Hz and at 25 Hz, lost no tick. The smallest margin left was
///   8.4 ms.
pub(super) const LEAD: Duration = Duration::from_millis(20);
/// Control messages the queue to the generator thread holds.
const CONTROL_QUEUE: usize = 64;
/// Spent blocks the queue back to the generator thread holds; past it, they go to the reaper.
pub(super) const RETURN_QUEUE: usize = 256;
/// How long shutdown tries to hand the thread what it is owed (the removals) when its queue is
/// full, and then how long it waits for the thread to end before leaving it running.
const SHUTDOWN_WAIT: Duration = Duration::from_millis(200);

/// What builds a device kind's generator: `generator::build`, or a test's own.
pub(super) type Factory = fn(&DeviceKind, Option<Box<dyn Generator>>) -> Option<Box<dyn Generator>>;

/// One message to the generator thread.
pub(super) enum Control {
    /// A stream to host, or a new build of one already hosted (its device edited): the generator
    /// is rebuilt, carrying the old one's state, and its blocks take `epoch` from now on.
    Build {
        stream: StreamId,
        epoch: u32,
        kind: Box<DeviceKind>,
    },
    /// The stream went (its device or track removed, or the scheduler is stopping): send its
    /// farewell as its last block, then drop it.
    Remove { stream: StreamId },
    /// The stream's run clock, as its gate last changed.
    Clock { stream: StreamId, clock: RunClock },
    /// The parameter values later renders read.
    Values(Arc<Values>),
}

/// What the generator thread was last told about one stream.
struct Known {
    id: StreamId,
    /// The scheduler's stream instance: a device removed and restored (undo) is a new one.
    instance: u32,
    epoch: u32,
    /// The device as of its last build: its settings are current, its values may not be.
    kind: DeviceKind,
    clock: RunClock,
}

/// The scheduler's end of the generator thread: what it owes the thread, and the thread itself.
pub(super) struct Generators {
    control: Option<SyncSender<Control>>,
    /// Messages the full queue couldn't take yet, oldest first.
    outbox: VecDeque<Control>,
    /// The latest value snapshot, and whether the thread still needs it.
    values: Option<Arc<Values>>,
    values_owed: bool,
    known: Vec<Known>,
    thread: Option<JoinHandle<()>>,
    /// Held by the thread while it runs: the tests' way to see that it has ended.
    #[cfg(test)]
    alive: std::sync::Weak<()>,
}

/// The block queues: blocks to the scheduler, and spent blocks back; and the view slots the
/// thread writes for the engine (`crate::points`), which the scheduler never touches.
pub(super) struct Queues {
    pub(super) blocks: SyncSender<Block>,
    pub(super) returns: Receiver<Spent>,
    pub(super) views: Arc<crate::points::Views>,
}

/// The queue spent blocks go back to the generator thread by.
pub(super) fn returns() -> (SyncSender<Spent>, Receiver<Spent>) {
    mpsc::sync_channel(RETURN_QUEUE)
}

impl Generators {
    /// Spawn the generator thread, sending blocks to `queues.blocks`.
    pub(super) fn spawn(queues: Queues, factory: Factory) -> io::Result<Self> {
        let (control, rx) = mpsc::sync_channel(CONTROL_QUEUE);
        let alive = Arc::new(());
        #[cfg(test)]
        let watched = Arc::downgrade(&alive);
        let thread = thread::Builder::new()
            .name("qtable-generators".into())
            .spawn(move || {
                let _alive = alive;
                #[cfg(target_os = "macos")]
                priority();
                host::Host::new(rx, queues, factory).run();
            })?;
        Ok(Self {
            control: Some(control),
            outbox: VecDeque::new(),
            values: None,
            values_owed: false,
            known: Vec::new(),
            thread: Some(thread),
            #[cfg(test)]
            alive: watched,
        })
    }

    /// Tell the thread what changed after a command applied, or as the scheduler starts: each
    /// stream that appeared or went (a device restored by undo is a new stream instance, so the
    /// old one goes first); each to rebuild (its declaration changed, moving its epoch, or, after
    /// a `structural` change, any other of its device's settings: never its parameter values,
    /// which the snapshot carries); each run clock that moved; the value snapshot. With no stream hosted or to host, it does nothing at all. A stream built
    /// again has its faults reported afresh.
    pub(super) fn sync(
        &mut self,
        streams: &mut Streams,
        project: &Project,
        values: &Arc<Values>,
        structural: bool,
        reaper: &Reaper,
    ) {
        if self.known.is_empty() && !streams.any_live() {
            return;
        }
        let mut index = 0;
        while index < self.known.len() {
            let known = &self.known[index];
            if streams.live_instance(known.id) == Some(known.instance) {
                index += 1;
            } else {
                let gone = self.known.remove(index);
                self.push(Control::Remove { stream: gone.id });
            }
        }
        for (id, instance, epoch, clock) in streams.live() {
            let place = self.known.iter().position(|known| known.id == id);
            let rebuild = match place {
                None => true,
                Some(place) => {
                    let known = &self.known[place];
                    known.epoch != epoch
                        || (structural
                            && device(project, id).is_some_and(|k| !k.same_settings(&known.kind)))
                }
            };
            if rebuild && let Some(kind) = device(project, id) {
                self.push(Control::Build {
                    stream: id,
                    epoch,
                    kind: Box::new(kind.clone()),
                });
                let known = Known {
                    id,
                    instance,
                    epoch,
                    kind: kind.clone(),
                    clock: RunClock::new(),
                };
                match place {
                    Some(place) => {
                        self.known[place] = Known {
                            clock: self.known[place].clock,
                            ..known
                        }
                    }
                    None => self.known.push(known),
                }
            }
            if let Some(known) = self.known.iter_mut().find(|known| known.id == id)
                && known.clock != clock
            {
                known.clock = clock;
                self.push(Control::Clock { stream: id, clock });
            }
        }
        // Each stream built (again) has its faults reported afresh; an older build still owed is
        // re-armed twice, which changes nothing.
        for message in &self.outbox {
            if let Control::Build { stream, .. } = message {
                streams.rearm(*stream);
            }
        }
        self.publish(values, reaper);
        self.flush();
    }

    /// A new value snapshot (after a voice transition's sync): the thread reads it from its next
    /// render on. Nothing while no stream is hosted. A changed snapshot always has a new address:
    /// this end holds the one it last sent, so the stages' `Arc::make_mut` copies rather than
    /// writing in place. The one it replaces goes to the reaper: this end may hold its last
    /// reference.
    pub(super) fn publish(&mut self, values: &Arc<Values>, reaper: &Reaper) {
        if self.known.is_empty() {
            return;
        }
        if !self
            .values
            .as_ref()
            .is_some_and(|sent| Arc::ptr_eq(sent, values))
        {
            if let Some(replaced) = self.values.replace(Arc::clone(values)) {
                reaper.retire(replaced);
            }
            self.values_owed = true;
            self.flush();
        }
    }

    /// Queue a message, coalescing a run clock with one for the same stream still unsent.
    fn push(&mut self, message: Control) {
        if let Control::Clock { stream, clock } = &message
            && let Some(Control::Clock { clock: owed, .. }) = self.outbox.iter_mut().rev().find(
                |owed| matches!(owed, Control::Clock { stream: s, .. } | Control::Build { stream: s, .. } | Control::Remove { stream: s } if s == stream),
            )
        {
            *owed = *clock;
            return;
        }
        self.outbox.push_back(message);
    }

    /// Hand the thread what it is owed, the value snapshot first, until its queue is full.
    pub(super) fn flush(&mut self) {
        let Some(control) = &self.control else {
            self.outbox.clear();
            return;
        };
        if self.values_owed
            && let Some(values) = &self.values
        {
            match control.try_send(Control::Values(Arc::clone(values))) {
                Ok(()) => self.values_owed = false,
                Err(TrySendError::Full(_)) => return,
                Err(TrySendError::Disconnected(_)) => return self.disconnected(),
            }
        }
        while let Some(message) = self.outbox.pop_front() {
            match control.try_send(message) {
                Ok(()) => {}
                Err(TrySendError::Full(message)) => {
                    self.outbox.push_front(message);
                    return;
                }
                Err(TrySendError::Disconnected(_)) => return self.disconnected(),
            }
        }
    }

    fn disconnected(&mut self) {
        self.control = None;
        self.outbox.clear();
        self.values_owed = false;
    }

    /// Whether the thread is still owed something a full queue refused.
    pub(super) fn owed(&self) -> bool {
        self.control.is_some() && (self.values_owed || !self.outbox.is_empty())
    }

    /// The scheduler is stopping: every stream goes, so the thread sends each one's farewell; then
    /// the queue closes, which ends the thread once it has read what is in it. Tries for at most
    /// `SHUTDOWN_WAIT` to hand over what a full queue refuses, calling `meanwhile` between tries
    /// (the worker takes blocks off their queue, so the thread is never kept waiting to send).
    pub(super) fn shutdown(&mut self, mut meanwhile: impl FnMut()) {
        for gone in std::mem::take(&mut self.known) {
            self.push(Control::Remove { stream: gone.id });
        }
        let start = Instant::now();
        self.flush();
        while self.owed() && start.elapsed() < SHUTDOWN_WAIT {
            meanwhile();
            thread::sleep(Duration::from_micros(500));
            self.flush();
        }
        self.control = None;
        self.outbox.clear();
    }

    /// Wait at most `SHUTDOWN_WAIT` for the thread to end, and join it. A thread still running
    /// then (a generator that never returns) is left behind rather than stalling the shutdown.
    /// Returns whether it ended.
    pub(super) fn join(&mut self) -> bool {
        let Some(thread) = self.thread.take() else {
            return true;
        };
        let start = Instant::now();
        while !thread.is_finished() && start.elapsed() < SHUTDOWN_WAIT {
            thread::sleep(Duration::from_micros(500));
        }
        if thread.is_finished() {
            let _ = thread.join();
            true
        } else {
            false
        }
    }

    #[cfg(test)]
    pub(super) fn alive(&self) -> std::sync::Weak<()> {
        self.alive.clone()
    }
}

impl Drop for Generators {
    /// Closing the queue ends the thread; a scheduler that panicked doesn't wait for it.
    fn drop(&mut self) {
        self.control = None;
    }
}

/// The device behind a stream, as the project now holds it.
fn device(project: &Project, id: StreamId) -> Option<&DeviceKind> {
    project
        .track(id.track)?
        .devices
        .iter()
        .find(|device| device.id == id.device)
        .map(|device| &device.kind)
}

/// Above background work and below the scheduler, so a render never delays a send. As measured
/// on 2026-12-03, the default, user-initiated and user-interactive classes woke the thread equally late (p99.9 about
/// 8.3 ms, with 60 Hz streams); utility woke it up to 47 ms late, past the lead, so its ticks went
/// late and the generator overran.
#[cfg(target_os = "macos")]
pub(super) fn priority() {
    let class = libc::qos_class_t::QOS_CLASS_USER_INITIATED;
    // Measurements only: `QTABLE_MEASURE_GENERATOR_QOS` names another class to compare.
    #[cfg(feature = "dev-hooks")]
    let class = renders::qos_override().unwrap_or(class);
    // SAFETY: affects only this thread; class and relative priority are valid.
    let qos = unsafe { libc::pthread_set_qos_class_self_np(class, 0) };
    if qos != 0 {
        eprintln!("qtable generators: QoS {class:?} failed: {qos}");
    }
}
