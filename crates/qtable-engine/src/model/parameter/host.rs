//! The parameter seam: every device kind answers one question, "which parameters do you have,
//! and where do their values live?", by implementing [`ParameterHost`] (LOM `Device.parameters`).
//! Each parameter carries one or more arguments (fields), since one OSC message carries several:
//! qtable's departure from `DeviceParameter`, which holds one value.
//!
//! `DeviceKind::parameters` is the one exhaustive match a new kind must answer; every resolver
//! below goes through `Track::host`, so a new kind gets lanes, chooser entries, Map Mode, the
//! remote descriptor and sends without another edit. A Surface's parameters come from its
//! definition in the project's registry, so the resolvers take the project's `Definitions`.
use super::*;
use std::borrow::Cow;

/// One device kind's parameters, for a kind that keeps its own (every kind but the Surface, whose
/// `SurfaceView` answers the same questions through `DeviceHost`).
pub trait ParameterHost {
    /// What the host calls itself where a client names its parameters (a device's name).
    fn host_name(&self) -> Cow<'_, str>;
    /// Every parameter, in display order.
    fn parameters(&self) -> Vec<ParameterInfo<'_>>;
    fn parameter(&self, key: &ParameterKey) -> Option<ParameterInfo<'_>>;
    /// Every parameter with its address piece (None: it sends nowhere), in display order, found
    /// in one pass. The default asks `address_piece` by key for each, which a host with many
    /// parameters should override to read the piece from the parameter it already holds.
    fn addressed_parameters(&self) -> Vec<(ParameterInfo<'_>, Option<OscAddress>)> {
        self.parameters()
            .into_iter()
            .map(|parameter| {
                let piece = self.address_piece(&parameter.key);
                (parameter, piece)
            })
            .collect()
    }
    /// Store values the caller has already checked against the fields' specs.
    fn set_values(&mut self, key: &ParameterKey, checked: &[(FieldKey, f64)]);
    /// The stored output settings of a parameter that keeps its own. No device kind in a
    /// shipped build does since the Mixer's Volume went, so this, `ProjectEdit::SetParameterOutput`
    /// and `Project::parameter_output_mut` exist only with the `test-kinds` feature, where the
    /// Probe keeps one. A future device that stores its own output settings (such as a strip
    /// widget device) can bring all three back by dropping their `cfg`.
    #[cfg(feature = "test-kinds")]
    fn output_mut(&mut self, _key: &ParameterKey) -> Option<&mut ParameterOutput> {
        None
    }
    /// The parameter's address before track and output resolution.
    fn address_piece(&self, key: &ParameterKey) -> Option<OscAddress>;
}

pub struct ParameterInfo<'a> {
    pub key: ParameterKey,
    /// The parameter's own name, as its face labels it.
    pub name: Cow<'a, str>,
    pub fields: Vec<FieldInfo<'a>>,
    pub output: Cow<'a, ParameterOutput>,
    /// The mapping from the argument's range to the receiver's units, where the kind has one.
    /// None is the identity: the pipeline passes the value through.
    pub mapping: Option<Mapping>,
    pub enabled: bool,
    /// The two ends of each span among the arguments (`JointKind::Span`), by position.
    pub spans: Vec<[usize; 2]>,
}
impl ParameterInfo<'_> {
    /// The one name for an argument: a parameter with several arguments names each after both,
    /// as an event's argument reads ("Position x"); the only argument with a control goes by the
    /// parameter's name. One that takes a variable has no control, so it doesn't count.
    pub fn argument_name(&self, field: &FieldInfo<'_>) -> String {
        if self.is_only_control(field) {
            self.name.to_string()
        } else {
            format!("{} {}", self.name, field.name)
        }
    }

    /// Whether `field` is the only argument with a control of its own.
    pub fn is_only_control(&self, field: &FieldInfo<'_>) -> bool {
        field.variable.is_none() && self.fields.iter().filter(|f| f.variable.is_none()).count() == 1
    }

    /// The OSC argument `field` sends for the control value `value`, as the scheduler sends it
    /// with no modulation: an Enum's index as it is, anything else through the parameter flow
    /// (the clamp, then the mapping), then the wire conversion. None where it selects nothing.
    pub fn sent_argument(&self, field: &FieldInfo<'_>, value: f64) -> Option<OscArgument> {
        field.argument(wire_input(
            &field.spec,
            self.mapping,
            field.control,
            value,
            0.0,
        )?)
    }
}

