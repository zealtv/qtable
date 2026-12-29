//! One form's signature and arguments: its `TYPE`, the per-value attributes spread over its
//! arguments, and each argument's control, range, options and seed, as decided 2026-12-06.

use std::collections::HashSet;

use crate::model::{
    ColourControl, ColourSize, Control, EnumOption, FieldDef, FieldKey, FieldSource, FieldType,
    JointControl, JointKind, OscArgument, RangeEnd, Rgba, SeedSource, TriggerEncoding,
};

use super::super::SourceNode;
use super::super::json::Json;
use super::{NoticeCode, SkipReason};

/// What a `TYPE` describes, when qtable can send it as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Signature {
    /// No editable argument: an empty tag string, `N` or `I`.
    Trigger(TriggerEncoding),
    /// Ordered arguments, each `f`, `i`, `s`, `r`, `T` or `F`.
    Arguments(Vec<char>),
}

/// Read `TYPE`. Brackets are OSC arrays and are never flattened; `I` and `N` are constant slots
/// unless one stands alone; anything wider than 16 arguments is refused, not truncated.
pub(super) fn signature(tag: &str) -> Result<Signature, SkipReason> {
    if tag.contains(['[', ']']) {
        return Err(SkipReason::UnsupportedArray);
    }
    if !tag
        .chars()
        .all(|c| matches!(c, 'f' | 'i' | 's' | 'r' | 'T' | 'F' | 'I' | 'N'))
    {
        return Err(SkipReason::UnsupportedType);
    }
    match tag {
        "" => Ok(Signature::Trigger(TriggerEncoding::Bare)),
        "N" => Ok(Signature::Trigger(TriggerEncoding::Nil)),
        "I" => Ok(Signature::Trigger(TriggerEncoding::Impulse)),
        _ if tag.contains(['I', 'N']) => Err(SkipReason::UnsupportedConstantSlots),
        _ if tag.chars().count() > FieldDef::MAX_ARGUMENTS => Err(SkipReason::ArityLimit),
        _ => Ok(Signature::Arguments(tag.chars().collect())),
    }
}

/// `TYPE` with each `T` and `F` written `B`: one boolean form whatever value it was seen with.
pub(super) fn canonical(tag: &str) -> String {
    tag.chars()
        .map(|c| if matches!(c, 'T' | 'F') { 'B' } else { c })
        .collect()
}

fn value_type(letter: char) -> FieldType {
    match letter {
        'f' => FieldType::Float,
        'i' => FieldType::Int,
        's' => FieldType::String,
        'r' => FieldType::Colour,
        _ => FieldType::Bool,
    }
}

fn slot(value: &Json) -> Option<&Json> {
    (*value != Json::Null).then_some(value)
}

/// A per-value attribute spread over `n` arguments, `None` for an absent or `null` slot. A
/// non-array value applies to every argument (the proposal's shorthand); an array must have
/// one entry per argument, so a one-element array is not shorthand. `None` for a wrong length.
fn per_value(attribute: Option<&Json>, n: usize) -> Option<Vec<Option<&Json>>> {
    match attribute {
        None | Some(Json::Null) => Some(vec![None; n]),
        Some(Json::Array(items)) => (items.len() == n).then(|| items.iter().map(slot).collect()),
        Some(other) => Some(vec![slot(other); n]),
    }
}

/// `VALUE` spread over the arguments; `{}` means no value yet. `None` for a wrong length.
fn values(attribute: Option<&Json>, n: usize) -> Option<Vec<Option<&Json>>> {
    match attribute {
        Some(Json::Object(members)) if members.is_empty() => Some(vec![None; n]),
        other => per_value(other, n),
    }
}

