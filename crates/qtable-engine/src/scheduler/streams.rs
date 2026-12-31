//! Generators' streams in the scheduler (designed and accepted 2026-12-03): the read end of the
//! block queue from the generator thread, one `Stream` per generator device on a clip track, their
//! gates, run clocks and routes, and the last-in-line dispatch step.
//!
//! The scheduler decides everything about when and whether a stream tick is sent; it never calls a
//! generator. Blocks arrive with `try_recv`, a few a pass, and pass through neither `Hold` nor the
//! command epoch: a command waits for no stream packet and no stream packet waits for a command.
//! A stream packet goes only at the end of a pass, while no frame is part-way out and no clip
//! event, manual hit or frame falls due within `STREAM_CLEARANCE`, one packet a pass, taking turns
//! across streams and routes. Its deadline only caps the coarse wait; it adds no spin window.
//!
//! The decisions are pure (`stream`, `route`); this module is their I/O shell: the project, the
//! output stages, the sender and the reaper.
mod route;
mod stream;
#[cfg(feature = "dev-hooks")]
mod timing;

#[cfg(test)]
mod device_on_tests;
#[cfg(test)]
mod properties;
#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::time::{Duration, Instant};

use rosc::{OscBundle, OscMessage, OscPacket};

use super::SchedulerEvent;
use super::events::EventSink;
use super::output_stage::{OutputStages, bundle};
use super::reaper::Reaper;
use super::stage::Leaving;
use super::stage::Mark;
use super::values::Values;
use crate::generator::{Block, Fault, Faults, RunClock, StreamId};
use crate::model::{DeviceId, Project, StreamClass, StreamDecl, Track, TrackId};
use crate::sender::{OscSender, osc_type};
use crate::sent::MessageKind;
use crate::source::Source;
use route::{Passed, Stamped};
use stream::{GONE_BY, RouteSpec, Stream};

/// Blocks the queue from the generator thread holds; its sender `try_send`s and never waits.
pub(crate) const BLOCK_QUEUE: usize = 128;
/// Blocks a pass takes off the queue: a handful, so a burst never delays a send.
const RECEIVE_PER_PASS: usize = 4;
/// Housekeeping waits for a quiet pass, but never longer than this while any stream exists (then
/// only for a pass a stream packet could take), so sends a millisecond apart for long can't let
/// spent blocks pile up or keep a going stream.
const HOUSEKEEP_EVERY: Duration = Duration::from_millis(10);
/// A stream packet goes only while no clip event, manual hit or frame falls due within this long
/// (decided 2026-12-03). It plays the part `cluster::CLEARANCE` plays for frames, shorter because
/// a stream packet is one send: as measured on 2026-12-03, one packet's send took at most 0.1 ms, and with
/// this clearance no clip event or frame was later for a 64-point, 60 Hz stream beside it, while
/// a tick's first packet went at most 0.63 ms late (p99 0.56 ms), behind a cluster of clip events
/// or a jump.
pub(super) const STREAM_CLEARANCE: Duration = Duration::from_micros(250);

/// The most messages one pass takes past the processors on their way (decided 2026-12-29). A Delivery may
/// drop every one, so a pass that only stopped at a packet would go through all that is due on every
/// route, while a hit may fall due `STREAM_CLEARANCE` after it began. As measured on 2026-12-29, at the slow
/// speed of a Mac at rest, a message that a Delivery drops took 2.8 µs: 64 of them take 0.18 ms.
pub(super) const LOOKED_AT_A_PASS: usize = 64;

/// The block queue: the sender is the generator thread's, the receiver the scheduler's.
pub(crate) fn channel() -> (SyncSender<Block>, Receiver<Block>) {
    mpsc::sync_channel(BLOCK_QUEUE)
}

/// One packet of stream work, built and ready to send.
pub(super) struct StreamPacket {
    pub(super) output: TrackId,
    pub(super) track: TrackId,
    pub(super) packet: OscPacket,
    pub(super) kind: MessageKind,
    /// The generator output behind each message the packet carries, in order.
    pub(super) sources: Vec<Source>,
    /// Measurements only: the tick the packet belongs to.
    #[cfg(feature = "dev-hooks")]
    pub(super) tick: Option<timing::PacketTick>,
}

/// A spent block on its way back to the generator thread, which takes its buffers out (and frees
/// what is left), so no block's memory is freed on the timing thread.
pub(super) struct Spent(Kept);

enum Kept {
    /// A stamped block no route holds any more.
    Stamped(Arc<Stamped>),
    /// A block no stream took.
    Refused(Block),
}

impl Spent {
    /// The block, to render into again.
    pub(super) fn into_block(self) -> Option<Block> {
        match self.0 {
            Kept::Stamped(stamped) => Arc::try_unwrap(stamped).ok().map(|stamped| stamped.block),
            Kept::Refused(block) => Some(block),
        }
    }
}

