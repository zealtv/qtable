//! Stored device chains (LOM `Track.devices`).
use super::*;

#[cfg(feature = "test-kinds")]
mod probe;
#[cfg(feature = "test-kinds")]
pub use probe::{
    LEVEL as PROBE_LEVEL, ProbeDevice, UNIT_LEVEL as PROBE_UNIT_LEVEL, mode_options, probe_id,
};

mod monitor;
pub use monitor::{MonitorDevice, MonitorView};

pub const DEVICE_ON: &str = "device_on";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub id: DeviceId,
    pub name: String,
    /// LOM "Device On". An inactive device sends nothing.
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
    /// A test-only kind that proves the parameter seam (`model/device/probe.rs`).
    #[cfg(feature = "test-kinds")]
    Probe(ProbeDevice),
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

    /// The Target definition, or None for any other kind.
    pub fn target(&self) -> Option<&TargetDevice> {
        self.kind.target()
    }

    pub fn target_mut(&mut self) -> Option<&mut TargetDevice> {
        self.kind.target_mut()
    }
}

impl DeviceKind {
    /// The Target definition, or None for any other kind. The match stays exhaustive, so a
    /// new kind fails to compile here until it says what it answers.
    pub fn target(&self) -> Option<&TargetDevice> {
        match self {
            Self::Target(target) => Some(target),
            Self::Monitor(_) => None,
            #[cfg(feature = "test-kinds")]
            Self::Probe(_) => None,
        }
    }

    pub fn target_mut(&mut self) -> Option<&mut TargetDevice> {
        match self {
            Self::Target(target) => Some(target),
            Self::Monitor(_) => None,
            #[cfg(feature = "test-kinds")]
            Self::Probe(_) => None,
        }
    }

    /// The one match a new kind must answer for its parameters ("which parameters do you have,
    /// and where do their values live?"). Everything that lists, resolves, sets or addresses a
    /// parameter reaches a kind through here, so a kind fails to compile until it answers.
    pub fn parameters(&self) -> &dyn ParameterHost {
        match self {
            Self::Target(target) => target,
            Self::Monitor(monitor) => monitor,
            #[cfg(feature = "test-kinds")]
            Self::Probe(probe) => probe,
        }
    }

    pub fn parameters_mut(&mut self) -> &mut dyn ParameterHost {
        match self {
            Self::Target(target) => target,
            Self::Monitor(monitor) => monitor,
            #[cfg(feature = "test-kinds")]
            Self::Probe(probe) => probe,
        }
    }

    /// The events this kind defines, in definition order; none for a kind without
    /// `has_events`. Like `parameters`, an exhaustive match a new kind must answer.
    pub fn events(&self) -> &[EventDef] {
        match self {
            Self::Target(target) => &target.events,
            Self::Monitor(_) => &[],
            #[cfg(feature = "test-kinds")]
            Self::Probe(_) => &[],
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
            #[cfg(feature = "test-kinds")]
            Self::Probe(_) => DeviceCapabilities {
                category: DeviceCategory::Processor,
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
            #[cfg(feature = "test-kinds")]
            Self::Probe(_) => "Probe",
        }
    }
}

/// A chain device answers for its kind's parameters, adding what only the device holds: Device
/// On. An inactive device's parameters are disabled, so they send nothing.
impl ParameterHost for Device {
    fn host_name(&self) -> std::borrow::Cow<'_, str> {
        (&self.name).into()
    }
    fn parameters(&self) -> Vec<ParameterInfo<'_>> {
        let mut parameters = self.kind.parameters().parameters();
        parameters.iter_mut().for_each(|p| self.apply_device_on(p));
        parameters
    }
    fn parameter(&self, key: &ParameterKey) -> Option<ParameterInfo<'_>> {
        let mut parameter = self.kind.parameters().parameter(key)?;
        self.apply_device_on(&mut parameter);
        Some(parameter)
    }
    fn set_values(&mut self, key: &ParameterKey, checked: &[(FieldKey, f64)]) {
        self.kind.parameters_mut().set_values(key, checked);
    }
    #[cfg(feature = "test-kinds")]
    fn output_mut(&mut self, key: &ParameterKey) -> Option<&mut ParameterOutput> {
        self.kind.parameters_mut().output_mut(key)
    }
    fn address_piece(&self, key: &ParameterKey) -> Option<OscAddress> {
        self.kind.parameters().address_piece(key)
    }
}
impl Device {
    fn apply_device_on(&self, parameter: &mut ParameterInfo<'_>) {
        parameter.enabled = self.active;
        parameter.output.to_mut().enabled = self.active;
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
}
impl NewDevice {
    /// Every kind a Browser can add, in the order the Browser lists them within a category. A
    /// new kind adds one line here; its category and name come from the kind itself, so the
    /// Browser's divider for a new category appears with no other change.
    pub const ALL: &'static [NewDevice] = &[Self::Target, Self::Monitor];

    pub fn category(self) -> DeviceCategory {
        self.kind().capabilities().category
    }

    pub fn name(self) -> &'static str {
        self.kind().default_name()
    }

    pub fn kind(self) -> DeviceKind {
        match self {
            Self::Target => DeviceKind::Target(TargetDevice::default()),
            Self::Monitor => DeviceKind::Monitor(MonitorDevice::default()),
        }
    }

    pub fn build(self, id: DeviceId) -> Device {
        Device::new(id, self.kind())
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

    pub fn device_mut(&mut self, id: DeviceId) -> Option<&mut Device> {
        self.tracks
            .iter_mut()
            .chain(&mut self.outputs)
            .chain([&mut self.main])
            .flat_map(|track| &mut track.devices)
            .find(|device| device.id == id)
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
    pub fn argument(&self, reference: &ArgumentRef) -> Option<(&Device, &ParameterDef, &FieldDef)> {
        let (device, parameter) = self.argument_parameter(reference)?;
        Some((device, parameter, parameter.field(&reference.field)?))
    }

    /// `argument` without the field: the Target definition of the parameter the reference names,
    /// for callers that carry a parameter whose field may be gone.
    pub fn argument_parameter(&self, reference: &ArgumentRef) -> Option<(&Device, &ParameterDef)> {
        let DeviceRef::Chain(id) = reference.device;
        let device = self.device(id)?;
        Some((device, device.target()?.parameter(&reference.parameter)?))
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
    pub fn event_refs(&self) -> impl Iterator<Item = EventRef> {
        self.devices.iter().flat_map(|device| {
            device.kind.events().iter().map(|event| EventRef {
                device: device.id,
                key: event.key.clone(),
            })
        })
    }

    /// The chain's Target devices with their definitions, in chain order.
    pub fn targets(&self) -> impl Iterator<Item = (&Device, &TargetDevice)> {
        self.devices
            .iter()
            .filter_map(|device| Some((device, device.target()?)))
    }

    pub(super) fn validate_devices_with(&self, address: fn(&str) -> ModelResult) -> ModelResult {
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
                "Targets require a Track with clips; Groups, Outputs and Main cannot host them",
            )?;
            if let Some(target) = device.target() {
                target.validate_with(address)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
