//! One route's send order (decided 2026-12-03), as a pure state machine: stamped blocks in, the next
//! message to send out, with every instant passed in. No socket, no clock, no thread.
//!
//! A route sends each stamped block at its stamp plus the route's offset, never before. When more
//! than one block is due, or a newer one falls due while an older one is part-sent, every **event**
//! of every due block still goes, in order, and only the newest due block's **values** go: the
//! older ones are superseded and counted. A value tick older than one already sent never follows
//! it. With Budget on, a tick's values go only if the bucket holds a token for each and no
//! parameter change on the output waits for room (`StreamBudget`).
//!
//! A closed valve passes Ends only (decided 2026-12-04): the messages of an output the stream
//! declares as ending what an earlier event began. A route closes on the blocks it holds when the
//! valve closes (`close`), and on every block from then on when its stream goes behind a closed
//! valve (`Pass::Ends`).
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rosc::OscMessage;

use crate::generator::{Block, Message};
use crate::model::{StreamClass, TrackId};
use crate::scheduler::output_stage::StreamBudget;
use crate::source::Source;

/// Blocks a route keeps waiting before its oldest one's values are skipped: a positive offset of
/// up to 1000 ms at 60 Hz, plus the lead, needs about 62.
pub(super) const ROUTE_CAP: usize = 128;
/// Past this, the oldest block goes whole, events included, and is counted discarded. Only a
/// route starved of passes for seconds reaches it; it keeps the timing thread's memory bounded.
pub(super) const ROUTE_HARD_CAP: usize = 4 * ROUTE_CAP;

/// A block whose run time has come, stamped with the wall instant it fell due (its musical time).
#[derive(Debug)]
pub(super) struct Stamped {
    pub(super) block: Block,
    pub(super) at: Instant,
    /// How many of its messages are values, for the Budget's all-or-nothing take.
    pub(super) values: u32,
}

impl Stamped {
    pub(super) fn new(block: Block, at: Instant, classes: &[StreamClass]) -> Self {
        let values = block
            .messages
            .iter()
            .filter(|message| class_of(classes, message) == Some(StreamClass::Value))
            .count();
        Self {
            block,
            at,
            values: u32::try_from(values).unwrap_or(u32::MAX),
        }
    }
}

fn class_of(classes: &[StreamClass], message: &Message) -> Option<StreamClass> {
    classes.get(usize::from(message.output)).copied()
}

/// Whether `message` is an End: its output is declared as ending what an earlier event began.
fn is_end(ends: &[bool], message: &Message) -> bool {
    ends.get(usize::from(message.output))
        .copied()
        .unwrap_or(false)
}

/// A message that has passed the processors on its way and waits for a packet: one that no longer fits
/// the packet it was built for, or one of several a processor made of one.
#[derive(Debug)]
pub(super) struct Passed {
    pub(super) message: OscMessage,
    pub(super) class: StreamClass,
    pub(super) source: Source,
    /// How many messages, this one and those behind it, a processor made of the one it was; 0 for all but
    /// the first of them. Under Bundle they share a packet where one can hold them.
    pub(super) parts: usize,
    /// The stamp of the block it came in.
    pub(super) at: Instant,
    /// Measurements only: that block's tick.
    #[cfg(feature = "dev-hooks")]
    pub(super) tick: u64,
}

/// What a route still sends, narrowing only: everything; events only (its stream is going, so its
/// values are discarded); or Ends only (its stream went, or goes on, behind a closed valve).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Pass {
    All,
    Events,
    Ends,
}

/// What a route has dropped, by reason. Counts only grow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct RouteCounts {
    /// Values a newer due tick superseded, or the route's queue overflowed past.
    pub(super) superseded: u64,
    /// Values the output's Budget had no room for.
    pub(super) budget: u64,
    /// Messages thrown away unsent: the valve closed (all but the Ends), the route or stream
    /// went, or an output index the stream doesn't declare. The user's own edits and an
    /// undeclared index, not a loss worth showing.
    pub(super) discarded: u64,
    /// Messages thrown away unsent because the route was `ROUTE_HARD_CAP` blocks behind: values
    /// and events both, so the one count here that a receiver can miss.
    pub(super) overflowed: u64,
    /// Messages that could not go because the output or the address did not resolve.
    pub(super) unresolved: u64,
}

