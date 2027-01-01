//! The LFO: a modulator that moves numbers around what sets them, on a wave (decided 2026-12-31).
//!
//! What it stores is here, and the wave itself, as a function of how many turns it has made. Where in its turns
//! it stands at an instant is the scheduler's to say (`scheduler::modulation`), since that takes the clock, the
//! launches on its track and what a lane or a hand has its parameters at.
//!
//! **Its parameters** are the wave, the two rates, Phase and each row's Depth. Each rate keeps its value while
//! the other is in use. The rate in Hz takes no clip's lane (`Track::takes_lane`): the wave's place would be the
//! sum of every rate along the lane.
//!
//! The format stores what a later build does as well: the random waves, Spread and Repeats. This build
//! refuses a set that asks for one (`LfoDevice::validate`) rather than open it and move something else.
use super::*;
use std::borrow::Cow;
use std::f64::consts::TAU;
use std::sync::OnceLock;

/// The shape of one turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LfoWave {
    #[default]
    Sine,
    Triangle,
    SawUp,
    SawDown,
    Square,
    /// A new value at each turn. Stored for a later build, as the next two are; refused in this one.
    Jump,
    /// Slides from one value to the next.
    Glide,
    /// Slow noise.
    Wander,
}

/// How far a place may lie from a wave's turning point and count as on it, in turns. An edge is asked for at
/// an instant worked out from its place, and rounding on the way back must not leave it just short.
const ON_THE_POINT: f64 = 1.0e-7;

/// `turns`, on the half turn it all but stands on.
fn settled(turns: f64) -> f64 {
    let half = (turns * 2.0).round() / 2.0;
    if (turns - half).abs() < ON_THE_POINT {
        half
    } else {
        turns
    }
}

impl LfoWave {
    /// What the chooser offers, in the order the parameter counts them.
    pub const ALL: [Self; 5] = [
        Self::Sine,
        Self::Triangle,
        Self::SawUp,
        Self::SawDown,
        Self::Square,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Sine => "Sine",
            Self::Triangle => "Triangle",
            Self::SawUp => "Saw Up",
            Self::SawDown => "Saw Down",
            Self::Square => "Square",
            Self::Jump => "Jump",
            Self::Glide => "Glide",
            Self::Wander => "Wander",
        }
    }

    /// The wave the parameter stands at.
    pub fn at_index(value: f64) -> Self {
        let index = (value.max(0.0) as usize).min(Self::ALL.len() - 1);
        Self::ALL[index]
    }

    fn index(self) -> f64 {
        let place = Self::ALL.iter().position(|wave| *wave == self);
        place.unwrap_or(0) as f64
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// How far it stands from its low end (0) to its high one (1), `turns` from its start. The Sine and the
    /// Triangle start in the middle, going up; the Saw Up starts at its low end, and the Saw Down and the
    /// Square at their high one.
    pub fn way(self, turns: f64) -> f64 {
        let turns = settled(turns);
        let place = turns - turns.floor();
        match self {
            Self::Sine => 0.5 + 0.5 * (place * TAU).sin(),
            Self::Triangle if place < 0.25 => 0.5 + 2.0 * place,
            Self::Triangle if place < 0.75 => 1.5 - 2.0 * place,
            Self::Triangle => 2.0 * place - 1.5,
            Self::SawUp => place,
            Self::SawDown => 1.0 - place,
            Self::Square => f64::from(place < 0.5),
            Self::Jump | Self::Glide | Self::Wander => 0.5,
        }
    }

    /// The lowest and the highest `way` from `from` to `to`, both included.
    pub fn ways_between(self, from: f64, to: f64) -> [f64; 2] {
        let (start, end) = (settled(from), settled(to));
        let passes = |point: f64| (end - point).floor() > (start - point).floor();
        let (a, b) = (self.way(from), self.way(to));
        let (mut low, mut high) = (a.min(b), a.max(b));
        let (lowest, highest) = match self {
            Self::Sine | Self::Triangle => (passes(0.75), passes(0.25)),
            // It leaves one end for the other at once.
            Self::SawUp | Self::SawDown => (passes(0.0), passes(0.0)),
            Self::Square => {
                let either = passes(0.0) || passes(0.5);
                (either, either)
            }
            Self::Jump | Self::Glide | Self::Wander => (false, false),
        };
        if lowest {
            low = 0.0;
        }
        if highest {
            high = 1.0;
        }
        [low, high]
    }

    /// Whether it holds between its edges, and moves only at them.
    pub fn holds(self) -> bool {
        matches!(self, Self::Square | Self::Jump | Self::Glide | Self::Wander)
    }

    /// How many turns after `turns` the next edge comes of a wave that holds; None where it has none.
    pub fn to_next_edge(self, turns: f64) -> Option<f64> {
        let turns = settled(turns);
        (self == Self::Square).then(|| ((turns * 2.0).floor() + 1.0) / 2.0 - turns)
    }
}

