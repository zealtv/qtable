//! The generator thread: its loop, and the hosting of one stream.
//!
//! For each stream whose gate is open, while its next tick falls due within the lead, the thread
//! renders it: it finds the window's end and its wall instant from the run clock, reads every
//! parameter's effective value at that instant from the latest value snapshot, calls `render`
//! inside `catch_unwind`, timing it, and stamps and `try_send`s the block.
//!
//! - **Catching up.** A tick more than one period overdue stretches the window to the newest due
//!   tick (never past `MAX_PERIOD`), so the generator advances once across the gap; counted as an
//!   overrun, as is a render that takes longer than its period.
//! - **Queue full.** The block's values are dropped and its events kept, to go at the front of the
//!   next block; counted.
//! - **Panic.** The generator is dropped and its stream goes silent until a rebuild; one block
//!   with no next tick carries the fault (and any events still owed) to the scheduler.
//! - **Farewell.** On removal the generator's farewell goes as the stream's last block, with any
//!   events still owed before it.
//! - **Declaration edit.** Events still owed from before it go as blocks of the old epoch, first.
//! - **View.** While something watches (`crate::points`), after a pass has rendered and delivered
//!   a stream's ticks, the generator's view of its newest tick is copied into the stream's slot,
//!   with `try_lock` only: held by the reader, it waits for a later pass. Unwatched, a pass costs
//!   one relaxed load. A stream's slot goes when the stream does.
//!
//! `Hosted` takes every instant, value reader and outlet from its caller, so the tests run it
//! with no thread and no clock.
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError};
use std::thread;
use std::time::{Duration, Instant};

use super::{Control, Factory, LEAD, Queues, Spent};
use crate::generator::{
    Block, Fault, Faults, Generator, MAX_MESSAGES, MAX_PERIOD, Message, PointsView, Random,
    RunClock, RunTime, StreamId, Tick, Window, clamp_period, value_slots,
};
use crate::model::{DeviceKind, DeviceRef, FieldRef, KindParameters, ParameterRef, StreamClass};
use crate::points::Views;
use crate::scheduler::values::{Recall, Values};

/// Spent messages the thread keeps for reuse, and spent message lists.
const SPARE_MESSAGES: usize = 4 * MAX_MESSAGES;
const SPARE_LISTS: usize = 64;
/// How soon a stream that owes the scheduler a block (a faulted generator's last events) tries
/// again after the queue was full.
const RETRY: Duration = Duration::from_millis(5);
/// How long a last block waits for room in a full queue: the scheduler's wait for it.
const LAST_WAIT: Duration = Duration::from_millis(100);

/// Where parameter values come from: the published snapshot, or a test's own.
pub(super) trait Reader {
    /// The effective value of each of `fields` at the musical instant `at` (see
    /// `Values::read_recalled`).
    fn read(&self, fields: &[FieldRef], at: Instant, out: &mut [Option<f64>], recall: &mut Recall);
}

impl Reader for Values {
    fn read(&self, fields: &[FieldRef], at: Instant, out: &mut [Option<f64>], recall: &mut Recall) {
        self.read_recalled(fields, at, out, recall);
    }
}

/// Where a block goes: the queue to the scheduler's `try_send`, or a test's own.
pub(super) type Outlet<'a> = &'a mut dyn FnMut(Block) -> Result<(), TrySendError<Block>>;

/// Buffers spent blocks hand back, for renders to fill again.
#[derive(Default)]
pub(super) struct Pool {
    pub(super) messages: Vec<Message>,
    lists: Vec<Vec<Message>>,
}

impl Pool {
    fn list(&mut self) -> Vec<Message> {
        self.lists.pop().unwrap_or_default()
    }

    /// Keep a spent list and its messages, up to the pool's bounds.
    pub(super) fn reclaim(&mut self, mut list: Vec<Message>) {
        let room = SPARE_MESSAGES.saturating_sub(self.messages.len());
        self.messages.extend(list.drain(..).take(room));
        list.clear();
        if self.lists.len() < SPARE_LISTS {
            self.lists.push(list);
        }
    }

    fn spare(&mut self, message: Message) {
        if self.messages.len() < SPARE_MESSAGES {
            self.messages.push(message);
        }
    }
}

