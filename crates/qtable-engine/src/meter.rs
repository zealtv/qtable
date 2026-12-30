//! The meter feed: a small, always-on, bounded summary of what each strip sent, for the strips'
//! meters. It sits beside the Monitor's tap (`crate::sent`), not on it: the tap starts off and
//! drops copies when its queue fills, while the feed runs from the first send and never drops
//! what a meter draws.
//!
//! How it stays cheap. `OscSender::send_from` hands each message to `MeterTap::record` after its
//! packet has left. The tap keeps its summary in memory the scheduler thread owns alone, so a
//! record takes no lock and, once an address has been seen, allocates nothing. About every 8 ms,
//! and only when something was recorded, the scheduler publishes a copy for readers with
//! `try_lock` (`MeterTap::publish`); a reader holding the lock only delays the next publish,
//! never a send, and loses nothing, as the summary keeps accumulating locally. The publish runs
//! after the worker has looked at the next send and waits while one falls due within a
//! millisecond (at most 50 ms, so a stream that is never quiet still reaches the meters), and it
//! copies only the lanes that changed since the last copy, into that copy's own memory when no
//! reader holds it (`Gather::copy_from`). The engine turns the published copy into per-strip
//! meters (`Gather::read`) when it builds a snapshot.
//!
//! What it gathers depends on the kind the GUI chose (`MeterKind`), so a kind pays only for
//! what it draws:
//!
//! - every kind: per `(output, track)` counts of events and parameters, the last send time and
//!   how many sends went in the last second (Peak and flow draws from these; the GUI
//!   differences successive snapshots for a count per frame, and uses the last second to tell
//!   a burst from history);
//! - `AddressBands`: also a table of up to `MAX_ADDRESSES` addresses with the kind, rate, last
//!   send time, latest first number and latest source of each (`crate::source::Source`, a
//!   `Copy` handle every send site fills in: an address fed by two sources shows the one that
//!   sent last), the rest folded into one "other" entry;
//! - `RasterScope`: the same table, and a ring of the last `RASTER_WINDOW` of sends (time, row,
//!   kind, up to four numbers), at most `RING_CAP` of them per `(output, track)`, holding the newest
//!   of each row, kind and `RASTER_WINDOW / RASTER_SLOTS` of time (`Lane::mark`), so a lane
//!   sending thousands a second still spans the window. A lane with so many busy rows that its
//!   ring fills keeps coarser slices, not a shorter window (`Lane::coarsen`): where a strip sums
//!   lanes, one cut short would leave its rows blank at the left. A strip that sums several of them
//!   and holds more than `RASTER_CAP` marks is thinned to the newest mark of each row, kind and
//!   `RASTER_WINDOW / RASTER_SLOTS` of time, so a dense Output still spans the whole window (`thin`).
//!
//! **Focus.** The popup on a strip's meter (decided 2026-12-02) lists that strip's addresses
//! whatever the kind. Peak and flow gathers no tables, so the GUI names the one strip whose popup
//! is open (`Engine::set_meter_focus`) and the feed keeps the address table, and only that,
//! for the lanes that strip sums. Nothing extra is gathered while no popup is open. Under Peak and
//! flow, setting or clearing the focus starts every table afresh, so a popup shows what was sent
//! since it opened. The other kinds keep every lane's table (and Raster's its ring) with or without
//! a popup, so there a focus changes nothing: the popup shows what the meter beside it does. The
//! scheduler thread notices a new focus with one atomic load per packet and takes
//! the new set under a lock held for a pointer swap (`MeterSwitch`).
//!
//! Groups, Outputs and Main are sums over the lanes that reach them (`Gather::read`'s
//! selector): a group over its descendant clip tracks, an Output or Main over what was sent to
//! it. A track that routes to two outputs counts each send once per output.
//!
//! **Letting go.** An address keeps its place however long it is silent, until an edit leaves it behind
//! (`moved`): then a read lists it no more once it has been silent for ten seconds since.
mod args;
mod moved;

pub use args::{Arg, LastArgs, NUMBERS, Numbers, SHOWN as ARGS_SHOWN, Text as ArgText};
pub(crate) use moved::Moved;

use crate::model::{Project, TrackId};
use crate::sent::MessageKind;
use crate::source::Source;
use rosc::{OscPacket, OscType};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Addresses a strip's meter tells apart; later ones fold into "other".
pub const MAX_ADDRESSES: usize = 16;
/// How far back `RasterScope` looks.
pub const RASTER_WINDOW: Duration = Duration::from_secs(2);
/// Marks kept per `(output, track)` for `RasterScope`: enough for twelve controls at 30 messages a
/// second. A lane that would hold more keeps coarser slices (`Lane::coarsen`).
const RING_CAP: usize = 768;
/// A strip's marks (a sum over lanes, for a group, an Output or Main) are thinned past this many
/// (`thin`).
pub const RASTER_CAP: usize = 512;
/// A thinned strip keeps one mark per row and kind in each of this many slices of the window,
/// finer than the box can show (94 px a window), so thinning changes nothing a pixel could tell.
pub const RASTER_SLOTS: u32 = 128;
const WINDOW_MICROS: u64 = RASTER_WINDOW.as_micros() as u64;
const SLICE_MICROS: u64 = WINDOW_MICROS / RASTER_SLOTS as u64;
/// An address that has sent nothing for this long gives its place to a new one.
const IDLE_EVICT: Duration = Duration::from_secs(10);
/// `(output, track)` pairs kept; the one quiet longest makes room.
const LANE_CAP: usize = 256;
/// The least time between two publishes.
const PUBLISH_EVERY: Duration = Duration::from_millis(8);
/// A publish put off for a send about to fall due waits at most this long; a stream that is
/// never quiet for a millisecond still reaches the meters.
const PUBLISH_AT_MOST_STALE: Duration = Duration::from_millis(50);
/// The rate counts over `BUCKETS` buckets of `BUCKET`, one second in all.
const BUCKET: Duration = Duration::from_millis(100);
const BUCKETS: usize = 10;
const OTHER: u8 = u8::MAX;