pub struct FieldInfo<'a> {
    pub key: Cow<'a, FieldKey>,
    /// The argument's own name ("x", or "Arg 2" when unnamed).
    pub name: Cow<'a, str>,
    /// Named as `ParameterInfo::argument_name` reads it.
    pub spec: Cow<'a, ParameterSpec>,
    pub value: f64,
    pub value_type: FieldType,
    pub control: Control,
    /// An Enum's options: the definition's, or a list a kind makes as it answers (a path
    /// variable's names).
    pub options: Cow<'a, [EnumOption]>,
    /// Whether a colour sent as text says its alpha (`Conversion::alpha`).
    pub alpha: bool,
    pub threshold: f64,
    pub axis: Axis,
    /// The variable whose value the argument sends (`FieldDef::variable`): it then has no control
    /// of its own to move, draw an envelope for or map, and `value` is what it keeps for later.
    pub variable: Option<Cow<'a, str>>,
}
impl FieldInfo<'_> {
    pub fn conversion(&self) -> Conversion {
        Conversion {
            value_type: self.value_type,
            control: self.control,
            option_count: self.options.len(),
            alpha: self.alpha,
        }
    }
    /// The names of the values a discrete argument takes, in index order: a Toggle's "Off" and
    /// "On", an Enum's options. Empty for a continuous or stepped argument.
    pub fn value_labels(&self) -> Vec<String> {
        match (self.control, self.spec.kind) {
            (Control::Toggle, ParameterKind::Enum(items)) => {
                items.iter().map(|item| (*item).to_owned()).collect()
            }
            (Control::Enum, _) => self.options.iter().map(|o| o.label.clone()).collect(),
            _ => vec![],
        }
    }
    /// The OSC argument a control value selects, or None where it selects nothing.
    pub fn argument(&self, value: f64) -> Option<OscArgument> {
        self.conversion().argument(&self.options, value)
    }
}

/// A chain device's parameters, as its kind answers for them, with what only the device holds:
/// its name and Device On, which every kind lists first (`DEVICE_ON`), as Live lists it as
/// parameter 0. Device On doesn't disable the other parameters here: the scheduler samples it at
/// each send's beat and sends nothing while it is off (decided 2026-12-10), and a generator's
/// stream freezes while it is off (decided 2026-12-11), so an envelope can switch the device
/// during playback.
#[derive(Clone, Copy)]
pub struct DeviceHost<'a> {
    device: &'a Device,
    kind: HostKind<'a>,
    /// The events of a kind that keeps its own (`KindEvents::Own`); a Surface's answer through
    /// its view (`model/event.rs`).
    events: Option<&'a dyn EventHost>,
}

#[derive(Clone, Copy)]
enum HostKind<'a> {
    Surface(SurfaceView<'a>),
    Own(&'a dyn ParameterHost),
    /// A Surface whose definition isn't in the registry (validation refuses it): no parameters.
    Missing,
}

impl<'a> DeviceHost<'a> {
    pub fn new(device: &'a Device, definitions: &'a Definitions) -> Self {
        let kind = match device.kind.parameters() {
            KindParameters::Surface(_) => device
                .surface_view(definitions)
                .map_or(HostKind::Missing, HostKind::Surface),
            KindParameters::Own(host) => HostKind::Own(host),
        };
        let events = match device.kind.event_host() {
            KindEvents::Own(host) => Some(host),
            KindEvents::Surface(_) | KindEvents::None => None,
        };
        Self {
            device,
            kind,
            events,
        }
    }

    /// The Surface the device is, resolved; None for any other kind or a missing definition.
    pub(in crate::model) fn surface_view(self) -> Option<SurfaceView<'a>> {
        match self.kind {
            HostKind::Surface(surface) => Some(surface),
            HostKind::Own(_) | HostKind::Missing => None,
        }
    }

    /// The events of a kind that keeps its own.
    pub(in crate::model) fn own_events(self) -> Option<&'a dyn EventHost> {
        self.events
    }

    /// What the host calls itself where a client names its parameters: the device's name.
    pub fn host_name(self) -> Cow<'a, str> {
        (&self.device.name).into()
    }

    /// Every parameter, in display order.
    pub fn parameters(self) -> Vec<ParameterInfo<'a>> {
        let parameters = match self.kind {
            HostKind::Surface(surface) => surface.parameter_infos(),
            HostKind::Own(host) => host.parameters(),
            HostKind::Missing => Vec::new(),
        };
        std::iter::once(self.device.device_on_parameter())
            .chain(parameters)
            .collect()
    }

    pub fn parameter(self, key: &ParameterKey) -> Option<ParameterInfo<'a>> {
        if key.0 == DEVICE_ON {
            return Some(self.device.device_on_parameter());
        }
        match self.kind {
            HostKind::Surface(surface) => surface.parameter_info(key),
            HostKind::Own(host) => host.parameter(key),
            HostKind::Missing => None,
        }
    }

    /// Every parameter with its address piece (None: it sends nowhere), in display order, found
    /// in one pass.
    pub fn addressed_parameters(self) -> Vec<(ParameterInfo<'a>, Option<OscAddress>)> {
        let parameters = match self.kind {
            HostKind::Surface(surface) => surface.addressed_parameter_infos(),
            HostKind::Own(host) => host.addressed_parameters(),
            HostKind::Missing => Vec::new(),
        };
        std::iter::once((self.device.device_on_parameter(), None))
            .chain(parameters)
            .collect()
    }

    /// The parameter's address before track and output resolution. Device On has none.
    pub fn address_piece(self, key: &ParameterKey) -> Option<OscAddress> {
        if key.0 == DEVICE_ON {
            return None;
        }
        match self.kind {
            HostKind::Surface(surface) => surface.address_piece(key),
            HostKind::Own(host) => host.address_piece(key),
            HostKind::Missing => None,
        }
    }
}