/// What the wave keeps time with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LfoSync {
    /// The beat, from the last launch on the LFO's track; from Play before there has been one.
    #[default]
    Clip,
    /// The set's beat, on the grid launches keep to.
    Set,
    /// Seconds, from Play.
    Free,
}

impl LfoSync {
    pub const ALL: [Self; 3] = [Self::Clip, Self::Set, Self::Free];

    pub fn label(self) -> &'static str {
        match self {
            Self::Clip => "Clip",
            Self::Set => "Set",
            Self::Free => "Free",
        }
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// How long one turn takes in Clip and Set time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LfoRate {
    EightBars,
    FourBars,
    TwoBars,
    #[default]
    Bar,
    Half,
    Quarter,
    Eighth,
    Sixteenth,
}

impl LfoRate {
    /// In the order the chooser lists them and the parameter counts them.
    pub const ALL: [Self; 8] = [
        Self::EightBars,
        Self::FourBars,
        Self::TwoBars,
        Self::Bar,
        Self::Half,
        Self::Quarter,
        Self::Eighth,
        Self::Sixteenth,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::EightBars => "8 Bars",
            Self::FourBars => "4 Bars",
            Self::TwoBars => "2 Bars",
            Self::Bar => "1 Bar",
            Self::Half => "1/2",
            Self::Quarter => "1/4",
            Self::Eighth => "1/8",
            Self::Sixteenth => "1/16",
        }
    }

    /// The rate the parameter stands at.
    pub fn at_index(value: f64) -> Self {
        let index = (value.max(0.0) as usize).min(Self::ALL.len() - 1);
        Self::ALL[index]
    }

    fn index(self) -> f64 {
        f64::from(self as u8)
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// One turn's length under `signature`, which only the bars depend on.
    pub fn length(self, signature: TimeSignature) -> BeatTime {
        let bars = |bars: u64| BeatTime(signature.bar_length().ticks() * bars);
        match self {
            Self::EightBars => bars(8),
            Self::FourBars => bars(4),
            Self::TwoBars => bars(2),
            Self::Bar => bars(1),
            Self::Half => NoteValue::Half.duration(),
            Self::Quarter => NoteValue::Quarter.duration(),
            Self::Eighth => NoteValue::Eighth.duration(),
            Self::Sixteenth => NoteValue::Sixteenth.duration(),
        }
    }
}