/// What each strip's meter draws, chosen once for the whole app (Settings, later). The engine
/// gathers only what the chosen kind needs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MeterKind {
    /// Rate as a level, single hits and a held peak: counts and last send only.
    #[default]
    PeakFlow,
    /// A small spectrum, one band per address.
    AddressBands,
    /// The last two seconds, one row per address.
    RasterScope,
}

impl MeterKind {
    fn to_u8(self) -> u8 {
        match self {
            Self::PeakFlow => 0,
            Self::AddressBands => 1,
            Self::RasterScope => 2,
        }
    }

    fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::AddressBands,
            2 => Self::RasterScope,
            _ => Self::PeakFlow,
        }
    }

    fn tables(self) -> bool {
        self != Self::PeakFlow
    }
}

/// The lanes whose address table is kept whatever the meter kind: the strip whose popup is
/// open. A strip is a sum over lanes (`Gather::read`), so this is the same selection: the clip
/// tracks a clip track or group covers, or the Output or Main that sends reach.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Focus {
    output: Option<TrackId>,
    tracks: Vec<TrackId>,
}

impl Focus {
    /// The lanes behind `strip`'s meter in `project`: none for an id that is no strip.
    pub fn of(project: &Project, strip: TrackId) -> Self {
        if project.destination(strip).is_some() {
            return Self {
                output: Some(strip),
                tracks: Vec::new(),
            };
        }
        let tracks = match project.descendant_clip_track_ids(strip) {
            Some(members) => members,
            None if project.track(strip).is_some() => vec![strip],
            None => Vec::new(),
        };
        Self {
            output: None,
            tracks,
        }
    }

    fn admits(&self, output: TrackId, track: Option<TrackId>) -> bool {
        self.output == Some(output) || track.is_some_and(|track| self.tracks.contains(&track))
    }
}

/// What both threads agree on: the GUI stores the kind and the focus, the scheduler reads them
/// per packet (the kind) or when the focus's epoch moves.
#[derive(Debug, Default)]
pub(crate) struct MeterSwitch {
    kind: AtomicU8,
    epoch: AtomicU64,
    focus: Mutex<Arc<Focus>>,
}

impl MeterSwitch {
    pub(crate) fn set(&self, kind: MeterKind) {
        self.kind.store(kind.to_u8(), Ordering::Relaxed);
    }

    pub(crate) fn get(&self) -> MeterKind {
        MeterKind::from_u8(self.kind.load(Ordering::Relaxed))
    }

    /// Name the strip lanes to keep an address table for. Under Peak and flow every call, even with
    /// the same lanes, makes the tables start afresh.
    pub(crate) fn set_focus(&self, focus: Focus) {
        *self.focus.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(focus);
        self.epoch.fetch_add(1, Ordering::Release);
    }

    fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    /// The focus, or `None` while a setter holds it (the scheduler never waits).
    fn try_focus(&self) -> Option<Arc<Focus>> {
        self.focus.try_lock().ok().map(|focus| Arc::clone(&focus))
    }
}

/// Sends in the last second, in `BUCKETS` buckets, so recording is a few stores and a rate is
/// a sum. `head` names the newest bucket (the send time since the epoch, in `BUCKET`s).
#[derive(Clone, Debug, Default)]
struct Rate {
    buckets: [u32; BUCKETS],
    head: u64,
}

impl Rate {
    fn record(&mut self, id: u64) {
        if id > self.head {
            // The buckets between the old head and `id` saw nothing.
            for skipped in self.head + 1..=id.min(self.head + BUCKETS as u64) {
                self.buckets[skipped as usize % BUCKETS] = 0;
            }
            self.head = id;
        }
        if id + BUCKETS as u64 > self.head {
            let bucket = &mut self.buckets[id as usize % BUCKETS];
            *bucket = bucket.saturating_add(1);
        }
    }

    /// Sends in the second ending at bucket `now`.
    fn count(&self, now: u64) -> u32 {
        let newest = self.head.min(now);
        let oldest = (now + 1)
            .saturating_sub(BUCKETS as u64)
            .max(self.head.saturating_sub(BUCKETS as u64 - 1));
        if oldest > newest {
            return 0;
        }
        (oldest..=newest)
            .map(|id| self.buckets[id as usize % BUCKETS])
            .sum()
    }
}

