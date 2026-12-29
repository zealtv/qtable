//! The Delivery device: a Processor that decides which of the messages reaching it go on, and how
//! often each is said (decided 2026-12-29). Changes Only drops a value that repeats the last one let
//! through; Pass Again lets a repeat through after a time; Resend says a value again a moment later.
//!
//! What it stores is here. What it does to a message is the scheduler's stage.
//!
//! Format 32 stores one thing a later build may do as well, hits that are resent. This build refuses a
//! set that asks for it (`DeliveryDevice::validate`) rather than open it and send less than it asks for.
use super::*;
use std::borrow::Cow;

/// What a Delivery does with the hits it picks: messages a clip, a hand or a mapping fired, as
/// against a parameter's value or a generator's stream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeliveryHits {
    /// They pass untouched: every kick equals the last kick.
    #[default]
    Pass,
    /// They are values like any other: a hit that repeats the last message is dropped.
    Filter,
    /// Filtered, and resent as values are. Stored for a later build; refused in this one.
    FilterAndResend,
}

impl DeliveryHits {
    /// What the chooser offers.
    pub const ALL: [Self; 2] = [Self::Pass, Self::Filter];

    pub fn label(self) -> &'static str {
        match self {
            Self::Pass => "Pass",
            Self::Filter => "Filter",
            Self::FilterAndResend => "Filter and Resend",
        }
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// A Delivery's stored settings and values. A field at its default is left out of the file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DeliveryDevice {
    /// The messages it acts on (`Pick`); every other passes. Empty is all of them.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub messages: String,
    #[serde(skip_serializing_if = "DeliveryHits::is_default")]
    pub hits: DeliveryHits,
    /// Drop a value that equals the last one let through.
    #[serde(skip_serializing_if = "is_true")]
    pub changes_only: bool,
    /// How many of a message's first arguments say, with its address, what the value belongs to:
    /// 1 for a stream that sends every point to one address with the point's id in front.
    #[serde(skip_serializing_if = "is_zero")]
    pub key_arguments: u8,
    /// Let a repeat through once `pass_again` seconds have gone by.
    #[serde(skip_serializing_if = "is_true")]
    pub pass_again_on: bool,
    #[serde(skip_serializing_if = "is_default_pass_again")]
    pub pass_again: f64,
    /// Say each value that goes on again, `sent` times in all.
    #[serde(skip_serializing_if = "is_false")]
    pub resend: bool,
    /// How many times a message is sent in all.
    #[serde(skip_serializing_if = "is_default_sent")]
    pub sent: u8,
    /// Milliseconds between one sending and the next.
    #[serde(skip_serializing_if = "is_default_gap")]
    pub gap_ms: f64,
}

impl Default for DeliveryDevice {
    fn default() -> Self {
        Self {
            messages: String::new(),
            hits: DeliveryHits::default(),
            changes_only: true,
            key_arguments: 0,
            pass_again_on: true,
            pass_again: Self::PASS_AGAIN,
            resend: false,
            sent: Self::SENT,
            gap_ms: Self::GAP_MS,
        }
    }
}

fn is_zero(value: &u8) -> bool {
    *value == 0
}
fn is_default_pass_again(value: &f64) -> bool {
    *value == DeliveryDevice::PASS_AGAIN
}
fn is_default_sent(value: &u8) -> bool {
    *value == DeliveryDevice::SENT
}
fn is_default_gap(value: &f64) -> bool {
    *value == DeliveryDevice::GAP_MS
}

impl DeliveryDevice {
    /// The most arguments a key may take.
    pub const MAX_KEY_ARGUMENTS: u8 = 4;
    /// Pass Again's shortest, longest and first time, in seconds.
    pub const MIN_PASS_AGAIN: f64 = 0.1;
    pub const MAX_PASS_AGAIN: f64 = 10.0;
    pub const PASS_AGAIN: f64 = 1.0;
    /// How often a value may be sent in all, and how often it is on a new device.
    pub const MIN_SENT: u8 = 2;
    pub const MAX_SENT: u8 = 4;
    pub const SENT: u8 = 3;
    /// Gap's shortest, longest and first time.
    pub const MIN_GAP_MS: f64 = 5.0;
    pub const MAX_GAP_MS: f64 = 500.0;
    pub const GAP_MS: f64 = 40.0;