/// An LFO's stored settings, values and rows. A field at its default is left out of the file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LfoDevice {
    #[serde(skip_serializing_if = "LfoWave::is_default")]
    pub wave: LfoWave,
    #[serde(skip_serializing_if = "LfoSync::is_default")]
    pub sync: LfoSync,
    /// One turn's length in Clip and Set time.
    #[serde(skip_serializing_if = "LfoRate::is_default")]
    pub rate: LfoRate,
    /// Turns a second in Free time.
    #[serde(skip_serializing_if = "is_first_free_rate")]
    pub free_rate: f64,
    /// Where in the wave it starts, in degrees.
    #[serde(skip_serializing_if = "is_zero")]
    pub phase: f64,
    /// How much later each row is than the one above, in per cent of a turn over all of them. Stored for a
    /// later build; refused in this one unless it is 0.
    #[serde(skip_serializing_if = "is_zero")]
    pub spread: f64,
    /// Whether a random wave takes the same run every time. Stored for a later build; refused in this one
    /// unless it is on.
    #[serde(skip_serializing_if = "is_true")]
    pub repeats: bool,
    /// In the order the face shows them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<ModulationRow>,
}

fn is_zero(value: &f64) -> bool {
    *value == 0.0
}
fn is_first_free_rate(value: &f64) -> bool {
    *value == LfoDevice::FREE_RATE
}

impl Default for LfoDevice {
    fn default() -> Self {
        Self {
            wave: LfoWave::default(),
            sync: LfoSync::default(),
            rate: LfoRate::default(),
            free_rate: Self::FREE_RATE,
            phase: 0.0,
            spread: 0.0,
            repeats: true,
            rows: Vec::new(),
        }
    }
}

impl LfoDevice {
    /// The slowest, the fastest and the first rate in Free time, in Hz.
    pub const MIN_FREE_RATE: f64 = 0.01;
    pub const MAX_FREE_RATE: f64 = 20.0;
    pub const FREE_RATE: f64 = 1.0;

    pub fn validate(&self) -> ModelResult {
        require(
            LfoWave::ALL.contains(&self.wave),
            "the LFO's random waves need a newer build",
        )?;
        require(
            self.spread == 0.0 && self.repeats,
            "the LFO's Spread and Repeats need a newer build",
        )?;
        require(
            (Self::MIN_FREE_RATE..=Self::MAX_FREE_RATE).contains(&self.free_rate),
            "the LFO's rate is between 0.01 and 20 Hz",
        )?;
        require(
            (0.0..=360.0).contains(&self.phase),
            "the LFO's Phase is between 0 and 360 degrees",
        )?;
        crate::model::modulation::validate_rows(&self.rows)
    }

    pub fn row(&self, id: u32) -> Option<&ModulationRow> {
        self.rows.iter().find(|row| row.id == id)
    }
}

/// A value of the device, beside its rows' Depths, that a clip's lane, a mapping and a hand move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LfoParameter {
    Wave,
    Rate,
    FreeRate,
    Phase,
}

impl LfoParameter {
    /// Every parameter, in display order; `index` is the position in this list.
    pub const ALL: [Self; 4] = [Self::Wave, Self::Rate, Self::FreeRate, Self::Phase];

    pub fn index(self) -> usize {
        self as usize
    }

    /// The stable key an envelope, a mapping and a stored reference name it by.
    pub fn key(self) -> &'static str {
        match self {
            Self::Wave => "wave",
            Self::Rate => "rate",
            Self::FreeRate => "free-rate",
            Self::Phase => "phase",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key() == key)
    }

    /// The names it chooses from; none for a number.
    fn options(self) -> &'static [EnumOption] {
        static WAVES: OnceLock<Vec<EnumOption>> = OnceLock::new();
        static RATES: OnceLock<Vec<EnumOption>> = OnceLock::new();
        let named = |label: &'static str| EnumOption {
            label: label.into(),
            value: OscArgument::String(label.into()),
        };
        match self {
            Self::Wave => WAVES.get_or_init(|| LfoWave::ALL.map(|w| named(w.label())).into()),
            Self::Rate => RATES.get_or_init(|| LfoRate::ALL.map(|r| named(r.label())).into()),
            Self::FreeRate | Self::Phase => &[],
        }
    }

    pub fn spec(self) -> ParameterSpec {
        let most = self.options().len().saturating_sub(1) as f64;
        let steps = ParameterKind::Quantised { step: 1.0 };
        let (name, [min, max], default, kind, unit) = match self {
            Self::Wave => ("Wave", [0.0, most], 0.0, steps, Unit::None),
            Self::Rate => (
                "Rate",
                [0.0, most],
                LfoRate::default().index(),
                steps,
                Unit::None,
            ),
            Self::FreeRate => (
                "Free Rate",
                [LfoDevice::MIN_FREE_RATE, LfoDevice::MAX_FREE_RATE],
                LfoDevice::FREE_RATE,
                ParameterKind::Continuous,
                Unit::Hertz,
            ),
            Self::Phase => (
                "Phase",
                [0.0, 360.0],
                0.0,
                ParameterKind::Continuous,
                Unit::None,
            ),
        };
        ParameterSpec {
            name: Cow::Borrowed(name),
            min,
            max,
            default,
            kind,
            unit,
        }
    }
}