/// One output a stream reaches.
pub(super) struct Route {
    pub(super) output: TrackId,
    /// `max(0, send delay)`: negative delay is ignored for a stream (decided 2026-12-03):
    /// a stream doesn't look ahead, so an early output gets its ticks on time.
    pub(super) offset: Duration,
    /// Each declared output's resolved address on this route; None where it doesn't resolve.
    pub(super) addresses: Vec<Option<String>>,
    /// What has passed the processors and hasn't left, ahead of everything in `queue`. It is on its
    /// way, as a built frame's packets are, so nothing that closes the valve calls it back.
    pub(super) passed: VecDeque<Passed>,
    queue: VecDeque<Arc<Stamped>>,
    /// The next message of the front block.
    cursor: usize,
    /// Values of ticks before this one are not sent: a newer tick's values went, or the queue
    /// overflowed past them.
    values_from: u64,
    /// The Budget's decision for a tick's values on this route, once taken.
    budget: Option<(u64, bool)>,
    /// What it still sends: narrowed when its stream goes, and to Ends behind a closed valve.
    pass: Pass,
    /// How many blocks at the front were waiting when the valve last closed: they send their
    /// Ends only, whatever `pass` says.
    closed: usize,
    pub(super) counts: RouteCounts,
    /// What `take_budget` and `take_superseded` have already handed on.
    reported: RouteCounts,
}

impl Route {
    pub(super) fn new(output: TrackId, delay_ms: f64, addresses: Vec<Option<String>>) -> Self {
        Self {
            output,
            offset: offset(delay_ms),
            addresses,
            passed: VecDeque::new(),
            queue: VecDeque::new(),
            cursor: 0,
            values_from: 0,
            budget: None,
            pass: Pass::All,
            closed: 0,
            counts: RouteCounts::default(),
            reported: RouteCounts::default(),
        }
    }

    /// Values the Budget skipped since the last call, for the output's throughput.
    pub(super) fn take_budget(&mut self) -> u64 {
        let new = self.counts.budget - self.reported.budget;
        self.reported.budget = self.counts.budget;
        new
    }

    /// Values superseded since the last call, for the meters.
    pub(super) fn take_superseded(&mut self) -> u64 {
        let new = self.counts.superseded - self.reported.superseded;
        self.reported.superseded = self.counts.superseded;
        new
    }

    /// Take a newly stamped block. A route created after it fell due never sees it: a new route
    /// starts at the next tick and replays nothing.
    pub(super) fn push(&mut self, stamped: Arc<Stamped>) {
        if self.queue.len() >= ROUTE_HARD_CAP {
            self.counts.overflowed += self.drop_front();
        }
        if let Some(over) = self.queue.len().checked_sub(ROUTE_CAP)
            && let Some(oldest) = self.queue.get(over)
        {
            // The laggard skips the values of its oldest blocks past the cap; their events
            // still go.
            self.values_from = self.values_from.max(oldest.block.tick.saturating_add(1));
        }
        self.queue.push_back(stamped);
    }

    fn due(&self, stamped: &Stamped, now: Instant) -> bool {
        stamped
            .at
            .checked_add(self.offset)
            .is_some_and(|due| due <= now)
    }

    /// When this route next has something to send: its oldest unsent block's stamp plus offset. For
    /// what has passed already that instant has gone by.
    pub(super) fn deadline(&self) -> Option<Instant> {
        let passed = self.passed.front().map(|passed| passed.at);
        passed
            .or_else(|| self.queue.front().map(|front| front.at))
            .and_then(|at| at.checked_add(self.offset))
    }

    /// Whether anything is waiting, due or not.
    pub(super) fn is_empty(&self) -> bool {
        self.passed.is_empty() && self.queue.is_empty()
    }

    /// The message the next `peek` returned, while it is still in place.
    pub(super) fn message(&self) -> Option<(&Stamped, &Message)> {
        let front = self.queue.front()?;
        Some((front, front.block.messages.get(self.cursor)?))
    }