/// One stream as the thread hosts it: its generator, and the state that belongs to the stream
/// rather than the generator (its windows, random source, run clock and what it still owes).
pub(super) struct Hosted {
    pub(super) id: StreamId,
    epoch: u32,
    generator: Option<Box<dyn Generator>>,
    seed: u64,
    classes: Vec<StreamClass>,
    fields: Vec<FieldRef>,
    /// What each value slot read last: the stored value until a snapshot gives one.
    values: Vec<f64>,
    read: Vec<Option<f64>>,
    recall: Recall,
    random: Random,
    pub(super) clock: RunClock,
    /// The next window's number and start.
    index: u64,
    from: RunTime,
    /// The last window rendered, for the farewell.
    last: Option<Window>,
    /// When the next tick falls due; `RunTime(u64::MAX)` once the generator has failed.
    next: RunTime,
    period: Duration,
    /// Counted since the last block went, and sent with the next.
    faults: Faults,
    /// Events of blocks a full queue refused, to go at the front of the next block.
    carried: Vec<Message>,
    /// Events a full queue refused before a declaration edit moved the epoch, with the epoch
    /// they were made under, oldest first: each goes as a block of that epoch, ahead of any
    /// block of a later one, so the scheduler sends it through the old declaration's routes as
    /// they stood, never in a new shape.
    former: Vec<(u32, Vec<Message>)>,
    /// The last render was counted an overrun, so falling behind because of it isn't counted
    /// again.
    overran: bool,
    /// A generator was ever built: a stream without one (a kind that generates nothing) has
    /// nothing to say when it goes.
    built: bool,
    /// The watch session and tick of the view last written to the stream's slot (or found to be
    /// none), so a pass that rendered nothing new writes nothing.
    shown: Option<(u64, u64)>,
    /// The generator panicked in `view`: it is not asked again (its stream carries on).
    viewless: bool,
}

/// The value slots of `kind` on stream `id`, as fields of the project.
fn fields(id: StreamId, kind: &DeviceKind) -> Vec<FieldRef> {
    value_slots(kind)
        .into_iter()
        .map(|(key, field)| FieldRef {
            parameter: ParameterRef {
                track: id.track,
                device: DeviceRef::Chain(id.device),
                key,
            },
            field,
        })
        .collect()
}

/// Each value slot's stored value, in `value_slots` order.
fn stored(kind: &DeviceKind) -> Vec<f64> {
    // A generating kind keeps its own parameters; a Surface generates nothing.
    let KindParameters::Own(host) = kind.parameters() else {
        return Vec::new();
    };
    host.parameters()
        .into_iter()
        .flat_map(|parameter| parameter.fields.into_iter().map(|field| field.value))
        .collect()
}

/// Drop a generator, catching a panic in its drop.
fn drop_quietly(generator: Box<dyn Generator>) {
    let _ = catch_unwind(AssertUnwindSafe(move || drop(generator)));
}

impl Hosted {
    /// A freshly seeded stream for `kind`, its gate closed and run time at zero.
    pub(super) fn new(id: StreamId, epoch: u32, kind: &DeviceKind, factory: Factory) -> Self {
        let seed = kind.stream().map_or(0, |decl| decl.seed);
        let mut hosted = Self {
            id,
            epoch,
            generator: None,
            seed,
            classes: Vec::new(),
            fields: Vec::new(),
            values: Vec::new(),
            read: Vec::new(),
            recall: Recall::default(),
            random: Random::new(seed),
            clock: RunClock::new(),
            index: 0,
            from: RunTime::ZERO,
            last: None,
            next: RunTime::ZERO,
            period: MAX_PERIOD,
            faults: Faults::default(),
            carried: Vec::new(),
            former: Vec::new(),
            overran: false,
            built: false,
            shown: None,
            viewless: false,
        };
        hosted.build(epoch, kind, factory);
        hosted
    }

