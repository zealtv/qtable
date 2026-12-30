//! Send All stands aside: it catches a receiver up, and matters less than what plays or what a hand
//! does. Every other command, hit and frame passes it. It says each value as it stands when its frame
//! goes, so nothing that passes it is said wrongly after.
use super::*;

/// A Send All starts only with no hit and no frame due this soon. One of 4,096 values has held the
/// thread for 5.4 ms (2026-12-29).
pub(in crate::scheduler) const SEND_ALL_AHEAD: Duration = Duration::from_millis(6);
/// But this long after its posting it looks for no gap any more: it goes once no hit is due already,
/// before the next command is taken (decided 2026-12-30).
pub(in crate::scheduler) const SEND_ALL_LIMIT: Duration = Duration::from_millis(20);

/// The Send Alls that wait, one at most for each Delivery, first posted first.
#[derive(Default)]
pub(in crate::scheduler) struct Aside(Vec<Envelope>);

impl Aside {
    /// Any other command, given back to go on its way; a Send All stays here. One whose Delivery has
    /// one waiting is that one, which keeps its own posting.
    pub(in crate::scheduler) fn sort(&mut self, received: Envelope) -> Option<Envelope> {
        let SchedulerCommand::SendAll(pressed) = received.command else {
            return Some(received);
        };
        let same = |e: &Envelope| matches!(e.command, SchedulerCommand::SendAll(d) if d == pressed);
        if !self.0.iter().any(same) {
            self.0.push(received);
        }
        None
    }

    /// Whether one has waited its time, and goes before another command is taken.
    pub(in crate::scheduler) fn overdue(&self, now: Instant) -> bool {
        (self.0.first()).is_some_and(|first| now >= first.enqueued_at + SEND_ALL_LIMIT)
    }

    /// The next Send All to run at `now`, with the next hit due at `hit` and the next frame at `frame`.
    /// Past the limit too, every hit already due goes first: so none starts under a held bundle, which
    /// waits only for a hit due at its own instant, and hits one Send All made late go before another.
    pub(in crate::scheduler) fn next(
        &mut self,
        now: Instant,
        hit: Option<Instant>,
        frame: Option<Instant>,
    ) -> Option<Envelope> {
        let limit = self.0.first()?.enqueued_at + SEND_ALL_LIMIT;
        let soon = now + SEND_ALL_AHEAD;
        let waits = hit.is_some_and(|at| at <= soon.min(limit.max(now)))
            || now < limit && frame.is_some_and(|at| at <= soon);
        (!waits).then(|| self.0.remove(0))
    }
}
