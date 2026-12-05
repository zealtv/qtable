//! One generator's stream in the scheduler (decided 2026-12-03), as a pure state machine: its gate
//! and run clock, the blocks queued in run time, stamping, and its routes. Every instant is passed
//! in, so the properties run it with no thread, socket or clock.
//!
//! A block arrives **queued**, timed in run time. Once run time reaches its `at`, it is
//! **stamped** with the wall instant that was (its musical time) and handed to every route, which
//! sends it at stamp plus offset. Stamping happens each pass and, first, whenever the gate
//! changes, so a tick that fell due just before a Stop is stamped before the clock freezes.
//!
//! | Change | Run clock | Queued | Stamped |
//! |---|---|---|---|
//! | Stop | freezes | hold for the next Play | sent: the delayed tail |
//! | Valve closes (Activator, Solo elsewhere, Device On) | freezes | hold | discarded, but for their Ends |
//! | A route goes (Output Activator, route edit) | | that route skips them | that route's discarded |
//! | Declaration edit | | events go as they stood; values discarded | the same |
//! | Device or track removed, set unloaded | | events go; values discarded | the same; then the last block's events |
//!
//! A going stream's events go through its routes as they stood, each at its due time (never
//! early), or at once if run time has frozen short of it (a Stop, a closed valve), since this
//! stream's run time won't move again. The generator has counted every tick it rendered as sent,
//! so a dropped Start or End would never be repeated (decided 2026-12-03). A declaration edit
//! makes the stream's successor, at a new epoch, and the old stream goes with no farewell: what it
//! holds was shaped by the old declaration, so it never reaches a new address.
//!
//! **Ends pass a closed valve; nothing else does** (decided 2026-12-04). A muted track or a device
//! turned off freezes the points, but a point that has left, or whose device, track or set goes,
//! still has its End sent: the messages of each output the stream declares as an End (`ends`).
//! So a stream that goes behind a closed valve (removed, unloaded, or an old shape after a
//! declaration edit) sends its Ends, held and last, and nothing else; a valve closing keeps the
//! stamped Ends of points that left before it, and a block stamped late behind a closed valve
//! passes its Ends only; and a going stream follows what is left of its valve (an old shape its
//! successor's, a removed device its track's), so a closing stops all but its Ends.
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::route::{Route, Stamped};
use crate::generator::{Block, RunClock, RunTime, StreamId};
use crate::model::{StreamClass, StreamDecl, TrackId};
use crate::source::Source;

/// A stream silent this long past its expected tick, while its gate is open, is reported stalled
/// (decided 2026-12-03).
pub(super) const STALL: Duration = Duration::from_secs(1);
/// How long a going stream waits for its last block before it is forgotten without one.
pub(super) const FINAL_WAIT: Duration = Duration::from_millis(100);
/// The longest a going stream lives: its wait for the last block, the longest route delay its
/// messages can then wait for, and the same wait again for slack. Its routes drain well before.
pub(super) const GONE_BY: Duration =
    Duration::from_millis(2 * 100 + crate::model::MAX_TRACK_DELAY_MS as u64);

/// What a stream has counted. Counts only grow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct StreamCounts {
    /// Ticks that fell due before their block arrived.
    pub(super) late: u64,
    /// Times the stream went silent for over `STALL` with its gate open.
    pub(super) stalls: u64,
    /// Blocks thrown away unstamped: another epoch's, or one reaching a going stream after its
    /// last block.
    pub(super) stale: u64,
    /// Messages a removed route still held.
    pub(super) unrouted: u64,
    /// Value messages the stream's routes did not send, because a newer tick superseded them or
    /// the output's Budget had no room: those of routes that have since gone. The live routes'
    /// are in `Route::counts`.
    pub(super) skipped: u64,
    /// Messages lost to a route's hard cap, of routes that have since gone.
    pub(super) lost: u64,
}

/// A route as the project gives it: the output, its send delay, each declared output's address.
pub(super) type RouteSpec = (TrackId, f64, Vec<Option<String>>);

/// A stream that is going: its device or track was removed, the set is being unloaded, or its
/// declaration changed (it then has a successor, and no last block comes).
#[derive(Clone, Copy, Debug)]
struct Departure {
    since: Instant,
    /// The last block arrived and went to the routes.
    last: bool,
}

