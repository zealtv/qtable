//! What each enabled parameter wants sent to each recipient: address, mapped value, send mode,
//! Threshold and delay. The output stages do the sending, on frames.
use super::output_stage::slot::Settings;
use super::*;
use crate::model::{OscArgument, ParameterRef, Track, parameter_value_flow};
use crate::source::Source;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Control {
    pub target: ParameterRef,
    /// `target`'s handle for the sends it makes, hashed once here, not per send.
    pub source: Source,
    pub output: TrackId,
    pub address: String,
    /// The value in its receiver's OSC type and units.
    pub send: SendValues,
    pub settings: Settings,
}

pub(super) fn controls(project: &Project) -> Vec<Control> {
    project
        .tracks
        .iter()
        .chain(&project.outputs)
        .chain([&project.main])
        .flat_map(Track::parameters)
        .flat_map(|target| {
            project
                .sending_parameter_recipients(&target)
                .into_iter()
                .filter_map(move |output| {
                    let parameter = project.parameter(&target)?;
                    Some(Control {
                        source: target.source(),
                        target: target.clone(),
                        output: output.id,
                        address: project.parameter_address(&target, output.id)?,
                        send: send_values(&parameter)?,
                        settings: Settings {
                            mode: parameter.output.send_mode,
                            thresholds: parameter
                                .fields
                                .iter()
                                .map(|field| field.threshold)
                                .collect(),
                            delay_ms: project.parameter_delay_ms(&target, output.id),
                        },
                    })
                })
        })
        .collect()
}

/// The one wire conversion boundary for manual and sampled parameter values.
pub(super) fn send_values(parameter: &crate::model::ParameterInfo<'_>) -> Option<SendValues> {
    let template = SendTemplate::new(parameter);
    Some(SendValues(
        template
            .convert(parameter.fields.iter().map(|f| f.value))?
            .into(),
    ))
}

/// Prepared at sync: enum strings and specs never need rebuilding on a frame.
#[derive(Clone)]
pub(super) struct SendTemplate {
    fields: Arc<[WireField]>,
}
#[derive(Clone)]
struct WireField {
    spec: crate::model::ParameterSpec,
    /// The model's one conversion decides what a value selects; this holds its inputs.
    conversion: crate::model::Conversion,
    /// The Enum options as send values, for `Wire::Option`.
    options: Arc<[SendValue]>,
    /// The parameter's mapping, where its kind has one; None passes the value through.
    mapping: Option<crate::model::Mapping>,
}
impl SendTemplate {
    pub fn new(parameter: &crate::model::ParameterInfo<'_>) -> Self {
        Self {
            fields: parameter
                .fields
                .iter()
                .map(|field| WireField {
                    spec: field.spec.clone().into_owned(),
                    conversion: field.conversion(),
                    options: field
                        .options
                        .iter()
                        .map(|o| SendValue::from(o.value.clone()))
                        .collect(),
                    mapping: parameter.mapping,
                })
                .collect(),
        }
    }

    pub fn checked(&self, index: usize, value: f64) -> Option<f64> {
        let spec = &self.fields[index].spec;
        spec.check(value.clamp(spec.min, spec.max)).ok()
    }

    /// The control value argument `index` converts, before its mapping: the setter plus the
    /// offset, clamped by the parameter flow. An Enum ignores the offset, as `sample` does.
    pub fn effective(&self, index: usize, value: f64, offset: f64) -> f64 {
        let field = &self.fields[index];
        if field.enumerated() {
            value
        } else {
            crate::model::effective_value(&field.spec, value, offset)
        }
    }

    pub fn convert(&self, values: impl IntoIterator<Item = f64>) -> Option<Vec<SendValue>> {
        self.fields
            .iter()
            .zip(values)
            .map(|(field, value)| field.convert(value))
            .collect()
    }

    /// One complete sampled message: each argument's setter plus its modulation offset, through
    /// the parameter flow (the one clamp) and the wire conversion.
    pub fn sample(
        &self,
        values: impl IntoIterator<Item = f64>,
        offsets: impl IntoIterator<Item = f64>,
    ) -> Option<SendValues> {
        let mut result = std::array::from_fn(|_| SendValue::Bool(false));
        for (out, (field, (value, offset))) in result
            .iter_mut()
            .zip(self.fields.iter().zip(values.into_iter().zip(offsets)))
        {
            *out = field.convert_offset(value, offset)?;
        }
        Some(SendValues(ValueStorage::Sampled {
            values: result,
            len: self.fields.len(),
        }))
    }
}
impl WireField {
    fn convert(&self, value: f64) -> Option<SendValue> {
        self.convert_offset(value, 0.0)
    }

