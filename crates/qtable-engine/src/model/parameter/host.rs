//! The parameter seam: every device kind answers one question, "which parameters do you have,
//! and where do their values live?", by implementing [`ParameterHost`] (LOM `Device.parameters`).
//! Each parameter carries one or more arguments (fields), since one OSC message carries several:
//! qtable's departure from `DeviceParameter`, which holds one value.
//!
//! `DeviceKind::parameters` is the one exhaustive match a new kind must answer; every resolver
//! below goes through `Track::host`, so a new kind gets lanes, chooser entries, Map Mode, the
//! remote descriptor and sends without another edit.
use super::*;
use std::borrow::Cow;

/// One device's parameters.
pub trait ParameterHost {
    /// What the host calls itself where a client names its parameters (a device's name).
    fn host_name(&self) -> Cow<'_, str>;
    /// Every parameter, in display order.
    fn parameters(&self) -> Vec<ParameterInfo<'_>>;
    fn parameter(&self, key: &ParameterKey) -> Option<ParameterInfo<'_>>;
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
}
impl ParameterInfo<'_> {
    /// The one name for an argument: a parameter with several arguments names each after both,
    /// as an event's argument reads ("Position x"); a one-argument parameter keeps its own name.
    pub fn argument_name(&self, field: &FieldInfo<'_>) -> String {
        if self.fields.len() > 1 {
            format!("{} {}", self.name, field.name)
        } else {
            self.name.to_string()
        }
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
    pub options: &'a [EnumOption],
    pub threshold: f64,
    pub axis: Axis,
}
impl FieldInfo<'_> {
    pub fn conversion(&self) -> Conversion {
        Conversion {
            value_type: self.value_type,
            control: self.control,
            option_count: self.options.len(),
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
        self.conversion().argument(self.options, value)
    }
}

impl Track {
    /// The parameters of a device on this track's chain.
    pub fn host(&self, device: DeviceRef) -> Option<&dyn ParameterHost> {
        let DeviceRef::Chain(id) = device;
        Some(self.device(id)?)
    }

    pub fn host_mut(&mut self, device: DeviceRef) -> Option<&mut dyn ParameterHost> {
        let DeviceRef::Chain(id) = device;
        Some(self.device_mut(id)?)
    }

    /// Every device that answers for parameters, in display order: the chain.
    pub fn hosts(&self) -> impl Iterator<Item = (DeviceRef, &dyn ParameterHost)> {
        self.devices
            .iter()
            .map(|device| (DeviceRef::Chain(device.id), device as &dyn ParameterHost))
    }

    /// All parameters declared by this track's devices, in display order.
    pub fn parameters(&self) -> impl Iterator<Item = ParameterRef> {
        self.hosts().flat_map(move |(device, host)| {
            host.parameters()
                .into_iter()
                .map(move |parameter| ParameterRef {
                    track: self.id,
                    device,
                    key: parameter.key,
                })
        })
    }

    pub fn fields(&self) -> impl Iterator<Item = FieldRef> {
        self.hosts().flat_map(move |(device, host)| {
            host.parameters().into_iter().flat_map(move |parameter| {
                let key = parameter.key;
                parameter.fields.into_iter().map(move |field| FieldRef {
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
    pub fn argument_axis(&self, target: &ArgumentRef) -> Option<Axis> {
        Some(self.argument_info(target)?.field().axis)
    }

    /// Whether the argument's parameter has an address to send to. One that has none (a
    /// generator's parameter shapes its stream and sends nothing itself) has no send slot, and
    /// an exact jump of its envelope has nothing to send.
    pub fn argument_has_address(&self, target: &ArgumentRef) -> bool {
        self.host(target.device)
            .is_some_and(|host| host.address_piece(&target.parameter).is_some())
    }

    /// The argument's spec, as its device kind defines it.
    pub fn argument_spec(&self, target: &ArgumentRef) -> Option<ParameterSpec> {
        Some(
            self.argument_info(target)?
                .field()
                .spec
                .clone()
                .into_owned(),
        )
    }

    /// An argument as its device kind describes it, with the names clients show for it.
    pub fn argument_info(&self, target: &ArgumentRef) -> Option<ArgumentInfo<'_>> {
        let host = self.host(target.device)?;
        let parameter = host.parameter(&target.parameter)?;
        let position = parameter
            .fields
            .iter()
            .position(|f| *f.key == target.field)?;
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
            .host(target.device)?
            .parameter(&target.key)
    }

    /// Whether the argument exists.
    pub fn contains_field(&self, target: &FieldRef) -> bool {
        self.field(target).is_some()
    }

    pub fn field(&self, target: &FieldRef) -> Option<FieldInfo<'_>> {
        self.parameter(&target.parameter)?
            .fields
            .into_iter()
            .find(|f| *f.key == target.field)
    }

    /// The stored output settings of a parameter that keeps its own (`ParameterHost::output_mut`).
    #[cfg(feature = "test-kinds")]
    pub(crate) fn parameter_output_mut(
        &mut self,
        target: &ParameterRef,
    ) -> Option<&mut ParameterOutput> {
        self.track_mut(target.track)?
            .host_mut(target.device)?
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
        for (target, checked) in checked_parameters {
            self.write_parameter_values(&target, &checked);
        }
        Ok(())
    }

    /// Only called after every identity and value in a batch has been checked.
    fn write_parameter_values(&mut self, target: &ParameterRef, checked: &[(FieldKey, f64)]) {
        if let Some(host) = self
            .track_mut(target.track)
            .and_then(|track| track.host_mut(target.device))
        {
            host.set_values(&target.key, checked);
        }
    }
}

#[cfg(test)]
mod tests;
