//! One typed argument, with a control independent of its OSC wire type.
use super::*;
use std::borrow::Cow;

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FieldKey(pub String);

impl FieldKey {
    pub fn validate(&self) -> ModelResult {
        require(
            !self.0.is_empty()
                && self.0.bytes().all(|c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-'
                }),
            "argument key must be lowercase [a-z0-9_-]+",
        )
    }
    pub fn fresh(fields: &[FieldDef], name: &str) -> Self {
        let base: String = name
            .to_lowercase()
            .chars()
            .map(|c| {
                if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        if base.is_empty() {
            for n in 1.. {
                let key = Self(format!("f{n}"));
                if !fields.iter().any(|f| f.key == key) {
                    return key;
                }
            }
        }
        let mut key = Self(base.clone());
        let mut n = 2;
        while fields.iter().any(|f| f.key == key) {
            key = Self(format!("{base}-{n}"));
            n += 1;
        }
        key
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldType {
    Float,
    Int,
    Bool,
    String,
    /// OSC's `r`: one colour, eight bits a channel (format 31).
    Colour,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Control {
    Slider,
    Dial,
    NumberBox,
    Toggle,
    Enum,
    Text,
    /// The argument holds one colour, as the number `Rgba` makes of it (format 31). On a parameter a
    /// colour control plays it (`FieldDef::joint`).
    Colour,
}

impl FieldType {
    /// The range switched on when a numeric argument selects Slider or Dial.
    pub fn default_range(self) -> Option<[f64; 2]> {
        match self {
            Self::Float => Some([0.0, 1.0]),
            Self::Int => Some([0.0, 127.0]),
            Self::Bool | Self::String | Self::Colour => None,
        }
    }

    /// The control a new or retyped argument starts with: the first offered, except that an
    /// unranged number starts as a Number box, since Slider and Dial would switch a range on.
    pub fn default_control(self, parameter: bool, ranged: bool) -> Control {
        match self {
            Self::Float | Self::Int if !ranged => Control::NumberBox,
            _ => self.controls(parameter, ranged)[0],
        }
    }
    pub fn controls(self, parameter: bool, _ranged: bool) -> &'static [Control] {
        use Control::*;
        match self {
            // Toggle and Enum show and use no range, so any number offers all five; Slider and
            // Dial switch a range on when chosen without one.
            Self::Float | Self::Int => &[Slider, Dial, NumberBox, Toggle, Enum],
            Self::Bool => &[Toggle],
            // A parameter's text is one of a list, or a colour's hex.
            Self::String if parameter => &[Enum, Colour],
            Self::String => &[Text, Enum],
            Self::Colour => &[Colour],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnumOption {
    pub label: String,
    pub value: OscArgument,
}

impl EnumOption {
    pub(crate) fn numbered(value_type: FieldType, number: u32) -> Option<Self> {
        let words = [
            "One",
            "Two",
            "Three",
            "Four",
            "Five",
            "Six",
            "Seven",
            "Eight",
            "Nine",
            "Ten",
            "Eleven",
            "Twelve",
            "Thirteen",
            "Fourteen",
            "Fifteen",
            "Sixteen",
            "Seventeen",
            "Eighteen",
            "Nineteen",
            "Twenty",
        ];
        let label = number
            .checked_sub(1)
            .and_then(|n| words.get(n as usize))
            .map_or_else(|| number.to_string(), |s| (*s).to_owned());
        let value = match value_type {
            FieldType::Float => OscArgument::Float(number as f32),
            FieldType::Int => OscArgument::Int(i32::try_from(number).ok()?),
            FieldType::String => OscArgument::String(label.clone()),
            FieldType::Bool | FieldType::Colour => return None,
        };
        Some(Self { label, value })
    }
    /// First free positive number; option counts bound the search to small exact wire values.
    pub fn next_unused(value_type: FieldType, options: &[Self]) -> Option<Self> {
        (1..=options.len() as u32 + 1)
            .filter_map(|n| Self::numbered(value_type, n))
            .find(|candidate| !options.iter().any(|o| o.value == candidate.value))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldDef {
    pub key: FieldKey,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Plain text about this argument; shown by Info View, edited in the argument inspector.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub value_type: FieldType,
    pub control: Control,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<EnumOption>,
    /// What a new hit and a new Surface's current value start from. A Surface's current values
    /// are per track, in its `SurfaceValues`.
    pub default: OscArgument,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub threshold: f64,
    /// The variable whose value the argument sends in place of one of its own (format 30), by the
    /// name the Target Path and messages know it by. Every Surface using the definition declares
    /// a variable of that name, each with its own value. By name and not by key: a variable's
    /// key is fixed when it is made, so two Surfaces' unrelated variables may share one. The
    /// argument's control, range, options, default and Threshold stay stored, and a Surface's
    /// value and a hit's with them, so taking the variable away brings them all back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variable: Option<String>,
    /// The control that plays this argument and those after it together, such as an XY pad
    /// (format 31): the first argument of its run stores it. Each argument's own `control` stays
    /// stored, set aside while it lasts, and still says how the argument's value is held and sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint: Option<JointControl>,
    /// What an imported argument records about its source; None for one typed by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<FieldSource>,
    /// What definition edits set aside for this session, to bring back when the kind that uses
    /// it returns. Never stored, and never part of what makes two definitions equal.
    #[serde(skip)]
    pub set_aside: SetAside,
}

/// What an argument's edits put aside rather than throw away, for the session only: the set file
/// stores none of it, so a saved set reloads without it. It never takes part in comparing two
/// definitions, so a round trip through a file reads as equal.
#[derive(Clone, Debug, Default)]
pub struct SetAside {
    /// The last range the argument had when it lost it (Range off, or a Bool or String type).
    pub range: Option<[f64; 2]>,
    /// Whether the range was on when a Bool or String type took it, so a number type brings it
    /// back only then.
    pub range_was_on: bool,
    /// The options an Enum had when it stopped being one.
    pub options: Vec<EnumOption>,
    /// The Default a continuous control had when a Toggle or Enum took over.
    pub default: Option<OscArgument>,
    /// The Control a type change forced away, with the type it belonged to.
    pub control: Option<(FieldType, Control)>,
    /// The colour control an argument had when it last stopped being one colour.
    pub joint: Option<JointControl>,
    /// Whether the argument's hex text left alpha out when it became a Colour, which always sends it.
    pub short_hex: bool,
}

impl PartialEq for SetAside {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// `pair` (a valid `[min, max]`) with the `end` just typed set to `typed`. A typed end that would
/// meet or pass the other one slides the other one with it, keeping the pair's width, so a range
/// reached one end at a time lands wherever the user types, in either order: from 0 to 1, Min 10
/// gives 10 to 11, and Max 20 after that gives 10 to 20. A pair without a positive finite width
/// slides by 1. The result is not validated: a non-finite number still comes back non-finite, for
/// the caller's validation to refuse.
pub fn slide_range(pair: [f64; 2], end: RangeEnd, typed: f64) -> [f64; 2] {
    let width = pair[1] - pair[0];
    let width = if width.is_finite() && width > 0.0 {
        width
    } else {
        1.0
    };
    match end {
        RangeEnd::Min if typed < pair[1] => [typed, pair[1]],
        RangeEnd::Min => [typed, typed + width],
        RangeEnd::Max if typed > pair[0] => [pair[0], typed],
        RangeEnd::Max => [typed - width, typed],
    }
}

/// What an arrow or drag may do to one bound of `pair`: the `(lowest, highest, step)` the bound
/// takes. The step is a hundredth of the span (1 for whole numbers), and the bound stops one step
/// short of the other one, so an arrow never makes a pair the model refuses.
pub fn bound_arrow_limits(pair: [f64; 2], end: RangeEnd, whole: bool) -> (f64, f64, f64) {
    let span = pair[1] - pair[0];
    let step = if whole {
        1.0
    } else if span.is_finite() && span > 0.0 {
        span / 100.0
    } else {
        0.01
    };
    let (floor, ceiling) = if whole {
        (f64::from(i32::MIN), f64::from(i32::MAX))
    } else {
        (-f64::MAX, f64::MAX)
    };
    match end {
        RangeEnd::Min => (floor, pair[1] - step, step),
        RangeEnd::Max => (pair[0] + step, ceiling, step),
    }
}

impl FieldDef {
    /// Maximum parameter arity and maximum size to which edits can grow an event.
    /// Stored legacy events may have more arguments.
    pub const MAX_ARGUMENTS: usize = 16;

    pub fn new(key: FieldKey, value_type: FieldType, parameter: bool) -> Self {
        let range = match value_type {
            FieldType::Float | FieldType::Int if parameter => Some([0.0, 1.0]),
            _ => None,
        };
        let options = if value_type == FieldType::String && parameter {
            (1..=2)
                .map(|n| EnumOption::numbered(value_type, n).unwrap())
                .collect()
        } else {
            vec![]
        };
        let default = options
            .first()
            .map(|o: &EnumOption| o.value.clone())
            .unwrap_or_else(|| value_type.default_argument());
        Self {
            key,
            name: String::new(),
            description: String::new(),
            value_type,
            control: value_type.default_control(parameter, range.is_some()),
            range,
            options,
            default,
            threshold: 0.0,
            variable: None,
            joint: (parameter && value_type == FieldType::Colour)
                .then(|| JointControl::one_colour(value_type)),
            source: None,
            set_aside: SetAside::default(),
        }
    }

    /// Whether the argument holds one colour, sent as one value.
    pub fn is_colour(&self) -> bool {
        self.control == Control::Colour
    }

    /// The range a first switch-on gets, from one rule: the range set aside when there is one
    /// (for an Int, rounded outward and clamped to what an Int holds), else 0 to 1 for a Float or
    /// 0 to 127 for an Int, stretched to hold the Default. A set-aside pair an Int can't hold with
    /// any width takes the second.
    pub fn first_range(&self) -> [f64; 2] {
        let whole = self.value_type == FieldType::Int;
        if let Some([min, max]) = self.set_aside.range
            && min.is_finite()
            && max.is_finite()
            && min < max
        {
            if !whole {
                return [min, max];
            }
            let [min, max] = [
                min.floor().max(f64::from(i32::MIN)),
                max.ceil().min(f64::from(i32::MAX)),
            ];
            if min < max {
                return [min, max];
            }
        }
        let [min, max] = self.value_type.default_range().unwrap_or([0.0, 1.0]);
        let held = self.default_value();
        [min.min(held), max.max(held)]
    }

    /// Whether the argument has a control of its own: one that takes a variable sends the
    /// variable's value, and leaves the face, the lanes and Map Mode (decided 2026-12-23).
    pub fn has_control(&self) -> bool {
        self.variable.is_none()
    }

    /// The place of the only argument of `fields` with a control of its own; None for several, and
    /// for none.
    pub fn only_control(fields: &[Self]) -> Option<usize> {
        let mut own = fields.iter().enumerate().filter(|(_, f)| f.has_control());
        own.next()
            .filter(|_| own.next().is_none())
            .map(|(position, _)| position)
    }

    /// How an unnamed argument at the 0-based `position` reads: `Arg 1`, `Arg 2`, ... The word marks a
    /// position, so it does not read as a value ("1 0.50").
    pub fn position_label(position: usize) -> String {
        format!("Arg {}", position + 1)
    }
    pub fn display_name(&self, position: usize) -> Cow<'_, str> {
        if self.name.is_empty() {
            Cow::Owned(Self::position_label(position))
        } else {
            Cow::Borrowed(&self.name)
        }
    }
    /// How this field's control value becomes an OSC argument.
    pub fn conversion(&self) -> Conversion {
        Conversion {
            value_type: self.value_type,
            control: self.control,
            option_count: self.options.len(),
            alpha: self.joint.as_ref().is_none_or(JointControl::packs_alpha),
        }
    }
    /// The argument a bang sends: the `current` value a Surface holds for this field, or the
    /// default for none or a value that selects nothing.
    pub fn current_argument(&self, current: Option<&CurrentValue>) -> OscArgument {
        match current {
            Some(CurrentValue::Text(text)) => OscArgument::String(text.clone()),
            Some(CurrentValue::Number(value)) => self.argument_at(*value),
            None => self.default.clone(),
        }
    }
    /// The argument that holds `value`: how a number from a controller becomes the OSC argument
    /// a face edit stores. A value that selects nothing (an Enum index past its options, a
    /// String field, which has no number) keeps the default.
    pub fn argument_at(&self, value: f64) -> OscArgument {
        self.conversion()
            .argument(&self.options, value)
            .unwrap_or_else(|| self.default.clone())
    }
    /// Whether the argument is a continuous numeric one: a Float or Int under a Slider, Dial or
    /// Number box. A Toggle, Enum or Text, and a Bool or String value, are not.
    fn is_continuous_numeric(&self) -> bool {
        matches!(self.value_type, FieldType::Float | FieldType::Int)
            && matches!(
                self.control,
                Control::Slider | Control::Dial | Control::NumberBox
            )
    }
    /// Whether Threshold can govern this argument: a continuous numeric one. The rest have no
    /// small change to hold back.
    pub fn takes_threshold(&self) -> bool {
        self.is_continuous_numeric()
    }
    /// Whether the argument has a range to set (Range, Min and Max): a continuous numeric one. A
    /// Toggle spans 0–1 and an Enum its options, and a Bool, String or Text has no span, so a
    /// client shows no range controls for them. The stored range stays, so switching back to a
    /// continuous control restores it.
    pub fn takes_range(&self) -> bool {
        self.is_continuous_numeric()
    }
    /// The Threshold in force: the stored one where `takes_threshold`, otherwise 0. The stored
    /// value stays, so switching back to a continuous control restores it. The scheduler and the
    /// inspector's enabled state both read this.
    pub fn effective_threshold(&self) -> f64 {
        if self.takes_threshold() {
            self.threshold
        } else {
            0.0
        }
    }
    pub fn default_value(&self) -> f64 {
        if self.control == Control::Enum {
            return self
                .options
                .iter()
                .position(|o| o.value == self.default)
                .unwrap_or(0) as f64;
        }
        match &self.default {
            OscArgument::Float(v) => f64::from(*v),
            OscArgument::Int(v) => f64::from(*v),
            OscArgument::Bool(v) => f64::from(*v),
            OscArgument::Colour(v) => v.number(),
            OscArgument::String(text) if self.is_colour() => {
                Rgba::parse(text).unwrap_or(Rgba::BLACK).number()
            }
            OscArgument::String(_) => 0.0,
        }
    }
    pub fn axis(&self) -> Axis {
        match self.control {
            Control::Toggle | Control::Enum => Axis::Discrete,
            // Its number has no between, but a fade changes it from frame to frame.
            Control::Colour => Axis::Continuous,
            _ if self.value_type == FieldType::Int => Axis::Stepped,
            _ => Axis::Continuous,
        }
    }
    /// `spec` named as the argument reads in the UI, for messages that quote it.
    pub fn spec_named(&self, name: &str) -> ParameterSpec {
        ParameterSpec {
            name: name.to_owned().into(),
            ..self.spec()
        }
    }
    pub fn spec(&self) -> ParameterSpec {
        let [min, max] = match self.control {
            Control::Toggle => [0.0, 1.0],
            Control::Enum => [0.0, self.options.len().saturating_sub(1) as f64],
            Control::Colour => Rgba::RANGE,
            _ => self.range.unwrap_or(match self.value_type {
                FieldType::Int => [f64::from(i32::MIN), f64::from(i32::MAX)],
                _ => [-f64::from(f32::MAX), f64::from(f32::MAX)],
            }),
        };
        ParameterSpec {
            name: self.name.clone().into(),
            min,
            max,
            default: self.default_value().clamp(min, max),
            kind: match self.control {
                Control::Toggle => ParameterKind::Enum(&["Off", "On"]),
                Control::Enum | Control::Colour => ParameterKind::Quantised { step: 1.0 },
                _ if self.value_type == FieldType::Int => ParameterKind::Quantised { step: 1.0 },
                _ => ParameterKind::Continuous,
            },
            unit: Unit::None,
        }
    }
    pub fn validate_fields(fields: &[Self], parameter: bool) -> ModelResult {
        // Legacy events have no arity cap; AddField bounds new growth.
        require(
            !parameter || (1..=Self::MAX_ARGUMENTS).contains(&fields.len()),
            &format!("parameters need 1–{} arguments", Self::MAX_ARGUMENTS),
        )?;
        let mut keys = HashSet::new();
        for field in fields {
            field.validate(parameter)?;
            require(keys.insert(&field.key), "duplicate argument key")?;
        }
        JointControl::validate_all(fields, parameter)?;
        // With no control left to move, a parameter could only ever send at Play.
        require(
            !parameter || fields.iter().any(|field| field.variable.is_none()),
            "a parameter keeps at least one argument with a control of its own; make it an event instead",
        )
    }
    pub fn validate(&self, parameter: bool) -> ModelResult {
        self.key.validate()?;
        if let Some(name) = &self.variable {
            validate_variable_name(name)?;
        }
        require(
            self.value_type
                .controls(parameter, self.range.is_some())
                .contains(&self.control),
            "control is not allowed for this argument type and range",
        )?;
        require(
            !parameter
                || self.range.is_some()
                || !matches!(self.value_type, FieldType::Float | FieldType::Int),
            "numeric parameter arguments need a range",
        )?;
        require(
            FieldType::of(&self.default) == self.value_type,
            "argument default must match its wire type",
        )?;
        if let OscArgument::Float(v) = self.default {
            require(v.is_finite(), "argument default must be finite")?;
        }
        if let (Control::Colour, OscArgument::String(text)) = (self.control, &self.default) {
            require(
                Rgba::parse(text).is_some(),
                "a colour's default is written #RRGGBB or #RRGGBBAA",
            )?;
        }
        require(
            !parameter || !self.is_colour() || self.joint.is_some() || self.variable.is_some(),
            "an argument that holds a colour has a Swatch or a Picker",
        )?;
        if let Some([min, max]) = self.range {
            require(
                matches!(self.value_type, FieldType::Float | FieldType::Int),
                "only numeric arguments have ranges",
            )?;
            require(
                min.is_finite() && max.is_finite() && min < max,
                "argument range must be finite with min less than max",
            )?;
            require(
                match self.value_type {
                    FieldType::Float => (min as f32).is_finite() && (max as f32).is_finite(),
                    _ => {
                        min >= f64::from(i32::MIN)
                            && max <= f64::from(i32::MAX)
                            && min.fract() == 0.0
                            && max.fract() == 0.0
                    }
                },
                "argument range must fit its OSC type",
            )?;
        }
        if self.control == Control::Enum {
            require(
                (1..=64).contains(&self.options.len()),
                "Enum needs 1–64 options",
            )?;
            for option in &self.options {
                require(
                    FieldType::of(&option.value) == self.value_type,
                    "Enum option must match its wire type",
                )?;
                if let OscArgument::Float(v) = option.value {
                    require(v.is_finite(), "Enum option must be finite")?;
                }
                if let OscArgument::String(ref v) = option.value {
                    require(*v == option.label, "String Enum label must equal its value")?;
                }
            }
            require(
                !self.options.iter().enumerate().any(|(index, option)| {
                    self.options[..index]
                        .iter()
                        .any(|o| o.value == option.value)
                }),
                "Enum option values must be unique",
            )?;
            require(
                self.options.iter().any(|o| o.value == self.default),
                "Enum default must be an option",
            )?;
        } else {
            require(self.options.is_empty(), "only Enum arguments have options")?;
        }
        if self.control != Control::Text {
            let spec = self.spec();
            let check = |v: f64| -> ModelResult {
                let snapped = spec.check(v).map_err(ModelError)?;
                require(
                    snapped == v,
                    "argument value must be integral for a stepped control",
                )
            };
            let default = self.default_value();
            // Float defaults are already wire values: accept a rounded endpoint.
            let default = if self.value_type == FieldType::Float
                && !matches!(self.control, Control::Enum | Control::Toggle)
                && (default as f32 == spec.min as f32 || default as f32 == spec.max as f32)
            {
                default.clamp(spec.min, spec.max)
            } else {
                default
            };
            check(default)?;
        }
        THRESHOLD.check(self.threshold).map_err(ModelError)?;
        require(
            parameter || self.threshold == 0.0,
            "event arguments have no Threshold",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_takes_effect_only_for_a_continuous_numeric_argument() {
        let mut field = FieldDef::new(FieldKey("v".into()), FieldType::Float, true);
        field.threshold = 0.25;
        for control in [Control::Slider, Control::Dial, Control::NumberBox] {
            field.control = control;
            assert_eq!(field.effective_threshold(), 0.25, "{control:?}");
        }
        field.value_type = FieldType::Int;
        assert_eq!(field.effective_threshold(), 0.25);
        for control in [Control::Toggle, Control::Enum, Control::Text] {
            field.control = control;
            assert_eq!(field.effective_threshold(), 0.0, "{control:?}");
        }
        for value_type in [FieldType::Bool, FieldType::String] {
            field.value_type = value_type;
            field.control = Control::NumberBox;
            assert_eq!(field.effective_threshold(), 0.0, "{value_type:?}");
        }
        // The stored value stays, so a return to a continuous control restores it.
        assert_eq!(field.threshold, 0.25);
    }

    #[test]
    fn a_range_belongs_to_a_continuous_numeric_argument_only() {
        let mut field = FieldDef::new(FieldKey("v".into()), FieldType::Float, true);
        field.range = Some([0.0, 10.0]);
        for value_type in [FieldType::Float, FieldType::Int] {
            field.value_type = value_type;
            for control in [Control::Slider, Control::Dial, Control::NumberBox] {
                field.control = control;
                assert!(field.takes_range(), "{value_type:?} {control:?}");
            }
            for control in [Control::Toggle, Control::Enum, Control::Text] {
                field.control = control;
                assert!(!field.takes_range(), "{value_type:?} {control:?}");
            }
        }
        for value_type in [FieldType::Bool, FieldType::String] {
            field.value_type = value_type;
            field.control = Control::NumberBox;
            assert!(!field.takes_range(), "{value_type:?}");
        }
        // The stored range stays for a return to a continuous control.
        assert_eq!(field.range, Some([0.0, 10.0]));
    }

    #[test]
    fn auto_ranges_apply_only_to_numeric_wire_types() {
        assert_eq!(FieldType::Float.default_range(), Some([0.0, 1.0]));
        assert_eq!(FieldType::Int.default_range(), Some([0.0, 127.0]));
        assert_eq!(FieldType::Bool.default_range(), None);
        assert_eq!(FieldType::String.default_range(), None);
    }

    #[test]
    fn parameter_arity_is_bounded_but_legacy_event_arity_is_not() {
        let fields: Vec<_> = (0..=FieldDef::MAX_ARGUMENTS)
            .map(|n| FieldDef::new(FieldKey(format!("f{n}")), FieldType::Float, true))
            .collect();
        assert!(FieldDef::validate_fields(&[], true).is_err());
        assert!(FieldDef::validate_fields(&fields[..1], true).is_ok());
        assert!(FieldDef::validate_fields(&fields[..FieldDef::MAX_ARGUMENTS], true).is_ok());
        assert!(FieldDef::validate_fields(&fields, true).is_err());
        assert!(FieldDef::validate_fields(&[], false).is_ok());
        assert!(FieldDef::validate_fields(&fields, false).is_ok());
    }

    #[test]
    fn a_parameter_keeps_an_argument_with_a_control_and_an_event_need_not() {
        let mut fields = vec![
            FieldDef::new(FieldKey("track".into()), FieldType::Int, true),
            FieldDef::new(FieldKey("level".into()), FieldType::Float, true),
        ];
        fields[0].variable = Some("track".into());
        assert!(FieldDef::validate_fields(&fields, true).is_ok());
        fields[1].variable = Some("level".into());
        let error = FieldDef::validate_fields(&fields, true).unwrap_err().0;
        assert!(error.contains("make it an event"), "{error}");
        assert!(FieldDef::validate_fields(&fields, false).is_ok());
    }
}