    pub fn validate(&self) -> ModelResult {
        Pick::parse(&self.messages)?;
        require(
            self.key_arguments <= Self::MAX_KEY_ARGUMENTS,
            "Delivery takes at most 4 key arguments",
        )?;
        require(
            (Self::MIN_PASS_AGAIN..=Self::MAX_PASS_AGAIN).contains(&self.pass_again),
            "Delivery's Pass Again is between 0.1 and 10 seconds",
        )?;
        require(
            (Self::MIN_SENT..=Self::MAX_SENT).contains(&self.sent),
            "Delivery's Sent is between 2 and 4",
        )?;
        require(
            (Self::MIN_GAP_MS..=Self::MAX_GAP_MS).contains(&self.gap_ms),
            "Delivery's Gap is between 5 and 500 milliseconds",
        )?;
        require(
            self.hits != DeliveryHits::FilterAndResend,
            "Delivery resends hits, which needs a newer build",
        )
    }
}

/// What an edit of a Delivery's rail and panel replaces whole (`ProjectEdit::SetDelivery`). Its
/// parameters aren't among it: `SetParameter` sets those, as a hand, a lane or a mapping does.
#[derive(Clone, Debug, PartialEq)]
pub struct DeliverySettings {
    pub messages: String,
    pub hits: DeliveryHits,
    pub key_arguments: u8,
}

/// A value of the device that a clip's lane, a mapping and a hand move; the stage reads it at each
/// message's own beat. Decided 2026-12-29: the pick, Hits and Key Arguments are settings, not these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeliveryParameter {
    ChangesOnly,
    Resend,
    PassAgainOn,
    PassAgain,
    Sent,
    Gap,
}

impl DeliveryParameter {
    /// Every parameter, in display order; `index` is the position in this list.
    pub const ALL: &'static [Self] = &[
        Self::ChangesOnly,
        Self::Resend,
        Self::PassAgainOn,
        Self::PassAgain,
        Self::Sent,
        Self::Gap,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    /// The stable key an envelope, a mapping and a stored reference name it by.
    pub fn key(self) -> &'static str {
        match self {
            Self::ChangesOnly => "changes-only",
            Self::Resend => "resend",
            Self::PassAgainOn => "pass-again-on",
            Self::PassAgain => "pass-again",
            Self::Sent => "sent",
            Self::Gap => "gap",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|p| p.key() == key)
    }

    fn is_switch(self) -> bool {
        matches!(self, Self::ChangesOnly | Self::Resend | Self::PassAgainOn)
    }

    pub fn spec(self) -> ParameterSpec {
        let (name, min, max, default) = match self {
            Self::ChangesOnly => ("Changes Only", 0.0, 1.0, 1.0),
            Self::Resend => ("Resend", 0.0, 1.0, 0.0),
            Self::PassAgainOn => ("Pass Again On", 0.0, 1.0, 1.0),
            Self::PassAgain => (
                "Pass Again",
                DeliveryDevice::MIN_PASS_AGAIN,
                DeliveryDevice::MAX_PASS_AGAIN,
                DeliveryDevice::PASS_AGAIN,
            ),
            Self::Sent => (
                "Sent",
                f64::from(DeliveryDevice::MIN_SENT),
                f64::from(DeliveryDevice::MAX_SENT),
                f64::from(DeliveryDevice::SENT),
            ),
            Self::Gap => (
                "Gap",
                DeliveryDevice::MIN_GAP_MS,
                DeliveryDevice::MAX_GAP_MS,
                DeliveryDevice::GAP_MS,
            ),
        };
        ParameterSpec {
            name: Cow::Borrowed(name),
            min,
            max,
            default,
            kind: match self {
                Self::PassAgain => ParameterKind::Continuous,
                Self::Sent | Self::Gap => ParameterKind::Quantised { step: 1.0 },
                _ => ParameterKind::Enum(&["Off", "On"]),
            },
            unit: match self {
                Self::PassAgain => Unit::Seconds,
                Self::Gap => Unit::Milliseconds,
                _ => Unit::None,
            },
        }
    }
}

impl DeliveryDevice {
    pub fn settings(&self) -> DeliverySettings {
        DeliverySettings {
            messages: self.messages.clone(),
            hits: self.hits,
            key_arguments: self.key_arguments,
        }
    }

    pub fn set(&mut self, settings: DeliverySettings) {
        self.messages = settings.messages;
        self.hits = settings.hits;
        self.key_arguments = settings.key_arguments;
    }

    /// The stored value of `parameter`, a switch as 0 or 1.
    pub fn value(&self, parameter: DeliveryParameter) -> f64 {
        match parameter {
            DeliveryParameter::ChangesOnly => f64::from(self.changes_only),
            DeliveryParameter::PassAgainOn => f64::from(self.pass_again_on),
            DeliveryParameter::PassAgain => self.pass_again,
            DeliveryParameter::Resend => f64::from(self.resend),
            DeliveryParameter::Sent => f64::from(self.sent),
            DeliveryParameter::Gap => self.gap_ms,
        }
    }

