//! A test-only device kind, compiled only with the engine's `test-kinds` feature, that proves the
//! parameter seam: it lists two parameters (a Float, "Level", and an Enum, "Mode") and answers
//! nothing else. The tests of the engine, the GUI and the remote crate add one to a track and
//! show that its parameters get chooser entries, lanes, Map Mode, descriptors and sends from
//! `ParameterHost` alone.
//!
//! With `ping` set it also answers for one event, Ping, a fixed message (`/probe/ping 1`) that its
//! hits carry no values for: the tests show that validation, lane labels, the mapping
//! descriptor, clip playback and a fire by hand work from `EventHost` alone, with no Surface in
//! reach. It may also hold events of its own after Ping (`events`), each a whole message, and a
//! Path of its own that its relative events sit under (`path`): an owner that holds the whole
//! message, as the Triggers device does, with a device Path, an absolute event, or as many rows
//! as a plan-cost probe needs.
//!
//! Level also keeps a stored output (enabled, send mode, rate, address, mapping, threshold), so
//! it stands in for a parameter that holds its own, on any kind of track: a Processor sits on
//! Groups, Outputs and Main, where a Surface cannot. [`Track::with_probe`] adds one that lists
//! Level alone, and [`ParameterRef::probe_level`] names its Level.
use super::*;
use std::borrow::Cow;
use std::sync::OnceLock;

/// Level's spec.
pub const LEVEL: ParameterSpec = ParameterSpec {
    name: Cow::Borrowed("Level"),
    min: 0.0,
    max: 10.0,
    default: 5.0,
    kind: ParameterKind::Continuous,
    unit: Unit::None,
};
/// Level on a Probe that lists Level alone: 0 to 1, defaulting to 1, the range the strip's
/// Volume had, so the tests that stood Volume in keep their values.
pub const UNIT_LEVEL: ParameterSpec = ParameterSpec {
    name: Cow::Borrowed("Level"),
    min: 0.0,
    max: 1.0,
    default: 1.0,
    kind: ParameterKind::Continuous,
    unit: Unit::None,
};
const MODE: ParameterSpec = ParameterSpec {
    name: Cow::Borrowed("Mode"),
    min: 0.0,
    max: 2.0,
    default: 0.0,
    kind: ParameterKind::Quantised { step: 1.0 },
    unit: Unit::None,
};

/// The Mode options, in index order.
pub fn mode_options() -> &'static [EnumOption] {
    static OPTIONS: OnceLock<Vec<EnumOption>> = OnceLock::new();
    OPTIONS.get_or_init(|| {
        ["Off", "Slow", "Fast"]
            .map(|label| EnumOption {
                label: label.into(),
                value: OscArgument::String(label.to_lowercase()),
            })
            .into()
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProbeDevice {
    pub level: f64,
    /// Where Level sends and whether it does; Level is a parameter that stores its own.
    pub level_output: ParameterOutput,
    /// The Mode option index.
    pub mode: f64,
    /// List only Level, over [`UNIT_LEVEL`]'s range: the one stored-output parameter
    /// `Track::with_probe` stands in with.
    pub level_only: bool,
    /// Answer for the one event, Ping ([`PING`]). Off by default, so a Probe placed for its
    /// parameters lists no event and keeps no Path.
    pub ping: bool,
    /// Events the Probe holds itself, answered after Ping, in order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<ProbeEvent>,
    /// The device's own Path, which its relative events (Ping's too) sit under.
    #[serde(skip_serializing_if = "Path::is_empty")]
    pub path: Path,
}

/// An event a Probe holds itself: a whole message, which its hits hold nothing of.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeEvent {
    pub key: EntryKey,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub path: OscAddress,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<OscArgument>,
    #[serde(default)]
    pub trigger: TriggerEncoding,
}

impl ProbeEvent {
    /// An unnamed event under `key` sending `path` with `arguments`, bare when it has none.
    pub fn new(key: &str, path: OscAddress, arguments: Vec<OscArgument>) -> Self {
        Self {
            key: EntryKey(key.into()),
            name: String::new(),
            path,
            arguments,
            trigger: TriggerEncoding::Bare,
        }
    }

    fn info(&self) -> EventInfo<'_> {
        EventInfo {
            block: None,
            key: &self.key,
            name: Cow::Borrowed(&self.name),
            description: "",
            path: &self.path,
            drawn: None,
            values: HitValues::OnEvent(&self.arguments),
            trigger: self.trigger,
        }
    }
}
impl Default for ProbeDevice {
    fn default() -> Self {
        Self {
            level: LEVEL.default,
            level_output: ParameterOutput {
                enabled: true,
                address: "/probe/level".into(),
                ..ParameterOutput::default()
            },
            mode: MODE.default,
            level_only: false,
            ping: false,
            events: Vec::new(),
            path: Path::default(),
        }
    }
}