/// The argument a JSON value is on the wire for `letter`, when it is one: a 32-bit float rounded
/// once from the decimal text, an exact 32-bit integer, a string, a colour's `"#RRGGBBAA"`, a boolean.
fn wire(letter: char, value: &Json) -> Option<OscArgument> {
    match letter {
        'f' => value
            .number_text()?
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .map(OscArgument::Float),
        'i' => i32::try_from(value.as_i64()?).ok().map(OscArgument::Int),
        's' => value.as_str().map(|s| OscArgument::String(s.to_owned())),
        'r' => Rgba::parse(value.as_str()?).map(OscArgument::Colour),
        _ => value.as_bool().map(OscArgument::Bool),
    }
}

/// Whether `VALUE` gives a wire value for every argument: the evidence of a held value that
/// event-against-parameter inference reads.
pub(super) fn observed_all(letters: &[char], node: &SourceNode) -> bool {
    values(node.value(), letters.len()).is_some_and(|slots| {
        letters
            .iter()
            .zip(slots)
            .all(|(letter, value)| value.and_then(|v| wire(*letter, v)).is_some())
    })
}

/// The arguments of a form, and the notices they earn.
pub(super) struct Arguments {
    pub fields: Vec<FieldDef>,
    pub notices: Vec<NoticeCode>,
}

/// Build every argument of a form, or refuse the whole form: dropping one argument would change
/// every later position and the receiver's signature.
pub(super) fn arguments(
    letters: &[char],
    parameter: bool,
    node: &SourceNode,
) -> Result<Arguments, SkipReason> {
    let n = letters.len();
    let ranges = per_value(node.range(), n).ok_or(SkipReason::AttributeShape)?;
    let (observed, mut replaced) = match values(node.value(), n) {
        Some(slots) => (slots, false),
        None => (vec![None; n], true),
    };
    let mut hint_shape = false;
    let mut hints = |attribute: Option<&Json>| -> Vec<Option<String>> {
        let Some(slots) = per_value(attribute, n) else {
            hint_shape = true;
            return vec![None; n];
        };
        slots
            .into_iter()
            .map(|s| {
                let text = s.map(|v| v.as_str().map(str::to_owned));
                if text == Some(None) {
                    hint_shape = true;
                }
                text.flatten()
            })
            .collect()
    };
    let units = hints(node.unit());
    let extended = hints(node.extended_type());
    let clipmodes = hints(node.clipmode());
    let (names, names_shape) = match argument_names(node.argument_names(), n) {
        Some(names) => (names, false),
        None => (vec![None; n], true),
    };
    let (mut synthesized, mut duplicates) = (false, false);
    let mut fields = Vec::with_capacity(n);
    for (index, &letter) in letters.iter().enumerate() {
        let shape = domain(letter, parameter, ranges[index])?;
        let (default, seed_source, bad_seed) = seed(letter, &shape, observed[index]);
        replaced |= bad_seed;
        synthesized |= !shape.synthetic.is_empty();
        duplicates |= shape.duplicates;
        fields.push(FieldDef {
            key: FieldKey(format!("arg_{}", index + 1)),
            name: names[index]
                .clone()
                .unwrap_or_else(|| suggested_name(extended[index].as_deref())),
            description: String::new(),
            value_type: value_type(letter),
            control: shape.control,
            range: shape.range,
            options: shape.options,
            default,
            threshold: 0.0,
            set_aside: Default::default(),
            variable: None,
            joint: (parameter && letter == 'r')
                .then(|| JointControl::one_colour(FieldType::Colour)),
            source: Some(FieldSource {
                unit: units[index].clone(),
                extended_type: extended[index].clone(),
                clipmode: clipmodes[index].clone(),
                synthetic_bounds: shape.synthetic,
                seed_source,
            }),
        });
    }
    if parameter {
        join_hinted(&mut fields);
    }
    let notices = [
        (synthesized, NoticeCode::SynthesizedBounds),
        (duplicates, NoticeCode::DuplicateValsRemoved),
        (replaced, NoticeCode::ValueSeedReplaced),
        (hint_shape, NoticeCode::AttributeShape),
        (names_shape, NoticeCode::ArgumentNamesShape),
    ]
    .into_iter()
    .filter_map(|(raised, code)| raised.then_some(code))
    .collect();
    Ok(Arguments { fields, notices })
}