pub(super) struct Streams {
    rx: Receiver<Block>,
    live: Vec<Stream>,
    /// Streams whose device, track or set went, waiting for their last block.
    going: Vec<Stream>,
    /// The next route to offer a packet, counting across live then going streams' routes.
    turn: usize,
    /// Room for what comes out of the stage, kept between messages.
    passed: Vec<OscMessage>,
    /// The last `next_packet` stopped at `LOOKED_AT_A_PASS` with nothing to send, and goes on with the
    /// next pass.
    pub(super) unfinished: bool,
    /// When `housekeep` last ran.
    housekept: Option<Instant>,
    /// Stamped blocks no route holds any more, for the reaper.
    spent: Vec<Arc<Stamped>>,
    /// Blocks no stream took, for the reaper.
    refused: Vec<Block>,
    /// The latest output a packet could not go to because it hasn't resolved; the worker reports
    /// it through its report gate.
    pub(super) unresolved: Option<TrackId>,
    /// The epoch the next new stream or changed declaration takes: no two stream instances share
    /// one, so blocks rendered for a removed stream never reach a new one with its id. The
    /// generator thread learns each from the scheduler with the stream's build.
    next_epoch: u32,
    /// Where spent blocks go back to the generator thread, to be rendered into again; without
    /// it (the tests' hand-fed streams), or when it is full, they go to the reaper.
    returns: Option<SyncSender<Spent>>,
    /// The faults each device's generator has had this session, of each kind, by stream.
    faults: Vec<(StreamId, Faults)>,
    /// The kinds of fault reported for each device since its generator was last built.
    reported: Vec<(StreamId, Faults)>,
    /// Kinds of fault a device's generator has had since it was last built, not yet reported.
    unreported: Vec<(StreamId, Fault)>,
    /// Measurements only: each tick's send timing, with packet diagnostics on.
    #[cfg(feature = "dev-hooks")]
    timings: timing::TickTimings,
}

/// One generator's stream as the scheduler last saw it, published in the snapshot for its
/// device's face. Every count only grows. `late`, `stalls`, `skipped` and `lost` count from when
/// the stream began (its device was added or the set opened; an edit of the device keeps them, and
/// a deleted device that is restored begins a new stream); `faults` count over the session.
#[derive(Clone, Debug, PartialEq)]
pub struct GeneratorStatus {
    pub track: TrackId,
    pub device: DeviceId,
    /// The faults its generator has had this session, of each kind, over every build of it (a
    /// restored device keeps them).
    pub faults: Faults,
    /// Ticks that fell due before their block arrived.
    pub late: u64,
    /// Times it fell silent for over a second with its gate open.
    pub stalls: u64,
    /// Value messages not sent: a newer tick was ready, or the output's Budget had no room.
    pub skipped: u64,
    /// Its generator panicked and has not been built again since: it stays silent until its
    /// device is edited or the set reloaded.
    pub failed: bool,
    /// Messages thrown away because an output could not keep up (a route far behind): the one
    /// loss a receiver can miss. Zero in any healthy run.
    pub lost: u64,
}

/// Each route the project gives `track`'s stream: the outputs it reaches that accept sends, with
/// the send delay and each declared output's address resolved as clip events resolve theirs.
fn routes(project: &Project, track: TrackId, decl: &StreamDecl) -> Vec<RouteSpec> {
    project
        .routed_outputs(track)
        .filter(|output| output.accepts_sends())
        .map(|output| {
            let addresses = decl
                .outputs
                .iter()
                .map(|out| project.resolve_event_address(track, output.id, &out.address))
                .collect();
            (
                output.id,
                project.send_delay_ms(track, output.id),
                addresses,
            )
        })
        .collect()
}

/// A Device On change found this close after the last one is taken as the same: the lane's next
/// change is looked for from just after the instant just sampled, which already reads a change
/// due at it.
const NEXT_CHANGE: Duration = Duration::from_micros(1);

/// When a stream next samples its Device On after sampling it at `at`: its lane's next change
/// or boundary, as a frame wakes for one (`Values::next_frame`, on the beat: a delay shifts only
/// the routes).
fn next_change(values: &Values, stream: &Stream, at: Instant) -> Option<Instant> {
    values
        .next_frame(&stream.switch, at + NEXT_CHANGE, 0.0)
        .filter(|next| *next > at)
}

/// Device On of a stream's device at the beat `at`, as playback has it (`Values::device_on`:
/// the override, else the envelope, else the held value, else the stored switch).
fn device_on(values: &Values, id: StreamId, at: Instant) -> bool {
    values.device_on(id.track, id.device, at, 0.0)
}

/// Where a message of a stream goes under Bundle.
enum Fit {
    /// Into this packet, taking so many bytes.
    Bundled(usize),
    /// Too large for any bundle: it goes plain, counted, as a frame's would.
    Alone,
    /// This packet has no room left for it.
    Next,
}

