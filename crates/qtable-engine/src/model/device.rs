//! Stored device chains (LOM `Track.devices`).
use super::*;
use std::borrow::Cow;

#[cfg(feature = "test-kinds")]
mod probe;
#[cfg(feature = "test-kinds")]
pub use probe::{
    LEVEL as PROBE_LEVEL, PING as PROBE_PING, ProbeDevice, ProbeEvent,
    UNIT_LEVEL as PROBE_UNIT_LEVEL, mode_options, probe_id,
};

#[cfg(feature = "test-kinds")]
mod pulse;
#[cfg(feature = "test-kinds")]
pub use pulse::{PULSE_BEAT_OUTPUT, PULSE_LEVEL, PULSE_LEVEL_OUTPUT, PulseDevice};

mod delivery;
pub use delivery::{DeliveryDevice, DeliveryHits, DeliveryParameter, DeliverySettings};

mod lfo;
pub use lfo::{LfoDevice, LfoParameter, LfoRate, LfoSync, LfoWave};

mod monitor;
pub use monitor::{MonitorDevice, MonitorView};

mod particles;
pub use particles::{
    DATAGRAM_LIMIT, MAX_CONSTANT_TEXT, MAX_FRAME_POINT_ARGUMENTS, MAX_ID_OFFSET, MAX_POINTS,
    MAX_TEMPLATE_ARGUMENTS, MAX_UNITS_LABEL, MessageTemplate, ParticleBounds, ParticleEdges,
    ParticleForm, ParticleMotion, ParticleOutput, ParticleParameter, ParticleValues,
    ParticlesDevice, ParticlesSettings, PointField, TemplateArgument,
};

mod remap;
pub use remap::{RemapDevice, RemapNumber, RemapOutside, RemapRow, RemapType};

mod stream;
pub use stream::{StreamClass, StreamDecl, StreamOutput};

mod triggers;
pub(in crate::model) use triggers::has_fill_group;
pub use triggers::{MAX_TRIGGER_ROWS, TriggerRow, TriggersDevice, fill_messages};

/// The parameter key Device On answers under in the parameter seam: every device's first
/// parameter, an address-less on/off toggle with one argument, `DEVICE_ON_FIELD` (as Live lists
/// Device On as parameter 0). Reserved, so no entry may take it.
pub const DEVICE_ON: &str = "device_on";

/// The key of Device On's one argument, as every one-argument parameter a kind keeps itself
/// names its own.
pub const DEVICE_ON_FIELD: &str = "value";

/// The parameter key a Surface's path variables answer under in the parameter seam: one
/// address-less parameter whose arguments are the variables, keyed by each variable's key.
/// Reserved, so no entry may take it (decided 2026-12-09, as `device_on` is).
pub const TARGET_PATH: &str = "target_path";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub id: DeviceId,
    pub name: String,
    /// LOM "Device On": the stored switch. An envelope or a hand may drive it during playback
    /// (`DEVICE_ON`); the scheduler samples what is in force at each send's beat, and a device
    /// that is off then sends nothing.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub active: bool,
    /// Saved view state; older sets open on the generated controls.
    #[serde(default, skip_serializing_if = "is_false")]
    pub expanded: bool,
    pub kind: DeviceKind,
}

fn is_false(value: &bool) -> bool {
    !*value
}

pub(super) fn yes() -> bool {
    true
}
pub(super) fn is_true(value: &bool) -> bool {
    *value
}

/// What a new Control Surface is called, in the Browser and as its default name (decided
/// 2026-12-21; "Surface" for short in running text).
pub const SURFACE_NAME: &str = "Control Surface";