/// One address's line, or the folded "other".
#[derive(Clone, Debug)]
struct Slot {
    address: Arc<str>,
    kind: MessageKind,
    count: u64,
    last_send: Instant,
    last_value: Option<f32>,
    /// The first arguments of the latest message, for the popup.
    args: LastArgs,
    /// What sent the latest message: the latest source wins where two feed one address.
    source: Source,
    rate: Rate,
}

impl Slot {
    fn new(address: Arc<str>, at: Instant, source: Source) -> Self {
        Self {
            address,
            kind: MessageKind::Event,
            count: 0,
            last_send: at,
            last_value: None,
            args: LastArgs::default(),
            source,
            rate: Rate::default(),
        }
    }

    fn record(
        &mut self,
        kind: MessageKind,
        value: Option<f32>,
        args: LastArgs,
        source: Source,
        at: Instant,
        id: u64,
    ) {
        self.kind = kind;
        self.count += 1;
        self.last_send = at;
        self.last_value = value;
        self.args = args;
        self.source = source;
        self.rate.record(id);
    }
}

/// A mark as a ring holds it. Its time is a slice and the microseconds into it, smaller than an
/// `Instant`, as every publish copies the rings of the lanes that sent.
#[derive(Clone, Copy, Debug, PartialEq)]
struct RawMark {
    numbers: Numbers,
    /// The slice of time it falls in (`slice_at`).
    slice: u32,
    into: u16,
    /// Index into the lane's addresses, or `OTHER`.
    row: u8,
    kind: MessageKind,
}

impl RawMark {
    /// `at` is in microseconds since the epoch.
    fn new(at: u64, row: u8, kind: MessageKind, numbers: Numbers) -> Self {
        Self {
            numbers,
            slice: slice_at(at),
            into: (at % SLICE_MICROS) as u16,
            row,
            kind,
        }
    }

    /// Microseconds since the epoch.
    fn micros(&self) -> u64 {
        u64::from(self.slice) * SLICE_MICROS + u64::from(self.into)
    }
}

/// The newest slice kept of each row and kind, while marks are walked newest first: what `thin` and
/// `Lane::coarsen` keep one mark by.
#[derive(Default)]
struct Newest([[Option<u32>; 2]; MAX_ADDRESSES + 1]);

impl Newest {
    /// Whether this is the first mark met of its row and kind in `slice`.
    fn first(&mut self, row: u8, kind: MessageKind, slice: u32) -> bool {
        let kind = usize::from(kind == MessageKind::Event);
        self.0[usize::from(row).min(MAX_ADDRESSES)][kind].replace(slice) != Some(slice)
    }
}

/// What one `(output, track)` pair sent. The track is `None` for a send the scheduler couldn't
/// name a track for.
#[derive(Clone, Debug)]
struct Lane {
    output: TrackId,
    track: Option<TrackId>,
    events: u64,
    parameters: u64,
    /// Sends the scheduler dropped as too late, attributed to this lane (`Gather::record_dropped`).
    dropped: u64,
    last_dropped: Option<Instant>,
    /// When the lane last sent; a lane that has only dropped holds the time it was made.
    last_send: Instant,
    /// Sends of any kind in the last second, whatever the meter kind: what a reader needs to
    /// tell a strip's recent traffic from its history (`StripMeter::recent`).
    rate: Rate,
    /// The events among them, so a summary can say events and parameters apart.
    event_rate: Rate,
    addresses: Vec<Slot>,
    other: Option<Slot>,
    ring: VecDeque<RawMark>,
    /// How many slices of time share a mark in the ring: 1, or a power of two while more would
    /// overfill it.
    step: u32,
    /// The slice in which `step` last changed.
    stepped: u32,
    /// Which change of the `Gather` last touched this lane (`Gather::touch`): equal stamps mean
    /// equal lanes, so `Gather::copy_from` leaves a lane that hasn't changed alone.
    stamp: u64,
}

impl Lane {
    fn new(output: TrackId, track: Option<TrackId>, at: Instant) -> Self {
        Self {
            output,
            track,
            events: 0,
            parameters: 0,
            dropped: 0,
            last_dropped: None,
            last_send: at,
            rate: Rate::default(),
            event_rate: Rate::default(),
            addresses: Vec::new(),
            other: None,
            ring: VecDeque::new(),
            step: 1,
            stepped: 0,
            stamp: 0,
        }
    }

    /// Become a copy of `source`, reusing this lane's allocations (a `clone` would make new
    /// ones for the addresses and the ring).
    fn copy_from(&mut self, source: &Lane) {
        self.output = source.output;
        self.track = source.track;
        self.events = source.events;
        self.parameters = source.parameters;
        self.dropped = source.dropped;
        self.last_dropped = source.last_dropped;
        self.last_send = source.last_send;
        self.rate = source.rate.clone();
        self.event_rate = source.event_rate.clone();
        self.addresses.clone_from(&source.addresses);
        self.other.clone_from(&source.other);
        // In blocks: a `clone_from` goes mark by mark.
        self.ring.clear();
        let (front, back) = source.ring.as_slices();
        self.ring.extend(front);
        self.ring.extend(back);
        self.step = source.step;
        self.stepped = source.stepped;
        self.stamp = source.stamp;
    }

