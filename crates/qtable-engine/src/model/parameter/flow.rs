use super::*;

/// The parameter pipeline every parameter takes: base, modulation, clamp to the spec, mapping,
/// processors. `mapping` is None where a kind has none (a Target's values already sit in the
/// receiver's units), which passes the clamped value through untouched. The result is the value
/// in the receiver's units; the argument's `Conversion` turns it into the sent OSC type (the
/// "send" step). Runtime modulation and processors acquire implementations later.
pub fn parameter_value_flow(
    spec: &ParameterSpec,
    base: f64,
    mapping: Option<Mapping>,
) -> Result<f64, MappingError> {
    let modulation = 0.0;
    let effective = (base + modulation).clamp(spec.min, spec.max);
    let mapped = match mapping {
        Some(mapping) => mapping.map(effective)?,
        None => effective,
    };
    Ok(processors(mapped))
}
fn processors(value: f64) -> f64 {
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value with the output settings it was stored with: what a device that keeps its own
    /// output settings would hold for one parameter.
    #[derive(Clone, Debug, PartialEq)]
    struct StoredParameter {
        value: f64,
        output: ParameterOutput,
    }

    /// A normalized 0 to 1 value with no unit: the shape of the spec the strip's Volume once had.
    const UNIT: ParameterSpec = ParameterSpec {
        name: std::borrow::Cow::Borrowed("Unit"),
        min: 0.0,
        max: 1.0,
        default: 1.0,
        kind: ParameterKind::Continuous,
        unit: Unit::None,
    };
    #[test]
    fn clamps_before_mapping_and_yields_the_receivers_value() {
        let mut stored = StoredParameter {
            value: -1.0,
            output: ParameterOutput {
                mapping: Mapping::new([0.0, 1.0], [10.0, 20.0], 2.0, 3.0).unwrap(),
                ..ParameterOutput::default()
            },
        };
        let flow = |stored: &StoredParameter| {
            parameter_value_flow(&UNIT, stored.value, Some(stored.output.mapping)).unwrap()
        };
        assert_eq!(flow(&stored), 13.0);
        stored.value = 2.0;
        assert_eq!(flow(&stored), 23.0);
        stored.value = 0.5;
        assert_eq!(flow(&stored), 15.5);
    }

    #[test]
    fn a_parameter_without_a_mapping_is_clamped_and_otherwise_untouched() {
        let spec = ParameterSpec {
            min: 0.0,
            max: 127.0,
            ..UNIT
        };
        for value in [0.0, 0.3, 1.0 / 3.0, 64.5, 127.0] {
            assert_eq!(parameter_value_flow(&spec, value, None), Ok(value));
        }
        assert_eq!(parameter_value_flow(&spec, 200.0, None), Ok(127.0));
        assert_eq!(parameter_value_flow(&spec, -5.0, None), Ok(0.0));
    }
}