/// What formats up to 28 named a new Control Surface, and its definition, when the device was
/// called a Surface. Reading an older set renames a device or definition that still holds exactly
/// this name; a name the user typed stays.
pub const OLD_SURFACE_NAME: &str = "Target";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DeviceKind {
    /// A Control Surface: controls over a definition's events and parameters, pointed at its
    /// Target Path. Stored as `Surface` from format 29 (renamed 2026-12-21); the frozen readers
    /// read the `Target` that formats 24 to 28 wrote.
    Surface(SurfaceDevice),
    /// Shows the OSC its track sends; a Processor with no parameters (`model/device/monitor.rs`).
    Monitor(MonitorDevice),
    /// A Generator that moves points and sends a stream of its own (`model/device/particles.rs`).
    Particles(Box<ParticlesDevice>),
    /// The track's own list of whole OSC messages, each fired by a hit, a hand or a mapping
    /// (`model/device/triggers.rs`).
    Triggers(TriggersDevice),
    /// A Processor that drops repeats (`model/device/delivery.rs`; format 32).
    Delivery(DeliveryDevice),
    /// A Processor that moves numbers from one range to another (`model/device/remap.rs`;
    /// format 32).
    Remap(RemapDevice),
    /// A Modulator that moves numbers around what sets them (`model/device/lfo.rs`; format 34).
    Lfo(LfoDevice),
    /// A test-only kind that proves the parameter seam (`model/device/probe.rs`).
    #[cfg(feature = "test-kinds")]
    Probe(ProbeDevice),
    /// A test-only generator that proves the generator contract (`model/device/pulse.rs`).
    #[cfg(feature = "test-kinds")]
    Pulse(PulseDevice),
}

/// What a device does to its track's stream, read left to right: a source adds messages of its
/// own, a processor looks at and changes what reaches it, and a modulator moves controls, wherever they
/// are, and touches no message. A role only describes: it gives
/// the Browser its headings and an unplaced add its landing place (`Track::default_index`), and
/// sets no order, since any device may sit in any gap (decided 2026-12-21).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceRole {
    Source,
    Processor,
    Modulator,
}

impl DeviceRole {
    /// Every role, in the order a list of devices shows their headings.
    pub const ALL: &'static [DeviceRole] = &[Self::Source, Self::Processor, Self::Modulator];

    /// The heading a list of devices shows over this role's members.
    pub fn name(self) -> &'static str {
        match self {
            Self::Source => "Sources",
            Self::Processor => "Processors",
            Self::Modulator => "Modulators",
        }
    }
}

/// A gap in a track's chain that a drop or a move names: before a device, or at the right end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChainGap {
    Before(DeviceId),
    End,
}

impl ChainGap {
    /// The gap before `before`, or the end when None.
    pub fn before(before: Option<DeviceId>) -> Self {
        before.map_or(Self::End, Self::Before)
    }