    /// Add a mark to the ring. The ring keeps what the raster can tell apart: one mark per row
    /// and kind in each slice of the window, the newest, as `thin` leaves a strip. A mark that
    /// shares a slice, row and kind with one already held replaces it, so a lane sending
    /// thousands of messages a second still holds the whole `RASTER_WINDOW` in about
    /// `RASTER_SLOTS` marks a row, not the last few milliseconds. Marks older than the window go
    /// from the front. A ring that is full all the same takes coarser slices, never a shorter window.
    fn mark(&mut self, mark: RawMark) {
        let now = mark.micros();
        while (self.ring.front()).is_some_and(|front| front.micros() + WINDOW_MICROS <= now) {
            self.ring.pop_front();
        }
        if self.step > 1
            && self.ring.len() * 2 < RING_CAP
            && mark.slice.saturating_sub(self.stepped) >= RASTER_SLOTS
        {
            // A whole window at this step fills under half the ring, so twice as fine fits.
            self.step /= 2;
            self.stepped = mark.slice;
        }
        // Marks made in this step are the ring's last: slices only advance.
        let from = mark.slice - mark.slice % self.step;
        if let Some(held) = self
            .ring
            .iter_mut()
            .rev()
            .take_while(|held| held.slice >= from)
            .find(|held| held.row == mark.row && held.kind == mark.kind)
        {
            *held = mark;
            return;
        }
        while self.ring.len() >= RING_CAP {
            self.coarsen(mark.slice);
        }
        self.ring.push_back(mark);
    }

    /// Let twice as many slices share a mark, and keep the newest of each row and kind in them. Every
    /// row still reaches as far back. It ends with room: at the coarsest, a row has two marks of each kind.
    fn coarsen(&mut self, now: u32) {
        self.step *= 2;
        self.stepped = now;
        let mut newest = Newest::default();
        self.ring.make_contiguous().reverse();
        self.ring
            .retain(|mark| newest.first(mark.row, mark.kind, mark.slice / self.step));
        self.ring.make_contiguous().reverse();
    }

    fn forget_tables(&mut self) {
        self.addresses.clear();
        self.other = None;
        self.ring.clear();
        self.step = 1;
    }

    /// The slot for `address`, claiming one if it has none: a free place, an idle one's, or
    /// "other" once `MAX_ADDRESSES` are live. Returns its index, `OTHER` for the fold.
    fn slot(&mut self, address: &str, at: Instant, source: Source) -> u8 {
        if let Some(index) = self.addresses.iter().position(|s| &*s.address == address) {
            return index as u8;
        }
        if self.addresses.len() < MAX_ADDRESSES {
            self.addresses.push(Slot::new(address.into(), at, source));
            return (self.addresses.len() - 1) as u8;
        }
        let idle = self
            .addresses
            .iter()
            .enumerate()
            .filter(|(_, s)| at.saturating_duration_since(s.last_send) >= IDLE_EVICT)
            .min_by_key(|(_, s)| s.last_send)
            .map(|(index, _)| index);
        if let Some(index) = idle {
            self.addresses[index] = Slot::new(address.into(), at, source);
            return index as u8;
        }
        OTHER
    }
}

/// Everything the feed holds. The scheduler's copy is the working one; `publish` hands readers
/// a clone.
#[derive(Clone, Debug)]
pub(crate) struct Gather {
    epoch: Instant,
    kind: MeterKind,
    lanes: Vec<Lane>,
    /// Counts the changes made, to stamp the lanes they touch.
    changes: u64,
    /// The strip whose popup is open: its lanes keep a table under any kind.
    focus: Focus,
}

/// The first number of a message, for its address's band (`Band::last_value`).
fn first_number(args: &[OscType]) -> Option<f32> {
    args.iter().find_map(|arg| match arg {
        OscType::Float(v) => Some(*v),
        OscType::Double(v) => Some(*v as f32),
        OscType::Int(v) => Some(*v as f32),
        OscType::Long(v) => Some(*v as f32),
        OscType::Bool(v) => Some(f32::from(u8::from(*v))),
        _ => None,
    })
}

impl Gather {
    fn new(epoch: Instant) -> Self {
        Self {
            epoch,
            kind: MeterKind::default(),
            lanes: Vec::new(),
            changes: 0,
            focus: Focus::default(),
        }
    }

    /// Keep tables for `focus`'s lanes from now on. Under Peak and flow, which keeps none otherwise,
    /// every table starts afresh: what a popup shows is what was sent since it opened. A kind that
    /// keeps them all is drawing from them, so they stay.
    fn set_focus(&mut self, focus: &Focus) {
        self.focus = focus.clone();
        if self.kind.tables() {
            return;
        }
        self.lanes.iter_mut().for_each(Lane::forget_tables);
        for index in 0..self.lanes.len() {
            self.touch(index);
        }
    }

