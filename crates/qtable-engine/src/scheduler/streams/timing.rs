//! Measurements only (`dev-hooks` feature, with packet diagnostics): each stream tick's send timing
//! on each route, reported as one `StreamTickSent` once its last message has gone. Playback never
//! reads it.
//!
//! A packet counts under the tick of its first message. With Bundle On, one bundle can carry the
//! end of one tick and the start of the next when both are due at once, which happens only when
//! ticks are late: the next tick is then reported with the following packet's timing, or not at
//! all if the bundle carried all of it (it then shows as a gap). Splitting bundles at a tick change
//! here would make measurement builds send differently from release ones, so the limit stays.
use std::time::{Duration, Instant};

use super::SchedulerEvent;
use crate::generator::StreamId;
use crate::model::TrackId;
use crate::scheduler::events::EventSink;

/// Which tick a stream packet belongs to, and whether it carries that tick's last message on its
/// route.
#[derive(Clone, Copy, Debug)]
pub(in crate::scheduler) struct PacketTick {
    pub(in crate::scheduler) stream: StreamId,
    pub(in crate::scheduler) tick: u64,
    /// The tick's stamp plus the route's offset.
    pub(in crate::scheduler) due: Instant,
    pub(in crate::scheduler) ends: bool,
}

/// A tick part-way out on one route.
struct Open {
    stream: StreamId,
    output: TrackId,
    tick: u64,
    due: Instant,
    first: Instant,
    longest: Duration,
    packets: u32,
    messages: u32,
}

#[derive(Default)]
pub(in crate::scheduler) struct TickTimings {
    open: Vec<Open>,
}

impl TickTimings {
    /// A packet of `tick` went to `output` with `messages` messages: its send call began at
    /// `before` and returned at `after`. A tick still open on that route when a newer one starts
    /// (its last values superseded) is dropped unreported.
    pub(in crate::scheduler) fn sent(
        &mut self,
        output: TrackId,
        tick: PacketTick,
        messages: usize,
        before: Instant,
        after: Instant,
        tx: &mut EventSink,
    ) {
        let place = self
            .open
            .iter()
            .position(|open| open.stream == tick.stream && open.output == output);
        let index = match place {
            Some(index) if self.open[index].tick == tick.tick => index,
            _ => {
                let open = Open {
                    stream: tick.stream,
                    output,
                    tick: tick.tick,
                    due: tick.due,
                    first: before,
                    longest: Duration::ZERO,
                    packets: 0,
                    messages: 0,
                };
                match place {
                    Some(index) => {
                        self.open[index] = open;
                        index
                    }
                    None => {
                        self.open.push(open);
                        self.open.len() - 1
                    }
                }
            }
        };
        let open = &mut self.open[index];
        open.packets += 1;
        open.messages += u32::try_from(messages).unwrap_or(u32::MAX);
        open.longest = open.longest.max(after.saturating_duration_since(before));
        if tick.ends {
            let open = self.open.swap_remove(index);
            tx.send(SchedulerEvent::StreamTickSent {
                output,
                tick: open.tick,
                due: open.due,
                first: open.first,
                last: after,
                longest: open.longest,
                packets: open.packets,
                messages: open.messages,
            });
        }
    }
}
