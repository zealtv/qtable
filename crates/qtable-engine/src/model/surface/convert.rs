//! Event argument signatures and value conversion.
use super::*;

impl FieldType {
    pub fn of(argument: &OscArgument) -> Self {
        match argument {
            OscArgument::Int(_) => Self::Int,
            OscArgument::Float(_) => Self::Float,
            OscArgument::String(_) => Self::String,
            OscArgument::Bool(_) => Self::Bool,
            OscArgument::Colour(_) => Self::Colour,
        }
    }

    /// The value a missing argument takes when hits are conformed.
    pub fn default_argument(self) -> OscArgument {
        match self {
            Self::Int => OscArgument::Int(0),
            Self::Float => OscArgument::Float(0.0),
            Self::String => OscArgument::String(String::new()),
            Self::Bool => OscArgument::Bool(false),
            Self::Colour => OscArgument::Colour(Rgba::BLACK),
        }
    }

    /// The OSC type tag a value of this type goes out with (a Bool's is `T`).
    pub fn type_tag(self) -> &'static str {
        match self {
            Self::Int => "i",
            Self::Float => "f",
            Self::String => "s",
            Self::Bool => "T",
            Self::Colour => "r",
        }
    }

    /// The letter a signature shows: `i f s b r`.
    pub fn letter(self) -> char {
        match self {
            Self::Int => 'i',
            Self::Float => 'f',
            Self::String => 's',
            Self::Bool => 'b',
            Self::Colour => 'r',
        }
    }
}

impl OscArgument {
    /// The OSC type tag the argument goes out with: `i`, `f`, `s`, `r`, and `T` or `F` for a Bool.
    pub fn type_tag(&self) -> &'static str {
        match self {
            Self::Bool(false) => "F",
            other => FieldType::of(other).type_tag(),
        }
    }

    /// Retype a value by the target design's conversion table.
    pub fn convert(self, kind: FieldType) -> Self {
        match (self, kind) {
            (value, kind) if FieldType::of(&value) == kind => value,
            // A colour carries over only as its text: no number or Bool says which it was.
            (Self::String(v), FieldType::Colour) => {
                Self::Colour(Rgba::parse(v.trim()).unwrap_or(Rgba::BLACK))
            }
            (Self::Colour(v), FieldType::String) => Self::String(v.to_string()),
            (_, FieldType::Colour) | (Self::Colour(_), _) => kind.default_argument(),
            (Self::Int(v), FieldType::Float) => Self::Float(v as f32),
            (Self::Int(v), FieldType::String) => Self::String(v.to_string()),
            (Self::Int(v), _) => Self::Bool(v != 0),
            // `as` rounds toward zero and saturates; round first.
            (Self::Float(v), FieldType::Int) => Self::Int(v.round() as i32),
            (Self::Float(v), FieldType::String) => Self::String(format_float(v, None)),
            (Self::Float(v), _) => Self::Bool(v != 0.0),
            (Self::String(v), FieldType::Int) => Self::Int(v.trim().parse().unwrap_or(0)),
            (Self::String(v), FieldType::Float) => Self::Float(v.trim().parse().unwrap_or(0.0)),
            (Self::String(v), _) => Self::Bool(
                ["true", "on", "1"]
                    .iter()
                    .any(|word| v.trim().eq_ignore_ascii_case(word)),
            ),
            (Self::Bool(v), FieldType::Int) => Self::Int(v.into()),
            (Self::Bool(v), FieldType::Float) => Self::Float(if v { 1.0 } else { 0.0 }),
            (Self::Bool(v), _) => Self::String(v.to_string()),
        }
    }
}

/// A signature as dim letters (`i f`), or "no arguments".
pub fn signature_text(signature: &[FieldType]) -> String {
    if signature.is_empty() {
        return "no arguments".into();
    }
    signature
        .iter()
        .map(|kind| kind.letter().to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

impl Event {
    pub fn signature(&self) -> Vec<FieldType> {
        self.arguments.iter().map(FieldType::of).collect()
    }

    /// Match `signature` by position: convert retyped values, append defaults, drop extras.
    /// Returns whether a value the hit held was retyped or dropped; appending a default
    /// loses nothing, so it alone returns false.
    pub fn conform(&mut self, signature: &[FieldType]) -> bool {
        let mut converted = self.arguments.len() > signature.len();
        self.arguments.truncate(signature.len());
        for (index, kind) in signature.iter().enumerate() {
            match self.arguments.get_mut(index) {
                Some(argument) if FieldType::of(argument) != *kind => {
                    let value = std::mem::replace(argument, OscArgument::Bool(false));
                    *argument = value.convert(*kind);
                    converted = true;
                }
                Some(_) => {}
                None => self.arguments.push(kind.default_argument()),
            }
        }
        converted
    }
}

/// How an argument's control value becomes an OSC argument: the one conversion for every
/// client and for the scheduler. A [`FieldDef`] and a [`FieldInfo`] both hand one out, so the
/// face, a bang, a mapped controller and every sent frame agree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Conversion {
    pub value_type: FieldType,
    pub control: Control,
    /// How many Enum options the field has; an Enum value selects one of them.
    pub option_count: usize,
    /// Whether a colour sent as text says its alpha.
    pub alpha: bool,
}

/// What `Conversion::wire` decided, before any OSC value is built. The scheduler holds its
/// Enum options as prepared `Arc` strings, so it maps `Option(index)` onto those itself; every
/// other client maps it onto `options[index].value` through [`Conversion::argument`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wire {
    Float(f32),
    Int(i32),
    Bool(bool),
    /// The Enum option at this index.
    Option(usize),
    Colour(Rgba),
    /// A colour as text, with its alpha or without it.
    Hex(Rgba, bool),
}

impl Conversion {
    /// The one decision: Float to f32, Int rounded, Bool from non-zero, an Enum to its option
    /// index. None where the value selects nothing: an Enum index past its options, or a String
    /// value with no Enum control (it holds no number). Callers decide what that means: a sent
    /// frame sends nothing; a display or a bang falls back to the field's default.
    pub fn wire(&self, value: f64) -> Option<Wire> {
        if self.control == Control::Enum {
            // `as` saturates, so a negative index reads as the first option.
            let index = value.round() as usize;
            return (index < self.option_count).then_some(Wire::Option(index));
        }
        if self.control == Control::Colour {
            let colour = Rgba::of_number(value);
            return Some(match self.value_type {
                FieldType::String => Wire::Hex(colour, self.alpha),
                _ => Wire::Colour(colour),
            });
        }
        match self.value_type {
            FieldType::Float => Some(Wire::Float(value as f32)),
            FieldType::Int => Some(Wire::Int(value.round() as i32)),
            FieldType::Bool => Some(Wire::Bool(value != 0.0)),
            FieldType::String | FieldType::Colour => None,
        }
    }

    /// The OSC argument `value` selects among `options`, or None as `wire` does.
    pub fn argument(&self, options: &[EnumOption], value: f64) -> Option<OscArgument> {
        Some(match self.wire(value)? {
            Wire::Float(v) => OscArgument::Float(v),
            Wire::Int(v) => OscArgument::Int(v),
            Wire::Bool(v) => OscArgument::Bool(v),
            Wire::Option(index) => options.get(index)?.value.clone(),
            Wire::Colour(v) => OscArgument::Colour(v),
            Wire::Hex(v, alpha) => OscArgument::String(v.hex(alpha)),
        })
    }
}

#[cfg(test)]
mod tests;