pub(super) struct Stream {
    pub(super) id: StreamId,
    /// The epoch it was created at: unique to this stream instance, and unchanged by declaration
    /// edits, so the generator host can tell a rebuilt stream from a removed and restored one.
    pub(super) instance: u32,
    /// Unique to this stream and declaration among every stream the scheduler has held: moves on
    /// every declaration change; blocks of any other epoch are discarded.
    pub(super) epoch: u32,
    decl: StreamDecl,
    /// Each declared output's class, by index.
    pub(super) classes: Vec<StreamClass>,
    /// Whether each declared output, by index, is an End: it passes a closed valve.
    pub(super) ends: Vec<bool>,
    /// Each declared output's source handle, by index.
    pub(super) sources: Vec<Source>,
    clock: RunClock,
    /// The latest close: its instant and the run time it froze at. Stamps a block that falls due
    /// at or before it.
    last_close: Option<(Instant, RunTime)>,
    /// Arrived, not yet due, in tick order.
    queued: VecDeque<Block>,
    /// Every stamped block some route may still hold, oldest first; a block no route holds
    /// leaves here for the reaper, so its memory is never freed on the timing thread.
    ring: VecDeque<Arc<Stamped>>,
    pub(super) routes: Vec<Route>,
    /// The track's valve and Device On, as of the last gate change.
    valve: bool,
    /// When the generator said its next tick falls due (the latest block's `next`).
    expected: Option<RunTime>,
    /// The expected tick last counted late, so each is counted once.
    late_at: Option<RunTime>,
    stalled: bool,
    departing: Option<Departure>,
    pub(super) counts: StreamCounts,
}

impl Stream {
    /// A new stream at `epoch` (unique to it: a stream recreated with the same id, as by undoing a
    /// delete, takes no block of the old one), its gate closed and run time at zero, no routes yet.
    pub(super) fn new(id: StreamId, decl: StreamDecl, epoch: u32) -> Self {
        let mut stream = Self {
            id,
            instance: epoch,
            epoch,
            decl: StreamDecl {
                outputs: Vec::new(),
                seed: decl.seed,
            },
            classes: Vec::new(),
            ends: Vec::new(),
            sources: Vec::new(),
            clock: RunClock::new(),
            last_close: None,
            queued: VecDeque::new(),
            ring: VecDeque::new(),
            routes: Vec::new(),
            valve: false,
            expected: None,
            late_at: None,
            stalled: false,
            departing: None,
            counts: StreamCounts::default(),
        };
        stream.adopt(decl);
        stream
    }

    fn adopt(&mut self, decl: StreamDecl) {
        self.classes = decl.outputs.iter().map(|output| output.class).collect();
        self.ends = decl.outputs.iter().map(|output| output.ends).collect();
        self.sources = decl
            .outputs
            .iter()
            .map(|output| Source::generator(self.id.track, self.id.device, &output.key))
            .collect();
        self.decl = decl;
    }

    pub(super) fn decl(&self) -> &StreamDecl {
        &self.decl
    }

    /// Take the device's declaration as it now stands at `now`. A changed one (decided
    /// 2026-12-03) returns this stream's successor at a new epoch from `epoch`: the same instance, run
    /// clock, gate and counts, with nothing queued or stamped and no route yet. This stream then
    /// goes as on removal, with no last block to wait for: its events, queued, stamped and still
    /// on their way, go through its routes and addresses as they stood, and its values don't. So
    /// no old-shaped message reaches a new address, and no event is dropped.
    pub(super) fn declare(
        &mut self,
        decl: StreamDecl,
        epoch: impl FnOnce() -> u32,
        now: Instant,
    ) -> Option<Stream> {
        if decl == self.decl {
            return None;
        }
        let mut successor = Stream::new(self.id, decl, epoch());
        successor.instance = self.instance;
        successor.clock = self.clock;
        successor.last_close = self.last_close;
        successor.valve = self.valve;
        successor.expected = self.expected;
        successor.late_at = self.late_at;
        successor.stalled = self.stalled;
        successor.counts = self.counts;
        self.depart(now);
        Some(successor)
    }

    /// The routes the project now gives: a kept output keeps its waiting blocks and takes the new
    /// delay and addresses (resolved at send time from this table, so a path edit reaches the very
    /// next packet); a new output starts at the next tick; a removed one's blocks go.
    pub(super) fn set_routes(&mut self, specs: Vec<RouteSpec>) {
        let mut old = std::mem::take(&mut self.routes);
        for (output, delay_ms, addresses) in specs {
            let route = match old.iter().position(|route| route.output == output) {
                Some(index) => {
                    let mut route = old.swap_remove(index);
                    route.offset = super::route::offset(delay_ms);
                    route.addresses = addresses;
                    route
                }
                None => Route::new(output, delay_ms, addresses),
            };
            self.routes.push(route);
        }
        for mut gone in old {
            let before = gone.counts.discarded;
            gone.discard();
            self.counts.unrouted += gone.counts.discarded - before;
            self.counts.skipped += gone.counts.superseded + gone.counts.budget;
            self.counts.lost += gone.counts.overflowed;
        }
    }