    /// The device this gap sits before; None at the end.
    pub fn device(self) -> Option<DeviceId> {
        match self {
            Self::Before(id) => Some(id),
            Self::End => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceCapabilities {
    pub role: DeviceRole,
    /// Its messages come from clips, so it sits only on a track that holds them: Groups,
    /// Outputs and Main refuse it.
    pub needs_clips: bool,
    pub has_events: bool,
    pub has_parameters: bool,
    pub user_defined: bool,
}

impl Device {
    /// A fresh, active, expanded device of `kind`, named as the kind names itself.
    pub fn new(id: DeviceId, kind: DeviceKind) -> Self {
        Self {
            id,
            name: kind.default_name().into(),
            active: true,
            expanded: true,
            kind,
        }
    }

    /// The path variables it holds: a Surface's, or the one in a Remap's Send As.
    pub fn path_variables(&self) -> &[PathVariable] {
        match &self.kind {
            DeviceKind::Surface(surface) => &surface.variables,
            DeviceKind::Remap(remap) => remap.variable.as_slice(),
            _ => &[],
        }
    }

    /// Device On as a parameter (`DEVICE_ON`), which every kind answers, generators included
    /// (decided 2026-12-11): one Bool toggle, 0 off and 1 on, with no address, so it sends nothing
    /// itself and gates what the device sends. A generator's stream reads it as playback has it.
    pub fn device_on_parameter(&self) -> ParameterInfo<'static> {
        let spec = ParameterSpec {
            name: Cow::Borrowed("Device On"),
            min: 0.0,
            max: 1.0,
            default: 1.0,
            kind: ParameterKind::Enum(&["Off", "On"]),
            unit: Unit::None,
        };
        ParameterInfo {
            key: ParameterKey(DEVICE_ON.into()),
            name: Cow::Borrowed("Device On"),
            fields: vec![FieldInfo {
                key: Cow::Owned(FieldKey(DEVICE_ON_FIELD.into())),
                name: Cow::Borrowed("Device On"),
                spec: Cow::Owned(spec),
                value: if self.active { 1.0 } else { 0.0 },
                value_type: FieldType::Bool,
                control: Control::Toggle,
                options: Cow::Borrowed(&[]),
                alpha: true,
                threshold: 0.0,
                axis: Axis::Discrete,
                variable: None,
            }],
            output: Cow::Owned(ParameterOutput::default()),
            mapping: None,
            enabled: true,
            spans: Vec::new(),
        }
    }

    /// The Particles device's stored shape, or None for any other kind.
    pub fn particles(&self) -> Option<&ParticlesDevice> {
        match &self.kind {
            DeviceKind::Particles(particles) => Some(particles),
            _ => None,
        }
    }
}

impl DeviceKind {
    /// The one match a new kind must answer for its parameters ("which parameters do you have,
    /// and where do their values live?"). Everything that lists, resolves, sets or addresses a
    /// parameter reaches a kind through here, so a kind fails to compile until it answers. A
    /// Surface's parameters come from its definition in the project's registry, so it answers
    /// with its instance and `DeviceHost` resolves it.
    pub fn parameters(&self) -> KindParameters<'_> {
        match self {
            Self::Surface(surface) => KindParameters::Surface(surface),
            Self::Monitor(monitor) => KindParameters::Own(monitor),
            Self::Particles(particles) => KindParameters::Own(particles.as_ref()),
            Self::Triggers(triggers) => KindParameters::Own(triggers),
            Self::Delivery(delivery) => KindParameters::Own(delivery),
            Self::Remap(remap) => KindParameters::Own(remap),
            Self::Lfo(lfo) => KindParameters::Own(lfo),
            #[cfg(feature = "test-kinds")]
            Self::Probe(probe) => KindParameters::Own(probe),
            #[cfg(feature = "test-kinds")]
            Self::Pulse(pulse) => KindParameters::Own(pulse),
        }
    }

    pub fn parameters_mut(&mut self) -> KindParametersMut<'_> {
        match self {
            Self::Surface(surface) => KindParametersMut::Surface(surface),
            Self::Monitor(monitor) => KindParametersMut::Own(monitor),
            Self::Particles(particles) => KindParametersMut::Own(particles.as_mut()),
            Self::Triggers(triggers) => KindParametersMut::Own(triggers),
            Self::Delivery(delivery) => KindParametersMut::Own(delivery),
            Self::Remap(remap) => KindParametersMut::Own(remap),
            Self::Lfo(lfo) => KindParametersMut::Own(lfo),
            #[cfg(feature = "test-kinds")]
            Self::Probe(probe) => KindParametersMut::Own(probe),
            #[cfg(feature = "test-kinds")]
            Self::Pulse(pulse) => KindParametersMut::Own(pulse),
        }
    }

    /// Whether `other` differs from this in nothing but its parameter values. A generator is
    /// rebuilt only when this is false: the values reach it through the value snapshot, so a
    /// parameter edit never rebuilds it. A kind that doesn't keep its values apart compares whole.
    pub fn same_settings(&self, other: &DeviceKind) -> bool {
        match (self, other) {
            (Self::Particles(a), Self::Particles(b)) => a.settings == b.settings,
            // Level is its one parameter.
            #[cfg(feature = "test-kinds")]
            (Self::Pulse(a), Self::Pulse(b)) => a.seed == b.seed,
            _ => self == other,
        }
    }

    /// The stream a generating kind declares it sends; None for a kind that generates nothing.
    /// Like `parameters`, an exhaustive match a new kind must answer. It reads the stored device
    /// alone, so routes, faces and lanes never wait on a generator having run.
    pub fn stream(&self) -> Option<StreamDecl> {
        match self {
            Self::Surface(_)
            | Self::Monitor(_)
            | Self::Triggers(_)
            | Self::Delivery(_)
            | Self::Remap(_)
            | Self::Lfo(_) => None,
            Self::Particles(particles) => Some(particles.stream()),
            #[cfg(feature = "test-kinds")]
            Self::Probe(_) => None,
            #[cfg(feature = "test-kinds")]
            Self::Pulse(pulse) => Some(pulse.stream()),
        }
    }

