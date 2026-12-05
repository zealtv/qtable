//! What a generating device declares it sends: its stream outputs. The model answers this from the
//! stored device alone, without the generator having run, so the scheduler can build routes and a
//! client can build a face and lanes before any tick exists. `DeviceKind::stream` is the one
//! exhaustive match that asks a kind for it; the runtime half of the contract is
//! `crate::generator::Generator`.
use super::*;
use std::borrow::Cow;

/// A generating device's declared stream: its outputs, in index order, and the seed of the random
/// source its host lends it. A generator names an output by its index here.
#[derive(Clone, Debug, PartialEq)]
pub struct StreamDecl {
    pub outputs: Vec<StreamOutput>,
    /// Seeds the stream's random source (`crate::generator::Random`), so the same seed, parameter
    /// values and windows give the same stream.
    pub seed: u64,
}

/// One message shape a generator may emit.
#[derive(Clone, Debug, PartialEq)]
pub struct StreamOutput {
    /// Stable across edits and sessions ("update", "start", "end"); the Monitor and meters key
    /// the source by it.
    pub key: Cow<'static, str>,
    /// Shown by the Monitor and meters.
    pub name: Cow<'static, str>,
    /// Relative to the track's path, or absolute, as an event's address is.
    pub address: OscAddress,
    pub class: StreamClass,
    /// Its messages end what an earlier event began (a point leaving), so they go even through a
    /// closed valve (a muted track, a device turned off; decided 2026-12-04): a stream that goes,
    /// or a valve that closes after one fell due, leaves nothing on a receiver that would never
    /// end. Nothing else passes a closed valve.
    pub ends: bool,
}

/// How the scheduler treats an output's messages when a tick is late. The meters count a `Value`
/// as a parameter and an `Event` as an event; this enum stays the model's own, since the meters'
/// kind lives above the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamClass {
    /// A held value: the next tick's message supersedes it, so a late one may be dropped.
    Value,
    /// Sent once and never dropped (a point appearing or leaving).
    Event,
}