/// The hints of neighbouring arguments that one control plays together: all of a run, in this order. A
/// colour with alpha stands before the one without, which its first three would pass for.
const RUNS: [(JointKind, &[&str]); 4] = {
    const SWATCH: JointKind = JointKind::Colour(ColourControl::new(ColourSize::Swatch));
    [
        (
            JointKind::Xy,
            &["position.cartesian.x", "position.cartesian.y"],
        ),
        (
            SWATCH,
            &[
                "color.rgba.r",
                "color.rgba.g",
                "color.rgba.b",
                "color.rgba.a",
            ],
        ),
        (SWATCH, &["color.rgba.r", "color.rgba.g", "color.rgba.b"]),
        (SWATCH, &["color.rgb.r", "color.rgb.g", "color.rgb.b"]),
    ]
};

/// Gives each run of arguments hinted as one place or one colour the control that plays it. The
/// receiver has to bound them all: a control across an end qtable supplied, which is the wire type's
/// own, could aim at nothing.
fn join_hinted(fields: &mut [FieldDef]) {
    let hinted = |field: &FieldDef, hint: &str| {
        field.source.as_ref().is_some_and(|source| {
            source.extended_type.as_deref() == Some(hint) && source.synthetic_bounds.is_empty()
        })
    };
    for first in 0..fields.len() {
        let joint = RUNS.iter().find_map(|(kind, hints)| {
            let run = fields.get(first..first + hints.len())?;
            let joint = JointControl::new(*kind, hints.len());
            let all = run
                .iter()
                .zip(*hints)
                .all(|(field, hint)| hinted(field, hint));
            (all && joint.check(fields, first).is_ok()).then_some(joint)
        });
        if joint.is_some() {
            fields[first].joint = joint;
        }
    }
}

/// `ARGUMENT_NAMES` spread over `n` arguments: the receiver's name for each, `None` where it gives
/// none (`null`, or text that is empty or only spaces). An absent or `null` attribute names
/// nothing. `None` for an attribute of the wrong shape (not an array, the wrong length, or an
/// entry that is neither a string nor `null`), whose names are then all ignored: a list that
/// doesn't match the arguments can't say which name belongs to which. Unlike the hints, a single
/// value is not shorthand for every argument, since names are meant to differ (as drafted
/// for the OSCQuery proposal on 2026-12-09). This is the one place that reads the attribute.
fn argument_names(attribute: Option<&Json>, n: usize) -> Option<Vec<Option<String>>> {
    match attribute {
        None | Some(Json::Null) => Some(vec![None; n]),
        Some(Json::Array(items)) if items.len() == n => items
            .iter()
            .map(|item| match item {
                Json::Null => Some(None),
                Json::String(text) if text.trim().is_empty() => Some(None),
                Json::String(text) => Some(Some(text.clone())),
                _ => None,
            })
            .collect(),
        Some(_) => None,
    }
}

/// An argument name the semantic hint suggests: the axis or channel of a recognised family.
/// Anything else stays unnamed (Arg n), with the raw hint kept in the source.
fn suggested_name(extended: Option<&str>) -> String {
    let Some((family, part)) = extended.and_then(|e| e.rsplit_once('.')) else {
        return String::new();
    };
    let known = match family {
        "color.rgba" => matches!(part, "r" | "g" | "b" | "a"),
        "color.rgb" => matches!(part, "r" | "g" | "b"),
        "position.cartesian" => matches!(part, "x" | "y" | "z"),
        _ => false,
    };
    if known {
        part.to_ascii_uppercase()
    } else {
        String::new()
    }
}

/// An argument's control, range and options.
#[derive(Debug)]
struct Shape {
    control: Control,
    range: Option<[f64; 2]>,
    options: Vec<EnumOption>,
    /// The range ends qtable supplied.
    synthetic: Vec<RangeEnd>,
    /// A continuous control's bounds as the receiver gave them (the wire domain for a missing
    /// end), before rounding inward: what an observed value is checked against.
    limits: Option<[f64; 2]>,
    /// Whether repeated `VALS` were dropped.
    duplicates: bool,
}