    /// Build the generator for `kind`, carrying the current one's state across (its device was
    /// edited). A new epoch means a new declaration: events still owed were shaped by the old one,
    /// so they go under the old epoch (`former`). A new seed reseeds the random source. A failed
    /// generator starts afresh.
    pub(super) fn build(&mut self, epoch: u32, kind: &DeviceKind, factory: Factory) {
        if epoch != self.epoch {
            if !self.carried.is_empty() {
                self.former
                    .push((self.epoch, std::mem::take(&mut self.carried)));
            }
            self.epoch = epoch;
        }
        let decl = kind.stream();
        let seed = decl.as_ref().map_or(0, |decl| decl.seed);
        if seed != self.seed {
            self.seed = seed;
            self.random = Random::new(seed);
        }
        self.classes = decl
            .map(|decl| decl.outputs.iter().map(|output| output.class).collect())
            .unwrap_or_default();
        self.fields = fields(self.id, kind);
        let values = stored(kind);
        if self.values.len() != values.len() {
            // A first build, or parameters of another shape: start from the stored values.
            self.values = values;
        }
        self.read = vec![None; self.fields.len()];
        self.recall = Recall::default();
        // A rebuilt generator is asked for its view again: a settings edit while nothing renders
        // (stopped, muted) moves its points (into new bounds) with no new tick.
        self.shown = None;
        self.viewless = false;
        let carry = self.generator.take();
        match catch_unwind(AssertUnwindSafe(|| factory(kind, carry))) {
            Ok(generator) => {
                self.built |= generator.is_some();
                self.generator = generator;
            }
            // A factory that panics fails the stream as a panicking render does: no next tick,
            // so the scheduler doesn't also report it stalled.
            Err(_) => self.fail(),
        }
        if self.generator.is_some() && self.next == RunTime(u64::MAX) {
            // A failed generator rebuilt: it starts again at the next window.
            self.next = self.from;
        }
    }

    /// When the thread must next look at this stream: its next tick's wall instant less the lead
    /// while its gate is open; soon, while it owes a block a full queue refused; else never.
    pub(super) fn wake(&self, now: Instant) -> Option<Instant> {
        let retry = (self.owes() || !self.former.is_empty()).then(|| now + RETRY);
        let due = self
            .generator
            .as_ref()
            .and_then(|_| self.clock.instant_of(self.next))
            .map(|due| due.checked_sub(LEAD).unwrap_or(due));
        retry.into_iter().chain(due).min()
    }

    /// A failed generator's stream still owes the scheduler the events and faults a full queue
    /// refused.
    fn owes(&self) -> bool {
        self.generator.is_none() && (!self.carried.is_empty() || !self.faults.is_empty())
    }

    /// Render every tick due within the lead of `now`. Returns false once the scheduler has gone.
    pub(super) fn render_due(
        &mut self,
        now: Instant,
        reader: &dyn Reader,
        pool: &mut Pool,
        send: Outlet,
    ) -> bool {
        match self.send_former(&mut *send) {
            None => return false,
            // Still refused: nothing of a later epoch may go ahead of them.
            Some(false) => return true,
            Some(true) => {}
        }
        if self.owes() {
            let list = pool.list();
            let block = self.block(list, false);
            return self.deliver(block, pool, send);
        }
        let horizon = now + LEAD;
        while self.generator.is_some() {
            let Some(due) = self.clock.instant_of(self.next) else {
                break;
            };
            if due > horizon {
                break;
            }
            let to = self.window_end(now);
            if !self.render(to, reader, pool, send) {
                return false;
            }
        }
        true
    }

    /// The end of the next window: the next tick's time, or, when that is more than one period
    /// overdue, the newest tick due by `now` (counted as an overrun unless the render that made
    /// it late was), no more than `MAX_PERIOD` after the window's start.
    fn window_end(&mut self, now: Instant) -> RunTime {
        let run = self.clock.read(now);
        let period = self.period.as_nanos().max(1) as u64;
        if run.0 <= self.next.0.saturating_add(period) {
            return self.next;
        }
        if !self.overran {
            self.faults.add(Fault::Overrun);
        }
        self.overran = true;
        let newest = self.next.0 + (run.0 - self.next.0) / period * period;
        let longest = self.from.after(MAX_PERIOD).0;
        RunTime(newest.min(longest).max(self.next.0))
    }