    fn info(&self, parameter: DeliveryParameter) -> ParameterInfo<'_> {
        let spec = parameter.spec();
        let switch = parameter.is_switch();
        ParameterInfo {
            key: ParameterKey(parameter.key().into()),
            name: spec.name.clone(),
            fields: vec![FieldInfo {
                key: Cow::Owned(FieldKey("value".into())),
                name: spec.name.clone(),
                spec: Cow::Owned(spec),
                value: self.value(parameter),
                value_type: match parameter {
                    DeliveryParameter::Sent => FieldType::Int,
                    _ if switch => FieldType::Bool,
                    _ => FieldType::Float,
                },
                control: if switch {
                    Control::Toggle
                } else {
                    Control::NumberBox
                },
                options: Cow::Borrowed(&[]),
                alpha: true,
                threshold: 0.0,
                axis: match parameter {
                    DeliveryParameter::Sent => Axis::Stepped,
                    _ if switch => Axis::Discrete,
                    _ => Axis::Continuous,
                },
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

impl ParameterHost for DeliveryDevice {
    fn host_name(&self) -> Cow<'_, str> {
        "Delivery".into()
    }
    fn parameters(&self) -> Vec<ParameterInfo<'_>> {
        let parameters = DeliveryParameter::ALL.iter();
        parameters.map(|parameter| self.info(*parameter)).collect()
    }
    fn parameter(&self, key: &ParameterKey) -> Option<ParameterInfo<'_>> {
        Some(self.info(DeliveryParameter::from_key(&key.0)?))
    }
    fn set_values(&mut self, key: &ParameterKey, checked: &[(FieldKey, f64)]) {
        let Some((_, value)) = checked.first() else {
            return;
        };
        match DeliveryParameter::from_key(&key.0) {
            Some(DeliveryParameter::ChangesOnly) => self.changes_only = *value >= 0.5,
            Some(DeliveryParameter::PassAgainOn) => self.pass_again_on = *value >= 0.5,
            Some(DeliveryParameter::PassAgain) => self.pass_again = *value,
            Some(DeliveryParameter::Resend) => self.resend = *value >= 0.5,
            Some(DeliveryParameter::Sent) => self.sent = value.round() as u8,
            Some(DeliveryParameter::Gap) => self.gap_ms = *value,
            None => {}
        }
    }
    fn address_piece(&self, _: &ParameterKey) -> Option<OscAddress> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_delivery_stores_nothing() {
        let text = ron::to_string(&DeliveryDevice::default()).unwrap();
        assert_eq!(text, "()");
        let read: DeliveryDevice = ron::from_str("()").unwrap();
        assert_eq!(read, DeliveryDevice::default());
        assert!(read.changes_only && read.pass_again_on && !read.resend);
    }

    #[test]
    fn values_out_of_range_are_refused() {
        let with = |change: &dyn Fn(&mut DeliveryDevice)| {
            let mut device = DeliveryDevice::default();
            change(&mut device);
            device.validate()
        };
        assert!(with(&|_| ()).is_ok());
        assert!(with(&|d| d.messages = "/p/*/pos".into()).is_ok());
        assert!(with(&|d| d.messages = "pad".into()).is_err());
        assert!(with(&|d| d.key_arguments = 4).is_ok());
        assert!(with(&|d| d.key_arguments = 5).is_err());
        for (time, valid) in [(0.1, true), (10.0, true), (0.0, false), (10.5, false)] {
            assert_eq!(with(&|d| d.pass_again = time).is_ok(), valid, "{time}");
        }
        assert!(with(&|d| d.pass_again = f64::NAN).is_err());
        for (sent, valid) in [(2, true), (4, true), (1, false), (5, false)] {
            assert_eq!(with(&|d| d.sent = sent).is_ok(), valid, "{sent}");
        }
        for (gap, valid) in [(5.0, true), (500.0, true), (4.9, false), (501.0, false)] {
            assert_eq!(with(&|d| d.gap_ms = gap).is_ok(), valid, "{gap}");
        }
        assert!(with(&|d| d.gap_ms = f64::NAN).is_err());
    }

    #[test]
    fn what_a_later_build_does_is_refused_by_name() {
        let refusal = |change: &dyn Fn(&mut DeliveryDevice)| {
            let mut device = DeliveryDevice::default();
            change(&mut device);
            device.validate().unwrap_err().0
        };
        let text = refusal(&|d| d.hits = DeliveryHits::FilterAndResend);
        assert!(text.contains("needs a newer build"), "{text}");
    }
}
