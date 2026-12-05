//! Each generator's view of its points (`Generator::view`), for a display beside its device.
//!
//! The generator thread writes a stream's view into its slot after the tick's block has gone; the
//! engine reads it out for a client. Neither side ever waits for the other: both take the slots'
//! lock with `try_lock` only. A writer that finds it held skips that view (the next tick, 16 to
//! 1000 ms later, replaces it anyway, and the next pass of the thread retries it); a reader that
//! finds it held gets [`ViewRead::Missed`] and keeps the picture it had. The lock is held only
//! for one copy of a fixed-size [`PointsView`], so neither unlock has a sleeper to wake.
//!
//! **Off unless watched.** A [`PointsWatch`] from `Engine::watch_points` turns the feed on while
//! it lives; with none, the generator thread pays one relaxed atomic load a pass and writes
//! nothing. Each watch that begins after none was alive starts a new session, and a read shows
//! only views written in the current one, so a display opened later never shows points from an
//! earlier watch. A view is written on the generator thread's next pass after a tick (or after the
//! watch begins), so while no tick renders (the transport stopped, the valve closed) a new
//! session shows nothing until the thread next wakes.
//!
//! **The scheduler thread never touches any of it**: nothing rides on a block, in the streams or
//! in the published state. A stream's slot goes when the generator thread drops the stream.
use crate::generator::{PointsView, StreamId};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

/// What a read of one stream's view found.
#[derive(Clone, Copy, Debug, PartialEq)]
// The view goes by value, a copy with no heap, as the design asks: boxing it would allocate on
// every read.
#[allow(clippy::large_enum_variant)]
pub enum ViewRead {
    /// The newest view written in this watch session.
    View(PointsView),
    /// None: nothing watches, the stream has rendered no tick since the watch began, its
    /// generator has no picture, or there is no such stream.
    Empty,
    /// The generator thread held the slots at that instant; read again on the next frame and
    /// keep the picture you had meanwhile.
    Missed,
}

/// One stream's slot: its newest view, and the session it was written in.
pub(crate) struct Slot {
    stream: StreamId,
    session: u64,
    view: PointsView,
}

/// The slots one scheduler's generator thread writes and the engine reads.
#[derive(Default)]
pub(crate) struct Views {
    /// The watch session views are written for; 0 while nothing watches.
    session: AtomicU64,
    slots: Mutex<Vec<Slot>>,
}

/// Take the lock without waiting; a poisoned lock still holds whole views (nothing panics while
/// holding it), so it is used as it is.
fn try_take(slots: &Mutex<Vec<Slot>>) -> Option<MutexGuard<'_, Vec<Slot>>> {
    match slots.try_lock() {
        Ok(guard) => Some(guard),
        Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

impl Views {
    /// The session to write for, or 0 while nothing watches: one relaxed load, the whole cost of
    /// the feed on the generator thread while unwatched.
    #[inline]
    pub(crate) fn session(&self) -> u64 {
        self.session.load(Ordering::Relaxed)
    }

    /// Write for `session` from now on (0: stop writing). The engine does this from its watches.
    pub(crate) fn set_session(&self, session: u64) {
        self.session.store(session, Ordering::Relaxed);
    }

    /// The generator thread's write: `view` becomes `stream`'s, for `session`. Returns false,
    /// writing nothing, when the reader holds the slots. The slots of `gone` (streams dropped
    /// while the slots were held) go first, under the same lock.
    pub(crate) fn offer(
        &self,
        stream: StreamId,
        session: u64,
        view: &PointsView,
        gone: &mut Vec<StreamId>,
    ) -> bool {
        let Some(mut slots) = try_take(&self.slots) else {
            return false;
        };
        forget(&mut slots, gone);
        match slots.iter_mut().find(|slot| slot.stream == stream) {
            Some(slot) => {
                slot.session = session;
                slot.view = *view;
            }
            None => slots.push(Slot {
                stream,
                session,
                view: *view,
            }),
        }
        true
    }

    /// The generator thread dropped the streams in `gone`: remove their slots. Those it can't
    /// remove (the reader holds the slots) stay in `gone`, for a later pass.
    pub(crate) fn remove(&self, gone: &mut Vec<StreamId>) {
        if gone.is_empty() {
            return;
        }
        if let Some(mut slots) = try_take(&self.slots) {
            forget(&mut slots, gone);
        }
    }

    /// The engine's read: a copy of `stream`'s view, if one was written in the current session.
    pub(crate) fn read(&self, stream: StreamId) -> ViewRead {
        let session = self.session();
        if session == 0 {
            return ViewRead::Empty;
        }
        let Some(slots) = try_take(&self.slots) else {
            return ViewRead::Missed;
        };
        slots
            .iter()
            .find(|slot| slot.stream == stream && slot.session == session)
            .map_or(ViewRead::Empty, |slot| ViewRead::View(slot.view))
    }

    /// Hold the slots, as a reader copying out does, until the guard drops: the tests' way to
    /// make the generator thread's write find them held.
    #[cfg(test)]
    pub(crate) fn hold(&self) -> MutexGuard<'_, Vec<Slot>> {
        self.slots.lock().unwrap()
    }

    /// How many streams have a slot.
    #[cfg(test)]
    pub(crate) fn slots(&self) -> usize {
        self.slots.lock().unwrap().len()
    }
}

fn forget(slots: &mut Vec<Slot>, gone: &mut Vec<StreamId>) {
    if !gone.is_empty() {
        slots.retain(|slot| !gone.contains(&slot.stream));
        gone.clear();
    }
}

/// Keeps the points feed on while it lives. Take one from `Engine::watch_points` for as long as
/// views are wanted (the client decides: the GUI holds one while the set has a generator that shows
/// points); the feed stops within one `Engine::poll_events` after the last drops.
#[derive(Debug)]
pub struct PointsWatch(Arc<AtomicUsize>);

impl PointsWatch {
    /// A new watch on `watchers`, and whether it is the only one alive (so it starts a session).
    pub(crate) fn new(watchers: &Arc<AtomicUsize>) -> (Self, bool) {
        let first = watchers.fetch_add(1, Ordering::Relaxed) == 0;
        (Self(Arc::clone(watchers)), first)
    }
}

impl Drop for PointsWatch {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}