    /// Note that lane `index` changed.
    fn touch(&mut self, index: usize) {
        self.changes += 1;
        self.lanes[index].stamp = self.changes;
    }

    /// Become a copy of `source`, copying only the lanes that changed since this one last was
    /// and reusing the allocations of those. Cost follows what changed, not what is held.
    fn copy_from(&mut self, source: &Gather) {
        self.epoch = source.epoch;
        self.kind = source.kind;
        self.changes = source.changes;
        self.lanes.truncate(source.lanes.len());
        for (index, lane) in source.lanes.iter().enumerate() {
            match self.lanes.get_mut(index) {
                Some(mine) if mine.stamp == lane.stamp => {}
                Some(mine) => mine.copy_from(lane),
                None => {
                    let mut mine = Lane::new(lane.output, lane.track, lane.last_send);
                    mine.copy_from(lane);
                    self.lanes.push(mine);
                }
            }
        }
    }

    fn bucket(&self, at: Instant) -> u64 {
        (at.saturating_duration_since(self.epoch).as_millis() / BUCKET.as_millis()) as u64
    }

    /// The index of the `(output, track)` lane, made if need be; the one quiet longest makes
    /// room once `LANE_CAP` are held.
    fn lane_index(&mut self, output: TrackId, track: Option<TrackId>, at: Instant) -> usize {
        if let Some(index) = self
            .lanes
            .iter()
            .position(|l| l.output == output && l.track == track)
        {
            return index;
        }
        if self.lanes.len() >= LANE_CAP
            && let Some(oldest) = self
                .lanes
                .iter()
                .enumerate()
                .min_by_key(|(_, l)| l.last_send)
                .map(|(index, _)| index)
        {
            self.lanes.swap_remove(oldest);
        }
        self.lanes.push(Lane::new(output, track, at));
        self.lanes.len() - 1
    }

    /// `count` sends of `track` to `output` were dropped as too late. They are counted on the
    /// lane that would have carried them, so a strip's meter sums them as it sums its sends.
    fn record_dropped(&mut self, output: TrackId, track: Option<TrackId>, count: u64, at: Instant) {
        let index = self.lane_index(output, track, at);
        let lane = &mut self.lanes[index];
        lane.dropped = lane.dropped.saturating_add(count);
        lane.last_dropped = Some(at);
        self.touch(index);
    }

    /// One message went out. `kind` is the meter kind in use; a change from the last record
    /// starts the tables afresh, as what they held was gathered for another kind.
    #[allow(clippy::too_many_arguments)]
    fn record(
        &mut self,
        meter: MeterKind,
        output: TrackId,
        track: Option<TrackId>,
        kind: MessageKind,
        source: Source,
        address: &str,
        args: &[OscType],
        at: Instant,
    ) {
        if meter != self.kind {
            self.kind = meter;
            self.lanes.iter_mut().for_each(Lane::forget_tables);
            for index in 0..self.lanes.len() {
                self.touch(index);
            }
        }
        let id = self.bucket(at);
        let index = self.lane_index(output, track, at);
        self.touch(index);
        // The kind's tables, or the open popup's strip's, whatever the kind.
        let tables = meter.tables() || self.focus.admits(output, track);
        let lane = &mut self.lanes[index];
        match kind {
            MessageKind::Event => {
                lane.events += 1;
                lane.event_rate.record(id);
            }
            MessageKind::Parameter => lane.parameters += 1,
        }
        lane.last_send = at;
        lane.rate.record(id);
        if !tables {
            return;
        }
        let value = first_number(args);
        let latest = LastArgs::of(args);
        let row = lane.slot(address, at, source);
        if row == OTHER {
            let other = lane
                .other
                .get_or_insert_with(|| Slot::new("".into(), at, source));
            other.record(kind, value, latest, source, at, id);
        } else {
            lane.addresses[row as usize].record(kind, value, latest, source, at, id);
        }
        if meter == MeterKind::RasterScope {
            let at = micros(at, self.epoch);
            lane.mark(RawMark::new(at, row, kind, Numbers::of(args)));
        }
    }