    /// An Enum's value is an option index: past its options it selects nothing, so a frame sends
    /// nothing rather than the last option; nothing modulates it yet, so it ignores `offset`.
    /// Every other value takes the pipeline, offset and all.
    fn enumerated(&self) -> bool {
        self.conversion.control == crate::model::Control::Enum
    }

    fn convert_offset(&self, value: f64, offset: f64) -> Option<SendValue> {
        use crate::model::Wire;
        let value = if self.enumerated() {
            value
        } else {
            parameter_value_flow(&self.spec, value, offset, self.mapping).ok()?
        };
        Some(match self.conversion.wire(value)? {
            Wire::Float(v) => SendValue::Float(v),
            Wire::Int(v) => SendValue::Int(v),
            Wire::Bool(v) => SendValue::Bool(v),
            Wire::Option(index) => self.options.get(index)?.clone(),
        })
    }
}

/// Wire values stay typed through frame coalescing, including delayed edits.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum SendValue {
    Float(f32),
    Int(i32),
    Bool(bool),
    String(Arc<str>),
}
impl From<OscArgument> for SendValue {
    fn from(value: OscArgument) -> Self {
        match value {
            OscArgument::Float(v) => Self::Float(v),
            OscArgument::Int(v) => Self::Int(v),
            OscArgument::Bool(v) => Self::Bool(v),
            OscArgument::String(v) => Self::String(v.into()),
        }
    }
}
impl SendValue {
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Float(a), Self::Float(b)) => a.to_bits() == b.to_bits(),
            _ => self == other,
        }
    }
    fn distance(&self, other: &Self) -> f64 {
        match (self, other) {
            (Self::Float(a), Self::Float(b)) => (f64::from(*a) - f64::from(*b)).abs(),
            (Self::Int(a), Self::Int(b)) => (f64::from(*a) - f64::from(*b)).abs(),
            (Self::Bool(a), Self::Bool(b)) => {
                if a == b {
                    0.0
                } else {
                    1.0
                }
            }
            _ => f64::INFINITY,
        }
    }
    fn argument(&self) -> rosc::OscType {
        match self {
            Self::Float(v) => rosc::OscType::Float(*v),
            Self::Int(v) => rosc::OscType::Int(*v),
            Self::Bool(v) => rosc::OscType::Bool(*v),
            Self::String(v) => rosc::OscType::String(v.to_string()),
        }
    }
}

/// Manual edits share snapshots; frame samples use bounded inline storage so retaining
/// a sample (including last-sent and delayed histories) never allocates or aliases mutation.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SendValues(pub ValueStorage);
// Boxing the bounded sample would reintroduce the per-frame allocation this storage avoids.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
pub(super) enum ValueStorage {
    Shared(Arc<[SendValue]>),
    Sampled {
        values: [SendValue; crate::model::FieldDef::MAX_ARGUMENTS],
        len: usize,
    },
}
impl std::ops::Deref for ValueStorage {
    type Target = [SendValue];
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Shared(values) => values,
            Self::Sampled { values, len } => &values[..*len],
        }
    }
}
impl PartialEq for ValueStorage {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}
impl From<Vec<SendValue>> for ValueStorage {
    fn from(values: Vec<SendValue>) -> Self {
        Self::Shared(values.into())
    }
}
impl From<&[SendValue]> for ValueStorage {
    fn from(values: &[SendValue]) -> Self {
        Self::Shared(values.into())
    }
}
#[cfg(test)]
impl ValueStorage {
    pub fn shared(&self) -> &Arc<[SendValue]> {
        match self {
            Self::Shared(values) => values,
            _ => panic!("expected shared manual values"),
        }
    }
}
impl From<SendValue> for SendValues {
    fn from(value: SendValue) -> Self {
        Self(ValueStorage::Shared(Arc::from([value])))
    }
}
impl From<f32> for SendValues {
    fn from(value: f32) -> Self {
        SendValue::Float(value).into()
    }
}
impl SendValues {
    pub fn same(&self, other: &Self) -> bool {
        self.0.len() == other.0.len() && self.0.iter().zip(other.0.iter()).all(|(a, b)| a.same(b))
    }
    pub fn holds(&self, last: &Self, thresholds: &[f64]) -> bool {
        !self.same(last)
            && self.0.len() == last.0.len()
            && self.0.len() == thresholds.len()
            && self
                .0
                .iter()
                .zip(last.0.iter())
                .zip(thresholds)
                .all(|((a, b), threshold)| {
                    std::mem::discriminant(a) == std::mem::discriminant(b)
                        && (a.same(b) || a.distance(b) < *threshold)
                })
    }
    pub fn arguments(&self) -> Vec<rosc::OscType> {
        self.0.iter().map(SendValue::argument).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        DeviceId, DeviceRef, EntryKey, FieldDef, FieldKey, FieldType, OscAddress, ParameterDef,
        SendMode,
    };