    /// The class of the next message this route may send at `now`, leaving it in place
    /// (`message` reads it, `advance` passes it). On the way it passes, and counts, the values a
    /// newer due tick supersedes and those the Budget has no room for, and what its `Pass` (or a
    /// valve's closing) no longer lets through. None while nothing is due. `classes` and `ends`
    /// are the stream's, by output index.
    pub(super) fn peek(
        &mut self,
        now: Instant,
        classes: &[StreamClass],
        ends: &[bool],
        mut budget: Option<&mut StreamBudget<'_>>,
    ) -> Option<StreamClass> {
        loop {
            let front = self.queue.front()?;
            if !self.due(front, now) {
                return None;
            }
            let Some(message) = front.block.messages.get(self.cursor) else {
                self.pop_front();
                continue;
            };
            let tick = front.block.tick;
            let pass = if self.closed > 0 {
                Pass::Ends
            } else {
                self.pass
            };
            match class_of(classes, message) {
                Some(StreamClass::Event) if pass == Pass::Ends && !is_end(ends, message) => {
                    self.counts.discarded += 1;
                    self.step();
                }
                Some(StreamClass::Event) => return Some(StreamClass::Event),
                Some(StreamClass::Value) if pass != Pass::All => {
                    self.counts.discarded += 1;
                    self.step();
                }
                Some(StreamClass::Value) => {
                    let newest = !self.queue.get(1).is_some_and(|next| self.due(next, now));
                    if !newest || tick < self.values_from {
                        self.counts.superseded += 1;
                        self.step();
                        continue;
                    }
                    if let Some(bucket) = budget.as_deref_mut() {
                        let allowed = match self.budget {
                            Some((decided, allowed)) if decided == tick => allowed,
                            _ => {
                                let allowed = bucket.take(front.values, now);
                                self.budget = Some((tick, allowed));
                                allowed
                            }
                        };
                        if !allowed {
                            self.counts.budget += 1;
                            self.step();
                            continue;
                        }
                    }
                    return Some(StreamClass::Value);
                }
                None => {
                    self.counts.discarded += 1;
                    self.step();
                }
            }
        }
    }

    /// Pass the message `peek` returned, as sent: an event takes a Budget token, as a clip event
    /// does, and a value bars older ticks' values from following it.
    pub(super) fn advance(
        &mut self,
        class: StreamClass,
        now: Instant,
        budget: Option<&mut StreamBudget<'_>>,
    ) {
        let Some(front) = self.queue.front() else {
            return;
        };
        match class {
            StreamClass::Event => {
                if let Some(bucket) = budget {
                    bucket.event(now);
                }
            }
            StreamClass::Value => self.values_from = self.values_from.max(front.block.tick),
        }
        self.step();
    }

    /// Pass the message `peek` returned without sending it: its output or address didn't resolve.
    pub(super) fn unresolved(&mut self) {
        self.counts.unresolved += 1;
        self.step();
    }

    fn step(&mut self) {
        self.cursor += 1;
        if self
            .queue
            .front()
            .is_none_or(|front| self.cursor >= front.block.messages.len())
        {
            self.pop_front();
        }
    }

    fn pop_front(&mut self) {
        self.queue.pop_front();
        self.cursor = 0;
        self.closed = self.closed.saturating_sub(1);
    }

    /// Pop the oldest block, returning how many of its messages were still unsent.
    fn drop_front(&mut self) -> u64 {
        let left = self.queue.front().map_or(0, |front| {
            front.block.messages.len().saturating_sub(self.cursor) as u64
        });
        self.pop_front();
        left
    }

    /// Throw away every stamped block waiting here, counted: the route went.
    pub(super) fn discard(&mut self) {
        self.counts.discarded += self.passed.drain(..).count() as u64;
        while !self.queue.is_empty() {
            self.counts.discarded += self.drop_front();
        }
        self.budget = None;
    }

    /// The valve closed (decided 2026-12-04): of the stamped blocks waiting here, those with an End
    /// still unsent stay and send their Ends only, each at its due time; the rest are thrown away,
    /// counted, as the closing always did. Blocks stamped after it go whole. The Ends are of
    /// points that left before the valve closed, so the generator won't end them again.
    pub(super) fn close(&mut self, ends: &[bool]) {
        let front = self.queue.front().map(Arc::as_ptr);
        let mut from = self.cursor;
        let mut discarded = 0;
        self.queue.retain(|stamped| {
            let unsent = stamped.block.messages.get(from..).unwrap_or_default();
            from = 0;
            let keep = unsent.iter().any(|message| is_end(ends, message));
            if !keep {
                discarded += unsent.len() as u64;
            }
            keep
        });
        if self.queue.front().map(Arc::as_ptr) != front {
            self.cursor = 0;
        }
        self.counts.discarded += discarded;
        self.closed = self.queue.len();
        self.budget = None;
    }

    /// The stream is going: discard its values from here on, stamped ones included, and keep
    /// sending its events at their due times.
    pub(super) fn events_only(&mut self) {
        self.pass = self.pass.max(Pass::Events);
        self.budget = None;
    }

    /// The stream goes behind a closed valve, or goes on after its valve closed (an old shape
    /// after a declaration edit): from here on, stamped blocks included, send its Ends only.
    pub(super) fn ends_only(&mut self) {
        self.pass = Pass::Ends;
        self.budget = None;
    }
}

/// A route's offset: the send delay in ms, negative taken as zero.
pub(super) fn offset(delay_ms: f64) -> Duration {
    Duration::try_from_secs_f64(delay_ms.max(0.0) / 1000.0).unwrap_or(Duration::ZERO)
}