    /// The meter for one strip: the lanes `select` admits, summed, as of `now`, without the addresses
    /// that `moved` says an edit left behind.
    fn read(
        &self,
        strip: TrackId,
        now: Instant,
        moved: &Moved,
        select: impl Fn(&Lane) -> bool,
    ) -> StripMeter {
        let id = self.bucket(now);
        let mut meter = StripMeter::empty(strip);
        let mut merged: Vec<Merged> = Vec::new();
        let mut other: Option<Merged> = None;
        let mut any = false;
        for lane in self.lanes.iter().filter(|l| select(l)) {
            any = true;
            meter.events += lane.events;
            meter.parameters += lane.parameters;
            meter.recent += u64::from(lane.rate.count(id));
            meter.recent_events += u64::from(lane.event_rate.count(id));
            meter.dropped = meter.dropped.saturating_add(lane.dropped);
            meter.last_dropped = meter.last_dropped.max(lane.last_dropped);
            if lane.events + lane.parameters > 0 {
                meter.last_send = meter.last_send.max(Some(lane.last_send));
            }
            let listed = lane.addresses.iter();
            for slot in listed.filter(|s| !moved.left_behind(lane.output, s, now)) {
                let slot = Merged::from(slot, id);
                match merged.iter_mut().find(|m| m.address == slot.address) {
                    Some(entry) => entry.absorb(&slot),
                    None => merged.push(slot),
                }
            }
            if let Some(slot) = &lane.other
                && !moved.left_behind_by(lane.track, slot.last_send, now)
            {
                Merged::fold(&mut other, Merged::from(slot, id));
            }
        }
        if !any {
            return meter;
        }
        // Past `MAX_ADDRESSES` distinct addresses (several lanes can add up to more), the
        // busiest, then the most recent, keep their places and the rest fold.
        if merged.len() > MAX_ADDRESSES {
            merged.sort_by_key(|m| std::cmp::Reverse((m.in_window, m.last_send)));
            for folded in merged.split_off(MAX_ADDRESSES) {
                Merged::fold(&mut other, folded);
            }
        }
        merged.sort_by(|a, b| a.address.cmp(&b.address));
        if self.kind == MeterKind::RasterScope {
            let now = micros(now, self.epoch);
            // Gathered as the rings hold them; only what is left after thinning becomes a `Mark`.
            let mut marks: Vec<RawMark> = Vec::new();
            let folded = merged.len() as u8;
            for lane in self.lanes.iter().filter(|l| select(l)) {
                // This lane's addresses as this strip's rows, found once, not once per mark.
                let rows: Vec<u8> = lane
                    .addresses
                    .iter()
                    .map(|slot| {
                        let row = merged.iter().position(|m| m.address == slot.address);
                        row.map_or(folded, |row| row as u8)
                    })
                    .collect();
                let held = lane.ring.iter().filter(|mark| {
                    let at = mark.micros();
                    at + WINDOW_MICROS > now && at <= now
                });
                marks.extend(held.map(|mark| RawMark {
                    // `OTHER` is past the end too.
                    row: rows.get(usize::from(mark.row)).copied().unwrap_or(folded),
                    ..*mark
                }));
            }
            marks.sort_by_key(RawMark::micros);
            if marks.len() > RASTER_CAP {
                thin(&mut marks);
            }
            let marks = marks.iter().map(|mark| Mark {
                at: self.epoch + Duration::from_micros(mark.micros()),
                row: mark.row.into(),
                kind: mark.kind,
                numbers: mark.numbers,
            });
            meter.marks = marks.collect();
        }
        meter.bands = merged.iter().map(Merged::band).collect();
        meter.other = other.as_ref().map(Merged::band);
        meter
    }
}

/// Microseconds from `epoch` to `at`.
fn micros(at: Instant, epoch: Instant) -> u64 {
    let since = at.saturating_duration_since(epoch);
    since.as_secs() * 1_000_000 + u64::from(since.subsec_micros())
}

/// The slice of time `at` microseconds from the epoch falls in: `RASTER_WINDOW / RASTER_SLOTS` long.
fn slice_at(at: u64) -> u32 {
    u32::try_from(at / SLICE_MICROS).unwrap_or(u32::MAX)
}

/// The slice of time `at` falls in, counted from `epoch`.
#[cfg(test)]
fn slice_of(at: Instant, epoch: Instant) -> u32 {
    slice_at(micros(at, epoch))
}

/// Thin `marks` (oldest first) to the newest of each row, kind and slice of time. Slices are
/// counted from `epoch`, not from the newest mark, so a mark that survives one read survives the
/// next and the picture scrolls without shimmering. At most `rows * 2 * (RASTER_SLOTS + 1)` stay.
fn thin(marks: &mut Vec<RawMark>) {
    let mut newest = Newest::default();
    marks.reverse();
    marks.retain(|mark| newest.first(mark.row, mark.kind, mark.slice));
    marks.reverse();
}

/// An address's slots across lanes, added up while a strip is read.
#[derive(Debug)]
struct Merged {
    address: Arc<str>,
    kind: MessageKind,
    count: u64,
    in_window: u32,
    last_send: Instant,
    last_value: Option<f32>,
    args: LastArgs,
    source: Source,
}

impl Merged {
    fn from(slot: &Slot, id: u64) -> Self {
        Self {
            address: Arc::clone(&slot.address),
            kind: slot.kind,
            count: slot.count,
            in_window: slot.rate.count(id),
            last_send: slot.last_send,
            last_value: slot.last_value,
            args: slot.args,
            source: slot.source,
        }
    }

    /// Add `other` in: counts and rates sum, and the latest send gives the kind and value.
    fn absorb(&mut self, other: &Merged) {
        if other.last_send >= self.last_send {
            self.kind = other.kind;
            self.last_send = other.last_send;
            self.last_value = other.last_value;
            self.args = other.args;
            self.source = other.source;
        }
        self.count += other.count;
        self.in_window += other.in_window;
    }

    /// Add `part` to the folded "other", starting it if need be.
    fn fold(other: &mut Option<Merged>, mut part: Merged) {
        match other {
            Some(other) => other.absorb(&part),
            None => {
                part.address = "".into();
                *other = Some(part);
            }
        }
    }