    /// Render the window ending at `to` and send its block.
    fn render(&mut self, to: RunTime, reader: &dyn Reader, pool: &mut Pool, send: Outlet) -> bool {
        let window = Window {
            index: self.index,
            from: self.from,
            to,
        };
        if let Some(at) = self.clock.instant_of(to) {
            reader.read(&self.fields, at, &mut self.read, &mut self.recall);
            for (value, read) in self.values.iter_mut().zip(&self.read) {
                if let Some(read) = read {
                    *value = *read;
                }
            }
        }
        let Some(generator) = self.generator.as_mut() else {
            return true;
        };
        let list = pool.list();
        let mut tick = Tick::reusing(
            window,
            &self.values,
            &mut self.random,
            self.classes.len(),
            list,
            &mut pool.messages,
        );
        let started = Instant::now();
        let rendered = catch_unwind(AssertUnwindSafe(|| generator.render(&mut tick)));
        let took = started.elapsed();
        #[cfg(feature = "dev-hooks")]
        if let Some(due) = self.clock.instant_of(to) {
            super::renders::note(super::renders::Render {
                due,
                began: started,
                took,
                lead: LEAD,
            });
        }
        let (mut messages, faults) = tick.finish();
        self.faults.merge(&faults);
        self.index += 1;
        self.from = to;
        self.last = Some(window);
        match rendered {
            Ok(asked) => {
                self.period = clamp_period(asked);
                self.overran = took > self.period;
                if self.overran {
                    self.faults.add(Fault::Overrun);
                }
                self.next = to.after(self.period);
            }
            Err(_) => {
                // What a panicking tick emitted can't be trusted: none of it goes.
                for message in messages.drain(..) {
                    pool.spare(message);
                }
                self.fail();
            }
        }
        let block = self.block(messages, false);
        self.deliver(block, pool, send)
    }

    /// The generator panicked: drop it and fall silent until a rebuild.
    fn fail(&mut self) {
        self.faults.add(Fault::Panicked);
        if let Some(generator) = self.generator.take() {
            drop_quietly(generator);
        }
        self.next = RunTime(u64::MAX);
        // A rebuild resumes at the newest due tick; the gap is the failure's, already counted.
        self.overran = true;
    }

    /// A block of `messages`, after the events still owed, carrying the faults counted since the
    /// last block. Its tick is the last window's, due at its end.
    fn block(&mut self, mut messages: Vec<Message>, last: bool) -> Block {
        if !self.carried.is_empty() {
            self.carried.append(&mut messages);
            std::mem::swap(&mut self.carried, &mut messages);
        }
        Block {
            stream: self.id,
            epoch: self.epoch,
            tick: self.last.map_or(0, |window| window.index),
            at: self.from,
            next: self.next,
            messages,
            faults: std::mem::take(&mut self.faults),
            last,
        }
    }

    /// Send a block. If the queue is full, its values go and its events are owed, to go at the
    /// front of the next block; its faults wait for that block too. Returns false once the
    /// scheduler has gone.
    fn deliver(&mut self, block: Block, pool: &mut Pool, send: Outlet) -> bool {
        match send(block) {
            Ok(()) => true,
            Err(TrySendError::Full(mut block)) => {
                for message in block.messages.drain(..) {
                    if self.classes.get(usize::from(message.output)) == Some(&StreamClass::Event) {
                        self.carried.push(message);
                    } else {
                        pool.spare(message);
                    }
                }
                self.faults.merge(&block.faults);
                self.faults.add(Fault::QueueFull);
                pool.reclaim(block.messages);
                true
            }
            Err(TrySendError::Disconnected(_)) => false,
        }
    }

    /// Send the events owed under earlier epochs, oldest first, each as a block of its epoch due
    /// at the last window's end. Returns None once the scheduler has gone, and Some(false) while
    /// the queue is still full. The scheduler's going stream for that epoch waits `FINAL_WAIT`
    /// (100 ms) once drained; a block retried past that (the queue full all the while) finds it
    /// forgotten and is refused, counted stale by the live successor if there is one. Rare enough
    /// to note rather than prevent.
    fn send_former(&mut self, send: Outlet) -> Option<bool> {
        while !self.former.is_empty() {
            let (epoch, messages) = self.former.remove(0);
            match send(self.former_block(epoch, messages)) {
                Ok(()) => {}
                Err(TrySendError::Full(block)) => {
                    self.former.insert(0, (epoch, block.messages));
                    self.faults.add(Fault::QueueFull);
                    return Some(false);
                }
                Err(TrySendError::Disconnected(_)) => return None,
            }
        }
        Some(true)
    }

    fn former_block(&self, epoch: u32, messages: Vec<Message>) -> Block {
        Block {
            stream: self.id,
            epoch,
            tick: self.last.map_or(0, |window| window.index),
            at: self.from,
            next: self.next,
            messages,
            faults: Faults::default(),
            last: false,
        }
    }

