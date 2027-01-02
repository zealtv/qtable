use super::*;

/// When a parameter value reaches its OSC destination. The client decides which edits are
/// drag steps; the engine sends whatever project it is given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum SendMode {
    /// Send on every live edit, including each step of a fader drag.
    #[default]
    Continuous,
    /// Send once when a fader drag ends; typed values and resets send at once.
    OnRelease,
    /// Send the current value every output frame while transport plays. Keeps v3.0's wire
    /// name, so v3.0 Stream sets load unchanged and v3.0 reads it as its own Stream.
    #[serde(rename = "Stream")]
    EveryFrame,
    /// Send nothing, ever: not when moved, at Play or at Refresh. The control still holds a value,
    /// takes lanes, mappings and LFOs, and is read by `{surface.key}` (decided 2027-01-01).
    Off,
}
impl SendMode {
    pub const ALL: [Self; 4] = [
        Self::Continuous,
        Self::OnRelease,
        Self::EveryFrame,
        Self::Off,
    ];

    /// Whether a control in this mode sends its value at all.
    pub fn sends(self) -> bool {
        self != Self::Off
    }
}
impl std::fmt::Display for SendMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Continuous => "Continuous",
            Self::OnRelease => "On Release",
            Self::EveryFrame => "Every Frame",
            Self::Off => "Off",
        })
    }
}

/// Smallest change from the last value sent that is worth sending, in sent OSC units after
/// Mapping (the output stage design, open question 6). 0 sends any change.
pub const THRESHOLD: ParameterSpec = ParameterSpec {
    name: std::borrow::Cow::Borrowed("Threshold"),
    min: 0.0,
    // Any distance between two finite OSC floats.
    max: f32::MAX as f64,
    default: 0.0,
    kind: ParameterKind::Continuous,
    unit: Unit::None,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ParameterOutput {
    pub enabled: bool,
    pub send_mode: SendMode,
    /// Last chosen rate, retained in every send mode. Omit the default for v2 format 6 readers.
    /// Dormant from v3.1, where Every Frame follows its output's Frame Rate; still stored and
    /// validated because v3.0 uses it.
    #[serde(skip_serializing_if = "is_default_stream_rate")]
    pub stream_rate: f64,
    /// Complete relative address, composed like a clip lane's, with no implicit extra segment.
    pub address: String,
    pub mapping: Mapping,
    /// See [`THRESHOLD`]. Omitted at its default so the set still opens in v3.0.
    #[serde(skip_serializing_if = "is_default_threshold")]
    pub threshold: f64,
}
impl Default for ParameterOutput {
    fn default() -> Self {
        Self {
            enabled: false,
            send_mode: SendMode::default(),
            stream_rate: STREAM_RATE.default,
            address: String::new(),
            mapping: Mapping::default(),
            threshold: THRESHOLD.default,
        }
    }
}
impl ParameterOutput {
    /// What a stored output must hold: finite settings in range, a path that is not empty and
    /// passes `address`, and a mapping whose ends fit a finite OSC float.
    pub(in crate::model) fn validate_with(&self, address: fn(&str) -> ModelResult) -> ModelResult {
        ParameterSpec {
            max: 200.0,
            ..STREAM_RATE
        }
        .check(self.stream_rate)
        .map_err(ModelError)?;
        THRESHOLD.check(self.threshold).map_err(ModelError)?;
        require(!self.address.is_empty(), "parameter path must not be empty")?;
        address(&self.address)?;
        for input in [0.0, 1.0] {
            let mapped = self
                .mapping
                .map(input)
                .map_err(|e| ModelError(e.to_string()))?;
            require(
                (mapped as f32).is_finite(),
                "mapped parameter value must fit a finite OSC float",
            )?;
        }
        Ok(())
    }

    /// Active stream rate; scheduling ignores the stored rate in other modes.
    pub fn stream_rate(&self) -> Option<f64> {
        (self.send_mode == SendMode::EveryFrame).then_some(self.stream_rate)
    }
}

fn is_default_stream_rate(rate: &f64) -> bool {
    *rate == STREAM_RATE.default
}

fn is_default_threshold(threshold: &f64) -> bool {
    *threshold == THRESHOLD.default
}
