//! A Surface answers for the parameters its definition declares, and for its path variables as
//! one more parameter under the reserved key `TARGET_PATH`, with no address of its own; each
//! argument's current value lives on the instance, per track.
use super::*;
use std::borrow::Cow;

impl<'a> SurfaceView<'a> {
    /// The parameter's address before track and output resolution: a relative one sits under
    /// the Surface's own path, each path variable at the control's stored value.
    fn definition_parameter_piece(self, entry: &ParameterDef) -> OscAddress {
        self.piece(&entry.path)
    }

    /// The path variables as one parameter, one argument per variable keyed by its key: the face
    /// control's value, lanes, Map Mode and the remote reach them through the seam. It sends
    /// nothing itself (no address); hits read it when they send. None with no variable.
    fn path_info(self) -> Option<ParameterInfo<'a>> {
        path_info(&self.instance.variables)
    }

    fn info(self, definition: &'a ParameterDef) -> ParameterInfo<'a> {
        #[cfg(test)]
        lookup_counts::info();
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
                value: self.number(&definition.key, f),
                value_type: f.value_type,
                control: f.control,
                options: Cow::Borrowed(&f.options),
                alpha: f.conversion().alpha,
                threshold: f.effective_threshold(),
                axis: f.axis(),
                variable: f.variable.as_deref().map(Cow::Borrowed),
            })
            .collect();
        ParameterInfo {
            key: ParameterKey(definition.key.0.clone()),
            name: Cow::Borrowed(definition.display_name()),
            fields,
            output: Cow::Owned(ParameterOutput {
                // The device's Device On decides this; see `DeviceHost`.
                enabled: true,
                send_mode: definition.send_mode,
                address: self.piece(&definition.path).text().to_owned(),
                ..ParameterOutput::default()
            }),
            // Its values already sit in the receiver's units.
            mapping: None,
            enabled: true,
            spans: JointControl::spans(&definition.fields).collect(),
        }
    }

    /// The Surface's side of `ParameterHost::parameters`: every parameter its definition declares.
    pub(in crate::model) fn parameter_infos(self) -> Vec<ParameterInfo<'a>> {
        self.definition
            .parameters
            .iter()
            .map(|p| self.info(p))
            .chain(self.path_info())
            .collect()
    }

    pub(in crate::model) fn parameter_info(self, key: &ParameterKey) -> Option<ParameterInfo<'a>> {
        if key.0 == TARGET_PATH {
            return self.path_info();
        }
        Some(self.info(self.definition.parameter(key)?))
    }

    pub(in crate::model) fn addressed_parameter_infos(
        self,
    ) -> Vec<(ParameterInfo<'a>, Option<OscAddress>)> {
        self.definition
            .parameters
            .iter()
            .map(|p| (self.info(p), Some(self.definition_parameter_piece(p))))
            .chain(self.path_info().map(|info| (info, None)))
            .collect()
    }

    pub(in crate::model) fn address_piece(self, key: &ParameterKey) -> Option<OscAddress> {
        Some(self.definition_parameter_piece(self.definition.parameter(key)?))
    }
}

/// The parameter under `TARGET_PATH` of a device that holds `variables`, a Surface or a Remap; None where
/// it holds none.
pub(in crate::model) fn path_info(variables: &[PathVariable]) -> Option<ParameterInfo<'_>> {
    let first = variables.first()?;
    let fields = variables.iter().map(variable_info).collect();
    Some(ParameterInfo {
        key: ParameterKey(TARGET_PATH.into()),
        // One variable names its lane itself ("box"); several read "Path box", "Path n".
        name: Cow::Borrowed(if variables.len() == 1 {
            first.name.as_str()
        } else {
            "Path"
        }),
        fields,
        output: Cow::Owned(ParameterOutput::default()),
        mapping: None,
        enabled: true,
        spans: Vec::new(),
    })
}

/// Set `variables` as `TARGET_PATH`'s arguments, each to its nearest value.
pub(in crate::model) fn set_variables(variables: &mut [PathVariable], checked: &[(FieldKey, f64)]) {
    for (field, value) in checked {
        if let Some(variable) = variables.iter_mut().find(|v| v.key.0 == field.0) {
            variable.set_current(variable.values.quantise(*value));
        }
    }
}

impl Device {
    pub fn path_variable(&self, key: &VariableKey) -> Option<&PathVariable> {
        self.path_variables().iter().find(|v| v.key == *key)
    }

    /// One variable's argument under `TARGET_PATH`, without building the others' (a value
    /// update on the scheduler reads its arguments one at a time).
    pub(in crate::model) fn path_field(&self, key: &FieldKey) -> Option<FieldInfo<'_>> {
        let mut variables = self.path_variables().iter();
        variables.find(|v| v.key.0 == key.0).map(variable_info)
    }
}

impl Project {
    /// The values of the path variable that the argument `field` of `parameter` moves; None for an
    /// argument of any other parameter than `TARGET_PATH`.
    pub(crate) fn path_values(
        &self,
        track: TrackId,
        device: DeviceRef,
        parameter: &ParameterKey,
        field: &FieldKey,
    ) -> Option<&VariableValues> {
        if parameter.0 != TARGET_PATH {
            return None;
        }
        let DeviceRef::Chain(device) = device;
        let mut variables = self.track(track)?.device(device)?.path_variables().iter();
        Some(&variables.find(|v| v.key.0 == field.0)?.values)
    }
}

/// A path variable as an argument of `TARGET_PATH`.
fn variable_info(variable: &PathVariable) -> FieldInfo<'_> {
    FieldInfo {
        key: Cow::Owned(variable.field_key()),
        name: Cow::Borrowed(variable.name.as_str()),
        spec: Cow::Owned(variable.spec()),
        value: variable.control_number(),
        value_type: variable.value_type(),
        control: variable.control(),
        options: Cow::Owned(variable.options()),
        alpha: true,
        threshold: 0.0,
        axis: variable.axis(),
        variable: None,
    }
}

impl SurfaceDevice {
    /// Store values the caller has already checked against the definition's argument specs.
    pub(in crate::model) fn set_values(&mut self, key: &ParameterKey, checked: &[(FieldKey, f64)]) {
        if key.0 == TARGET_PATH {
            return set_variables(&mut self.variables, checked);
        }
        let entry = EntryKey(key.0.clone());
        for (field, value) in checked {
            self.values.set_number(&entry, field, *value);
        }
    }
}