impl Track {
    /// The parameters of a device on this track's chain.
    pub fn host<'a>(
        &'a self,
        definitions: &'a Definitions,
        device: DeviceRef,
    ) -> Option<DeviceHost<'a>> {
        let DeviceRef::Chain(id) = device;
        Some(DeviceHost::new(self.device(id)?, definitions))
    }

    /// Every device that answers for parameters, in display order: the chain.
    pub fn hosts<'a>(
        &'a self,
        definitions: &'a Definitions,
    ) -> impl Iterator<Item = (DeviceRef, DeviceHost<'a>)> + 'a {
        self.devices.iter().map(move |device| {
            (
                DeviceRef::Chain(device.id),
                DeviceHost::new(device, definitions),
            )
        })
    }

    /// All parameters declared by this track's devices, in display order.
    pub fn parameters<'a>(
        &'a self,
        definitions: &'a Definitions,
    ) -> impl Iterator<Item = ParameterRef> + 'a {
        self.hosts(definitions).flat_map(move |(device, host)| {
            host.parameters()
                .into_iter()
                .map(move |parameter| ParameterRef {
                    track: self.id,
                    device,
                    key: parameter.key,
                })
        })
    }

    /// `parameters`, each with what a send needs from it (its info and address piece), without
    /// finding any again by key.
    pub fn addressed_parameters<'a>(
        &'a self,
        definitions: &'a Definitions,
    ) -> impl Iterator<Item = (ParameterRef, ParameterInfo<'a>, Option<OscAddress>)> + 'a {
        self.hosts(definitions).flat_map(move |(device, host)| {
            host.addressed_parameters()
                .into_iter()
                .map(move |(parameter, piece)| {
                    let target = ParameterRef {
                        track: self.id,
                        device,
                        key: parameter.key.clone(),
                    };
                    (target, parameter, piece)
                })
        })
    }

    /// Every argument with a control of its own: one that takes a variable has none.
    pub fn fields<'a>(
        &'a self,
        definitions: &'a Definitions,
    ) -> impl Iterator<Item = FieldRef> + 'a {
        self.hosts(definitions).flat_map(move |(device, host)| {
            host.parameters().into_iter().flat_map(move |parameter| {
                let key = parameter.key;
                let own = |field: &FieldInfo| field.variable.is_none();
                parameter
                    .fields
                    .into_iter()
                    .filter(own)
                    .map(move |field| FieldRef {
                        parameter: ParameterRef {
                            track: self.id,
                            device,
                            key: key.clone(),
                        },
                        field: field.key.into_owned(),
                    })
            })
        })
    }

    /// The argument's axis, as its device kind defines it.
    pub fn argument_axis(&self, definitions: &Definitions, target: &ArgumentRef) -> Option<Axis> {
        Some(self.argument_info(definitions, target)?.field().axis)
    }

    /// Whether the argument's parameter has an address to send to. One that has none (a
    /// generator's parameter shapes its stream and sends nothing itself) has no send slot, and
    /// an exact jump of its envelope has nothing to send.
    pub fn argument_has_address(&self, definitions: &Definitions, target: &ArgumentRef) -> bool {
        self.host(definitions, target.device)
            .is_some_and(|host| host.address_piece(&target.parameter).is_some())
    }

    /// The argument's spec, as its device kind defines it.
    pub fn argument_spec(
        &self,
        definitions: &Definitions,
        target: &ArgumentRef,
    ) -> Option<ParameterSpec> {
        Some(
            self.argument_info(definitions, target)?
                .field()
                .spec
                .clone()
                .into_owned(),
        )
    }

    /// An argument as its device kind describes it, with the names clients show for it. None for
    /// one that takes a variable: it has no control of its own.
    pub fn argument_info<'a>(
        &'a self,
        definitions: &'a Definitions,
        target: &ArgumentRef,
    ) -> Option<ArgumentInfo<'a>> {
        let host = self.host(definitions, target.device)?;
        let parameter = host.parameter(&target.parameter)?;
        let position = parameter
            .fields
            .iter()
            .position(|f| *f.key == target.field && f.variable.is_none())?;
        Some(ArgumentInfo {
            device_name: host.host_name(),
            parameter,
            position,
        })
    }
}