/// Where `message` goes from a packet that holds `size` bytes, or none yet (`empty`).
fn fit(message: &OscMessage, size: usize, empty: bool) -> Fit {
    let element = bundle::element_size(message).unwrap_or(usize::MAX);
    if empty && bundle::HEADER_SIZE.saturating_add(element) > bundle::MTU {
        Fit::Alone
    } else if size.saturating_add(element) > bundle::MTU {
        Fit::Next
    } else {
        Fit::Bundled(element)
    }
}

fn kind_of(class: StreamClass) -> MessageKind {
    match class {
        // A held value, superseded by the next tick's: a receiver holds a value until the next.
        StreamClass::Value => MessageKind::Parameter,
        StreamClass::Event => MessageKind::Event,
    }
}

impl Streams {
    pub(super) fn new(rx: Receiver<Block>) -> Self {
        Self {
            rx,
            live: Vec::new(),
            going: Vec::new(),
            turn: 0,
            passed: Vec::new(),
            unfinished: false,
            housekept: None,
            spent: Vec::new(),
            refused: Vec::new(),
            unresolved: None,
            next_epoch: 0,
            returns: None,
            reported: Vec::new(),
            faults: Vec::new(),
            unreported: Vec::new(),
            #[cfg(feature = "dev-hooks")]
            timings: timing::TickTimings::default(),
        }
    }

    /// Hand spent blocks back to the generator thread through `returns` from now on.
    pub(super) fn recycle_to(&mut self, returns: SyncSender<Spent>) {
        self.returns = Some(returns);
    }

    /// Whether any generator device has a live stream.
    pub(super) fn any_live(&self) -> bool {
        !self.live.is_empty()
    }