    /// What the kind is and answers for. `has_events` is derived from the kind's answer to
    /// `event_host`, so the two can't disagree.
    pub fn capabilities(&self) -> DeviceCapabilities {
        let (role, needs_clips, has_parameters, user_defined) = match self {
            Self::Surface(_) => (DeviceRole::Source, true, true, true),
            Self::Monitor(_) => (DeviceRole::Processor, false, false, false),
            Self::Particles(_) => (DeviceRole::Source, true, true, false),
            // Sends OSC that clips play, as a Surface does; Device On is its one parameter.
            Self::Triggers(_) => (DeviceRole::Source, true, false, true),
            // They act on what reaches them, whatever sent it, so any chain takes them.
            Self::Delivery(_) | Self::Remap(_) => (DeviceRole::Processor, false, true, false),
            // It reaches any control from any chain, clips or none.
            Self::Lfo(_) => (DeviceRole::Modulator, false, true, false),
            #[cfg(feature = "test-kinds")]
            Self::Probe(_) => (DeviceRole::Processor, false, true, false),
            #[cfg(feature = "test-kinds")]
            Self::Pulse(_) => (DeviceRole::Source, true, true, false),
        };
        DeviceCapabilities {
            role,
            needs_clips,
            has_events: self.has_events(),
            has_parameters,
            user_defined,
        }
    }

    /// Whether a device of this kind can be saved as a preset (decided 2026-12-21). A Monitor
    /// holds only a view and a filter, nothing worth a name of its own, and what an LFO holds beside its
    /// rate is which of this set's controls it moves.
    pub fn has_presets(&self) -> bool {
        match self {
            Self::Surface(_) | Self::Particles(_) | Self::Triggers(_) | Self::Remap(_) => true,
            Self::Monitor(_) | Self::Delivery(_) | Self::Lfo(_) => false,
            #[cfg(feature = "test-kinds")]
            Self::Probe(_) | Self::Pulse(_) => false,
        }
    }

    pub fn default_name(&self) -> &'static str {
        match self {
            Self::Surface(_) => SURFACE_NAME,
            Self::Monitor(_) => "Monitor",
            Self::Particles(_) => "Particles",
            Self::Triggers(_) => "Triggers",
            Self::Delivery(_) => "Delivery",
            Self::Remap(_) => "Remap",
            Self::Lfo(_) => "LFO",
            #[cfg(feature = "test-kinds")]
            Self::Probe(_) => "Probe",
            #[cfg(feature = "test-kinds")]
            Self::Pulse(_) => "Pulse",
        }
    }
}

/// How a kind answers for its parameters: a Surface through its definition, any other kind
/// from what it stores itself.
pub enum KindParameters<'a> {
    Surface(&'a SurfaceDevice),
    Own(&'a dyn ParameterHost),
}

pub enum KindParametersMut<'a> {
    Surface(&'a mut SurfaceDevice),
    Own(&'a mut dyn ParameterHost),
}

impl Device {
    /// Store values the caller has already checked against the parameter's specs.
    pub(crate) fn set_values(&mut self, key: &ParameterKey, checked: &[(FieldKey, f64)]) {
        if key.0 == DEVICE_ON {
            if let Some((_, value)) = checked.iter().find(|(f, _)| f.0 == DEVICE_ON_FIELD) {
                self.active = *value >= 0.5;
            }
            return;
        }
        match self.kind.parameters_mut() {
            KindParametersMut::Surface(surface) => surface.set_values(key, checked),
            KindParametersMut::Own(host) => host.set_values(key, checked),
        }
    }

    #[cfg(feature = "test-kinds")]
    pub(crate) fn output_mut(&mut self, key: &ParameterKey) -> Option<&mut ParameterOutput> {
        match self.kind.parameters_mut() {
            KindParametersMut::Surface(_) => None,
            KindParametersMut::Own(host) => host.output_mut(key),
        }
    }
}

/// The browser's catalogue key for a device kind: a data-free, `Copy` name for "add one of
/// these", carried by `ProjectEdit::AddDevice` and the browser's selection and drag state.
/// `DeviceKind` holds a definition, so it can't serve as that key; `kind()` is the one place
/// that turns a key into a kind, and `Device::new` the one that builds the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewDevice {
    Surface,
    Triggers,
    Monitor,
    Particles,
    Delivery,
    Remap,
    Lfo,
}
impl NewDevice {
    /// Every kind a Browser can add, in the order the Browser lists them within a role. A new
    /// kind adds one line here; its role and name come from the kind itself, so the Browser's
    /// divider for a new role appears with no other change.
    pub const ALL: &'static [NewDevice] = &[
        Self::Surface,
        Self::Triggers,
        Self::Particles,
        Self::Remap,
        Self::Delivery,
        Self::Monitor,
        Self::Lfo,
    ];

    pub fn role(self) -> DeviceRole {
        self.kind().capabilities().role
    }

    pub fn name(self) -> &'static str {
        self.kind().default_name()
    }

    /// The kind's shape, for its role, placement and name. A Surface's names no definition yet:
    /// `build` gives it one.
    pub fn kind(self) -> DeviceKind {
        match self {
            Self::Surface => DeviceKind::Surface(SurfaceDevice::new(DefinitionId(0))),
            Self::Triggers => DeviceKind::Triggers(TriggersDevice::default()),
            Self::Delivery => DeviceKind::Delivery(DeliveryDevice::default()),
            Self::Monitor => DeviceKind::Monitor(MonitorDevice::default()),
            Self::Particles => DeviceKind::Particles(Box::default()),
            Self::Remap => DeviceKind::Remap(RemapDevice::default()),
            Self::Lfo => DeviceKind::Lfo(LfoDevice::default()),
        }
    }

    /// A new device of this kind. A Surface gets a fresh, empty definition of its own in
    /// `definitions`, named after the device, as a hand-typed Surface has always been its own.
    pub fn build(self, id: DeviceId, definitions: &mut Definitions) -> Device {
        let mut device = Device::new(id, self.kind());
        if let Some(instance) = device.kind.surface_mut() {
            instance.definition =
                definitions.add(DefinitionData::new(DefinitionId(0), &device.name));
        }
        device
    }
}