impl Shape {
    fn new(control: Control, range: Option<[f64; 2]>) -> Self {
        Shape {
            control,
            range,
            options: Vec::new(),
            synthetic: Vec::new(),
            limits: None,
            duplicates: false,
        }
    }
}

/// One `RANGE` entry's members; a `null` member counts as absent.
struct Bounds<'a> {
    min: Option<&'a Json>,
    max: Option<&'a Json>,
    vals: Option<&'a Json>,
}

fn bounds(range: Option<&Json>) -> Result<Bounds<'_>, SkipReason> {
    match range {
        None => Ok(Bounds {
            min: None,
            max: None,
            vals: None,
        }),
        Some(object @ Json::Object(_)) => {
            let member = |key| object.get(key).and_then(slot);
            Ok(Bounds {
                min: member("MIN"),
                max: member("MAX"),
                vals: member("VALS"),
            })
        }
        Some(_) => Err(SkipReason::AttributeShape),
    }
}

fn domain(letter: char, parameter: bool, range: Option<&Json>) -> Result<Shape, SkipReason> {
    let bounds = bounds(range)?;
    match letter {
        'f' | 'i' => numeric(letter == 'i', parameter, &bounds),
        's' => text(parameter, &bounds),
        // Every colour is legal: a range has nothing to bound.
        'r' => Ok(Shape::new(Control::Colour, None)),
        _ => boolean(&bounds),
    }
}

/// The most options an Enum holds (the model refuses more).
const MAX_OPTIONS: usize = 64;

/// The finite domain of a numeric wire type: what fills a missing bound.
fn wire_domain(int: bool) -> [f64; 2] {
    if int {
        [f64::from(i32::MIN), f64::from(i32::MAX)]
    } else {
        [-f64::from(f32::MAX), f64::from(f32::MAX)]
    }
}

/// The 32-bit float nearest `value` on the inside of a bound: the least at or above it for a
/// minimum (`up`), the greatest at or below it for a maximum. None when no finite float lies
/// on that side.
pub(super) fn inward(value: f64, up: bool) -> Option<f32> {
    let nearest = value as f32;
    let rounded = if up && f64::from(nearest) < value {
        nearest.next_up()
    } else if !up && f64::from(nearest) > value {
        nearest.next_down()
    } else {
        nearest
    };
    rounded.is_finite().then_some(rounded)
}

/// A numeric bound as the source value and the wire value inside it.
fn bound(value: &Json, int: bool, up: bool) -> Result<(f64, f64), SkipReason> {
    if int {
        let exact = value
            .as_i64()
            .and_then(|v| i32::try_from(v).ok())
            .ok_or(SkipReason::InvalidBounds)?;
        return Ok((f64::from(exact), f64::from(exact)));
    }
    let source = value.as_f64().ok_or(SkipReason::InvalidBounds)?;
    let wire = inward(source, up).ok_or(SkipReason::InvalidBounds)?;
    Ok((source, f64::from(wire)))
}