/// The id of the Probe `Track::with_probe` adds to a track: unique to the track, and a million
/// apart from every other track's, so the ids a set hands out for new devices (the next one up)
/// never meet one.
pub const fn probe_id(track: TrackId) -> DeviceId {
    DeviceId(1_000_000 * (track.0 + 1))
}

impl Track {
    /// This track with a Probe at the end of its chain, after any Surface. The
    /// Probe starts switched off, as the Volume it stands in for did: `set_probe_on(true)` opens
    /// it.
    pub fn with_probe(mut self) -> Self {
        let id = probe_id(self.id);
        let mut device = Device::new(
            id,
            DeviceKind::Probe(ProbeDevice {
                level: UNIT_LEVEL.default,
                // As short as the Volume path it stands in for, so a message weighs the same.
                level_output: ParameterOutput {
                    address: "/level".into(),
                    ..ProbeDevice::default().level_output
                },
                level_only: true,
                ..ProbeDevice::default()
            }),
        );
        device.active = false;
        self.devices.push(device);
        self
    }

    /// The track's first Probe (the one `with_probe` added); panics when it has none.
    pub fn probe(&self) -> &ProbeDevice {
        self.devices
            .iter()
            .find_map(|device| match &device.kind {
                DeviceKind::Probe(probe) => Some(probe),
                _ => None,
            })
            .expect("a probe")
    }

    pub fn probe_mut(&mut self) -> &mut ProbeDevice {
        self.devices
            .iter_mut()
            .find_map(|device| match &mut device.kind {
                DeviceKind::Probe(probe) => Some(probe),
                _ => None,
            })
            .expect("a probe")
    }

    /// Switch the Probe's Device On: off, its parameters send nothing, as any chain device's.
    pub fn set_probe_on(&mut self, on: bool) {
        self.devices
            .iter_mut()
            .find(|device| matches!(device.kind, DeviceKind::Probe(_)))
            .expect("a probe")
            .active = on;
    }
}
impl ParameterRef {
    /// The Level of the Probe `Track::with_probe` adds to `track`.
    pub fn probe_level(track: TrackId) -> Self {
        Self {
            track,
            device: DeviceRef::Chain(probe_id(track)),
            key: ParameterKey("level".into()),
        }
    }
}
impl crate::edit::ProjectEdit {
    /// Switch the Probe's Device On for `track`.
    pub fn set_probe_active(track: TrackId, active: bool) -> Self {
        Self::SetDevicesActive {
            devices: vec![probe_id(track)],
            active,
        }
    }

    /// Set the Level of the Probe `Track::with_probe` adds to `track`.
    pub fn set_level(track: TrackId, value: f64) -> Self {
        Self::SetParameter {
            target: ParameterRef::probe_level(track),
            values: vec![(FieldKey("value".into()), value)],
        }
    }
}
impl FieldRef {
    pub fn probe_level(track: TrackId) -> Self {
        Self {
            parameter: ParameterRef::probe_level(track),
            field: FieldKey("value".into()),
        }
    }
}
impl ArgumentRef {
    pub fn probe_level(track: TrackId) -> Self {
        Self {
            device: DeviceRef::Chain(probe_id(track)),
            parameter: ParameterKey("level".into()),
            field: FieldKey("value".into()),
        }
    }
}

