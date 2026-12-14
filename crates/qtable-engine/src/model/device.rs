//! Stored device chains (LOM `Track.devices`).
use super::*;
use std::borrow::Cow;

#[cfg(feature = "test-kinds")]
mod probe;
#[cfg(feature = "test-kinds")]
pub use probe::{
    LEVEL as PROBE_LEVEL, ProbeDevice, UNIT_LEVEL as PROBE_UNIT_LEVEL, mode_options, probe_id,
};

#[cfg(feature = "test-kinds")]
mod pulse;
#[cfg(feature = "test-kinds")]
pub use pulse::{PULSE_BEAT_OUTPUT, PULSE_LEVEL, PULSE_LEVEL_OUTPUT, PulseDevice};

mod monitor;
pub use monitor::{MonitorDevice, MonitorView};

mod particles;
pub use particles::{
    DATAGRAM_LIMIT, MAX_CONSTANT_TEXT, MAX_FRAME_POINT_ARGUMENTS, MAX_POINTS,
    MAX_TEMPLATE_ARGUMENTS, MAX_UNITS_LABEL, MessageTemplate, ParticleBounds, ParticleEdges,
    ParticleForm, ParticleMotion, ParticleOutput, ParticleParameter, ParticleValues,
    ParticlesDevice, ParticlesSettings, PointField, TemplateArgument,
};

mod stream;
pub use stream::{StreamClass, StreamDecl, StreamOutput};

/// The parameter key Device On answers under in the parameter seam: every device's first
/// parameter, an address-less on/off toggle with one argument, `DEVICE_ON_FIELD` (as Live lists
/// Device On as parameter 0). Reserved, so no entry may take it.
pub const DEVICE_ON: &str = "device_on";

/// The key of Device On's one argument, as every one-argument parameter a kind keeps itself
/// names its own.
pub const DEVICE_ON_FIELD: &str = "value";

/// The parameter key a Target's path variables answer under in the parameter seam: one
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

fn yes() -> bool {
    true
}
fn is_true(value: &bool) -> bool {
    *value
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DeviceKind {
    Target(TargetDevice),
    /// Shows the OSC its track sends; a Processor with no parameters (`model/device/monitor.rs`).
    Monitor(MonitorDevice),
    /// A Generator that moves points and sends a stream of its own (`model/device/particles.rs`).
    Particles(Box<ParticlesDevice>),
    /// A test-only kind that proves the parameter seam (`model/device/probe.rs`).
    #[cfg(feature = "test-kinds")]
    Probe(ProbeDevice),
    /// A test-only generator that proves the generator contract (`model/device/pulse.rs`).
    #[cfg(feature = "test-kinds")]
    Pulse(PulseDevice),
}

/// Left-to-right value-flow order of a track's chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeviceCategory {
    Control,
    Generator,
    Modulator,
    Target,
    Processor,
}

