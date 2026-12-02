//! A Target answers for the parameters its user defined; each field's value lives in the
//! definition.
use super::*;
use std::borrow::Cow;

impl TargetDevice {
    fn info<'a>(&'a self, definition: &'a ParameterDef) -> ParameterInfo<'a> {
        let fields = definition
            .fields
            .iter()
            .enumerate()
            .map(|(position, f)| FieldInfo {
                key: Cow::Borrowed(&f.key),
                name: f.display_name(position),
                spec: Cow::Owned(
                    definition
                        .field_spec(position)
                        .expect("position of a field"),
                ),
                value: f.value.unwrap_or_else(|| f.default_value()),
                value_type: f.value_type,
                control: f.control,
                options: &f.options,
                threshold: f.effective_threshold(),
                axis: f.axis(),
            })
            .collect();
        ParameterInfo {
            key: ParameterKey(definition.key.0.clone()),
            name: Cow::Borrowed(definition.display_name()),
            fields,
            output: Cow::Owned(ParameterOutput {
                // The device's Device On decides this; see `Device`'s `ParameterHost`.
                enabled: true,
                send_mode: definition.send_mode,
                address: resolve_address(self.path.as_str(), &definition.path),
                ..ParameterOutput::default()
            }),
            // Its values already sit in the receiver's units.
            mapping: None,
            enabled: true,
        }
    }
}

impl ParameterHost for TargetDevice {
    fn host_name(&self) -> Cow<'_, str> {
        "Target".into()
    }
    fn parameters(&self) -> Vec<ParameterInfo<'_>> {
        self.parameters.iter().map(|p| self.info(p)).collect()
    }
    fn parameter(&self, key: &ParameterKey) -> Option<ParameterInfo<'_>> {
        Some(self.info(TargetDevice::parameter(self, key)?))
    }
    fn set_values(&mut self, key: &ParameterKey, checked: &[(FieldKey, f64)]) {
        let Some(parameter) = self.parameter_mut(key) else {
            return;
        };
        for (key, value) in checked {
            if let Some(field) = parameter.fields.iter_mut().find(|f| f.key == *key) {
                field.value = Some(*value);
            }
        }
    }
    fn address_piece(&self, key: &ParameterKey) -> Option<OscAddress> {
        let entry = TargetDevice::parameter(self, key)?;
        Some(match &entry.path {
            OscAddress::Absolute(_) => entry.path.clone(),
            OscAddress::Relative(_) => {
                OscAddress::Relative(resolve_address(self.path.as_str(), &entry.path))
            }
        })
    }
}