fn numeric(int: bool, parameter: bool, bounds: &Bounds) -> Result<Shape, SkipReason> {
    let min = bounds.min.map(|v| bound(v, int, true)).transpose()?;
    let max = bounds.max.map(|v| bound(v, int, false)).transpose()?;
    if let (Some((low, low_wire)), Some((high, high_wire))) = (min, max)
        && (low > high || low_wire > high_wire)
    {
        // Descending, or no wire value between them.
        return Err(SkipReason::InvalidBounds);
    }
    let [floor, ceiling] = wire_domain(int);
    if let Some(vals) = bounds.vals {
        let (options, duplicates) = numeric_options(int, vals, min.map(|b| b.0), max.map(|b| b.0))?;
        let values: Vec<f64> = options.iter().map(|o| number(&o.value)).collect();
        let low = values.iter().copied().fold(f64::INFINITY, f64::min);
        let high = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let range = if low < high {
            [low, high]
        } else {
            // A singleton's range is never seen; the model needs one, so the wire domain.
            [floor, ceiling]
        };
        return Ok(Shape {
            control: Control::Enum,
            range: Some(range),
            options,
            synthetic: Vec::new(),
            limits: None,
            duplicates,
        });
    }
    let limits = Some([min.map_or(floor, |b| b.0), max.map_or(ceiling, |b| b.0)]);
    let (low_wire, high_wire) = (min.map(|b| b.1), max.map(|b| b.1));
    // One end alone at the far end of the wire type (MIN at its largest value, MAX at its
    // smallest) leaves one legal value, as two equal ends do.
    let only = match (low_wire, high_wire) {
        (Some(low), Some(high)) if low == high => Some(low),
        (Some(low), None) if low == ceiling => Some(low),
        (None, Some(high)) if high == floor => Some(high),
        _ => None,
    };
    let shape = match (low_wire, high_wire) {
        _ if let Some(value) = only => Shape {
            options: vec![option(if int {
                OscArgument::Int(value as i32)
            } else {
                OscArgument::Float(value as f32)
            })],
            // Never seen: the model needs a range, so the wire domain.
            ..Shape::new(Control::Enum, Some([floor, ceiling]))
        },
        (Some(low), Some(high)) if int && low == 0.0 && high == 1.0 => {
            // Sends i 0/1, as a receiver that asked for an int expects, not T/F.
            Shape::new(Control::Toggle, Some([0.0, 1.0]))
        }
        (Some(low), Some(high)) => Shape {
            limits,
            ..Shape::new(Control::Slider, Some([low, high]))
        },
        (None, None) if !parameter => Shape::new(Control::NumberBox, None),
        (low, high) => {
            let mut shape = Shape {
                limits,
                ..Shape::new(
                    Control::NumberBox,
                    Some([low.unwrap_or(floor), high.unwrap_or(ceiling)]),
                )
            };
            if low.is_none() {
                shape.synthetic.push(RangeEnd::Min);
            }
            if high.is_none() {
                shape.synthetic.push(RangeEnd::Max);
            }
            shape
        }
    };
    Ok(shape)
}

fn number(argument: &OscArgument) -> f64 {
    match argument {
        OscArgument::Float(v) => f64::from(*v),
        OscArgument::Int(v) => f64::from(*v),
        _ => 0.0,
    }
}

/// An option labelled by its wire value, written locale-independently and short: a float in
/// exponent form when it is very large or very small (`1e30`, not 31 digits), and zero unsigned.
fn option(value: OscArgument) -> EnumOption {
    let label = match &value {
        OscArgument::Float(v) if *v == 0.0 => "0".to_owned(),
        OscArgument::Float(v) if !(1e-4..1e16).contains(&v.abs()) => format!("{v:e}"),
        OscArgument::Float(v) => v.to_string(),
        OscArgument::Int(v) => v.to_string(),
        OscArgument::String(v) => v.clone(),
        OscArgument::Bool(v) => v.to_string(),
        OscArgument::Colour(v) => v.to_string(),
    };
    EnumOption { label, value }
}

/// `VALS` as options in their given order, each once, checked against the source bounds. Stops
/// at the first distinct value past the limit, so a huge list costs no more than a short one.
fn numeric_options(
    int: bool,
    vals: &Json,
    min: Option<f64>,
    max: Option<f64>,
) -> Result<(Vec<EnumOption>, bool), SkipReason> {
    let items = vals.as_array().ok_or(SkipReason::InvalidVals)?;
    if items.is_empty() {
        return Err(SkipReason::EmptyVals);
    }
    let mut sources: Vec<f64> = Vec::new();
    let mut options = Vec::new();
    let mut duplicates = false;
    for item in items {
        let value = wire(if int { 'i' } else { 'f' }, item).ok_or(SkipReason::InvalidVals)?;
        let source = if int {
            number(&value)
        } else {
            item.as_f64().ok_or(SkipReason::InvalidVals)?
        };
        if min.is_some_and(|m| source < m) || max.is_some_and(|m| source > m) {
            return Err(SkipReason::InconsistentDomain);
        }
        if sources.contains(&source) {
            duplicates = true;
            continue;
        }
        if options.iter().any(|o: &EnumOption| o.value == value) {
            // Distinct choices would become one on the wire.
            return Err(SkipReason::OptionRoundingCollision);
        }
        if options.len() == MAX_OPTIONS {
            return Err(SkipReason::EnumLimit);
        }
        sources.push(source);
        options.push(option(value));
    }
    Ok((options, duplicates))
}

