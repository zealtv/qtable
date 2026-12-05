//! The test-only `Pulse` generator, the runtime half of `DeviceKind::Pulse`
//! (`model/device/pulse.rs`): it proves the contract with one parameter, one value output and one
//! event output, without any real behaviour to get in the way.
//!
//! Each tick it emits Level and one random draw on the value output. For each whole second of run
//! time its window crosses it emits a beat on the event output, numbered from 1; the count is its
//! state, carried across a rebuild. When it goes for good (`farewell`), a Pulse that has ticked
//! emits beat 0 on the event output: its End, which a receiver must see once.
use super::{Generator, Tick, carried};
use crate::model::{OscArgument, PULSE_BEAT_OUTPUT, PULSE_LEVEL_OUTPUT, PulseDevice};
use std::time::Duration;

/// The period Pulse asks for: 25 Hz.
pub const PULSE_PERIOD: Duration = Duration::from_millis(40);

const SECOND: u64 = 1_000_000_000;

#[derive(Debug, Default)]
pub struct Pulse {
    beats: i32,
    /// It has rendered a tick, so a receiver has heard from it.
    started: bool,
}

impl Pulse {
    /// A Pulse for `device`, taking over the beat count of a Pulse it replaces.
    pub fn build(_device: &PulseDevice, carry: Option<Box<dyn Generator>>) -> Self {
        carried::<Pulse>(carry).unwrap_or_default()
    }
}

impl Generator for Pulse {
    fn render(&mut self, tick: &mut Tick<'_>) -> Duration {
        let window = tick.window();
        let level = tick.value(0);
        let draw = tick.random();
        tick.emit(
            PULSE_LEVEL_OUTPUT,
            &[
                OscArgument::Float(level as f32),
                OscArgument::Float(draw as f32),
            ],
        );
        for _ in window.from.0 / SECOND + 1..=window.to.0 / SECOND {
            self.beats = self.beats.wrapping_add(1);
            tick.emit(PULSE_BEAT_OUTPUT, &[OscArgument::Int(self.beats)]);
        }
        self.started = true;
        PULSE_PERIOD
    }

    fn farewell(&mut self, tick: &mut Tick<'_>) {
        if self.started {
            tick.emit(PULSE_BEAT_OUTPUT, &[OscArgument::Int(0)]);
        }
    }
}