    /// A block off the queue from the generator thread. Returns it if it is not taken: another
    /// epoch's, or one reaching a going stream after its last block.
    pub(super) fn arrive(&mut self, block: Block, now: Instant) -> Option<Block> {
        if let Some(departure) = self.departing {
            if departure.last || block.epoch != self.epoch {
                self.counts.stale += 1;
                return Some(block);
            }
            // One rendered before the generator heard the stream was going: its events go at
            // their due time. The last block carries the farewell's Ends, after all before it.
            let at = if block.last {
                self.departing = Some(Departure {
                    last: true,
                    ..departure
                });
                now
            } else {
                self.parting_stamp(block.at, now)
            };
            self.deliver(block, at);
            return None;
        }
        if block.epoch != self.epoch {
            self.counts.stale += 1;
            return Some(block);
        }
        self.expected = Some(block.next);
        self.stalled = false;
        let index = self
            .queued
            .partition_point(|queued| queued.tick <= block.tick);
        self.queued.insert(index, block);
        None
    }

    /// Value messages not sent for want of time or Budget, over every route this stream has had.
    pub(super) fn skipped(&self) -> u64 {
        self.counts.skipped
            + self
                .routes
                .iter()
                .map(|route| route.counts.superseded + route.counts.budget)
                .sum::<u64>()
    }

    /// Messages lost to a route's hard cap, over every route this stream has had.
    pub(super) fn lost(&self) -> u64 {
        self.counts.lost
            + self
                .routes
                .iter()
                .map(|route| route.counts.overflowed)
                .sum::<u64>()
    }

    /// The wall instant at which run time reached `run`, if it has by `now`: before or at the
    /// latest close, counted back from it; otherwise while open, from the run clock.
    fn stamp_of(&self, run: RunTime, now: Instant) -> Option<Instant> {
        if let Some((closed, closed_run)) = self.last_close
            && run <= closed_run
        {
            return Some(closed.checked_sub(closed_run.since(run)).unwrap_or(closed));
        }
        if self.clock.is_open() && run <= self.clock.read(now) {
            return self.clock.instant_of(run);
        }
        None
    }

    /// Stamp every queued block whose run time has come by `now`. One stamped while the valve is
    /// closed (a late block whose run time fell before the closing) passes its Ends only, as the
    /// blocks stamped at the closing do (decided 2026-12-04): nothing else passes a closed valve.
    pub(super) fn stamp(&mut self, now: Instant) {
        let mut stamped = false;
        while let Some(at) = self
            .queued
            .front()
            .and_then(|front| self.stamp_of(front.at, now))
        {
            let block = self.queued.pop_front().expect("a front to stamp");
            self.deliver(block, at);
            stamped = true;
        }
        if stamped && !self.valve && self.departing.is_none() {
            for route in &mut self.routes {
                route.close(&self.ends);
            }
        }
    }

    /// When a going stream's block, due at run time `at`, falls due: as for any block, when run
    /// time reaches it (a later instant waits for it, so nothing goes early); or at once, `now`,
    /// if run time has frozen short of it, since this stream's run time won't move again.
    fn parting_stamp(&self, at: RunTime, now: Instant) -> Instant {
        self.stamp_of(at, now)
            .or_else(|| self.clock.instant_of(at))
            .unwrap_or(now)
    }

    /// Hand a block to every route, stamped `at`. A going stream's routes send events only and
    /// discard its values, counted, leaving the block whole: its memory goes back to the generator
    /// thread as any spent block's does. A route sends in arrival order, so a block stamped earlier
    /// than one ahead of it waits for that one.
    fn deliver(&mut self, block: Block, at: Instant) {
        let stamped = Arc::new(Stamped::new(block, at, &self.classes));
        for route in &mut self.routes {
            route.push(Arc::clone(&stamped));
        }
        self.ring.push_back(stamped);
    }