fn text(parameter: bool, bounds: &Bounds) -> Result<Shape, SkipReason> {
    if let Some(vals) = bounds.vals {
        let items = vals.as_array().ok_or(SkipReason::InvalidVals)?;
        if items.is_empty() {
            return Err(SkipReason::EmptyVals);
        }
        let mut seen = HashSet::new();
        let mut options = Vec::new();
        let mut duplicates = false;
        for item in items {
            let value = item.as_str().ok_or(SkipReason::InvalidVals)?;
            if seen.insert(value) {
                if options.len() == MAX_OPTIONS {
                    return Err(SkipReason::EnumLimit);
                }
                options.push(option(OscArgument::String(value.to_owned())));
            } else {
                duplicates = true;
            }
        }
        return Ok(Shape {
            options,
            duplicates,
            ..Shape::new(Control::Enum, None)
        });
    }
    if bounds.min.is_some() || bounds.max.is_some() {
        return Err(SkipReason::StringBoundsUnsupported);
    }
    if parameter {
        return Err(SkipReason::StringParameterNeedsOptions);
    }
    Ok(Shape::new(Control::Text, None))
}

/// A Bool is a Toggle, which reaches both values: a domain of one value is refused.
fn boolean(bounds: &Bounds) -> Result<Shape, SkipReason> {
    let end = |value: Option<&Json>| -> Result<Option<bool>, SkipReason> {
        value
            .map(|v| v.as_bool().ok_or(SkipReason::InvalidBounds))
            .transpose()
    };
    let low = end(bounds.min)?.unwrap_or(false);
    let high = end(bounds.max)?.unwrap_or(true);
    if low && !high {
        return Err(SkipReason::InvalidBounds);
    }
    let mut allowed: Vec<bool> = [false, true]
        .into_iter()
        .filter(|v| *v >= low && *v <= high)
        .collect();
    let mut duplicates = false;
    if let Some(vals) = bounds.vals {
        let items = vals.as_array().ok_or(SkipReason::InvalidVals)?;
        if items.is_empty() {
            return Err(SkipReason::EmptyVals);
        }
        let mut listed = Vec::new();
        for item in items {
            let value = item.as_bool().ok_or(SkipReason::InvalidVals)?;
            if !allowed.contains(&value) {
                return Err(SkipReason::InconsistentDomain);
            }
            if listed.contains(&value) {
                duplicates = true;
            } else {
                listed.push(value);
            }
        }
        allowed = listed;
    }
    if allowed.len() < 2 {
        return Err(SkipReason::BoolDomainUnsupported);
    }
    Ok(Shape {
        duplicates,
        ..Shape::new(Control::Toggle, None)
    })
}

/// The default an argument starts from, where it came from, and whether an observed value had
/// to be replaced. An observed value is kept only when it is legal here; otherwise the first
/// option, the tag's truth, empty text, or zero brought inside the range.
fn seed(letter: char, shape: &Shape, observed: Option<&Json>) -> (OscArgument, SeedSource, bool) {
    let mut replaced = false;
    if let Some(value) = observed {
        match wire(letter, value).and_then(|argument| held(shape, value, argument)) {
            Some(argument) => return (argument, SeedSource::Observed, false),
            None => replaced = true,
        }
    }
    let synthesized = match (letter, shape.control) {
        (_, Control::Enum) => shape.options[0].value.clone(),
        ('s', _) => OscArgument::String(String::new()),
        ('r', _) => FieldType::Colour.default_argument(),
        ('T', _) => OscArgument::Bool(true),
        ('F', _) => OscArgument::Bool(false),
        (_, _) => {
            let [low, high] = shape.range.unwrap_or([0.0, 0.0]);
            let zero = 0.0f64.clamp(low, high);
            if letter == 'i' {
                OscArgument::Int(zero as i32)
            } else {
                OscArgument::Float(zero as f32)
            }
        }
    };
    (synthesized, SeedSource::Synthesized, replaced)
}