impl ProbeDevice {
    fn info(&self, key: &ParameterKey) -> Option<ParameterInfo<'_>> {
        if self.level_only && key.0 != "level" {
            return None;
        }
        let (spec, value, value_type, control, options, axis) = match key.0.as_str() {
            "level" => (
                if self.level_only { &UNIT_LEVEL } else { &LEVEL },
                self.level,
                FieldType::Float,
                Control::Slider,
                &[][..],
                Axis::Continuous,
            ),
            "mode" => (
                &MODE,
                self.mode,
                FieldType::String,
                Control::Enum,
                mode_options(),
                Axis::Discrete,
            ),
            _ => return None,
        };
        let level = key.0 == "level";
        Some(ParameterInfo {
            key: key.clone(),
            name: spec.name.clone(),
            fields: vec![FieldInfo {
                key: Cow::Owned(FieldKey("value".into())),
                name: spec.name.clone(),
                spec: Cow::Borrowed(spec),
                value,
                value_type,
                control,
                options: Cow::Borrowed(options),
                alpha: true,
                threshold: if level {
                    self.level_output.threshold
                } else {
                    0.0
                },
                axis,
                variable: None,
            }],
            output: if level {
                Cow::Borrowed(&self.level_output)
            } else {
                Cow::Owned(ParameterOutput {
                    address: "/probe/mode".into(),
                    ..ParameterOutput::default()
                })
            },
            // A Level over 0 to 1 takes the stored mapping; the plain Probe sends Level as it is.
            mapping: (level && self.level_only).then_some(self.level_output.mapping),
            enabled: true,
            spans: Vec::new(),
        })
    }
}

/// The key of the Probe's one event, Ping.
pub const PING: &str = "ping";

/// Ping's stored shape: its key, its path and the fixed message it sends.
struct Ping {
    key: EntryKey,
    path: OscAddress,
    arguments: [OscArgument; 1],
}

fn ping() -> &'static Ping {
    static PING_EVENT: OnceLock<Ping> = OnceLock::new();
    PING_EVENT.get_or_init(|| Ping {
        key: EntryKey(PING.into()),
        path: OscAddress::Relative("/probe/ping".into()),
        arguments: [OscArgument::Int(1)],
    })
}

impl ProbeDevice {
    /// How the Probe answers for events: as their host when `ping` is set or it holds events of
    /// its own, else not at all.
    pub(in crate::model) fn events_host(&self) -> KindEvents<'_> {
        if self.ping || !self.events.is_empty() {
            KindEvents::Own(self)
        } else {
            KindEvents::None
        }
    }
}

impl EventRef {
    /// The Ping of the Probe `Track::with_probe` adds to `track`.
    pub fn probe_ping(track: TrackId) -> Self {
        Self {
            device: probe_id(track),
            key: EntryKey(PING.into()),
        }
    }
}

impl ProbeDevice {
    /// Ping, while `ping` is set.
    fn ping_info(&self) -> Option<EventInfo<'static>> {
        let ping = ping();
        self.ping.then_some(EventInfo {
            block: None,
            key: &ping.key,
            name: Cow::Borrowed("Ping"),
            description: "A fixed message for tests.",
            path: &ping.path,
            drawn: None,
            values: HitValues::OnEvent(&ping.arguments),
            trigger: TriggerEncoding::Bare,
        })
    }
}

impl EventHost for ProbeDevice {
    fn events(&self) -> Vec<EventInfo<'_>> {
        self.ping_info()
            .into_iter()
            .chain(self.events.iter().map(ProbeEvent::info))
            .collect()
    }

    fn event(&self, key: &EntryKey) -> Option<EventInfo<'_>> {
        self.ping_info().filter(|ping| ping.key == key).or_else(|| {
            self.events
                .iter()
                .find(|e| e.key == *key)
                .map(ProbeEvent::info)
        })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl ParameterHost for ProbeDevice {
    fn host_name(&self) -> Cow<'_, str> {
        "Probe".into()
    }
    fn parameters(&self) -> Vec<ParameterInfo<'_>> {
        ["level", "mode"]
            .iter()
            .filter_map(|key| self.info(&ParameterKey((*key).into())))
            .collect()
    }
    fn parameter(&self, key: &ParameterKey) -> Option<ParameterInfo<'_>> {
        self.info(key)
    }
    fn set_values(&mut self, key: &ParameterKey, checked: &[(FieldKey, f64)]) {
        let Some((_, value)) = checked.first() else {
            return;
        };
        match key.0.as_str() {
            "level" => self.level = *value,
            "mode" => self.mode = *value,
            _ => {}
        }
    }
    fn output_mut(&mut self, key: &ParameterKey) -> Option<&mut ParameterOutput> {
        (key.0 == "level").then_some(&mut self.level_output)
    }
    fn address_piece(&self, key: &ParameterKey) -> Option<OscAddress> {
        match key.0.as_str() {
            "level" => Some(OscAddress::Relative(self.level_output.address.clone())),
            "mode" if !self.level_only => Some(OscAddress::Relative("/probe/mode".into())),
            _ => None,
        }
    }
}