    /// The gate at `at`: open while the transport plays and the valve is open (the track sends and
    /// the device is on). Stamps first. A closing valve discards what is stamped but its Ends; Stop
    /// keeps it (the delayed tail). Either freezes run time; queued blocks wait for it to move
    /// again.
    ///
    /// A going stream is gated only by what is left of its valve (decided 2026-12-04): an old
    /// shape's by its successor's, a removed device's by its track's while the track is there. A
    /// closing then passes its Ends only, from then on; its run time stays as it was.
    pub(super) fn gate(&mut self, playing: bool, valve: bool, at: Instant) {
        if self.departing.is_some() {
            if self.valve && !valve {
                for route in &mut self.routes {
                    route.ends_only();
                }
            }
            self.valve = valve;
            return;
        }
        self.stamp(at);
        if self.valve && !valve {
            for route in &mut self.routes {
                route.close(&self.ends);
            }
        }
        self.valve = valve;
        if playing && valve {
            self.clock.open(at);
        } else if self.clock.is_open() {
            let run = self.clock.read(at);
            self.clock.close(at);
            self.last_close = Some((at, run));
        }
    }

    /// The run clock, as the last gate change left it.
    pub(super) fn clock(&self) -> RunClock {
        self.clock
    }

    /// Run time at `now`.
    #[cfg(test)]
    pub(super) fn run_time(&self, now: Instant) -> RunTime {
        self.clock.read(now)
    }

    /// When this stream next has work: a route's next send, or the next queued block's stamping.
    pub(super) fn deadline(&self) -> Option<Instant> {
        let routes = self.routes.iter().filter_map(Route::deadline).min();
        let queued = self.queued.front().and_then(|front| match self.last_close {
            Some((closed, closed_run)) if front.at <= closed_run => Some(closed),
            _ => self.clock.instant_of(front.at),
        });
        routes.into_iter().chain(queued).min()
    }

    /// The watchdog on the latest block's `next`: an overdue tick is counted late once;
    /// a stream silent for over `STALL` while open is reported, once, by returning true. A block
    /// arriving clears the stall.
    pub(super) fn watchdog(&mut self, now: Instant) -> bool {
        if !self.clock.is_open() || self.departing.is_some() {
            return false;
        }
        let Some(expected) = self.expected else {
            return false;
        };
        let run = self.clock.read(now);
        if run > expected && self.late_at != Some(expected) {
            self.late_at = Some(expected);
            self.counts.late += 1;
        }
        if !self.stalled && run.since(expected) > STALL {
            self.stalled = true;
            self.counts.stalls += 1;
            return true;
        }
        false
    }

    /// The device or track has gone, the set is being unloaded, or the declaration changed
    /// (decided 2026-12-03): throw away every stamped and queued value, keep every event, and
    /// wait for the last block. Through the routes as they stood, the stamped events go at their
    /// due times, then the queued ones at theirs (at once if run time has frozen short of them),
    /// then any rendered meanwhile, then the last block's End messages, never early, so no event
    /// is dropped (decided 2026-12-03). Behind a closed valve only the Ends go, held and last
    /// (decided 2026-12-04): the points stay frozen until then, and still end.
    pub(super) fn depart(&mut self, now: Instant) {
        if self.departing.is_some() {
            return;
        }
        for route in &mut self.routes {
            if self.valve {
                route.events_only();
            } else {
                route.ends_only();
            }
        }
        self.departing = Some(Departure {
            since: now,
            last: false,
        });
        while let Some(block) = self.queued.pop_front() {
            let at = self.parting_stamp(block.at, now);
            self.deliver(block, at);
        }
    }

    /// If this going stream still waits for its last block, it waits from `now`.
    pub(super) fn wait_from(&mut self, now: Instant) {
        if let Some(departure) = &mut self.departing
            && !departure.last
        {
            departure.since = departure.since.max(now);
        }
    }

    /// Whether this going stream can be forgotten at `now`: its routes have drained, and its last
    /// block came or it waited `FINAL_WAIT` for one; or, whatever is left, `GONE_BY` has passed.
    pub(super) fn is_gone(&self, now: Instant) -> bool {
        let Some(departure) = self.departing else {
            return false;
        };
        let waited = now.saturating_duration_since(departure.since);
        let drained = self.routes.iter().all(Route::is_empty);
        (drained && (departure.last || waited >= FINAL_WAIT)) || waited >= GONE_BY
    }

    /// Move the stamped blocks no route holds any more into `spent`, oldest first.
    pub(super) fn spent(&mut self, spent: &mut Vec<Arc<Stamped>>) {
        while self
            .ring
            .front()
            .is_some_and(|front| Arc::strong_count(front) == 1)
        {
            spent.push(self.ring.pop_front().expect("a front to retire"));
        }
    }
}