/// The observed argument as this argument holds it, when the receiver's value is legal here:
/// one of the options, or inside the bounds. A float is checked against the bounds the receiver
/// gave, then kept inside the range rounded from them, so a value at a bound that no 32-bit
/// float represents stays the observation rather than being replaced.
fn held(shape: &Shape, value: &Json, argument: OscArgument) -> Option<OscArgument> {
    match (shape.control, &argument) {
        (Control::Enum, _) => shape
            .options
            .iter()
            .any(|o| o.value == argument)
            .then_some(argument),
        (_, OscArgument::Float(rounded)) => match (shape.limits, shape.range) {
            (Some([low, high]), Some([wire_low, wire_high])) => {
                let source = value.as_f64()?;
                (low <= source && source <= high)
                    .then(|| OscArgument::Float(rounded.clamp(wire_low as f32, wire_high as f32)))
            }
            _ => Some(argument),
        },
        (_, OscArgument::Int(v)) => shape
            .range
            .is_none_or(|[low, high]| low <= f64::from(*v) && f64::from(*v) <= high)
            .then_some(argument),
        _ => Some(argument),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inward_rounding_stays_inside_the_bound() {
        // 0.1 lies between two floats: a minimum takes the one above, a maximum the one below.
        let up = inward(0.1, true).unwrap();
        let down = inward(0.1, false).unwrap();
        assert!(f64::from(up) >= 0.1 && f64::from(down) <= 0.1);
        assert_eq!(up, down.next_up());
        // Exact values stay.
        assert_eq!(inward(0.5, true), Some(0.5));
        assert_eq!(inward(0.5, false), Some(0.5));
        // Beyond the float range: a maximum comes down to f32::MAX, a minimum has nothing.
        assert_eq!(inward(1e39, false), Some(f32::MAX));
        assert_eq!(inward(1e39, true), None);
        assert_eq!(inward(-1e39, true), Some(-f32::MAX));
        assert_eq!(inward(-1e39, false), None);
        // 16777217 is not a float: as a minimum it rounds up, as a maximum down.
        assert_eq!(inward(16_777_217.0, true), Some(16_777_218.0));
        assert_eq!(inward(16_777_217.0, false), Some(16_777_216.0));
    }

    #[test]
    fn a_type_reads_as_a_trigger_arguments_or_a_reason() {
        use SkipReason::*;
        assert_eq!(signature(""), Ok(Signature::Trigger(TriggerEncoding::Bare)));
        assert_eq!(signature("N"), Ok(Signature::Trigger(TriggerEncoding::Nil)));
        assert_eq!(
            signature("I"),
            Ok(Signature::Trigger(TriggerEncoding::Impulse))
        );
        assert_eq!(
            signature("fisTF"),
            Ok(Signature::Arguments(vec!['f', 'i', 's', 'T', 'F']))
        );
        assert_eq!(signature("[f]"), Err(UnsupportedArray));
        assert_eq!(signature("d"), Err(UnsupportedType));
        assert_eq!(signature("fI"), Err(UnsupportedConstantSlots));
        assert_eq!(signature("NN"), Err(UnsupportedConstantSlots));
        assert!(signature(&"f".repeat(16)).is_ok());
        assert_eq!(signature(&"f".repeat(17)), Err(ArityLimit));
        assert_eq!(canonical("TfF"), "BfB");
    }
}
