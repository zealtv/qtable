//! The generator contract: what a device that computes its own stream of messages implements, and
//! what its host hands it. The Rust devices and a scripted generator implement this and nothing
//! else, so one can be diffed against the other.
//!
//! A generator has two halves. Its **declaration** lives in the model, from the stored device
//! alone: its parameters through `DeviceKind::parameters`, its stream outputs through
//! `DeviceKind::stream`. Its **behaviour** is a [`Generator`]: one working method, `render`, called
//! once per tick with a [`Window`] of run time, the parameter values in force at the window's end,
//! a seeded random source and an emitter ([`Tick`]). What it emits becomes one [`Block`].
//!
//! The contract holds no thread and reads no clock. Time reaches a generator only as [`RunTime`]
//! in its window; the wall clock appears only as `Instant`s a caller passes to a [`RunClock`]. The
//! synchronous [`driver`] runs a generator with neither, and is the oracle: the blocks a generator
//! emits are a function of its seed, the parameter values at each window's end and the sequence
//! of windows. Which thread runs it, and when, never enters.
//!
//! This module names neither the scheduler nor the engine: they import the contract, never the
//! reverse (`tests/module_boundaries.rs`).
use crate::model::{DeviceKind, EntryKey, FieldKey, KindParameters, OscArgument, ParameterKey};
use std::any::Any;
use std::time::Duration;

mod block;
pub mod driver;
mod fault;
mod particles;
#[cfg(feature = "test-kinds")]
mod pulse;
mod random;
mod tick;
mod time;
mod view;

pub use block::{Block, StreamId};
pub use fault::{Fault, Faults};
pub use particles::{Particles, STEP as PARTICLE_STEP, STEP_NANOS as PARTICLE_STEP_NANOS};
#[cfg(feature = "test-kinds")]
pub use pulse::{PULSE_PERIOD, Pulse};
pub use random::Random;
pub use tick::{MAX_ARGS, MAX_MESSAGES, MAX_OUTPUTS, Message, Tick};
pub use time::{RunClock, RunTime, Window};
pub use view::{PointsView, ViewPoint};

/// The shortest period a host ticks a generator at: 60 Hz.
pub const MIN_PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// The longest period a host ticks a generator at, and the longest window a generator must accept.
pub const MAX_PERIOD: Duration = Duration::from_secs(1);

/// A device's runtime behaviour: it advances through windows of run time and emits what falls due
/// at each window's end.
///
/// `render` is pure in everything but `self`: no clock, no I/O, no global state. A generator must
/// accept any window from empty up to [`MAX_PERIOD`] long and must not assume windows are uniform:
/// after its host falls behind, one window covers the whole gap. A generator whose state must not
/// depend on how windows fall (a simulation) steps at a fixed internal interval aligned to run
/// time.
pub trait Generator: Any + Send {
    /// Advance to the end of the window and emit what is due there. Returns the time until the
    /// next tick, which the host clamps to [`MIN_PERIOD`]..=[`MAX_PERIOD`] ([`clamp_period`]).
    fn render(&mut self, tick: &mut Tick<'_>) -> Duration;

    /// An event the device declares (`DeviceKind::events`), fired at it at run time `at`.
    /// Delivered between renders.
    fn event(&mut self, _at: RunTime, _event: &Fired) {}

    /// The messages a receiver needs when this generator is dropped for good (its device deleted,
    /// its track removed, another set loaded): what lets it let go of what the generator holds,
    /// as the points' End messages do. Not called on Stop, which holds. Emits through `tick` as
    /// `render` does (its window and values are the last tick's); the host sends these
    /// as events, never dropped.
    fn farewell(&mut self, _tick: &mut Tick<'_>) {}

    /// Its points as of the last `render`, for a display beside the device: fill `into` (empty,
    /// its tick set) and return true. A generator with no picture keeps the default, false, and
    /// its stream shows none. Asked on the generator thread after a tick's block has gone, and
    /// only while something watches; what it shows never reaches a receiver.
    fn view(&self, _into: &mut PointsView) -> bool {
        false
    }
}

/// An event fired at a generator: the declared event's key and its arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct Fired {
    pub key: EntryKey,
    pub args: Vec<OscArgument>,
}

/// The period a host waits before the next tick, given what `render` asked for.
pub fn clamp_period(asked: Duration) -> Duration {
    asked.clamp(MIN_PERIOD, MAX_PERIOD)
}

/// The generator for a device kind, or None for a kind that generates nothing. The one exhaustive
/// match a new generating kind must answer, beside `DeviceKind::stream`.
///
/// `carry` is the instance being replaced when a device's declaration is edited: a kind may take
/// its state over (so points keep their places across a template edit) or start afresh.
#[cfg_attr(not(feature = "test-kinds"), allow(unused_variables))]
pub fn build(kind: &DeviceKind, carry: Option<Box<dyn Generator>>) -> Option<Box<dyn Generator>> {
    match kind {
        DeviceKind::Surface(_)
        | DeviceKind::Monitor(_)
        | DeviceKind::Triggers(_)
        | DeviceKind::Delivery(_)
        | DeviceKind::Remap(_)
        | DeviceKind::Lfo(_) => None,
        DeviceKind::Particles(device) => Some(Box::new(Particles::build(device, carry))),
        #[cfg(feature = "test-kinds")]
        DeviceKind::Probe(_) => None,
        #[cfg(feature = "test-kinds")]
        DeviceKind::Pulse(device) => Some(Box::new(Pulse::build(device, carry))),
    }
}

/// What each value index of [`Tick::value`] reads, in order: every argument of every parameter
/// the kind lists, in display order. A one-argument parameter takes one index. The host resolves
/// this once when it builds a generator, so no key is looked up per tick.
pub fn value_slots(kind: &DeviceKind) -> Vec<(ParameterKey, FieldKey)> {
    // A generating kind keeps its own parameters; a Surface generates nothing.
    let KindParameters::Own(host) = kind.parameters() else {
        return Vec::new();
    };
    host.parameters()
        .into_iter()
        .flat_map(|parameter| {
            let key = parameter.key;
            parameter
                .fields
                .into_iter()
                .map(move |field| (key.clone(), field.key.into_owned()))
        })
        .collect()
}

/// Take back the concrete generator a `carry` holds, if it is a `T`.
pub fn carried<T: Generator>(carry: Option<Box<dyn Generator>>) -> Option<T> {
    let any: Box<dyn Any> = carry?;
    any.downcast::<T>().ok().map(|boxed| *boxed)
}

#[cfg(test)]
mod tests;
