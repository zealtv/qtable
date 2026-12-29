//! The Particles device's parameters: ordinary qtable parameters, listed in the Envelopes
//! chooser, automatable by clip envelopes and mappable, but with no OSC address of their own (the
//! device sends a stream, not parameter values), so they get no send slot and plan no jump.
//!
//! One table (`particle_parameters!`) gives each parameter its enum variant, its stored field, its
//! key, its range, its control and the motion mode it belongs to. A position and a length are
//! stored in the device's units, as the receiver gets them (the spec: "Positions and size are sent
//! in those units"). Their ranges follow the bounds: a position ranges over the bounds on its
//! axis, and every length (a size, a speed in units a second, a radius, a spacing) ranges from 0
//! to the larger span, one scale for both axes, so a circle stays a circle on bounds that are not
//! square. `ParticleParameter::spec` builds the spec from the bounds; a settings edit that moves
//! the bounds conforms the stored values and the envelopes to the new ranges.
//! Whatever the device reads once when it is built (bounds, templates, seed, id offset) is a
//! setting, in `ParticlesSettings`; whatever it reads every tick is a parameter, here.
use super::*;
use std::borrow::Cow;
use std::sync::OnceLock;

/// How the points move. Each mode's parameters are always present, and envelopes and mappings
/// reach them in any mode; the face shows only the chosen mode's (`ParticleParameter::applies_to`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleMotion {
    /// A smooth random walk.
    Drift,
    /// Straight lines that turn at the edges.
    Bounce,
    /// A circle round a centre.
    Orbit,
    /// Separation, alignment and cohesion between the points.
    Flock,
}

impl ParticleMotion {
    pub const ALL: [Self; 4] = [Self::Drift, Self::Bounce, Self::Orbit, Self::Flock];

    pub fn label(self) -> &'static str {
        match self {
            Self::Drift => "Drift",
            Self::Bounce => "Bounce",
            Self::Orbit => "Orbit",
            Self::Flock => "Flock",
        }
    }

    /// The mode a stored option index names; an index out of range takes the nearest.
    pub fn from_value(value: f64) -> Self {
        Self::ALL[option_index(value, Self::ALL.len())]
    }
}

/// What a point does at the edge of the bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleEdges {
    /// Leaves one side and comes in at the other.
    Wrap,
    /// Turns back.
    Bounce,
    /// Stops at the edge.
    Clamp,
}

impl ParticleEdges {
    pub const ALL: [Self; 3] = [Self::Wrap, Self::Bounce, Self::Clamp];

    pub fn label(self) -> &'static str {
        match self {
            Self::Wrap => "Wrap",
            Self::Bounce => "Bounce",
            Self::Clamp => "Clamp",
        }
    }

    pub fn from_value(value: f64) -> Self {
        Self::ALL[option_index(value, Self::ALL.len())]
    }
}

fn option_index(value: f64, count: usize) -> usize {
    if value.is_nan() {
        return 0;
    }
    (value.round().max(0.0) as usize).min(count - 1)
}

fn options_of(labels: impl Iterator<Item = &'static str>) -> Vec<EnumOption> {
    labels
        .map(|label| EnumOption {
            label: label.into(),
            value: OscArgument::String(label.to_lowercase()),
        })
        .collect()
}

fn motion_options() -> &'static [EnumOption] {
    static OPTIONS: OnceLock<Vec<EnumOption>> = OnceLock::new();
    OPTIONS.get_or_init(|| options_of(ParticleMotion::ALL.into_iter().map(ParticleMotion::label)))
}

fn edge_options() -> &'static [EnumOption] {
    static OPTIONS: OnceLock<Vec<EnumOption>> = OnceLock::new();
    OPTIONS.get_or_init(|| options_of(ParticleEdges::ALL.into_iter().map(ParticleEdges::label)))
}

const WHOLE: ParameterKind = ParameterKind::Quantised { step: 1.0 };
const CONTINUOUS: ParameterKind = ParameterKind::Continuous;
const OFF_ON: ParameterKind = ParameterKind::Enum(&["Off", "On"]);

/// Where a parameter's range comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Range {
    /// The same whatever the bounds: a count, a time, a rate, a fraction of a turn.
    Fixed { min: f64, max: f64, default: f64 },
    /// A length in the device's units, 0 to the larger span. The default is stated in units (the
    /// bopOS preset's metres) and kept inside the range for smaller bounds.
    Length { default: f64 },
    /// A position along x, over the bounds; the default is the middle.
    AlongX,
    /// A position along y, over the bounds; the default is the middle.
    AlongY,
}