    /// Write the generator's view of its newest tick to the stream's slot for watch `session`,
    /// unless it is already there, using `scratch` to fill it. Nothing before the first render, or
    /// once the generator has gone. A generator with no picture is noted as shown, so it isn't
    /// asked again until the next tick. Slots held by the reader leave it for a later pass.
    /// Returns None if it didn't ask the generator, else whether the view is where it belongs
    /// (false: the reader held the slots, so it is owed).
    pub(super) fn show(
        &mut self,
        views: &Views,
        session: u64,
        scratch: &mut PointsView,
        gone: &mut Vec<StreamId>,
    ) -> Option<bool> {
        let (Some(generator), Some(window)) = (&self.generator, self.last) else {
            return None;
        };
        let now = Some((session, window.index));
        if self.viewless || self.shown == now {
            return None;
        }
        scratch.clear(window.index);
        match catch_unwind(AssertUnwindSafe(|| generator.view(scratch))) {
            Ok(true) => {
                if !views.offer(self.id, session, scratch, gone) {
                    return Some(false);
                }
            }
            Ok(false) => {}
            // Not a fault of the stream: what it sends is untouched (`view` reads only).
            Err(_) => {
                self.viewless = true;
                return Some(true);
            }
        }
        self.shown = now;
        Some(true)
    }

    /// The events still owed under earlier epochs, as blocks to send ahead of the farewell.
    pub(super) fn take_former(&mut self) -> Vec<Block> {
        std::mem::take(&mut self.former)
            .into_iter()
            .map(|(epoch, messages)| self.former_block(epoch, messages))
            .collect()
    }

    /// The stream goes for good: the generator's farewell (the End of each live point), after
    /// the events still owed, as the stream's last block, and the generator dropped. Its window
    /// and values are the last tick's. None for a stream that never had a generator.
    pub(super) fn farewell(&mut self, pool: &mut Pool) -> Option<Block> {
        if !self.built {
            return None;
        }
        let mut messages = pool.list();
        if let Some(mut generator) = self.generator.take() {
            let window = self.last.unwrap_or(Window {
                index: self.index,
                from: self.from,
                to: self.from,
            });
            let mut tick = Tick::reusing(
                window,
                &self.values,
                &mut self.random,
                self.classes.len(),
                messages,
                &mut pool.messages,
            );
            if catch_unwind(AssertUnwindSafe(|| generator.farewell(&mut tick))).is_err() {
                self.faults.add(Fault::Panicked);
            }
            let (farewell, faults) = tick.finish();
            self.faults.merge(&faults);
            messages = farewell;
            drop_quietly(generator);
        }
        Some(self.block(messages, true))
    }
}

/// The generator thread.
pub(super) struct Host {
    rx: Receiver<Control>,
    blocks: SyncSender<Block>,
    returns: Receiver<Spent>,
    factory: Factory,
    values: Arc<Values>,
    streams: Vec<Hosted>,
    pool: Pool,
    /// The streams' view slots, shared with the engine.
    views: Arc<Views>,
    /// Where a view is filled before its copy into a slot.
    scratch: Box<PointsView>,
    /// Streams dropped whose slots the reader held at the time: removed on a later pass.
    gone: Vec<StreamId>,
    /// A view the reader's hold kept out of its slot: written on a later pass.
    owed_view: bool,
}

impl Host {
    pub(super) fn new(rx: Receiver<Control>, queues: Queues, factory: Factory) -> Self {
        Self {
            rx,
            blocks: queues.blocks,
            returns: queues.returns,
            factory,
            values: Arc::default(),
            streams: Vec::new(),
            pool: Pool::default(),
            views: queues.views,
            scratch: Box::default(),
            gone: Vec::new(),
            owed_view: false,
        }
    }