impl DeviceCategory {
    /// The heading a list of devices shows over this category's members.
    pub fn name(self) -> &'static str {
        match self {
            Self::Control => "Controls",
            Self::Generator => "Generators",
            Self::Modulator => "Modulators",
            Self::Target => "Targets",
            Self::Processor => "Processors",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceCapabilities {
    pub category: DeviceCategory,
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
                threshold: 0.0,
                axis: Axis::Discrete,
            }],
            output: Cow::Owned(ParameterOutput::default()),
            mapping: None,
            enabled: true,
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
    /// Target's parameters come from its definition in the project's registry, so it answers
    /// with its instance and `DeviceHost` resolves it.
    pub fn parameters(&self) -> KindParameters<'_> {
        match self {
            Self::Target(target) => KindParameters::Target(target),
            Self::Monitor(monitor) => KindParameters::Own(monitor),
            Self::Particles(particles) => KindParameters::Own(particles.as_ref()),
            #[cfg(feature = "test-kinds")]
            Self::Probe(probe) => KindParameters::Own(probe),
            #[cfg(feature = "test-kinds")]
            Self::Pulse(pulse) => KindParameters::Own(pulse),
        }
    }

    pub fn parameters_mut(&mut self) -> KindParametersMut<'_> {
        match self {
            Self::Target(target) => KindParametersMut::Target(target),
            Self::Monitor(monitor) => KindParametersMut::Own(monitor),
            Self::Particles(particles) => KindParametersMut::Own(particles.as_mut()),
            #[cfg(feature = "test-kinds")]
            Self::Probe(probe) => KindParametersMut::Own(probe),
            #[cfg(feature = "test-kinds")]
            Self::Pulse(pulse) => KindParametersMut::Own(pulse),
        }
    }

    /// The events this kind defines, in definition order; none for a kind without
    /// `has_events`. Like `parameters`, an exhaustive match a new kind must answer; a Target's
    /// come from its definition.
    pub fn events<'a>(&'a self, definitions: &'a Definitions) -> &'a [EventDef] {
        match self {
            Self::Target(target) => definitions
                .get(target.definition)
                .map_or(&[], |d| d.events.as_slice()),
            Self::Monitor(_) | Self::Particles(_) => &[],
            #[cfg(feature = "test-kinds")]
            Self::Probe(_) | Self::Pulse(_) => &[],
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
            Self::Target(_) | Self::Monitor(_) => None,
            Self::Particles(particles) => Some(particles.stream()),
            #[cfg(feature = "test-kinds")]
            Self::Probe(_) => None,
            #[cfg(feature = "test-kinds")]
            Self::Pulse(pulse) => Some(pulse.stream()),
        }
    }

    pub fn capabilities(&self) -> DeviceCapabilities {
        match self {
            Self::Target(_) => DeviceCapabilities {
                category: DeviceCategory::Target,
                has_events: true,
                has_parameters: true,
                user_defined: true,
            },
            Self::Monitor(_) => DeviceCapabilities {
                category: DeviceCategory::Processor,
                has_events: false,
                has_parameters: false,
                user_defined: false,
            },
            Self::Particles(_) => DeviceCapabilities {
                category: DeviceCategory::Generator,
                has_events: false,
                has_parameters: true,
                user_defined: false,
            },
            #[cfg(feature = "test-kinds")]
            Self::Probe(_) => DeviceCapabilities {
                category: DeviceCategory::Processor,
                has_events: false,
                has_parameters: true,
                user_defined: false,
            },
            #[cfg(feature = "test-kinds")]
            Self::Pulse(_) => DeviceCapabilities {
                category: DeviceCategory::Generator,
                has_events: false,
                has_parameters: true,
                user_defined: false,
            },
        }
    }

    pub fn default_name(&self) -> &'static str {
        match self {
            Self::Target(_) => "Target",
            Self::Monitor(_) => "Monitor",
            Self::Particles(_) => "Particles",
            #[cfg(feature = "test-kinds")]
            Self::Probe(_) => "Probe",
            #[cfg(feature = "test-kinds")]
            Self::Pulse(_) => "Pulse",
        }
    }
}

