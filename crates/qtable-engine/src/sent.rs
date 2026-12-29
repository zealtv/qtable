//! What the scheduler sent, for readers that want to see it (the Monitor device, later the CLI
//! and the meters).
//!
//! The scheduler thread copies each message into a bounded queue *after* its packet has left
//! (`OscSender::send_timed`), with `try_send`: a full queue drops the copy and bumps a counter,
//! so a reader can cost a missed line, never a late send. The tap starts off; with no watcher
//! the send path pays one relaxed load. The engine drains the queue in `Engine::poll_events`
//! into a `SentLog` (a ring of the latest messages plus a per-address table), and readers ask
//! the engine for a slice of it by `SentScope`: a Track's own messages, a Group's tracks', an
//! Output's, all of them on Main, or some devices' (`SentScope::Devices`, for a view that follows
//! the device selection). Each message names its device through its source (`Source::device`).
//!
//! A Monitor in a chain doesn't read this tap. It shows what reached it at its own place, which
//! the scheduler's stage records before the packet is built (`PlaceTap`, decided 2026-12-29); each
//! Monitor has a log of its own here, beside the socket's.
use crate::model::{DeviceId, TrackId};
use crate::source::Source;
use rosc::OscPacket;
pub use rosc::{OscColor, OscMessage, OscType};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::time::{Duration, Instant, SystemTime};

/// Messages the queue holds between two drains before it starts dropping.
pub const QUEUE: usize = 4096;
/// Messages the log keeps in order.
pub const RING: usize = 2000;
/// The window `AddressRow::rate` counts over.
pub const RATE_WINDOW: Duration = Duration::from_secs(1);
/// Send times kept per row for the rate. An address that sends more than this within
/// `RATE_WINDOW` has its rate read over the span these stamps cover instead (`Row::rate`), so
/// a dense stream reads at its true rate, at any density, in bounded memory.
const RATE_STAMPS: usize = 1024;
/// The shortest span a full row's rate is read over. A packet's messages share one stamp, so a
/// full row can hold stamps of a single instant.
const MIN_SPAN: Duration = Duration::from_millis(1);

/// What a message is, tagged where it is sent: a clip's event (a hit, a note-like cue) or a
/// value of a target parameter (an envelope's step, a stream, a hand's edit).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MessageKind {
    #[default]
    Event,
    Parameter,
}

/// One OSC message as it left, with where it went and who played it.
#[derive(Clone, Debug, PartialEq)]
pub struct SentMessage {
    /// Just after the datagram carrying it left, so after track delay and output latency. In a
    /// Monitor's own log, the start of the pass that sent it, just before it left.
    pub at: Instant,
    pub output: TrackId,
    /// The clip track that played it, when the send site knew (an Output's own sends may not):
    /// the track of `source`.
    pub track: Option<TrackId>,
    /// What sent it: a parameter's control, a clip, a control pressed by hand, or the Output's
    /// own send where the site named none. Ids only, so it costs the send path no allocation.
    pub source: Source,
    /// Whether the send site sent it as an event or a parameter value.
    pub kind: MessageKind,
    pub address: String,
    pub args: Vec<OscType>,
}

/// The tap's shared state: whether it is on, and how many messages it had to drop.
#[derive(Debug, Default)]
pub(crate) struct Switch {
    on: AtomicBool,
    dropped: AtomicU64,
}

impl Switch {
    pub(crate) fn set(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
    }
}

/// The scheduler's end: copies messages into the queue, never blocking.
#[derive(Debug)]
pub(crate) struct SentTap {
    switch: Arc<Switch>,
    queue: SyncSender<SentMessage>,
}

impl SentTap {
    /// One relaxed load: the whole cost of the tap while nobody watches.
    #[inline]
    pub(crate) fn is_on(&self) -> bool {
        self.switch.on.load(Ordering::Relaxed)
    }