/// The highest device id a set has given out, held or not. Bookkeeping, as the counter of
/// `Definitions` is: never stored, and equal to any other. A loaded set starts after the highest
/// id it holds.
#[derive(Clone, Copy, Debug, Default)]
pub struct IssuedDevices(u64);

impl PartialEq for IssuedDevices {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Project {
    /// The id for a new device: after the highest held and the highest ever given out here, so
    /// that a device that went doesn't free its id. A copied clip still names the device it played.
    pub fn next_device_id(&self) -> DeviceId {
        DeviceId(
            self.tracks
                .iter()
                .chain(&self.outputs)
                .chain([&self.main])
                .flat_map(|track| &track.devices)
                .map(|device| device.id.0)
                .max()
                .unwrap_or(0)
                .max(self.issued_devices.0)
                + 1,
        )
    }

    /// Take the next device id after those `other` has given out too: the set before an edit, or
    /// the one an undo or a redo replaces.
    pub(crate) fn skip_issued_devices(&mut self, other: &Project) {
        let issued = other.next_device_id().0 - 1;
        self.issued_devices.0 = self.issued_devices.0.max(issued);
    }

    pub fn device(&self, id: DeviceId) -> Option<(&Track, &Device)> {
        self.tracks
            .iter()
            .chain(&self.outputs)
            .chain([&self.main])
            .find_map(|track| track.device(id).map(|device| (track, device)))
    }

    /// The track that holds a device, for writing, beside the registry: a Surface edit needs
    /// both. Takes mutable access to that one track only.
    pub fn device_owner_mut(&mut self, id: DeviceId) -> Option<(&mut Track, &mut Definitions)> {
        let Project {
            tracks,
            outputs,
            main,
            definitions,
            ..
        } = self;
        let track = tracks
            .iter_mut()
            .chain(outputs.iter_mut())
            .chain([main])
            .find(|track| track.device(id).is_some())?;
        Some((track, definitions))
    }

    /// Mutable access copies only the strip that holds the device: the search reads, since
    /// `&mut` on a shared track copies it (`Track` is shared until mutated).
    pub fn device_mut(&mut self, id: DeviceId) -> Option<&mut Device> {
        self.tracks
            .iter_mut()
            .chain(&mut self.outputs)
            .chain([&mut self.main])
            .find(|track| track.device(id).is_some())?
            .device_mut(id)
    }
}

impl Track {
    pub fn device(&self, id: DeviceId) -> Option<&Device> {
        self.devices.iter().find(|device| device.id == id)
    }

    pub fn device_mut(&mut self, id: DeviceId) -> Option<&mut Device> {
        self.devices.iter_mut().find(|device| device.id == id)
    }

