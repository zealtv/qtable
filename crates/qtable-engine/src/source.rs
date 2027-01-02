//! Where a sent message came from: a small `Copy` handle every send site fills in, so the
//! Monitor's copy of a message and the meter feed's address rows can name their source without
//! a string on the send path.
//!
//! A handle names what the project holds by id, never by name. It is resolved later, by whoever
//! shows it, against the project they have (`Source::is_parameter` and the like).
use crate::model::{ClipId, DeviceId, DeviceRef, EventRef, ParameterRef, TrackId};
use std::num::NonZeroU64;

/// A parameter or event key reduced to eight bytes, so a handle needs no `String`. FNV-1a over
/// the key's bytes: the same key always gives the same id, in any process. Two keys of one
/// device colliding would take two keys sharing a 64-bit hash; a reader resolving a handle
/// compares ids within one device, so such a clash could only ever mix up those two.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyId(pub u64);

impl KeyId {
    pub fn of(key: &str) -> Self {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in key.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        Self(hash)
    }
}

/// A clip hit's device, or none for a clip's own message, in one word: the id plus one, so a clip
/// source stays four words (`Option<DeviceId>` would take two). An id of `u64::MAX`, which no
/// set reaches, reads as none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HitDevice(Option<NonZeroU64>);

impl HitDevice {
    /// A clip's own message, which no device sent.
    pub const NONE: Self = Self(None);

    pub fn new(device: Option<DeviceId>) -> Self {
        Self(device.and_then(|id| NonZeroU64::new(id.0.wrapping_add(1))))
    }

    pub fn get(self) -> Option<DeviceId> {
        self.0.map(|id| DeviceId(id.get() - 1))
    }
}

/// What sent one message. Small and `Copy`: four words at most, tag included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// A device parameter's control (Slider, Dial, Number box, Toggle, an XY's fields): the
    /// track and device it lives on and its parameter key, as `ParameterRef` names them.
    Parameter {
        track: TrackId,
        device: DeviceRef,
        key: KeyId,
    },
    /// A device's event control pressed by hand (a bang): the track, device and event key.
    Control {
        track: TrackId,
        device: DeviceRef,
        key: KeyId,
    },
    /// A clip's event: the track, the clip and the slot it sat in when it launched, and the
    /// device whose event or row the hit played (a Surface's, a Triggers row's), none for the
    /// clip's own message. A Monitor tells the two apart by it (`crate::sent::SentScope`).
    Clip {
        track: TrackId,
        clip: ClipId,
        slot: u32,
        device: HitDevice,
    },
    /// A message of a clip's script: the track, the clip and the slot it sat in when it launched, the line
    /// of the text that says it, and which mark of that line's row (`crate::script::Program::mark`).
    Script {
        track: TrackId,
        clip: ClipId,
        slot: u32,
        line: u16,
        mark: u16,
    },
    /// A generator's stream: the track and device it runs on and the declared output's key
    /// (`StreamOutput::key`), as `crate::model::StreamDecl` names it.
    Generator {
        track: TrackId,
        device: DeviceId,
        key: KeyId,
    },
    /// An Output's own send, where no control or clip stands behind it.
    Output(TrackId),
}

impl Source {
    /// The clip track behind the send, if the source names one (an Output's own send doesn't).
    pub fn track(&self) -> Option<TrackId> {
        match *self {
            Self::Parameter { track, .. }
            | Self::Control { track, .. }
            | Self::Clip { track, .. }
            | Self::Script { track, .. }
            | Self::Generator { track, .. } => Some(track),
            Self::Output(_) => None,
        }
    }

    /// A clip's own message's source. `slot` saturates, as a grid that big cannot exist.
    pub fn clip(track: TrackId, clip: ClipId, slot: usize) -> Self {
        Self::hit(track, clip, slot, None)
    }

    /// A clip hit's source: `device` played it (the device whose Device On gates it), or none
    /// for the clip's own message.
    pub fn hit(track: TrackId, clip: ClipId, slot: usize, device: Option<DeviceId>) -> Self {
        Self::Clip {
            track,
            clip,
            slot: u32::try_from(slot).unwrap_or(u32::MAX),
            device: HitDevice::new(device),
        }
    }

    /// The device on the source's chain that sent it, whatever it sent: a parameter's, a
    /// control's or a stream's device, a clip hit's device. None for a clip's own message, its
    /// script's and an Output's own send.
    pub fn device(&self) -> Option<DeviceId> {
        match *self {
            Self::Parameter {
                device: DeviceRef::Chain(device),
                ..
            }
            | Self::Control {
                device: DeviceRef::Chain(device),
                ..
            }
            | Self::Generator { device, .. } => Some(device),
            Self::Clip { device, .. } => device.get(),
            Self::Script { .. } | Self::Output(_) => None,
        }
    }

    /// The source of a script's message, played by the clip at this track, clip and slot.
    pub fn script((track, clip, slot): (TrackId, ClipId, usize), line: u16, mark: u16) -> Self {
        Self::Script {
            track,
            clip,
            slot: u32::try_from(slot).unwrap_or(u32::MAX),
            line,
            mark,
        }
    }

    /// A manual event's source (a bang pressed in the GUI).
    pub fn control(track: TrackId, event: &EventRef) -> Self {
        Self::Control {
            track,
            device: DeviceRef::Chain(event.device),
            key: KeyId::of(&event.key.0),
        }
    }

    /// A generator's declared output: hashes the key, so build it when a stream is set up, never
    /// per send.
    pub fn generator(track: TrackId, device: DeviceId, key: &str) -> Self {
        Self::Generator {
            track,
            device,
            key: KeyId::of(key),
        }
    }

    /// Whether this names that parameter: the way a reader finds the control again.
    pub fn is_parameter(&self, target: &ParameterRef) -> bool {
        *self == target.source()
    }

    /// Whether this names that device on that track, whatever it sent.
    pub fn is_device(&self, track: TrackId, device: DeviceId) -> bool {
        self.track() == Some(track) && self.device() == Some(device)
    }
}

impl ParameterRef {
    /// The handle a send of this parameter carries. Hashes the key, so build it when a control
    /// is set up, never per send.
    pub fn source(&self) -> Source {
        Source::Parameter {
            track: self.track,
            device: self.device,
            key: KeyId::of(&self.key.0),
        }
    }
}

#[cfg(test)]
mod tests;
