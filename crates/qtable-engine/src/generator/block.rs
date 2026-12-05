//! A block: one tick's messages, as they travel from a generator's host to the scheduler.
use super::{Faults, Message, RunTime};
use crate::model::{DeviceId, TrackId};

/// One generator's stream: the device and the track it sits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StreamId {
    pub track: TrackId,
    pub device: DeviceId,
}

/// One tick's messages, timed in the stream's run time.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub stream: StreamId,
    /// The stream's declaration epoch the block was rendered under; a declaration change moves it,
    /// and the scheduler discards blocks of an older epoch.
    pub epoch: u32,
    /// The tick's number (its window's index).
    pub tick: u64,
    /// When the block falls due: its window's end.
    pub at: RunTime,
    /// When the generator expects its next tick, its period clamped: the scheduler's watchdog.
    pub next: RunTime,
    /// What the tick emitted, in emitted order, naming declared outputs by index.
    pub messages: Vec<Message>,
    /// The faults counted while rendering it.
    pub faults: Faults,
    /// The stream's final block, emitted as its generator goes (its device or track removed, or
    /// the set unloaded): it carries an End for each live point. The scheduler sends its events
    /// through the routes as they stood, after the events already stamped, each at its due time,
    /// and then forgets the stream; it is never held, and its values are not sent. A host sends
    /// it only after the scheduler has the departure, which is what tells the host to send it.
    pub last: bool,
}