impl Range {
    const fn fixed(min: f64, max: f64, default: f64) -> Self {
        Self::Fixed { min, max, default }
    }

    /// The range's lowest, highest and default values for these bounds.
    fn resolve(self, bounds: &ParticleBounds) -> (f64, f64, f64) {
        match self {
            Self::Fixed { min, max, default } => (min, max, default),
            Self::Length { default } => {
                let max = bounds.size_scale();
                (0.0, max, default.min(max))
            }
            Self::AlongX => (
                bounds.x_min,
                bounds.x_max,
                bounds.x_min + bounds.x_span() / 2.0,
            ),
            Self::AlongY => (
                bounds.y_min,
                bounds.y_max,
                bounds.y_min + bounds.y_span() / 2.0,
            ),
        }
    }
}

/// The one table. Columns: variant, stored field, key, name, range, spec kind, unit,
/// argument type, control, the motion mode it belongs to.
macro_rules! particle_parameters {
    ($(
        $variant:ident, $field:ident, $key:literal, $name:literal,
        $range:expr, $kind:expr, $unit:expr,
        $value_type:ident, $control:ident, $mode:expr;
    )*) => {
        /// A parameter of the device, in display order.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum ParticleParameter {
            $($variant,)*
        }

        impl ParticleParameter {
            /// Every parameter, in display order; `index` is the position in this list.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)*];

            /// The stable key an envelope, a mapping and a stored reference name it by.
            pub fn key(self) -> &'static str {
                match self {
                    $(Self::$variant => $key,)*
                }
            }

            /// The parameter a key names. A direct match, so a lookup builds nothing.
            pub fn from_key(key: &str) -> Option<Self> {
                match key {
                    $($key => Some(Self::$variant),)*
                    _ => None,
                }
            }

            pub fn value_type(self) -> FieldType {
                match self {
                    $(Self::$variant => FieldType::$value_type,)*
                }
            }

            pub fn control(self) -> Control {
                match self {
                    $(Self::$variant => Control::$control,)*
                }
            }

            /// The parameter's spec for a device with these bounds.
            pub fn spec(self, bounds: &ParticleBounds) -> ParameterSpec {
                match self {
                    $(Self::$variant => {
                        let (min, max, default) = $range.resolve(bounds);
                        ParameterSpec {
                            name: Cow::Borrowed($name),
                            min,
                            max,
                            default,
                            kind: $kind,
                            unit: $unit,
                        }
                    })*
                }
            }

            /// The motion mode whose parameter this is; None for one every mode shares.
            pub fn mode(self) -> Option<ParticleMotion> {
                match self {
                    $(Self::$variant => $mode,)*
                }
            }
        }

        /// The stored value of every parameter, each in its own control units.
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct ParticleValues {
            $(pub $field: f64,)*
        }

        impl ParticleValues {
            /// The defaults for a device with these bounds: lengths and positions in its units.
            pub fn for_bounds(bounds: &ParticleBounds) -> Self {
                Self { $($field: ParticleParameter::$variant.spec(bounds).default,)* }
            }
        }

        impl Default for ParticleValues {
            fn default() -> Self {
                Self::for_bounds(&ParticleBounds::default())
            }
        }

        impl ParticleValues {
            pub fn get(&self, parameter: ParticleParameter) -> f64 {
                match parameter {
                    $(ParticleParameter::$variant => self.$field,)*
                }
            }

            pub fn set(&mut self, parameter: ParticleParameter, value: f64) {
                match parameter {
                    $(ParticleParameter::$variant => self.$field = value,)*
                }
            }
        }
    };
}

use ParticleMotion::{Bounce, Drift, Flock, Orbit};