impl LfoDevice {
    pub fn value(&self, parameter: LfoParameter) -> f64 {
        match parameter {
            LfoParameter::Wave => self.wave.index(),
            LfoParameter::Rate => self.rate.index(),
            LfoParameter::FreeRate => self.free_rate,
            LfoParameter::Phase => self.phase,
        }
    }

    fn info(&self, parameter: LfoParameter) -> ParameterInfo<'_> {
        let key = ParameterKey(parameter.key().into());
        let mut info =
            crate::model::modulation::own_number(key, parameter.spec(), self.value(parameter));
        let options = parameter.options();
        if !options.is_empty() {
            let field = &mut info.fields[0];
            field.value_type = FieldType::String;
            field.control = Control::Enum;
            field.options = Cow::Borrowed(options);
            field.axis = Axis::Discrete;
        }
        info
    }
}

impl ParameterHost for LfoDevice {
    fn host_name(&self) -> Cow<'_, str> {
        "LFO".into()
    }
    fn parameters(&self) -> Vec<ParameterInfo<'_>> {
        let own = LfoParameter::ALL.map(|parameter| self.info(parameter));
        let rows = self.rows.iter().enumerate();
        own.into_iter()
            .chain(rows.map(|(place, row)| row.depth_info(place)))
            .collect()
    }
    fn parameter(&self, key: &ParameterKey) -> Option<ParameterInfo<'_>> {
        if let Some(parameter) = LfoParameter::from_key(&key.0) {
            return Some(self.info(parameter));
        }
        let id = ModulationRow::id_of(key)?;
        let place = self.rows.iter().position(|row| row.id == id)?;
        Some(self.rows[place].depth_info(place))
    }
    fn set_values(&mut self, key: &ParameterKey, checked: &[(FieldKey, f64)]) {
        let Some((_, value)) = checked.first() else {
            return;
        };
        match LfoParameter::from_key(&key.0) {
            Some(LfoParameter::Wave) => self.wave = LfoWave::at_index(*value),
            Some(LfoParameter::Rate) => self.rate = LfoRate::at_index(*value),
            Some(LfoParameter::FreeRate) => self.free_rate = *value,
            Some(LfoParameter::Phase) => self.phase = *value,
            None => {
                let id = ModulationRow::id_of(key);
                if let Some(row) = self.rows.iter_mut().find(|row| Some(row.id) == id) {
                    row.depth = *value;
                }
            }
        }
    }
    /// They shape a movement, and send nothing themselves.
    fn address_piece(&self, _: &ParameterKey) -> Option<OscAddress> {
        None
    }
}

impl Track {
    /// Whether a clip's lane can move `target`: any argument it has but an LFO's rate in Hz.
    pub fn takes_lane(&self, target: &ArgumentRef) -> bool {
        let DeviceRef::Chain(device) = target.device;
        let lfo = self
            .device(device)
            .is_some_and(|device| matches!(device.kind, DeviceKind::Lfo(_)));
        !lfo || target.parameter.0 != LfoParameter::FreeRate.key()
    }
}

#[cfg(test)]
mod tests;