    /// One parameter with an argument of each wire type, so one table covers every conversion.
    fn project() -> (Project, ParameterRef) {
        let mut track = Track::new(TrackId(1), "Track", 0);
        let device = track.first_target_mut_or_insert(|| DeviceId(1));
        let fields = [
            ("f", FieldType::Float),
            ("i", FieldType::Int),
            ("b", FieldType::Bool),
            ("e", FieldType::String),
        ]
        .map(|(key, kind)| FieldDef::new(FieldKey(key.into()), kind, true))
        .to_vec();
        device.target_mut().unwrap().parameters.push(ParameterDef {
            key: EntryKey("p".into()),
            name: String::new(),
            path: OscAddress::Relative("/p".into()),
            fields,
            send_mode: SendMode::Continuous,
        });
        let target = ParameterRef {
            track: TrackId(1),
            device: DeviceRef::Chain(DeviceId(1)),
            key: crate::model::ParameterKey("p".into()),
        };
        (
            Project {
                tracks: vec![track],
                ..Project::default()
            },
            target,
        )
    }

    #[test]
    fn a_sent_frame_converts_as_every_other_client_does() {
        let (project, target) = project();
        let info = project.parameter(&target).unwrap();
        let template = SendTemplate::new(&info);
        // Whole and fractional values, and the Enum's two option indexes.
        for value in [0.0, 0.4, 0.5, 1.0] {
            for (position, field) in info.fields.iter().enumerate() {
                assert_eq!(
                    template.fields[position].convert(value),
                    field.argument(value).map(SendValue::from),
                    "{} at {value}",
                    field.key.0
                );
            }
        }
    }

    #[test]
    fn every_parameter_takes_the_pipeline_except_that_an_enum_index_past_its_options_sends_nothing()
    {
        let (project, target) = project();
        let info = project.parameter(&target).unwrap();
        let template = SendTemplate::new(&info);
        // A Float past its range is clamped to the spec first.
        assert_eq!(template.fields[0].convert(1.6), Some(SendValue::Float(1.0)));
        // An Enum index past its options selects nothing, here and in every other client.
        assert_eq!(template.fields[3].convert(5.0), None);
        assert_eq!(template.convert([0.0, 0.0, 0.0, 2.0]), None);
        assert_eq!(info.fields[3].argument(2.0), None);
        // A negative index saturates to the first option, as everywhere.
        assert_eq!(
            template.fields[3].convert(-3.0),
            template.fields[3].convert(0.0)
        );
    }

    #[test]
    fn a_target_value_passes_the_pipeline_untouched_whatever_its_range() {
        let (mut project, target) = project();
        // A range wider than a default Mapping's [0, 1] input must not squeeze the value.
        let field = &mut project.tracks[0].devices[0]
            .target_mut()
            .unwrap()
            .parameters[0]
            .fields[0];
        field.range = Some([0.0, 127.0]);
        field.value = Some(100.5);
        let info = project.parameter(&target).unwrap();
        let template = SendTemplate::new(&info);
        assert_eq!(
            template.fields[0].convert(100.5),
            Some(SendValue::Float(100.5))
        );
        assert_eq!(
            template.fields[1].convert(0.3),
            Some(SendValue::Int(0)),
            "an Int argument still rounds after the pipeline"
        );
    }
}