particle_parameters! {
    Count, count, "count", "Count",
        Range::fixed(0.0, MAX_POINTS as f64, 3.0), WHOLE, Unit::None, Int, NumberBox, None;
    Size, size, "size", "Size",
        Range::Length { default: 1.0 }, CONTINUOUS, Unit::None, Float, Slider, None;
    SizeSpread, size_spread, "size-spread", "Size Spread",
        Range::Length { default: 0.0 }, CONTINUOUS, Unit::None, Float, Slider, None;
    ExpandIn, expand_in, "expand-in", "Expand In",
        Range::fixed(0.0, 10.0, 0.0), CONTINUOUS, Unit::Seconds, Float, NumberBox, None;
    ShrinkOut, shrink_out, "shrink-out", "Shrink Out",
        Range::fixed(0.0, 10.0, 0.0), CONTINUOUS, Unit::Seconds, Float, NumberBox, None;
    Motion, motion, "motion", "Motion",
        Range::fixed(0.0, 3.0, 0.0), WHOLE, Unit::None, String, Enum, None;
    DriftSpeed, drift_speed, "drift-speed", "Drift Speed",
        Range::Length { default: 0.5 }, CONTINUOUS, Unit::None, Float, Slider, Some(Drift);
    DriftWander, drift_wander, "drift-wander", "Drift Wander",
        Range::fixed(0.0, 1.0, 0.5), CONTINUOUS, Unit::None, Float, Slider, Some(Drift);
    BounceSpeed, bounce_speed, "bounce-speed", "Bounce Speed",
        Range::Length { default: 1.0 }, CONTINUOUS, Unit::None, Float, Slider, Some(Bounce);
    BounceHeadingSpread, bounce_heading_spread, "bounce-heading-spread", "Bounce Heading Spread",
        Range::fixed(0.0, 1.0, 1.0), CONTINUOUS, Unit::None, Float, Slider, Some(Bounce);
    OrbitCentreX, orbit_centre_x, "orbit-centre-x", "Orbit Centre X",
        Range::AlongX, CONTINUOUS, Unit::None, Float, Slider, Some(Orbit);
    OrbitCentreY, orbit_centre_y, "orbit-centre-y", "Orbit Centre Y",
        Range::AlongY, CONTINUOUS, Unit::None, Float, Slider, Some(Orbit);
    OrbitRadius, orbit_radius, "orbit-radius", "Orbit Radius",
        Range::Length { default: 3.0 }, CONTINUOUS, Unit::None, Float, Slider, Some(Orbit);
    OrbitPeriod, orbit_period, "orbit-period", "Orbit Period",
        Range::fixed(0.1, 600.0, 20.0), CONTINUOUS, Unit::Seconds, Float, NumberBox, Some(Orbit);
    OrbitPhaseSpread, orbit_phase_spread, "orbit-phase-spread", "Orbit Phase Spread",
        Range::fixed(0.0, 1.0, 1.0), CONTINUOUS, Unit::None, Float, Slider, Some(Orbit);
    FlockSpeedLimit, flock_speed_limit, "flock-speed-limit", "Flock Speed Limit",
        Range::Length { default: 1.0 }, CONTINUOUS, Unit::None, Float, Slider, Some(Flock);
    FlockSeparation, flock_separation, "flock-separation", "Flock Separation",
        Range::Length { default: 1.0 }, CONTINUOUS, Unit::None, Float, Slider, Some(Flock);
    FlockAlignment, flock_alignment, "flock-alignment", "Flock Alignment",
        Range::fixed(0.0, 1.0, 0.5), CONTINUOUS, Unit::None, Float, Slider, Some(Flock);
    FlockCohesion, flock_cohesion, "flock-cohesion", "Flock Cohesion",
        Range::fixed(0.0, 1.0, 0.5), CONTINUOUS, Unit::None, Float, Slider, Some(Flock);
    FlockHeading, flock_heading, "flock-heading", "Flock Heading",
        Range::fixed(0.0, 1.0, 0.0), CONTINUOUS, Unit::None, Float, Slider, Some(Flock);
    CentreX, centre_x, "centre-x", "Centre X",
        Range::AlongX, CONTINUOUS, Unit::None, Float, Slider, None;
    CentreY, centre_y, "centre-y", "Centre Y",
        Range::AlongY, CONTINUOUS, Unit::None, Float, Slider, None;
    Spread, spread, "spread", "Spread",
        Range::Length { default: 2.5 }, CONTINUOUS, Unit::None, Float, Slider, None;
    Edges, edges, "edges", "Edges",
        Range::fixed(0.0, 2.0, 1.0), WHOLE, Unit::None, String, Enum, None;
    Rate, rate, "rate", "Rate",
        Range::fixed(1.0, 60.0, 25.0), CONTINUOUS, Unit::Hertz, Float, NumberBox, None;
    KeepAlive, keep_alive, "keep-alive", "Keep-alive",
        Range::fixed(0.0, 60.0, 1.0), CONTINUOUS, Unit::Hertz, Float, NumberBox, None;
    Clear, clear, "clear", "Clear",
        Range::fixed(0.0, 1.0, 0.0), OFF_ON, Unit::None, Bool, Toggle, None;
}

