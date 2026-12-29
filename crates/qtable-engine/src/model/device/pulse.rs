//! A test-only generating device kind, compiled only with the engine's `test-kinds` feature, that
//! proves the generator contract: one parameter (Level), one value output and one event output.
//! Its runtime half is `crate::generator::Pulse`.
//!
//! Level has no address: a generator's parameters send nothing themselves, they only shape its
//! stream, which echoes Level on the value output.
use super::*;
use std::borrow::Cow;

/// Level's spec.
pub const PULSE_LEVEL: ParameterSpec = ParameterSpec {
    name: Cow::Borrowed("Level"),
    min: 0.0,
    max: 1.0,
    default: 0.5,
    kind: ParameterKind::Continuous,
    unit: Unit::None,
};

/// The index of each declared output, as a generator names it.
pub const PULSE_LEVEL_OUTPUT: usize = 0;
pub const PULSE_BEAT_OUTPUT: usize = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PulseDevice {
    pub level: f64,
    pub seed: u64,
}
impl Default for PulseDevice {
    fn default() -> Self {
        Self {
            level: PULSE_LEVEL.default,
            seed: 1,
        }
    }
}

impl PulseDevice {
    /// The stream: Level and a random draw at every tick (a value), and a beat each whole second
    /// of run time (an event).
    pub fn stream(&self) -> StreamDecl {
        StreamDecl {
            outputs: vec![
                StreamOutput {
                    key: "level".into(),
                    name: "Level".into(),
                    address: OscAddress::Relative("/pulse/level".into()),
                    class: StreamClass::Value,
                    ends: false,
                },
                StreamOutput {
                    key: "beat".into(),
                    name: "Beat".into(),
                    address: OscAddress::Relative("/pulse/beat".into()),
                    class: StreamClass::Event,
                    // Its beats are no End: its farewell's beat 0 doesn't pass a closed valve.
                    ends: false,
                },
            ],
            seed: self.seed,
        }
    }

    fn info(&self, key: &ParameterKey) -> Option<ParameterInfo<'_>> {
        (key.0 == "level").then(|| ParameterInfo {
            key: key.clone(),
            name: PULSE_LEVEL.name.clone(),
            fields: vec![FieldInfo {
                key: Cow::Owned(FieldKey("value".into())),
                name: PULSE_LEVEL.name.clone(),
                spec: Cow::Borrowed(&PULSE_LEVEL),
                value: self.level,
                value_type: FieldType::Float,
                control: Control::Slider,
                options: Cow::Borrowed(&[]),
                alpha: true,
                threshold: 0.0,
                axis: Axis::Continuous,
                variable: None,
            }],
            // Validation wants a stored output path on every parameter, even one that sends
            // nothing; Level has no address piece, so this one never makes a slot.
            output: Cow::Owned(ParameterOutput {
                address: "/level".into(),
                ..ParameterOutput::default()
            }),
            mapping: None,
            enabled: true,
            spans: Vec::new(),
        })
    }
}

impl ParameterHost for PulseDevice {
    fn host_name(&self) -> Cow<'_, str> {
        "Pulse".into()
    }
    fn parameters(&self) -> Vec<ParameterInfo<'_>> {
        self.info(&ParameterKey("level".into()))
            .into_iter()
            .collect()
    }
    fn parameter(&self, key: &ParameterKey) -> Option<ParameterInfo<'_>> {
        self.info(key)
    }
    fn set_values(&mut self, key: &ParameterKey, checked: &[(FieldKey, f64)]) {
        if let (true, Some((_, value))) = (key.0 == "level", checked.first()) {
            self.level = *value;
        }
    }
    fn address_piece(&self, _key: &ParameterKey) -> Option<OscAddress> {
        None
    }
}