    /// Queue a copy of every message `packet` carries (bundles unpacked, in order). `source_of`
    /// names the source behind the n-th message of the packet, if known (a message it names
    /// none for is the Output's own). Drops and counts what doesn't fit.
    pub(crate) fn record(
        &self,
        output: TrackId,
        kind: MessageKind,
        packet: &OscPacket,
        source_of: &mut dyn FnMut(usize) -> Option<Source>,
    ) {
        let at = Instant::now();
        let mut index = 0;
        self.unpack(output, kind, at, packet, source_of, &mut index);
    }

    fn unpack(
        &self,
        output: TrackId,
        kind: MessageKind,
        at: Instant,
        packet: &OscPacket,
        source_of: &mut dyn FnMut(usize) -> Option<Source>,
        index: &mut usize,
    ) {
        match packet {
            OscPacket::Message(message) => {
                let source = source_of(*index).unwrap_or(Source::Output(output));
                *index += 1;
                let sent = SentMessage {
                    at,
                    output,
                    track: source.track(),
                    source,
                    kind,
                    address: message.addr.clone(),
                    args: message.args.clone(),
                };
                match self.queue.try_send(sent) {
                    Ok(()) => {}
                    Err(TrySendError::Full(_)) => {
                        self.switch.dropped.fetch_add(1, Ordering::Relaxed);
                    }
                    // The log went away with its scheduler; nothing is reading.
                    Err(TrySendError::Disconnected(_)) => {}
                }
            }
            OscPacket::Bundle(bundle) => {
                for inner in &bundle.content {
                    self.unpack(output, kind, at, inner, source_of, index);
                }
            }
        }
    }
}

/// What a device in a chain did.
#[derive(Debug)]
enum Reached {
    /// A message reached it, and it made this many of it: 1 where it only looked on, 0 where it
    /// dropped it.
    Met(DeviceId, SentMessage, usize),
    /// It said a value again on its own.
    Said(DeviceId, Instant),
}

/// The stage's end: records what reached each Monitor and each processor with a pick, never
/// blocking. A clone feeds the same queue.
#[derive(Clone, Debug)]
pub(crate) struct PlaceTap {
    switch: Arc<Switch>,
    queue: SyncSender<Reached>,
}

impl PlaceTap {
    /// Queue `sent` as seen by `device`, which let `came_out` messages go on for it; dropped and
    /// counted where it doesn't fit.
    pub(crate) fn record(&self, device: DeviceId, sent: SentMessage, came_out: usize) {
        self.queue(Reached::Met(device, sent, came_out));
    }

    /// Count a message `device` said again on its own at `at`: it went out and never came in.
    pub(crate) fn said(&self, device: DeviceId, at: Instant) {
        self.queue(Reached::Said(device, at));
    }