impl ParticleParameter {
    /// The position in `ALL`, which is the index `Tick::value` takes for this parameter (each
    /// parameter has one argument).
    pub fn index(self) -> usize {
        self as usize
    }

    /// The names of an Enum parameter's options, in index order; empty for any other.
    pub fn options(self) -> &'static [EnumOption] {
        match self {
            Self::Motion => motion_options(),
            Self::Edges => edge_options(),
            _ => &[],
        }
    }

    /// How an envelope may move it: a toggle or an enum steps, a whole number is stepped, the
    /// rest slide.
    pub fn axis(self) -> Axis {
        match self.control() {
            Control::Toggle | Control::Enum => Axis::Discrete,
            _ if self.value_type() == FieldType::Int => Axis::Stepped,
            _ => Axis::Continuous,
        }
    }

    /// Whether the parameter does anything while `motion` is chosen: one every mode shares
    /// always does, a mode's own only in that mode. The face shows only those that do.
    pub fn applies_to(self, motion: ParticleMotion) -> bool {
        self.mode().is_none_or(|mode| mode == motion)
    }
}

impl ParticleValues {
    /// The chosen motion mode.
    pub fn motion_mode(&self) -> ParticleMotion {
        ParticleMotion::from_value(self.motion)
    }

    /// The chosen edge behaviour.
    pub fn edge_mode(&self) -> ParticleEdges {
        ParticleEdges::from_value(self.edges)
    }

    /// How many points there are: Count rounded to a whole number within the bound.
    pub fn points(&self) -> usize {
        (self.count.round().max(0.0) as usize).min(MAX_POINTS)
    }

    /// Each value brought inside the range these bounds give it (a value no range allows takes
    /// the default). A settings edit that moves the bounds does this before it validates.
    pub fn conformed(&self, bounds: &ParticleBounds) -> Self {
        let mut values = self.clone();
        for parameter in ParticleParameter::ALL {
            let spec = parameter.spec(bounds);
            let value = self.get(*parameter);
            let value = if value.is_finite() {
                spec.check(value.clamp(spec.min, spec.max))
                    .unwrap_or(spec.default)
            } else {
                spec.default
            };
            values.set(*parameter, value);
        }
        values
    }

    pub(super) fn validate(&self, bounds: &ParticleBounds) -> ModelResult {
        for parameter in ParticleParameter::ALL {
            let value = self.get(*parameter);
            require(
                parameter
                    .spec(bounds)
                    .check(value)
                    .is_ok_and(|checked| checked == value),
                "a Particles parameter holds a value its range and steps don't allow",
            )?;
        }
        Ok(())
    }
}

impl ParticlesDevice {
    fn info(&self, parameter: ParticleParameter) -> ParameterInfo<'_> {
        let spec = parameter.spec(&self.settings.bounds);
        ParameterInfo {
            key: ParameterKey(parameter.key().into()),
            name: spec.name.clone(),
            fields: vec![FieldInfo {
                key: Cow::Owned(FieldKey("value".into())),
                name: spec.name.clone(),
                spec: Cow::Owned(spec),
                value: self.values.get(parameter),
                value_type: parameter.value_type(),
                control: parameter.control(),
                options: Cow::Borrowed(parameter.options()),
                alpha: true,
                threshold: 0.0,
                axis: parameter.axis(),
                variable: None,
            }],
            // No address (`address_piece` answers None): the parameter sends nothing itself.
            output: Cow::Owned(ParameterOutput::default()),
            mapping: None,
            enabled: true,
            spans: Vec::new(),
        }
    }
}

impl ParameterHost for ParticlesDevice {
    fn host_name(&self) -> Cow<'_, str> {
        "Particles".into()
    }
    fn parameters(&self) -> Vec<ParameterInfo<'_>> {
        ParticleParameter::ALL
            .iter()
            .map(|parameter| self.info(*parameter))
            .collect()
    }
    fn parameter(&self, key: &ParameterKey) -> Option<ParameterInfo<'_>> {
        Some(self.info(ParticleParameter::from_key(&key.0)?))
    }
    fn set_values(&mut self, key: &ParameterKey, checked: &[(FieldKey, f64)]) {
        if let (Some(parameter), Some((_, value))) =
            (ParticleParameter::from_key(&key.0), checked.first())
        {
            self.values.set(parameter, *value);
        }
    }
    fn address_piece(&self, _key: &ParameterKey) -> Option<OscAddress> {
        None
    }
}