    /// Until the scheduler closes the control queue (or goes): wait for a message or the next
    /// render, apply what came, render what is due. Then send any stream still hosted its
    /// farewell.
    pub(super) fn run(mut self) {
        loop {
            let now = Instant::now();
            let wake = self.wake(now);
            let first = match wake {
                Some(at) => self.rx.recv_timeout(at.saturating_duration_since(now)),
                None => self.rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            let mut closed = match first {
                Ok(message) => {
                    self.apply(message);
                    false
                }
                Err(RecvTimeoutError::Timeout) => false,
                Err(RecvTimeoutError::Disconnected) => true,
            };
            while !closed {
                match self.rx.try_recv() {
                    Ok(message) => self.apply(message),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => closed = true,
                }
            }
            if closed {
                break;
            }
            self.reclaim();
            if !self.render(Instant::now()) {
                return;
            }
            self.show();
        }
        for stream in std::mem::take(&mut self.streams) {
            self.goodbye(stream);
        }
    }

    /// When the loop must next look: the soonest stream's wake, or soon while slots the reader
    /// held are owed a removal or a view; None to wait for a message alone.
    pub(super) fn wake(&self, now: Instant) -> Option<Instant> {
        let retry = (!self.gone.is_empty() || self.owed_view).then(|| now + RETRY);
        self.streams
            .iter()
            .filter_map(|s| s.wake(now))
            .chain(retry)
            .min()
    }

    /// A stream goes for good: what it still owes under earlier epochs, then its farewell.
    fn goodbye(&mut self, mut stream: Hosted) {
        for block in stream.take_former() {
            self.send_last(block);
        }
        if let Some(block) = stream.farewell(&mut self.pool) {
            self.send_last(block);
        }
        self.gone.push(stream.id);
        self.views.remove(&mut self.gone);
    }

    /// After a pass's renders, while something watches: each stream's view of its newest tick,
    /// into its slot. Unwatched, one relaxed load. Slots of streams gone go first.
    pub(super) fn show(&mut self) {
        let session = self.views.session();
        if session == 0 {
            self.owed_view = false;
            self.views.remove(&mut self.gone);
            return;
        }
        #[cfg(feature = "dev-hooks")]
        let started = Instant::now();
        let Self {
            streams,
            views,
            scratch,
            gone,
            ..
        } = self;
        let (mut asked, mut owed) = (false, false);
        for stream in streams.iter_mut() {
            if let Some(written) = stream.show(views, session, scratch, gone) {
                asked = true;
                owed |= !written;
            }
        }
        views.remove(gone);
        self.owed_view = owed;
        #[cfg(feature = "dev-hooks")]
        if asked {
            super::renders::note_views(started.elapsed());
        }
        #[cfg(not(feature = "dev-hooks"))]
        let _ = asked;
    }

    pub(super) fn apply(&mut self, message: Control) {
        match message {
            Control::Build {
                stream,
                epoch,
                kind,
            } => match self.streams.iter_mut().find(|s| s.id == stream) {
                Some(hosted) => hosted.build(epoch, &kind, self.factory),
                None => self
                    .streams
                    .push(Hosted::new(stream, epoch, &kind, self.factory)),
            },
            Control::Remove { stream } => {
                if let Some(index) = self.streams.iter().position(|s| s.id == stream) {
                    let gone = self.streams.swap_remove(index);
                    self.goodbye(gone);
                }
            }
            Control::Clock { stream, clock } => {
                if let Some(hosted) = self.streams.iter_mut().find(|s| s.id == stream) {
                    hosted.clock = clock;
                }
            }
            Control::Values(values) => self.values = values,
        }
    }

    /// Take back spent blocks' buffers.
    fn reclaim(&mut self) {
        while let Ok(spent) = self.returns.try_recv() {
            if let Some(block) = spent.into_block() {
                self.pool.reclaim(block.messages);
            }
        }
    }

    /// Render what is due within the lead of `now`, stream by stream. Returns false once the
    /// scheduler has gone.
    pub(super) fn render(&mut self, now: Instant) -> bool {
        let Self {
            blocks,
            values,
            streams,
            pool,
            ..
        } = self;
        let mut send = |block| blocks.try_send(block);
        streams
            .iter_mut()
            .all(|stream| stream.render_due(now, values.as_ref(), pool, &mut send))
    }

    /// A last block (or one owed ahead of it) is never dropped: while the queue is full it waits,
    /// up to the scheduler's own wait for it.
    fn send_last(&mut self, mut block: Block) {
        let start = Instant::now();
        loop {
            match self.blocks.try_send(block) {
                Ok(()) | Err(TrySendError::Disconnected(_)) => return,
                Err(TrySendError::Full(refused)) => {
                    if start.elapsed() >= LAST_WAIT {
                        return;
                    }
                    block = refused;
                    thread::sleep(Duration::from_micros(200));
                }
            }
        }
    }
}