/// How a kind answers for its parameters: a Target through its definition, any other kind
/// from what it stores itself.
pub enum KindParameters<'a> {
    Target(&'a TargetDevice),
    Own(&'a dyn ParameterHost),
}

pub enum KindParametersMut<'a> {
    Target(&'a mut TargetDevice),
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
            KindParametersMut::Target(target) => target.set_values(key, checked),
            KindParametersMut::Own(host) => host.set_values(key, checked),
        }
    }

    #[cfg(feature = "test-kinds")]
    pub(crate) fn output_mut(&mut self, key: &ParameterKey) -> Option<&mut ParameterOutput> {
        match self.kind.parameters_mut() {
            KindParametersMut::Target(_) => None,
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
    Target,
    Monitor,
    Particles,
}
impl NewDevice {
    /// Every kind a Browser can add, in the order the Browser lists them within a category. A
    /// new kind adds one line here; its category and name come from the kind itself, so the
    /// Browser's divider for a new category appears with no other change.
    pub const ALL: &'static [NewDevice] = &[Self::Target, Self::Particles, Self::Monitor];

    pub fn category(self) -> DeviceCategory {
        self.kind().capabilities().category
    }

    pub fn name(self) -> &'static str {
        self.kind().default_name()
    }

    /// The kind's shape, for its category and name. A Target's names no definition yet:
    /// `build` gives it one.
    pub fn kind(self) -> DeviceKind {
        match self {
            Self::Target => DeviceKind::Target(TargetDevice::new(DefinitionId(0))),
            Self::Monitor => DeviceKind::Monitor(MonitorDevice::default()),
            Self::Particles => DeviceKind::Particles(Box::default()),
        }
    }

    /// A new device of this kind. A Target gets a fresh, empty definition of its own in
    /// `definitions`, named after the device, as a hand-typed Target has always been its own.
    pub fn build(self, id: DeviceId, definitions: &mut Definitions) -> Device {
        let mut device = Device::new(id, self.kind());
        if let Some(instance) = device.kind.target_mut() {
            instance.definition =
                definitions.add(DefinitionData::new(DefinitionId(0), &device.name));
        }
        device
    }
}

impl Project {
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
                + 1,
        )
    }

    pub fn device(&self, id: DeviceId) -> Option<(&Track, &Device)> {
        self.tracks
            .iter()
            .chain(&self.outputs)
            .chain([&self.main])
            .find_map(|track| track.device(id).map(|device| (track, device)))
    }

    /// The track that holds a device, for writing, beside the registry: a Target edit needs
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

    /// The Target *definition* of an argument: the device, parameter and field a definition edit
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

    /// `argument` without the field: the Target definition of the parameter the reference names,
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
                .target_view(definitions)?
                .parameter(&reference.parameter)?,
        ))
    }

    pub fn device_index(&self, id: DeviceId) -> Option<usize> {
        self.devices.iter().position(|device| device.id == id)
    }

    /// Clamp a requested position into the category's run. None appends to the run.
    pub fn insert_index(&self, category: DeviceCategory, before: Option<DeviceId>) -> usize {
        let start = self
            .devices
            .partition_point(|d| d.kind.capabilities().category < category);
        let end = self
            .devices
            .partition_point(|d| d.kind.capabilities().category <= category);
        before
            .and_then(|id| self.device_index(id))
            .unwrap_or(end)
            .clamp(start, end)
    }

    /// Every event the chain's devices define, in chain order.
    pub fn event_refs<'a>(
        &'a self,
        definitions: &'a Definitions,
    ) -> impl Iterator<Item = EventRef> + 'a {
        self.devices.iter().flat_map(move |device| {
            device
                .kind
                .events(definitions)
                .iter()
                .map(|event| EventRef {
                    device: device.id,
                    key: event.key.clone(),
                })
        })
    }

    /// The chain's order and placement, and each device's own settings. A Target's instance is
    /// checked against its definition here (Target Path, values); the definition itself once,
    /// with the registry.
    pub(super) fn validate_devices_with(
        &self,
        definitions: &Definitions,
        address: fn(&str) -> ModelResult,
    ) -> ModelResult {
        require(
            self.devices.windows(2).all(|pair| {
                pair[0].kind.capabilities().category <= pair[1].kind.capabilities().category
            }),
            "device chain must be in category order",
        )?;
        for device in &self.devices {
            require(
                self.capabilities()
                    .accepts_device(device.kind.capabilities().category),
                device_refusal(device.kind.capabilities().category),
            )?;
            if let Some(instance) = device.kind.target() {
                let definition = definitions.get(instance.definition).ok_or_else(|| {
                    ModelError("a Target uses a definition the set doesn't have".into())
                })?;
                instance.validate_path(address)?;
                instance.values.validate(definition)?;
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
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
