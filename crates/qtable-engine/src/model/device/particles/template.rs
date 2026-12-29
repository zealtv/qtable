//! What the Particles device sends: three message templates (Update, Start, End), each an
//! address and an ordered list of typed arguments on the Surface's argument model (a type, then a
//! value), where an argument is either a point's field or a constant.
//!
//! The frame form packs one tick into one message: a count, then every point's Update arguments
//! in turn. Its size grows with the count, so this module also counts the bytes of such a message
//! and says how many points fit one datagram (`ParticlesDevice::frame_capacity`).
use super::*;

/// The most arguments a template may hold.
pub const MAX_TEMPLATE_ARGUMENTS: usize = FieldDef::MAX_ARGUMENTS;

/// The most arguments a point may take in the frame form, so that the count and every point's
/// arguments (`MAX_POINTS` of them) fit the 512 arguments a generator may emit in one message.
pub const MAX_FRAME_POINT_ARGUMENTS: usize = 7;

/// The bytes one UDP datagram carries before a plain message outgrows it: an Ethernet MTU of 1500
/// less the IPv4 and UDP headers.
pub const DATAGRAM_LIMIT: usize = 1472;

/// The longest text a constant String argument may hold.
pub const MAX_CONSTANT_TEXT: usize = 256;

/// A field of a point, as a message argument can name it. Positions and size go out in the
/// device's bounds' units; `slot` is the point's fixed place, `id` the slot plus the id offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PointField {
    Id,
    X,
    Y,
    Size,
    Vx,
    Vy,
    Slot,
}

impl PointField {
    pub const ALL: [Self; 7] = [
        Self::Id,
        Self::X,
        Self::Y,
        Self::Size,
        Self::Vx,
        Self::Vy,
        Self::Slot,
    ];

    /// The name an argument list shows for it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::X => "x",
            Self::Y => "y",
            Self::Size => "size",
            Self::Vx => "vx",
            Self::Vy => "vy",
            Self::Slot => "slot",
        }
    }

    /// The type the field has before a template retypes it: whole numbers for the two that
    /// count, floats for the rest.
    pub fn natural_type(self) -> FieldType {
        match self {
            Self::Id | Self::Slot => FieldType::Int,
            Self::X | Self::Y | Self::Size | Self::Vx | Self::Vy => FieldType::Float,
        }
    }
}

/// One argument of a message: a point's field sent as `value_type` (converted by the same table a
/// retyped Surface argument is), or a constant of its own declared type.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum TemplateArgument {
    Point {
        field: PointField,
        value_type: FieldType,
    },
    Constant(OscArgument),
}

impl TemplateArgument {
    /// A point's field in its natural type.
    pub fn point(field: PointField) -> Self {
        Self::Point {
            field,
            value_type: field.natural_type(),
        }
    }

    /// The type this argument has on the wire.
    pub fn value_type(&self) -> FieldType {
        match self {
            Self::Point { value_type, .. } => *value_type,
            Self::Constant(argument) => FieldType::of(argument),
        }
    }

    /// The bytes the argument's value takes after the type tags: a number four, a text its
    /// characters and a NUL rounded up to four, a Bool none (its tag says it). A point field sent
    /// as text counts at 16, which holds any float or int a number prints as.
    fn value_bytes(&self) -> usize {
        match self {
            Self::Point { value_type, .. } => match value_type {
                FieldType::Int | FieldType::Float | FieldType::Colour => 4,
                FieldType::Bool => 0,
                FieldType::String => 16,
            },
            Self::Constant(argument) => match argument {
                OscArgument::Int(_) | OscArgument::Float(_) | OscArgument::Colour(_) => 4,
                OscArgument::Bool(_) => 0,
                OscArgument::String(text) => padded(text.len() + 1),
            },
        }
    }

    fn validate(&self) -> ModelResult {
        match self {
            Self::Point { value_type, .. } => require(
                *value_type != FieldType::Colour,
                "a point's number is no colour",
            ),
            Self::Constant(OscArgument::Float(value)) => {
                require(value.is_finite(), "a constant float must be finite")
            }
            Self::Constant(OscArgument::String(text)) => require(
                text.len() <= MAX_CONSTANT_TEXT,
                "a constant text is at most 256 bytes",
            ),
            Self::Constant(_) => Ok(()),
        }
    }
}

/// One message shape: where it goes and what it carries.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MessageTemplate {
    /// Relative to the track's path, or absolute, as a Surface's paths are.
    pub address: OscAddress,
    pub arguments: Vec<TemplateArgument>,
}

impl MessageTemplate {
    pub(super) fn validate_with(&self, address: fn(&str) -> ModelResult) -> ModelResult {
        address(self.address.text())?;
        require(
            self.arguments.len() <= MAX_TEMPLATE_ARGUMENTS,
            "a message takes at most 16 arguments",
        )?;
        self.arguments
            .iter()
            .try_for_each(TemplateArgument::validate)
    }

    /// The signature of the message: each argument's type, in order.
    pub fn signature(&self) -> Vec<FieldType> {
        self.arguments
            .iter()
            .map(TemplateArgument::value_type)
            .collect()
    }

    /// The bytes of the whole frame message for `points` points, with this template's address as
    /// stored. The track's path and the output's prefix come in front of it when it is sent, so
    /// a real frame can be longer (`frame_bytes_at` takes the whole address).
    pub fn frame_bytes(&self, points: usize) -> usize {
        self.frame_bytes_at(self.address.text().len(), points)
    }

    /// The bytes of the whole frame message for `points` points when the address on the wire is
    /// `address_len` bytes: the address, an Int count, then the template's arguments once per
    /// point. OSC rounds the address and the type tags (a comma, one letter an argument, a NUL)
    /// up to four bytes.
    pub fn frame_bytes_at(&self, address_len: usize, points: usize) -> usize {
        let tags = 1 + points * self.arguments.len();
        let values: usize = self
            .arguments
            .iter()
            .map(TemplateArgument::value_bytes)
            .sum();
        padded(address_len + 1) + padded(1 + tags + 1) + 4 + points * values
    }
}

fn padded(bytes: usize) -> usize {
    bytes.div_ceil(4) * 4
}