/// One argument of a device's parameter: the facts a lane header, a chooser entry or a value
/// scale shows, read from the device kind so every client names and labels it alike.
pub struct ArgumentInfo<'a> {
    /// The device's own name.
    pub device_name: Cow<'a, str>,
    pub parameter: ParameterInfo<'a>,
    position: usize,
}
impl ArgumentInfo<'_> {
    pub fn field(&self) -> &FieldInfo<'_> {
        &self.parameter.fields[self.position]
    }
    /// The one name for the argument ("Position x"; a one-argument parameter keeps its own).
    pub fn name(&self) -> String {
        self.parameter.argument_name(self.field())
    }
}

impl Project {
    pub fn parameter(&self, target: &ParameterRef) -> Option<ParameterInfo<'_>> {
        self.track(target.track)?
            .host(&self.definitions, target.device)?
            .parameter(&target.key)
    }

    /// Whether the argument exists and has a control of its own.
    pub fn contains_field(&self, target: &FieldRef) -> bool {
        self.field(target).is_some()
    }

    /// The argument, where it has a control of its own; None for one that takes a variable, whose
    /// envelopes and mappings go as a deleted argument's do.
    pub fn field(&self, target: &FieldRef) -> Option<FieldInfo<'_>> {
        if target.parameter.key.0 == TARGET_PATH {
            let DeviceRef::Chain(device) = target.parameter.device;
            return self
                .track(target.parameter.track)?
                .surface_view(&self.definitions, device)?
                .path_field(&target.field);
        }
        self.parameter(&target.parameter)?
            .fields
            .into_iter()
            .find(|f| *f.key == target.field && f.variable.is_none())
    }

    /// The stored output settings of a parameter that keeps its own (`ParameterHost::output_mut`).
    #[cfg(feature = "test-kinds")]
    pub(crate) fn parameter_output_mut(
        &mut self,
        target: &ParameterRef,
    ) -> Option<&mut ParameterOutput> {
        let DeviceRef::Chain(device) = target.device;
        self.track_mut(target.track)?
            .device_mut(device)?
            .output_mut(&target.key)
    }

    pub(crate) fn set_parameter_values(
        &mut self,
        target: &ParameterRef,
        values: Vec<(FieldKey, f64)>,
    ) -> ModelResult {
        self.set_parameters_values(std::iter::once((target.clone(), values)))
    }

    /// Check and snap the complete batch before changing any stored value.
    pub(crate) fn set_parameters_values(
        &mut self,
        parameters: impl IntoIterator<Item = (ParameterRef, Vec<(FieldKey, f64)>)>,
    ) -> ModelResult {
        let mut keys = HashSet::new();
        let mut checked_parameters = Vec::new();
        for (target, values) in parameters {
            let view = self
                .parameter(&target)
                .ok_or_else(|| ModelError("parameter not found".into()))?;
            require(!values.is_empty(), "no arguments supplied")?;
            let mut checked = Vec::with_capacity(values.len());
            for (key, value) in values {
                require(
                    keys.insert(FieldRef {
                        parameter: target.clone(),
                        field: key.clone(),
                    }),
                    "duplicate argument in SetParameter",
                )?;
                let field = view
                    .fields
                    .iter()
                    .find(|f| *f.key == key)
                    .ok_or_else(|| ModelError("argument not found".into()))?;
                checked.push((key, field.spec.check(value).map_err(ModelError)?));
            }
            checked_parameters.push((target, checked));
        }
        require(!checked_parameters.is_empty(), "no parameters supplied")?;
        for (target, checked) in &checked_parameters {
            self.write_parameter_values(target, checked);
        }
        for (target, _) in &checked_parameters {
            let pushed = self.pushed_ends(target, |end| keys.contains(end));
            if !pushed.is_empty() {
                self.write_parameter_values(target, &pushed);
            }
        }
        Ok(())
    }

    /// Only called after every identity and value in a batch has been checked.
    fn write_parameter_values(&mut self, target: &ParameterRef, checked: &[(FieldKey, f64)]) {
        let DeviceRef::Chain(device) = target.device;
        if let Some(device) = self
            .track_mut(target.track)
            .and_then(|track| track.device_mut(device))
        {
            device.set_values(&target.key, checked);
        }
    }
}

#[cfg(test)]
mod tests;
