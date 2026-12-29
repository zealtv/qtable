use super::*;

/// The parameter pipeline every parameter takes: base, modulation, clamp to the spec, mapping,
/// processors. `offset` is the sum of the runtime modulation offsets on this argument, in control
/// units (0.0 where nothing modulates it). `mapping` is None where a kind has none (a Surface's
/// values already sit in the receiver's units), which passes the clamped value through untouched.
/// The result is the value in the receiver's units; the argument's `Conversion` turns it into the
/// sent OSC type (the "send" step). Processors acquire implementations later.
pub fn parameter_value_flow(
    spec: &ParameterSpec,
    base: f64,
    offset: f64,
    mapping: Option<Mapping>,
) -> Result<f64, MappingError> {
    let effective = effective_value(spec, base, offset);
    let mapped = match mapping {
        Some(mapping) => mapping.map(effective)?,
        None => effective,
    };
    Ok(processors(mapped))
}

/// The value an argument's wire conversion takes, from its control value and the modulation
/// `offset` on it: a colour's is the whole colour, and an Enum's is an option index, which no clamp or mapping may move (past
/// its options it selects nothing, so a frame sends nothing rather than the last option, and
/// nothing modulates it yet, so `offset` is ignored); every other value takes
/// `parameter_value_flow`. None where the mapping refuses the value. The scheduler's send
/// (`WireField::convert_offset`) and the Info View's "sent" value (`ParameterInfo::sent_argument`)
/// both take this step, so they can't disagree on what reaches the wire.
pub(crate) fn wire_input(
    spec: &ParameterSpec,
    mapping: Option<Mapping>,
    control: Control,
    value: f64,
    offset: f64,
) -> Option<f64> {
    if matches!(control, Control::Enum | Control::Colour) {
        Some(value)
    } else {
        parameter_value_flow(spec, value, offset, mapping).ok()
    }
}

/// The effective control value: the base (whatever sets the argument) plus the modulation offsets,
/// clamped to the spec. The one clamp of a modulated value, so an offset can never push it out of
/// range. An offset that isn't finite contributes nothing.
pub fn effective_value(spec: &ParameterSpec, base: f64, offset: f64) -> f64 {
    let modulation = if offset.is_finite() { offset } else { 0.0 };
    (base + modulation).clamp(spec.min, spec.max)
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
            parameter_value_flow(&UNIT, stored.value, 0.0, Some(stored.output.mapping)).unwrap()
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
            assert_eq!(parameter_value_flow(&spec, value, 0.0, None), Ok(value));
        }
        assert_eq!(parameter_value_flow(&spec, 200.0, 0.0, None), Ok(127.0));
        assert_eq!(parameter_value_flow(&spec, -5.0, 0.0, None), Ok(0.0));
    }

    #[test]
    fn an_offset_adds_before_the_clamp_and_mapping() {
        let mapping = Some(Mapping::new([0.0, 1.0], [10.0, 20.0], 2.0, 3.0).unwrap());
        // 0.25 + 0.25 maps as 0.5 would.
        assert_eq!(parameter_value_flow(&UNIT, 0.25, 0.25, mapping), Ok(15.5));
        // An offset cannot push the value past either end of the spec.
        assert_eq!(parameter_value_flow(&UNIT, 0.75, 0.5, None), Ok(1.0));
        assert_eq!(parameter_value_flow(&UNIT, 0.25, -0.5, None), Ok(0.0));
        assert_eq!(parameter_value_flow(&UNIT, 0.75, 0.5, mapping), Ok(23.0));
    }

    #[test]
    fn an_offset_that_is_not_finite_contributes_nothing() {
        for offset in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(parameter_value_flow(&UNIT, 0.5, offset, None), Ok(0.5));
            assert_eq!(effective_value(&UNIT, 0.5, offset), 0.5);
        }
    }
}
