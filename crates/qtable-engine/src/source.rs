//! Where a sent message came from: a small `Copy` handle every send site fills in, so the
//! Monitor's copy of a message and the meter feed's address rows can name their source without
//! a string on the send path.
//!
//! A handle names what the project holds by id, never by name. It is resolved later, by whoever
//! shows it, against the project they have (`Source::is_parameter` and the like).
use crate::model::{ClipId, DeviceId, DeviceRef, EventRef, ParameterRef, TrackId};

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

/// What sent one message. Small and `Copy`: three words and a tag.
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
    /// A clip's event: the track, the clip and the slot it sat in when it launched.
    Clip {
        track: TrackId,
        clip: ClipId,
        slot: u32,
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
            | Self::Generator { track, .. } => Some(track),
            Self::Output(_) => None,
        }
    }

    /// A clip event's source. `slot` saturates, as a grid that big cannot exist.
    pub fn clip(track: TrackId, clip: ClipId, slot: usize) -> Self {
        Self::Clip {
            track,
            clip,
            slot: u32::try_from(slot).unwrap_or(u32::MAX),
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
        match *self {
            Self::Parameter {
                track: t,
                device: DeviceRef::Chain(d),
                ..
            }
            | Self::Control {
                track: t,
                device: DeviceRef::Chain(d),
                ..
            }
            | Self::Generator {
                track: t,
                device: d,
                ..
            } => t == track && d == device,
            _ => false,
        }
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