    /// Each live stream: its id, instance, epoch and run clock.
    pub(super) fn live(&self) -> impl Iterator<Item = (StreamId, u32, u32, RunClock)> + '_ {
        self.live
            .iter()
            .map(|stream| (stream.id, stream.instance, stream.epoch, stream.clock()))
    }

    /// The instance of the live stream `id`, if there is one.
    pub(super) fn live_instance(&self, id: StreamId) -> Option<u32> {
        self.live
            .iter()
            .find(|stream| stream.id == id)
            .map(|stream| stream.instance)
    }

    /// Each live stream's status, for the snapshot.
    pub(super) fn status(&self) -> Vec<GeneratorStatus> {
        self.live
            .iter()
            .map(|stream| GeneratorStatus {
                track: stream.id.track,
                device: stream.id.device,
                faults: self.faults_of(stream.id),
                late: stream.counts.late,
                stalls: stream.counts.stalls,
                failed: self
                    .reported
                    .iter()
                    .any(|(id, kinds)| *id == stream.id && kinds.count(Fault::Panicked) > 0),
                skipped: stream.skipped(),
                lost: stream.lost(),
            })
            .collect()
    }

    fn faults_of(&self, id: StreamId) -> Faults {
        self.faults
            .iter()
            .find(|(stream, _)| *stream == id)
            .map(|(_, faults)| *faults)
            .unwrap_or_default()
    }

    /// Count a block's faults against its device, noting each kind it has for the first time
    /// since its generator was built.
    fn note(&mut self, id: StreamId, faults: &Faults) {
        entry(&mut self.faults, id).merge(faults);
        let reported = entry(&mut self.reported, id);
        for fault in Fault::ALL {
            if faults.count(fault) > 0 && reported.count(fault) == 0 {
                reported.add(fault);
                self.unreported.push((id, fault));
            }
        }
    }

    /// The kinds of fault noted for reporting since the last call.
    #[cfg(test)]
    pub(super) fn take_unreported(&mut self) -> Vec<(StreamId, Fault)> {
        std::mem::take(&mut self.unreported)
    }

    /// The device's generator is being built again (its device edited, or restored): its next
    /// fault of any kind is reported afresh. Its counts stand.
    pub(super) fn rearm(&mut self, id: StreamId) {
        self.reported.retain(|(stream, _)| *stream != id);
    }

    fn all(&self) -> impl Iterator<Item = &Stream> {
        self.live.iter().chain(&self.going)
    }

    fn all_mut(&mut self) -> impl Iterator<Item = &mut Stream> {
        self.live.iter_mut().chain(&mut self.going)
    }

    /// Take the project as it now stands (with `stages.update`, on `UpdateProject`): a stream for
    /// each generator device on a clip track, routes and addresses rebuilt. A stream whose device
    /// or track went starts going; one whose declaration changed goes too, its successor at a new
    /// epoch taking its place.
    ///
    /// `leaving` is the way out as it stood before the edit: what goes keeps it.
    pub(super) fn update_leaving(
        &mut self,
        project: &Project,
        now: Instant,
        leaving: Option<&Leaving>,
    ) {
        let mut live = Vec::new();
        for track in project.clip_tracks() {
            for device in &track.devices {
                let Some(decl) = device.kind.stream() else {
                    continue;
                };
                let id = StreamId {
                    track: track.id,
                    device: device.id,
                };
                let next_epoch = &mut self.next_epoch;
                let mut epoch = || {
                    let epoch = *next_epoch;
                    *next_epoch = next_epoch.wrapping_add(1);
                    epoch
                };
                let mut stream = match self.live.iter().position(|stream| stream.id == id) {
                    Some(index) => {
                        let mut stream = self.live.swap_remove(index);
                        if let Some(successor) = stream.declare(decl, epoch, now) {
                            stream.leaving = leaving.cloned();
                            self.going.push(std::mem::replace(&mut stream, successor));
                        }
                        stream
                    }
                    None => Stream::new(id, decl, epoch()),
                };
                stream.set_routes(routes(project, track.id, stream.decl()));
                live.push(stream);
            }
        }
        for mut gone in std::mem::replace(&mut self.live, live) {
            gone.depart(now);
            gone.leaving = leaving.cloned();
            self.going.push(gone);
        }
    }

    /// `update_leaving` where nothing goes yet, or a test doesn't ask which way.
    pub(super) fn update(&mut self, project: &Project, now: Instant) {
        self.update_leaving(project, now, None);
    }

    /// Every stream's gate at `at`, after a command applied (and its automation sync): open while
    /// the transport plays, the track sends and the device is on as playback has it (decided
    /// 2026-12-11). A Device On the command turns off cuts the stream's stamped blocks but their
    /// Ends, as a mute does. Each live stream then samples its Device On again at its lane's next
    /// change. A going stream follows what is left of its valve (decided 2026-12-04), so a mute
    /// or Device Off made after it went stops all but its Ends: an old shape after a declaration
    /// edit (its successor is the live stream of its instance) the same valve; a removed device's
    /// stream its track's, while the track is still there. A stream whose track went has no valve
    /// left, and goes as it was. A command applied at an instant before a Device On change the
    /// stream has already taken reads Device On from that change (`Stream::sample_at`), so it
    /// never undoes it.
    pub(super) fn gate(&mut self, project: &Project, values: &Values, playing: bool, at: Instant) {
        self.gate_by(project, playing, at, |stream| {
            device_on(values, stream.id, stream.sample_at(at))
        });
        for stream in &mut self.live {
            stream.due = next_change(values, stream, stream.sample_at(at));
        }
    }

    /// `gate`, with Device On as the project stores it: for the tests' hand-fed streams, which
    /// have no automation.
    #[cfg(test)]
    pub(super) fn gate_stored(&mut self, project: &Project, playing: bool, at: Instant) {
        self.gate_by(project, playing, at, |stream| {
            project.stream_valve(stream.id.track, stream.id.device)
                != crate::model::Valve::DeviceOff
        });
    }

    /// Turn every live stream's Device On to what the project stores, as an envelope turns it at
    /// the beat `at`: for the tests' hand-fed streams, which have no automation. Returns whether a
    /// run clock moved.
    #[cfg(test)]
    pub(super) fn switch_stored(&mut self, project: &Project, at: Instant) -> bool {
        let mut moved = false;
        for stream in &mut self.live {
            let on = project.stream_valve(stream.id.track, stream.id.device)
                != crate::model::Valve::DeviceOff;
            moved |= stream.switch(on, at);
        }
        moved
    }

    fn gate_by(
        &mut self,
        project: &Project,
        playing: bool,
        at: Instant,
        on: impl Fn(&Stream) -> bool,
    ) {
        for stream in &mut self.live {
            // The track's half of the one valve rule; Device On is sampled apart, since what
            // turns it decides what happens to the tail.
            let sends = project
                .stream_valve_on(stream.id.track, stream.id.device, |_| true)
                .is_open();
            let on = on(stream);
            stream.gate(playing, sends, on, at);
        }
        for going in &mut self.going {
            let successor = self
                .live
                .iter()
                .find(|live| live.id == going.id && live.instance == going.instance);
            let valve = match successor {
                Some(live) => live.valve_open(),
                None if project.track(going.id.track).is_some() => {
                    project.track_sends(going.id.track)
                }
                None => continue,
            };
            going.gate(playing, valve, true, at);
        }
    }

    /// Apply every Device On change that has come due by `now`, each at its own beat and in time
    /// order (decided 2026-12-11): before a pass stamps anything, and before a command applies,
    /// so no block due after an off beat is stamped however late the pass, and the run clock's
    /// transitions stay in time order. Returns whether a run clock moved, for the generator
    /// thread to hear.
    pub(super) fn turn(&mut self, values: &Values, now: Instant) -> bool {
        let mut moved = false;
        for stream in &mut self.live {
            while let Some(due) = stream.due.filter(|due| *due <= now) {
                moved |= stream.switch(device_on(values, stream.id, due), due);
                stream.due = next_change(values, stream, due);
            }
        }
        moved
    }

    /// Sample every live stream's Device On again at the beat `at`, after automation was synced
    /// there (a clip launching or stopping on its boundary): a lane that turns it there turns it
    /// at that beat, keeping the tail. Returns whether a run clock moved.
    pub(super) fn resample(&mut self, values: &Values, at: Instant) -> bool {
        let mut moved = false;
        for stream in &mut self.live {
            moved |= stream.switch(device_on(values, stream.id, at), at);
            stream.due = next_change(values, stream, at);
        }
        moved
    }

    /// When a live stream next samples its Device On: a deadline that caps the worker's coarse
    /// wait and adds no spin window, as a stream packet's does.
    pub(super) fn turn_deadline(&self) -> Option<Instant> {
        self.live.iter().filter_map(|stream| stream.due).min()
    }

    /// Every stream goes (the scheduler is shutting down for a load or a quit): each waits for its
    /// last block, whose End messages go through the routes as they stood.
    pub(super) fn depart_all(&mut self, now: Instant) {
        for mut stream in self.live.drain(..) {
            stream.depart(now);
            self.going.push(stream);
        }
    }

    /// Whether a going stream still waits for its last block or still sends it.
    pub(super) fn going(&self) -> bool {
        !self.going.is_empty()
    }

    /// Take a few blocks off the queue and stamp what has come due by `now`. Never waits.
    pub(super) fn receive(&mut self, now: Instant) {
        self.receive_until(now, None);
    }

    /// `receive`, but stamping only what fell due before `held`, where that is due by `now`: a
    /// beat whose automation sync is yet to come (a clip launching on its boundary) may turn a
    /// Device On off there, and nothing due at or after an off beat is stamped.
    pub(super) fn receive_until(&mut self, now: Instant, held: Option<Instant>) {
        for _ in 0..RECEIVE_PER_PASS {
            match self.rx.try_recv() {
                Ok(block) => self.arrive(block, now),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        let (limit, through) = match held {
            Some(held) if held <= now => (held, false),
            _ => (now, true),
        };
        for stream in self.all_mut() {
            stream.stamp_to(limit, through);
        }
    }

    fn arrive(&mut self, block: Block, now: Instant) {
        if !block.faults.is_empty() {
            self.note(block.stream, &block.faults);
        }
        // A block is for the stream instance and declaration its epoch names, live or going: no
        // two share one, so a device deleted, restored and deleted again (undo, redo) has each
        // instance's last block reach that instance. Any other is the live stream's to refuse.
        let index = self
            .all()
            .position(|stream| stream.id == block.stream && stream.epoch == block.epoch)
            .or_else(|| {
                self.live
                    .iter()
                    .position(|stream| stream.id == block.stream)
            });
        let live = self.live.len();
        let stream = index.map(|index| match index.checked_sub(live) {
            None => &mut self.live[index],
            Some(going) => &mut self.going[going],
        });
        let refused = match stream {
            Some(stream) => stream.arrive(block, now),
            None => Some(block),
        };
        if let Some(block) = refused {
            self.refused.push(block);
        }
    }

    /// When any stream next has work.
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.all().filter_map(Stream::deadline).min()
    }

    /// Whether stream work is due at `now`: the worker then treats its plan as it does while a
    /// frame is part-way out, and doesn't repeat one already known to be empty.
    pub(super) fn ready(&self, now: Instant) -> bool {
        self.deadline().is_some_and(|due| due <= now)
    }

    /// Build the next packet of stream work due at `now`, taking turns across streams and routes.
    /// A route whose output has gone or hasn't resolved passes what is due unsent, counted
    /// (`unresolved` names the output for the worker's report gate). With Bundle on, the packet
    /// carries as many of the route's next due messages of one class as fit one datagram.
    /// A live stream's route waits while a going stream of the same id has work due to the same
    /// output (`held_behind`): the old instance's or shape's End for a slot goes before the new
    /// one's Start reusing it, whatever the turn.
    /// Where a processor stands on the way, a message passes it first and the packet is filled from
    /// what came out, whatever its size and number; what doesn't fit waits at the front of its route.
    /// A route whose messages are all dropped sends nothing, and the next one has the turn. Past
    /// `LOOKED_AT_A_PASS` messages it sends what it has, or gives None and sets `unfinished`, so that the
    /// worker looks at its hits before it goes on.
    pub(super) fn next_packet(
        &mut self,
        now: Instant,
        project: &Project,
        stages: &mut OutputStages,
        resolved: &dyn Fn(&Track) -> bool,
    ) -> Option<StreamPacket> {
        let total: usize = self.all().map(|stream| stream.routes.len()).sum();
        let mut looked = 0;
        self.unfinished = false;
        for step in 0..total {
            let index = (self.turn + step) % total;
            let (stream, route) = self.locate(index);
            if let Locator::Live(s) = stream
                && self.held_behind(s, route, now)
            {
                continue;
            }
            let stream = match stream {
                Locator::Live(s) => &mut self.live[s],
                Locator::Going(s) => &mut self.going[s],
            };
            let track = stream.id.track;
            let id = stream.id;
            let Stream {
                routes,
                classes,
                ends,
                sources,
                leaving,
                ..
            } = stream;
            let route = &mut routes[route];
            let Some(output) = project.destination(route.output).filter(|o| resolved(o)) else {
                if project.destination(route.output).is_some() {
                    self.unresolved = Some(route.output);
                }
                if !route.passed.is_empty() {
                    route.counts.unresolved += route.passed.drain(..).count() as u64;
                    stages.doubt(route.output);
                }
                while route.peek(now, classes, ends, None).is_some() {
                    route.unresolved();
                }
                continue;
            };
            let bundles = stages.bundles(output.id);
            let passes = stages.stream_passes(output.id, leaving.as_ref());
            let mut messages = Vec::new();
            let mut packet_sources = Vec::new();
            let mut size = bundle::HEADER_SIZE;
            let mut packet_class = None;
            let mut oversize = false;
            #[cfg(feature = "dev-hooks")]
            let mut tick = None;
            loop {
                if let Some(next) = route.passed.front() {
                    if packet_class.is_some_and(|first| first != next.class) {
                        break;
                    }
                    if bundles {
                        let parts = route.passed.iter().take(next.parts);
                        let parts = parts.map(|passed| &passed.message);
                        if next.parts > 1
                            && !messages.is_empty()
                            && bundle::wants_another(parts, size, bundle::MTU)
                        {
                            break;
                        }
                        match fit(&next.message, size, messages.is_empty()) {
                            Fit::Bundled(element) => size += element,
                            Fit::Alone => oversize = true,
                            Fit::Next => break,
                        }
                    }
                    let next = route.passed.pop_front().expect("a passed message");
                    #[cfg(feature = "dev-hooks")]
                    if tick.is_none() {
                        tick = Some(timing::PacketTick {
                            stream: id,
                            tick: next.tick,
                            due: next.at + route.offset,
                            ends: false,
                        });
                    }
                    packet_class = Some(next.class);
                    packet_sources.push(next.source);
                    messages.push(next.message);
                    if !bundles || oversize {
                        break;
                    }
                    continue;
                }
                if looked == LOOKED_AT_A_PASS {
                    break;
                }
                let Some(class) = route.peek(
                    now,
                    classes,
                    ends,
                    stages.stream_budget(output.id, id).as_mut(),
                ) else {
                    break;
                };
                if packet_class.is_some_and(|first| first != class) {
                    break;
                }
                let (stamped, message) = route.message().expect("a peeked message");
                if passes {
                    looked += 1;
                    let beat = stamped.at;
                    #[cfg(feature = "dev-hooks")]
                    let block = stamped.block.tick;
                    let output_index = usize::from(message.output);
                    let Some(address) = route.addresses.get(output_index).cloned().flatten() else {
                        route.unresolved();
                        continue;
                    };
                    let built = OscMessage {
                        addr: address,
                        args: message.args.iter().map(osc_type).collect(),
                    };
                    route.advance(class, now, stages.stream_budget(output.id, id).as_mut());
                    let source = sources[output_index];
                    let mark = Mark {
                        source,
                        kind: kind_of(class),
                        again: false,
                        ends: ends.get(output_index) == Some(&true),
                    };
                    stages.pass_stream(
                        output.id,
                        built,
                        mark,
                        beat,
                        now,
                        leaving.as_ref(),
                        &mut self.passed,
                    );
                    let parts = self.passed.len();
                    let passed = self.passed.drain(..).enumerate();
                    route.passed.extend(passed.map(|(part, message)| Passed {
                        message,
                        parts: if part == 0 { parts } else { 0 },
                        class,
                        source,
                        at: beat,
                        #[cfg(feature = "dev-hooks")]
                        tick: block,
                    }));
                    continue;
                }
                #[cfg(feature = "dev-hooks")]
                if tick.is_none() {
                    tick = Some(timing::PacketTick {
                        stream: id,
                        tick: stamped.block.tick,
                        due: stamped.at + route.offset,
                        ends: false,
                    });
                }
                let output_index = usize::from(message.output);
                let Some(address) = route.addresses.get(output_index).cloned().flatten() else {
                    route.unresolved();
                    continue;
                };
                let built = OscMessage {
                    addr: address,
                    args: message.args.iter().map(osc_type).collect(),
                };
                if bundles {
                    match fit(&built, size, messages.is_empty()) {
                        Fit::Bundled(element) => size += element,
                        Fit::Alone => oversize = true,
                        Fit::Next => break,
                    }
                }
                route.advance(class, now, stages.stream_budget(output.id, id).as_mut());
                packet_class = Some(class);
                packet_sources.push(sources[output_index]);
                messages.push(built);
                if !bundles || oversize {
                    break;
                }
            }
            stages.count_stream(output.id, route.take_budget(), u64::from(oversize));
            let Some(class) = packet_class else {
                if looked == LOOKED_AT_A_PASS {
                    // The others have their turn first, and this one goes on where it stopped.
                    self.turn = index + 1;
                    self.unfinished = true;
                    return None;
                }
                continue;
            };
            self.turn = index + 1;
            #[cfg(feature = "dev-hooks")]
            let tick = tick.map(|tick| {
                let waiting = route.passed.front().map(|next| next.tick);
                let next = waiting.or_else(|| route.message().map(|(next, _)| next.block.tick));
                timing::PacketTick {
                    ends: next != Some(tick.tick),
                    ..tick
                }
            });
            let packet = if bundles && !oversize {
                OscPacket::Bundle(OscBundle {
                    timetag: (0, 1).into(),
                    content: messages.into_iter().map(OscPacket::Message).collect(),
                })
            } else {
                OscPacket::Message(messages.pop().expect("one message"))
            };
            return Some(StreamPacket {
                output: output.id,
                track,
                packet,
                kind: kind_of(class),
                sources: packet_sources,
                #[cfg(feature = "dev-hooks")]
                tick,
            });
        }
        None
    }

    /// Whether live stream `live`'s route `route` must wait: a going stream of its id has work due
    /// at `now` to the same output. (Peeking a going route may drop its spent front or discard a
    /// value, as its own turn would.)
    fn held_behind(&mut self, live: usize, route: usize, now: Instant) -> bool {
        let (id, output) = (self.live[live].id, self.live[live].routes[route].output);
        self.going
            .iter_mut()
            .filter(|going| going.id == id)
            .any(|going| {
                let Stream {
                    routes,
                    classes,
                    ends,
                    ..
                } = going;
                routes
                    .iter_mut()
                    .filter(|route| route.output == output)
                    .any(|route| {
                        !route.passed.is_empty() || route.peek(now, classes, ends, None).is_some()
                    })
            })
    }

    fn locate(&self, mut index: usize) -> (Locator, usize) {
        for (s, stream) in self.live.iter().enumerate() {
            if index < stream.routes.len() {
                return (Locator::Live(s), index);
            }
            index -= stream.routes.len();
        }
        for (s, stream) in self.going.iter().enumerate() {
            if index < stream.routes.len() {
                return (Locator::Going(s), index);
            }
            index -= stream.routes.len();
        }
        unreachable!("a route index within the total")
    }

    /// Send the next packet of stream work due at `now`. Returns whether a packet went (or
    /// failed), or the look for one stopped short (`LOOKED_AT_A_PASS`); the worker then starts its next
    /// pass.
    pub(super) fn dispatch(
        &mut self,
        now: Instant,
        project: &Project,
        stages: &mut OutputStages,
        sender: &mut OscSender,
        activity: &crate::activity::Activity,
        tx: &mut EventSink,
    ) -> bool {
        let resolved = |output: &Track| sender.is_resolved(output);
        let Some(packet) = self.next_packet(now, project, stages, &resolved) else {
            return self.unfinished;
        };
        let Some(output) = project.destination(packet.output) else {
            return false;
        };
        #[cfg(feature = "dev-hooks")]
        let before = Instant::now();
        match stages.stream(sender, output, &packet.packet, packet.kind, &packet.sources) {
            Ok(bytes) if bytes > 0 => activity.record(output.id, Some(packet.track), now),
            Ok(_) => {}
            Err(error) => {
                stages.doubt(output.id);
                tx.send(SchedulerEvent::Error(error));
            }
        }
        #[cfg(feature = "dev-hooks")]
        if stages.diagnostics
            && let Some(tick) = packet.tick
        {
            let after = Instant::now();
            let messages = packet.sources.len();
            self.timings
                .sent(output.id, tick, messages, before, after, tx);
        }
        true
    }

    /// Whether housekeeping must run at `now` even though a send is near: it hasn't for
    /// `HOUSEKEEP_EVERY` and there is something to keep. Never with no stream.
    pub(super) fn housekeeping_overdue(&self, now: Instant) -> bool {
        let anything = !self.live.is_empty()
            || !self.going.is_empty()
            || !self.spent.is_empty()
            || !self.refused.is_empty();
        anything
            && self
                .housekept
                .is_none_or(|at| now.saturating_duration_since(at) >= HOUSEKEEP_EVERY)
    }

    /// Work that waits for a quiet pass (no send due within a millisecond), or, once overdue
    /// (`housekeeping_overdue`), for a pass clear of sends for `STREAM_CLEARANCE`: the watchdog,
    /// the meters' superseded counts, retiring spent blocks and forgetting gone streams.
    pub(super) fn housekeep(
        &mut self,
        now: Instant,
        project: &Project,
        sender: &mut OscSender,
        tx: &mut EventSink,
        reaper: &Reaper,
    ) {
        self.housekept = Some(now);
        for (id, fault) in self.unreported.drain(..) {
            tx.send(SchedulerEvent::GeneratorFault {
                track: id.track,
                device: id.device,
                name: name(project, id),
                fault,
            });
        }
        for stream in &mut self.live {
            if stream.watchdog(now) {
                tx.send(SchedulerEvent::StreamStalled {
                    track: stream.id.track,
                    device: stream.id.device,
                    name: name(project, stream.id),
                });
            }
        }
        for stream in self.live.iter_mut().chain(&mut self.going) {
            let track = stream.id.track;
            for route in &mut stream.routes {
                let superseded = route.take_superseded();
                if superseded > 0 {
                    sender.record_dropped(route.output, Some(track), superseded);
                }
            }
            stream.spent(&mut self.spent);
        }
        let before = self.going.len();
        let mut index = 0;
        while index < self.going.len() {
            if self.going[index].is_gone(now) {
                let mut gone = self.going.swap_remove(index);
                gone.spent(&mut self.spent);
                reaper.retire(gone);
            } else {
                index += 1;
            }
        }
        if self.going.len() != before {
            self.turn = 0;
        }
        self.give_back(reaper);
    }

    /// Hand spent and refused blocks back to the generator thread, whose renders reuse their
    /// buffers; what it has no room for, or every block without it, goes to the reaper, so no
    /// block's memory is freed on the timing thread.
    fn give_back(&mut self, reaper: &Reaper) {
        let Some(returns) = &self.returns else {
            if !self.spent.is_empty() {
                reaper.retire(std::mem::take(&mut self.spent));
            }
            if !self.refused.is_empty() {
                reaper.retire(std::mem::take(&mut self.refused));
            }
            return;
        };
        let spent = self.spent.drain(..).map(Kept::Stamped);
        let refused = self.refused.drain(..).map(Kept::Refused);
        let mut rest = Vec::new();
        for spent in spent.chain(refused) {
            if let Err(TrySendError::Full(spent) | TrySendError::Disconnected(spent)) =
                returns.try_send(Spent(spent))
            {
                rest.push(spent);
            }
        }
        if !rest.is_empty() {
            reaper.retire(rest);
        }
    }

    /// The scheduler is stopping: every stream goes as on removal, and this sends what is left
    /// (stamped events, then each last block's Ends, at their due times) until every stream is
    /// forgotten, so a load or quit leaves no point on a receiver (decided 2026-12-03). A stream
    /// waits `FINAL_WAIT` for its last block, and its delayed messages up to its route's delay;
    /// `GONE_BY` bounds the whole. Returns at once when there is no stream.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn finish(
        &mut self,
        project: &Project,
        stages: &mut OutputStages,
        sender: &mut OscSender,
        activity: &crate::activity::Activity,
        tx: &mut EventSink,
        reaper: &Reaper,
    ) {
        let start = Instant::now();
        self.depart_all(start);
        // The generator thread has only now been told to say goodbye (a full control queue can
        // hold the removals back): a stream still waiting for its last block waits from here.
        for stream in &mut self.going {
            stream.wait_from(start);
        }
        while self.going() {
            let now = Instant::now();
            self.receive(now);
            if !self.dispatch(now, project, stages, sender, activity, tx) {
                self.housekeep(now, project, sender, tx, reaper);
                if now.saturating_duration_since(start) >= GONE_BY {
                    break;
                }
                std::thread::sleep(Duration::from_micros(200));
            }
        }
    }

    /// Whether every live stream's track sends and its device is on.
    #[cfg(test)]
    pub(super) fn open(&self) -> bool {
        self.live.iter().all(|stream| stream.valve_open())
    }

    #[cfg(test)]
    fn stream(&self, id: StreamId) -> Option<&Stream> {
        self.all().find(|stream| stream.id == id)
    }
}

/// The faults recorded for `id`, made if there are none yet.
fn entry(all: &mut Vec<(StreamId, Faults)>, id: StreamId) -> &mut Faults {
    let index = match all.iter().position(|(stream, _)| *stream == id) {
        Some(index) => index,
        None => {
            all.push((id, Faults::default()));
            all.len() - 1
        }
    };
    &mut all[index].1
}

/// "Track · device", as the status bar names a generator; or "Generator" once it has gone.
fn name(project: &Project, id: StreamId) -> String {
    project
        .track(id.track)
        .and_then(|track| {
            let device = track.devices.iter().find(|d| d.id == id.device)?;
            Some(format!("{} \u{b7} {}", track.name, device.name))
        })
        .unwrap_or_else(|| "Generator".into())
}

enum Locator {
    Live(usize),
    Going(usize),
}