    fn band(&self) -> Band {
        Band {
            address: Arc::clone(&self.address),
            kind: self.kind,
            count: self.count,
            rate: self.in_window as f32 / (BUCKET * BUCKETS as u32).as_secs_f32(),
            last_send: self.last_send,
            last_value: self.last_value,
            last_args: self.args,
            source: self.source,
        }
    }
}

/// One address's band or raster row. The "other" band, folding everything past
/// `MAX_ADDRESSES`, has an empty address.
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub address: Arc<str>,
    /// What the address's latest message was.
    pub kind: MessageKind,
    /// Sends since the engine started.
    pub count: u64,
    /// Messages per second over the last second.
    pub rate: f32,
    pub last_send: Instant,
    /// The first number of the latest message, if it had one.
    pub last_value: Option<f32>,
    /// The first arguments of the latest message (`ARGS_SHOWN` of them), for the strip's popup.
    pub last_args: LastArgs,
    /// What sent the latest message: the control, clip or Output behind it. An address fed by
    /// two sources shows the one that sent last; "other" shows its latest fold's.
    pub source: Source,
}

/// One send on the raster.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub at: Instant,
    /// Index into `StripMeter::bands`; `bands.len()` is the "other" row.
    pub row: usize,
    pub kind: MessageKind,
    /// The message's first numbers, at most `NUMBERS`.
    pub numbers: Numbers,
}

/// What one strip's meter draws, for the kind in use (`Meters::kind`).
#[derive(Clone, Debug, PartialEq)]
pub struct StripMeter {
    pub strip: TrackId,
    /// Messages sent since the engine started, by kind. The GUI differences successive
    /// snapshots for a count per frame.
    pub events: u64,
    pub parameters: u64,
    /// How many of those went in the last second (as of the read). A strip first met with
    /// `events + parameters` far above this has history, not a burst; so has one whose count
    /// jumps by more than this (members moved in), which a count alone cannot tell from a rush.
    pub recent: u64,
    /// How many of `recent` were events; the rest were parameters.
    pub recent_events: u64,
    pub last_send: Option<Instant>,
    /// Sends dropped as too late since the engine started, attributed to this strip's lanes
    /// (a group's are its descendant tracks', an Output's and Main's are those bound for it).
    /// The GUI latches "dropped" by remembering the count it last cleared.
    pub dropped: u64,
    pub last_dropped: Option<Instant>,
    /// Address bands and raster rows, sorted by address; at most `MAX_ADDRESSES`. Empty for
    /// Peak and flow.
    pub bands: Vec<Band>,
    /// Everything past those, folded; None when nothing was.
    pub other: Option<Band>,
    /// The last `RASTER_WINDOW` of sends, oldest first, for the raster; empty for the others.
    /// A strip over `RASTER_CAP` marks is thinned (`thin`).
    pub marks: Vec<Mark>,
}

impl StripMeter {
    fn empty(strip: TrackId) -> Self {
        Self {
            strip,
            events: 0,
            parameters: 0,
            recent: 0,
            recent_events: 0,
            last_send: None,
            dropped: 0,
            last_dropped: None,
            bands: Vec::new(),
            other: None,
            marks: Vec::new(),
        }
    }
}

/// The snapshot's meters: one per strip that has sent or dropped anything.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meters {
    /// The kind these were gathered for.
    pub kind: MeterKind,
    pub strips: Vec<StripMeter>,
}

impl Meters {
    pub fn strip(&self, id: TrackId) -> Option<&StripMeter> {
        self.strips.iter().find(|m| m.strip == id)
    }
}

/// The scheduler's end: summarises each message into memory it owns, and now and then hands
/// readers a copy.
#[derive(Debug)]
pub(crate) struct MeterTap {
    switch: Arc<MeterSwitch>,
    local: Gather,
    shared: Arc<Shared>,
    dirty: bool,
    published: Instant,
    /// The focus epoch `local` has taken.
    focus_epoch: u64,
}

/// The reader's end, shared with the tap.
#[derive(Debug)]
pub(crate) struct Shared {
    latest: Mutex<Arc<Gather>>,
}