    fn queue(&self, reached: Reached) {
        if let Err(TrySendError::Full(_)) = self.queue.try_send(reached) {
            self.switch.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Test only: a stage's end and the queue it fills, to read what passed in its order.
#[cfg(test)]
pub(crate) fn place_channel(capacity: usize) -> (PlaceTap, Met) {
    let (queue, receiver) = sync_channel(capacity);
    let switch = Arc::default();
    (PlaceTap { switch, queue }, Met(receiver))
}

/// Test only: what reached each device, in order.
#[cfg(test)]
pub(crate) struct Met(Receiver<Reached>);

#[cfg(test)]
impl Met {
    pub(crate) fn try_iter(&self) -> impl Iterator<Item = (DeviceId, SentMessage)> {
        self.0.try_iter().filter_map(|reached| match reached {
            Reached::Met(device, sent, _) => Some((device, sent)),
            Reached::Said(..) => None,
        })
    }
}

/// Keeps the tap on while it lives. Take one from `Engine::watch_sent` for as long as something
/// reads the log; the tap switches off when the last one drops.
#[derive(Debug)]
pub struct SentWatch(Arc<AtomicUsize>);

impl SentWatch {
    pub(crate) fn new(watchers: &Arc<AtomicUsize>) -> Self {
        watchers.fetch_add(1, Ordering::Relaxed);
        Self(Arc::clone(watchers))
    }
}

impl Drop for SentWatch {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Which sent messages a reader wants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SentScope {
    /// Everything (a Monitor on Main).
    All,
    /// What went to this output (a Monitor on an Output).
    Output(TrackId),
    /// What these tracks played (a Monitor on a Group, with its descendants).
    /// Messages with no known track never match.
    Tracks(Vec<TrackId>),
    /// What one track played, except what the devices in `leave_out` sent (a Monitor on a Track:
    /// the devices at its own place and to its right). Leaving out rather than picking in is
    /// deliberate: the clip's own messages, and those of a device since deleted, still show.
    Upstream {
        track: TrackId,
        leave_out: Vec<DeviceId>,
    },
    /// What these devices of one track sent, and nothing else: not the clip's own messages, nor
    /// a deleted device's (`Upstream` admits both).
    Devices {
        track: TrackId,
        devices: Vec<DeviceId>,
    },
}

impl SentScope {
    /// Whether a message to `output`, played by `track` and sent by `device` (as
    /// `Source::device` names it), is in scope.
    pub fn admits(
        &self,
        output: TrackId,
        track: Option<TrackId>,
        device: Option<DeviceId>,
    ) -> bool {
        match self {
            Self::All => true,
            Self::Output(wanted) => *wanted == output,
            Self::Tracks(set) => track.is_some_and(|track| set.contains(&track)),
            Self::Upstream {
                track: wanted,
                leave_out,
            } => track == Some(*wanted) && device.is_none_or(|device| !leave_out.contains(&device)),
            Self::Devices {
                track: wanted,
                devices,
            } => track == Some(*wanted) && device.is_some_and(|device| devices.contains(&device)),
        }
    }
}

/// One address's line in the table.
#[derive(Clone, Debug, PartialEq)]
pub struct AddressRow {
    pub output: TrackId,
    pub address: String,
    /// The arguments of the most recent message.
    pub last_args: Vec<OscType>,
    pub count: u64,
    /// Messages per second over the last `RATE_WINDOW`.
    pub rate: f32,
    pub last_seen: Instant,
    /// What sent the most recent message the scope admits: where two sources feed one address,
    /// the later one.
    pub source: Source,
}

/// An address that has reached a device at its place in a chain, and what came to it last.
#[derive(Clone, Debug, PartialEq)]
pub struct Passing {
    pub address: String,
    pub args: Vec<OscType>,
    pub at: Instant,
    /// What sent it.
    pub source: Source,
}

#[derive(Debug)]
struct Row {
    last_args: Vec<OscType>,
    source: Source,
    count: u64,
    last_seen: Instant,
    /// Send times, oldest first, for the rate.
    stamps: VecDeque<Instant>,
}

impl Row {
    fn in_window(&self, now: Instant) -> usize {
        let from = now.checked_sub(RATE_WINDOW);
        let outside = self
            .stamps
            .partition_point(|at| from.is_some_and(|from| *at <= from));
        self.stamps.len() - outside
    }

    /// Messages per second as of `now`: the count in the last `RATE_WINDOW` over that window.
    /// When the row is full and its oldest stamp is still inside the window, more were sent in
    /// the window than the row holds, so the rate is read from the stamps held instead. A
    /// packet's messages share one stamp, so the oldest stamp's messages are left out of the
    /// count (they were sent before the span starts, and the others after) and the span runs to
    /// the newest stamp, or to `now` once the stream has been quiet for longer than twice its
    /// usual gap between stamps (it has slowed or stopped, and the newest stamp no longer ends
    /// the span fairly).
    fn rate(&self, now: Instant) -> f32 {
        let in_window = self.in_window(now);
        if in_window == RATE_STAMPS
            && let (Some(oldest), Some(newest)) = (self.stamps.front(), self.stamps.back())
        {
            let after = self.stamps.iter().filter(|at| *at != oldest).count();
            let instants = 1 + self
                .stamps
                .iter()
                .zip(self.stamps.iter().skip(1))
                .filter(|(a, b)| a != b)
                .count();
            let held = newest.saturating_duration_since(*oldest);
            let gap = held / (instants.saturating_sub(1).max(1) as u32);
            let end = if now.saturating_duration_since(*newest) > 2 * gap {
                now
            } else {
                *newest
            };
            let span = end.saturating_duration_since(*oldest).max(MIN_SPAN);
            return after as f32 / span.as_secs_f32();
        }
        in_window as f32 / RATE_WINDOW.as_secs_f32()
    }
}

/// Rows for one output, track and sending device, by address.
type Rows = HashMap<String, Row>;

/// The engine's end: drains what the socket sent, and what reached each Monitor in a chain, each
/// into a record of its own.
#[derive(Debug)]
pub struct SentLog {
    queue: Receiver<SentMessage>,
    switch: Arc<Switch>,
    record: Record,
    /// What reached the Monitors in the set's chains, once the scheduler has the other end.
    places: Option<Receiver<Reached>>,
    monitors: HashMap<DeviceId, Record>,
    /// A pair read together, to show an `Instant` as a wall-clock time.
    clock: (Instant, SystemTime),
}

/// A ring of the latest messages and a table by address.
#[derive(Debug, Default)]
struct Record {
    ring: VecDeque<SentMessage>,
    /// Keyed by output, playing track and sending device (`Source::device`), so a Track Monitor
    /// can ask for its own rows, less those of the devices it doesn't see. Two devices sending
    /// one address keep a row each, and a reader adds up those it admits.
    table: HashMap<(TrackId, Option<TrackId>, Option<DeviceId>), Rows>,
    /// How many messages came in and went out at each instant of the last `RATE_WINDOW`; a device's
    /// record only. Messages of one pass share an instant.
    flow: VecDeque<(Instant, Flow)>,
}

/// The messages a device in a chain met in the last second (`RATE_WINDOW`), and those it let go on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flow {
    pub came_in: usize,
    pub went_out: usize,
}

/// A tap for the scheduler and the log that reads it.
pub(crate) fn channel(capacity: usize) -> (SentTap, SentLog) {
    let switch = Arc::new(Switch::default());
    let (queue, receiver) = sync_channel(capacity);
    (
        SentTap {
            switch: Arc::clone(&switch),
            queue,
        },
        SentLog {
            queue: receiver,
            switch,
            record: Record::default(),
            places: None,
            monitors: HashMap::new(),
            clock: (Instant::now(), SystemTime::now()),
        },
    )
}

impl SentLog {
    /// The stage's end of this log's Monitor records, holding `capacity` messages between drains.
    /// They share the tap's count of dropped messages.
    pub(crate) fn places(&mut self, capacity: usize) -> PlaceTap {
        let (queue, receiver) = sync_channel(capacity);
        self.places = Some(receiver);
        PlaceTap {
            switch: Arc::clone(&self.switch),
            queue,
        }
    }

    /// Move everything queued into the log. With the tap off its queue is emptied unread and
    /// its record cleared, so a reader that starts watching later sees only what it watched.
    /// What reached the Monitors is recorded either way: the tap has no part in it.
    pub fn drain(&mut self) {
        for reached in self.places.iter().flat_map(Receiver::try_iter) {
            match reached {
                Reached::Met(device, sent, came_out) => {
                    let record = self.monitors.entry(device).or_default();
                    record.count(sent.at, (1, came_out));
                    record.take(sent);
                }
                Reached::Said(device, at) => {
                    self.monitors.entry(device).or_default().count(at, (0, 1));
                }
            }
        }
        if !self.switch.on.load(Ordering::Relaxed) {
            while self.queue.try_recv().is_ok() {}
            self.record = Record::default();
            return;
        }
        while let Ok(sent) = self.queue.try_recv() {
            self.record.take(sent);
        }
    }

    /// Forget the record of every Monitor `keep` refuses, told when its newest message passed: one
    /// switched off starts again empty when it comes back on, and a deleted one's goes with it.
    pub(crate) fn keep_monitors(&mut self, keep: impl Fn(DeviceId, Option<Instant>) -> bool) {
        self.monitors
            .retain(|monitor, record| keep(*monitor, record.ring.back().map(|sent| sent.at)));
    }

    pub(crate) fn has_monitors(&self) -> bool {
        !self.monitors.is_empty()
    }

    /// Forget everything `devices` sent, and what reached them, queued copies included. A deleted
    /// device's messages stay in the log under its id, and ids are given out again, so the engine
    /// calls this as an id comes into the set: the device that takes it starts with no rows but
    /// its own.
    pub(crate) fn forget(&mut self, devices: &[DeviceId]) {
        self.drain();
        self.monitors
            .retain(|monitor, _| !devices.contains(monitor));
        for record in self.monitors.values_mut().chain([&mut self.record]) {
            record.forget(devices);
        }
    }

    pub(crate) fn switch(&self) -> Arc<Switch> {
        Arc::clone(&self.switch)
    }

    /// Messages dropped because a queue was full, since the scheduler started.
    pub fn dropped(&self) -> u64 {
        self.switch.dropped.load(Ordering::Relaxed)
    }

    /// The latest messages `scope` admits, newest first, at most `limit`.
    pub fn recent(&self, scope: &SentScope, limit: usize) -> Vec<SentMessage> {
        self.recent_matching(scope, limit, |_| true)
    }

    /// `recent`, keeping only messages whose address `wanted` accepts, so `limit` counts what
    /// is kept.
    pub fn recent_matching(
        &self,
        scope: &SentScope,
        limit: usize,
        wanted: impl Fn(&str) -> bool,
    ) -> Vec<SentMessage> {
        self.record.recent_matching(scope, limit, wanted)
    }

    /// One row per `(output, address)` that `scope` admits, sorted by address then output, as of
    /// `now`. Rows from different tracks or devices to the same address merge: counts and rates
    /// add, and the arguments and the source are the latest admitted message's.
    pub fn table(&self, scope: &SentScope, now: Instant) -> Vec<AddressRow> {
        self.record.table(scope, now)
    }

    /// The latest messages that reached the Monitor `device` and whose address `wanted` accepts,
    /// newest first, at most `limit`.
    pub fn monitor_recent(
        &self,
        device: DeviceId,
        limit: usize,
        wanted: impl Fn(&str) -> bool,
    ) -> Vec<SentMessage> {
        self.monitors.get(&device).map_or_else(Vec::new, |record| {
            record.recent_matching(&SentScope::All, limit, wanted)
        })
    }

    /// One row per `(output, address)` that reached the Monitor `device`, as `table` gives them.
    pub fn monitor_table(&self, device: DeviceId, now: Instant) -> Vec<AddressRow> {
        self.monitors
            .get(&device)
            .map_or_else(Vec::new, |record| record.table(&SentScope::All, now))
    }

    /// Every address that has reached `device` at its place, whatever sent it and wherever it went,
    /// the one that came last first; empty for a device with no record.
    pub fn passing(&self, device: DeviceId) -> Vec<Passing> {
        self.monitors
            .get(&device)
            .map_or_else(Vec::new, Record::passing)
    }

    /// What `device` met and let go on in the second before `now`; None while nothing has reached it.
    pub fn flow(&self, device: DeviceId, now: Instant) -> Option<Flow> {
        self.monitors.get(&device).map(|record| record.flow(now))
    }

    /// `at` as a wall-clock time, for a log line.
    pub fn wall_time(&self, at: Instant) -> SystemTime {
        let (instant, wall) = self.clock;
        match at.checked_duration_since(instant) {
            Some(after) => wall + after,
            None => wall - instant.duration_since(at),
        }
    }
}

impl Record {
    fn count(&mut self, at: Instant, (came_in, went_out): (usize, usize)) {
        match self.flow.back_mut() {
            Some((last, flow)) if *last == at => {
                flow.came_in += came_in;
                flow.went_out += went_out;
            }
            _ => {
                let flow = Flow { came_in, went_out };
                self.flow.push_back((at, flow));
            }
        }
        while let Some((first, _)) = self.flow.front()
            && at.saturating_duration_since(*first) >= RATE_WINDOW
        {
            self.flow.pop_front();
        }
    }

    fn flow(&self, now: Instant) -> Flow {
        let within = |at: &Instant| now.saturating_duration_since(*at) < RATE_WINDOW;
        let latest = self.flow.iter().filter(|(at, _)| within(at));
        latest.fold(Flow::default(), |sum, (_, flow)| Flow {
            came_in: sum.came_in + flow.came_in,
            went_out: sum.went_out + flow.went_out,
        })
    }

    fn take(&mut self, sent: SentMessage) {
        let rows = self
            .table
            .entry((sent.output, sent.track, sent.source.device()))
            .or_default();
        match rows.get_mut(sent.address.as_str()) {
            Some(row) => {
                row.last_args.clone_from(&sent.args);
                row.source = sent.source;
                row.count += 1;
                row.last_seen = sent.at;
                row.stamps.push_back(sent.at);
                if row.stamps.len() > RATE_STAMPS {
                    row.stamps.pop_front();
                }
            }
            None => {
                rows.insert(
                    sent.address.clone(),
                    Row {
                        last_args: sent.args.clone(),
                        source: sent.source,
                        count: 1,
                        last_seen: sent.at,
                        stamps: VecDeque::from([sent.at]),
                    },
                );
            }
        }
        if self.ring.len() == RING {
            self.ring.pop_front();
        }
        self.ring.push_back(sent);
    }

    fn forget(&mut self, devices: &[DeviceId]) {
        let gone = |device: Option<DeviceId>| device.is_some_and(|id| devices.contains(&id));
        self.ring.retain(|sent| !gone(sent.source.device()));
        self.table.retain(|(_, _, device), _| !gone(*device));
    }

    fn recent_matching(
        &self,
        scope: &SentScope,
        limit: usize,
        wanted: impl Fn(&str) -> bool,
    ) -> Vec<SentMessage> {
        self.ring
            .iter()
            .rev()
            .filter(|sent| {
                scope.admits(sent.output, sent.track, sent.source.device()) && wanted(&sent.address)
            })
            .take(limit)
            .cloned()
            .collect()
    }

    fn passing(&self) -> Vec<Passing> {
        let mut latest: HashMap<&str, &Row> = HashMap::new();
        for (address, row) in self.table.values().flatten() {
            let kept = latest.entry(address.as_str()).or_insert(row);
            if row.last_seen > kept.last_seen {
                *kept = row;
            }
        }
        let mut passing: Vec<Passing> = latest
            .into_iter()
            .map(|(address, row)| Passing {
                address: address.to_owned(),
                args: row.last_args.clone(),
                at: row.last_seen,
                source: row.source,
            })
            .collect();
        passing.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.address.cmp(&b.address)));
        passing
    }

    fn table(&self, scope: &SentScope, now: Instant) -> Vec<AddressRow> {
        let mut merged: HashMap<(TrackId, &str), (u64, f32, &Row)> = HashMap::new();
        for ((output, track, device), rows) in &self.table {
            if !scope.admits(*output, *track, *device) {
                continue;
            }
            for (address, row) in rows {
                let entry = merged
                    .entry((*output, address.as_str()))
                    .or_insert((0, 0.0, row));
                entry.0 += row.count;
                entry.1 += row.rate(now);
                if row.last_seen >= entry.2.last_seen {
                    entry.2 = row;
                }
            }
        }
        let mut rows: Vec<AddressRow> = merged
            .into_iter()
            .map(|((output, address), (count, rate, latest))| AddressRow {
                output,
                address: address.to_owned(),
                last_args: latest.last_args.clone(),
                count,
                rate,
                last_seen: latest.last_seen,
                source: latest.source,
            })
            .collect();
        rows.sort_by(|a, b| (&a.address, a.output.0).cmp(&(&b.address, b.output.0)));
        rows
    }
}

#[cfg(test)]
mod tests;