    /// The Surface *definition* of an argument: the device, parameter and field a definition edit
    /// (conforming envelopes, rehoming lanes) rewrites. None for anything that doesn't
    /// resolve on this track. Whether an argument exists, and its spec, axis and value, are
    /// asked through `Track::host`, whatever the device kind.
    pub fn argument<'a>(
        &'a self,
        definitions: &'a Definitions,
        reference: &ArgumentRef,
    ) -> Option<(&'a Device, &'a ParameterDef, &'a FieldDef)> {
        let (device, parameter) = self.argument_parameter(definitions, reference)?;
        Some((device, parameter, parameter.field(&reference.field)?))
    }

    /// `argument` without the field: the Surface definition of the parameter the reference names,
    /// for callers that carry a parameter whose field may be gone.
    pub fn argument_parameter<'a>(
        &'a self,
        definitions: &'a Definitions,
        reference: &ArgumentRef,
    ) -> Option<(&'a Device, &'a ParameterDef)> {
        let DeviceRef::Chain(id) = reference.device;
        let device = self.device(id)?;
        Some((
            device,
            device
                .surface_view(definitions)?
                .parameter(&reference.parameter)?,
        ))
    }

    pub fn device_index(&self, id: DeviceId) -> Option<usize> {
        self.devices.iter().position(|device| device.id == id)
    }

    /// Where a device of `role` goes: in the gap `at` names, taken as given, or with no gap
    /// chosen where `default_index` places it. A gap before a device not on this chain is the
    /// end; edits refuse one first.
    pub fn insert_index(&self, role: DeviceRole, at: Option<ChainGap>) -> usize {
        match at {
            Some(gap) => self.gap_index(gap),
            None => self.default_index(role),
        }
    }

    /// The index a device dropped in `gap` takes.
    pub fn gap_index(&self, gap: ChainGap) -> usize {
        gap.device()
            .and_then(|id| self.device_index(id))
            .unwrap_or(self.devices.len())
    }

    /// Where a device added with no gap chosen lands (a double-click in the Browser, a drop on a
    /// header, a path typed in a clip, an import): a source after the last source, anything else
    /// at the end (decided 2026-12-21). So a Monitor at the end keeps every source in its sight,
    /// and a chain built only by such adds keeps the order it had before free order. A default,
    /// not a rule: every other gap stays open to a drop.
    pub fn default_index(&self, role: DeviceRole) -> usize {
        match role {
            DeviceRole::Source => self
                .devices
                .iter()
                .rposition(|d| d.kind.capabilities().role == DeviceRole::Source)
                .map_or(0, |last| last + 1),
            DeviceRole::Processor | DeviceRole::Modulator => self.devices.len(),
        }
    }

    /// The chain's placement, and each device's own settings. Any order is valid (decided
    /// 2026-12-21). A Surface's instance is
    /// checked against its definition here (Target Path, values); the definition itself once,
    /// with the registry.
    pub(super) fn validate_devices_with(
        &self,
        definitions: &Definitions,
        address: fn(&str) -> ModelResult,
    ) -> ModelResult {
        for device in &self.devices {
            if !self.capabilities().accepts_device(&device.kind) {
                return Err(ModelError(device_refusal(&device.kind)));
            }
            if let Some(instance) = device.kind.surface() {
                let definition = definitions.get(instance.definition).ok_or_else(|| {
                    ModelError("a Surface uses a definition the set doesn't have".into())
                })?;
                instance.validate_path(address)?;
                instance.values.validate(definition)?;
                instance.validate_argument_variables(definition)?;
            }
            if let DeviceKind::Particles(particles) = &device.kind {
                // Checked here, where the track is known, so the refusal can name it.
                let settings = &particles.settings;
                for template in [
                    Some(&settings.update),
                    settings.start.as_ref(),
                    settings.end.as_ref(),
                ]
                .into_iter()
                .flatten()
                {
                    refuse_braces(template.address.text(), || {
                        format!(
                            "the address of Particles message {:?} on track {:?}",
                            template.address.text(),
                            self.name
                        )
                    })?;
                }
                particles.validate_with(address)?;
            }
            match &device.kind {
                DeviceKind::Triggers(triggers) => {
                    triggers.validate_with(address, &device.name)?;
                }
                DeviceKind::Delivery(delivery) => delivery.validate()?,
                DeviceKind::Remap(remap) => remap.validate()?,
                DeviceKind::Lfo(lfo) => lfo.validate()?,
                _ => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