impl Shared {
    /// The latest published copy. The lock is held for one reference count.
    fn latest(&self) -> Arc<Gather> {
        Arc::clone(&self.latest.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// The feed's two ends and the switch the GUI sets.
pub(crate) fn channel() -> (MeterTap, MeterReader) {
    let now = Instant::now();
    let switch = Arc::new(MeterSwitch::default());
    let gather = Gather::new(now);
    let shared = Arc::new(Shared {
        latest: Mutex::new(Arc::new(gather.clone())),
    });
    (
        MeterTap {
            switch: Arc::clone(&switch),
            local: gather,
            shared: Arc::clone(&shared),
            dirty: false,
            published: now,
            focus_epoch: 0,
        },
        MeterReader { switch, shared },
    )
}

impl MeterTap {
    /// Summarise every message `packet` carries (bundles unpacked, in order). `source_of` names
    /// the source behind the n-th message, if known (the Output's own send where it isn't). No lock, and no allocation for an address
    /// already seen.
    pub(crate) fn record(
        &mut self,
        output: TrackId,
        kind: MessageKind,
        packet: &OscPacket,
        source_of: &mut dyn FnMut(usize) -> Option<Source>,
    ) {
        let meter = self.switch.get();
        let epoch = self.switch.epoch();
        if epoch != self.focus_epoch
            && let Some(focus) = self.switch.try_focus()
        {
            self.focus_epoch = epoch;
            self.local.set_focus(&focus);
            self.dirty = true;
        }
        let at = Instant::now();
        let mut index = 0;
        self.unpack(meter, output, kind, packet, at, source_of, &mut index);
        self.dirty = true;
    }

    #[allow(clippy::too_many_arguments)]
    fn unpack(
        &mut self,
        meter: MeterKind,
        output: TrackId,
        kind: MessageKind,
        packet: &OscPacket,
        at: Instant,
        source_of: &mut dyn FnMut(usize) -> Option<Source>,
        index: &mut usize,
    ) {
        match packet {
            OscPacket::Message(message) => {
                let source = source_of(*index).unwrap_or(Source::Output(output));
                *index += 1;
                self.local.record(
                    meter,
                    output,
                    source.track(),
                    kind,
                    source,
                    &message.addr,
                    &message.args,
                    at,
                );
            }
            OscPacket::Bundle(bundle) => {
                for inner in &bundle.content {
                    self.unpack(meter, output, kind, inner, at, source_of, index);
                }
            }
        }
    }

    /// `count` sends of `track` to `output` were dropped as too late. Takes no lock and
    /// allocates only for a lane never seen.
    pub(crate) fn record_dropped(&mut self, output: TrackId, track: Option<TrackId>, count: u64) {
        self.local
            .record_dropped(output, track, count, Instant::now());
        self.dirty = true;
    }

    /// Hand readers a copy if anything was recorded since the last, at most every
    /// `PUBLISH_EVERY`. A reader at the lock postpones this to the next call; nothing is lost.
    ///
    /// `send_due` says a send falls due within a millisecond: the copy waits for a quieter
    /// pass, as the replan does, unless the last is `PUBLISH_AT_MOST_STALE` old. The copy
    /// itself costs what changed: when no reader holds the last one, it is updated in place
    /// (`Gather::copy_from`), so a pass with few busy lanes allocates nothing.
    pub(crate) fn publish(&mut self, now: Instant, send_due: bool) {
        let since = now.saturating_duration_since(self.published);
        if !self.dirty || since < PUBLISH_EVERY {
            return;
        }
        if send_due && since < PUBLISH_AT_MOST_STALE {
            return;
        }
        if let Ok(mut latest) = self.shared.latest.try_lock() {
            // Readers take their reference under this lock, so with ours none can appear.
            match Arc::get_mut(&mut *latest) {
                Some(copy) => copy.copy_from(&self.local),
                None => {
                    let mut copy = Gather::new(self.local.epoch);
                    copy.copy_from(&self.local);
                    *latest = Arc::new(copy);
                }
            }
            self.dirty = false;
            self.published = now;
        }
    }
}

/// The engine's end: sets the kind and reads the meters.
#[derive(Debug)]
pub(crate) struct MeterReader {
    switch: Arc<MeterSwitch>,
    shared: Arc<Shared>,
}

impl MeterReader {
    pub(crate) fn set_kind(&self, kind: MeterKind) {
        self.switch.set(kind);
    }

    pub(crate) fn kind(&self) -> MeterKind {
        self.switch.get()
    }

    /// Keep an address table for `focus` under any kind (see the module's "Focus").
    pub(crate) fn set_focus(&self, focus: Focus) {
        self.switch.set_focus(focus);
    }

    /// The meters of every strip in `project` that has sent, as of `now`: each clip track, each
    /// group (its descendant clip tracks), each Output and Main (what reached it).
    pub(crate) fn read(&self, project: &Project, moved: &Moved, now: Instant) -> Meters {
        let gather = self.shared.latest();
        if gather.lanes.is_empty() {
            // Nothing has sent yet: an idle engine pays for nothing else.
            return Meters {
                kind: gather.kind,
                strips: Vec::new(),
            };
        }
        let mut strips = Vec::new();
        let mut push = |meter: StripMeter| {
            if meter.last_send.is_some() || meter.dropped > 0 {
                strips.push(meter);
            }
        };
        for track in project.clip_tracks() {
            let id = track.id;
            push(gather.read(id, now, moved, |lane| lane.track == Some(id)));
        }
        let topology = project.topology().ok();
        for group in project.group_tracks() {
            let members = topology
                .as_ref()
                .map(|topology| topology.descendant_clip_tracks(group.id))
                .unwrap_or_default();
            push(gather.read(group.id, now, moved, |lane| {
                lane.track.is_some_and(|track| members.contains(&track))
            }));
        }
        for output in project.destinations() {
            let id = output.id;
            push(gather.read(id, now, moved, |lane| lane.output == id));
        }
        Meters {
            kind: gather.kind,
            strips,
        }
    }
}

#[cfg(test)]
mod tests;
