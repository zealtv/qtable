//! The Monitor device: a Processor that shows the OSC its track sends (the accepted design of
//! 2026-11-30). Its one automatable parameter is Device On, which the seam lists for it
//! (decided 2026-12-10); its own `ParameterHost` lists none. It it stores three settings: which view it shows, its address filter and whether it is
//! paused (so Pause is an edit on the undo stack, and a paused Monitor reopens paused). Clear is
//! runtime only.
//!
//! What it shows comes from one engine query (`Project::monitor_scope_of`, then `Engine::monitor_*`),
//! and nothing here knows where the messages come from. Today the answer reads the scheduler's
//! send tap; once v4 Processors transform OSC in a chain, only that query changes.
use super::*;
use crate::sent::SentScope;
use std::borrow::Cow;

/// How a Monitor lays out what it saw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MonitorView {
    /// One row per address: last value, rate, count.
    #[default]
    Table,
    /// Newest message first.
    Log,
}

impl MonitorView {
    fn is_table(&self) -> bool {
        *self == Self::Table
    }
}

/// A Monitor's stored settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MonitorDevice {
    #[serde(skip_serializing_if = "MonitorView::is_table")]
    pub view: MonitorView,
    /// Shows only addresses that contain this text; empty shows every address.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub filter: String,
    /// Freezes the face as it is now; the record keeps filling underneath.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
}

impl MonitorDevice {
    /// Whether `address` passes the filter (a case-sensitive substring match).
    pub fn admits(&self, address: &str) -> bool {
        address.contains(self.filter.as_str())
    }
}

/// A Monitor lists no parameters of its own: Device On, which `DeviceHost` lists for it, is all
/// there is to automate or map.
impl ParameterHost for MonitorDevice {
    fn host_name(&self) -> Cow<'_, str> {
        "Monitor".into()
    }
    fn parameters(&self) -> Vec<ParameterInfo<'_>> {
        Vec::new()
    }
    fn parameter(&self, _: &ParameterKey) -> Option<ParameterInfo<'_>> {
        None
    }
    fn set_values(&mut self, _: &ParameterKey, _: &[(FieldKey, f64)]) {}
    fn address_piece(&self, _: &ParameterKey) -> Option<OscAddress> {
        None
    }
}

impl Track {
    /// Whether the chain holds a Monitor.
    pub fn has_monitor(&self) -> bool {
        self.devices
            .iter()
            .any(|device| matches!(device.kind, DeviceKind::Monitor(_)))
    }

    /// Whether the chain holds a Monitor that is on, by `on` (Device On as the caller has it).
    pub fn has_active_monitor(&self, on: impl Fn(TrackId, &Device) -> bool) -> bool {
        self.devices
            .iter()
            .any(|device| matches!(device.kind, DeviceKind::Monitor(_)) && on(self.id, device))
    }
}

impl Project {
    /// Whether any track, group, output or Main holds a Monitor.
    pub fn has_monitor(&self) -> bool {
        self.tracks
            .iter()
            .chain(&self.outputs)
            .chain([&self.main])
            .any(Track::has_monitor)
    }

    /// Whether any track, group, output or Main holds a Monitor whose Device On is on, by `on`
    /// (the engine passes Device On as playback has it, which an envelope or a hand may drive):
    /// the engine keeps the send tap on while this is true (or a `watch_sent` lives). An off
    /// Monitor reads nothing, so it costs nothing.
    pub fn has_active_monitor(&self, on: impl Fn(TrackId, &Device) -> bool + Copy) -> bool {
        self.tracks
            .iter()
            .chain(&self.outputs)
            .chain([&self.main])
            .any(|track| track.has_active_monitor(on))
    }

    /// Which sent messages a Monitor on `track` sees, wherever it sits (design "What each Monitor
    /// sees"): a Track its own, a Group those of every track below it, an Output everything sent
    /// to it, Main everything. Messages with no known track reach Outputs and Main only. None
    /// when `track` is unknown.
    pub fn monitor_scope(&self, track: TrackId) -> Option<SentScope> {
        let track = self.track(track)?;
        Some(match track.kind {
            TrackKind::Main => SentScope::All,
            TrackKind::Output => SentScope::Output(track.id),
            TrackKind::Group => SentScope::Tracks(self.descendant_clip_track_ids(track.id)?),
            TrackKind::Track => SentScope::Tracks(vec![track.id]),
        })
    }

    /// What the Monitor `device` sees from where it sits: a device sees what sits to its left
    /// (decided 2026-12-21). On a Track that is its track's messages less those of the devices at
    /// its place and to its right; on a Group, an Output or Main everything in scope enters at the
    /// left, so its place changes nothing. None when `device` is not on a track.
    pub fn monitor_scope_of(&self, device: DeviceId) -> Option<SentScope> {
        let (track, _) = self.device(device)?;
        if track.kind != TrackKind::Track {
            return self.monitor_scope(track.id);
        }
        let at = track.device_index(device)?;
        Some(SentScope::Upstream {
            track: track.id,
            leave_out: track.devices[at..].iter().map(|d| d.id).collect(),
        })
    }

    /// The scope of the Monitor `device` from its place, with its settings; None when `device`
    /// is not a Monitor.
    pub fn monitor(&self, device: DeviceId) -> Option<(SentScope, &MonitorDevice)> {
        let (_, found) = self.device(device)?;
        let DeviceKind::Monitor(settings) = &found.kind else {
            return None;
        };
        Some((self.monitor_scope_of(device)?, settings))
    }
}
