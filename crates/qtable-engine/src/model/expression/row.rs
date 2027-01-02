//! What a script's row lends the messages it sends: `hit.note`, `hit.value`, `hit.length` and
//! `hit.level`, beside the `hit.n` every message has (decided 2027-01-01). Only a row's hit has them,
//! so the parser takes them only where a [`RowReads`] says it is reading a row's message
//! ([`Expression::parse_in_row`]); anywhere else they are refused as they always were.
use super::grammar::{Span, Type, Value};
use super::*;

/// What a row's marks say of `hit.value`, which fixes its type and bounds it before anything plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RowValue {
    /// Every number in the row is whole: an Int from the least to the greatest.
    Whole(i32, i32),
    /// A number in the row has a point, or there is a ramp: a Float from the least to the greatest.
    Float(f64, f64),
}

/// The reads a row's messages may take, as its marks settle them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowReads {
    pub value: RowValue,
}

impl RowReads {
    /// For a row whose marks say nothing of a value, or couldn't be read: what suits most places, so
    /// its messages are still checked for mistakes of their own.
    pub const UNKNOWN: Self = Self {
        value: RowValue::Whole(1, 1),
    };
}

/// One of the reads only a row's hit has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowRead {
    /// `hit.note`: the note the mark sends, 0 to 127.
    Note,
    /// `hit.value`: the number in the row, or where a ramp has got to.
    Value,
    /// `hit.length`: beats from the hit's start to the end of its step.
    Length,
    /// `hit.level`: how loud, from 0 to 1.
    Level,
}

/// The reads a row's message has of its hit, as a refusal lists them.
pub(super) const ROW_READS: &str =
    "hit has five: hit.n, hit.note, hit.value, hit.length, hit.level";

impl RowRead {
    pub const ALL: [Self; 4] = [Self::Note, Self::Value, Self::Length, Self::Level];

    /// How it is typed.
    pub const fn text(self) -> &'static str {
        match self {
            Self::Note => "hit.note",
            Self::Value => "hit.value",
            Self::Length => "hit.length",
            Self::Level => "hit.level",
        }
    }

    pub(super) fn ty(self, reads: RowReads) -> Type {
        match (self, reads.value) {
            (Self::Note, _) | (Self::Value, RowValue::Whole(..)) => Type::Int,
            (Self::Value, RowValue::Float(..)) | (Self::Length | Self::Level, _) => Type::Float,
        }
    }

    pub(super) fn span(self, reads: RowReads) -> Span {
        match self {
            Self::Note => Span::Int(0, 127),
            Self::Value => match reads.value {
                RowValue::Whole(low, high) => Span::Int(i64::from(low), i64::from(high)),
                RowValue::Float(low, high) => Span::Float(low, high),
            },
            // As a beat's, with no top worth saying.
            Self::Length => Span::Float(0.0, f64::from(f32::MAX)),
            Self::Level => Span::Float(0.0, 1.0),
        }
    }

    /// Its value for `hit`. A row whose marks lack one is refused when its text is read.
    pub(super) fn value(self, reads: RowReads, hit: &RowHit) -> Value<'static> {
        match self {
            Self::Note => Value::Int(hit.note),
            Self::Value => match reads.value {
                RowValue::Whole(..) => Value::Int(hit.value as i32),
                RowValue::Float(..) => Value::Float(hit.value),
            },
            Self::Length => Value::Float(hit.length),
            Self::Level => Value::Float(hit.level),
        }
    }
}

/// What one send of a row's hit gives those reads: part of its [`Draw`], and no part of any draw's
/// key. All of it is nothing for a hit no row plays.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RowHit {
    pub note: i32,
    pub value: f64,
    /// In beats.
    pub length: f64,
    pub level: f64,
}

impl Expression {
    /// [`Expression::parse`] for a message a script's row sends, which may read what the row says
    /// of each hit.
    pub(crate) fn parse_in_row(text: &str, place: Place, row: RowReads) -> ModelResult<Self> {
        Self::parse_for(text, place, Some(row))
    }

    /// The row it was read for, if it was read for one.
    pub(crate) fn row(&self) -> Option<RowReads> {
        self.row
    }

    /// Whether `read` stands anywhere in it.
    pub(crate) fn reads_row(&self, read: RowRead) -> bool {
        match &self.root {
            Root::Call(call) => call.reads_row(read),
            Root::Node(node) => node.reads_row(read),
            Root::Reference(_) => false,
        }
    }

    /// Where each of its Surface reads stands in its text, with what it names, in the order typed.
    pub(crate) fn placed_reads(&self) -> ModelResult<Vec<(std::ops::Range<usize>, Reference)>> {
        let inner = self.text.trim();
        let lead = self.text.len() - self.text.trim_start().len();
        let spots = Reader::new(inner, self.place())
            .in_row(self.row)
            .read_spots()?;
        let read = |spot: std::ops::Range<usize>| {
            let held = Self::parse(&inner[spot.clone()], Place::Argument)?;
            let reference = held.lone_read().cloned();
            Ok(reference.map(|read| (lead + spot.start..lead + spot.end, read)))
        };
        spots
            .into_iter()
            .filter_map(|spot| read(spot).transpose())
            .collect()
    }
}

impl Draw {
    /// This draw, of a hit a row plays.
    pub fn of_row(self, row: RowHit) -> Self {
        Self { row, ..self }
    }

    /// The draw of a mark's chance, from 0 up to 1 (decided 2027-01-01): keyed as [`Draw::fires`] keys
    /// a hit's, with the row's own key ([`row_key`]) standing where its lane's does.
    pub fn chance(&self, row: u64) -> f64 {
        (self.raw(mix(row ^ CHANCE_TAG), false) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// One number for a row of a script: FNV-1a, as [`lane_hash`], over `r`, the row's `text`, and how many
/// rows above are spelled exactly so. So nothing outside a row moves its draws, and two rows alike draw
/// apart.
pub(crate) fn row_key(text: &str, alike: u64) -> u64 {
    let bytes = b"r".iter().chain(text.as_bytes());
    bytes
        .chain(&alike.to_le_bytes())
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A set opened again plays the chances it played before, in this build and the next: the number
    /// is FNV-1a over the bytes `row_key` lists, worked out apart from it.
    #[test]
    fn a_rows_key_is_held() {
        let text = "x.x. x.?. chance 70 /hat 1\n/light 1";
        assert_eq!(row_key(text, 0), 0x4035_b285_2191_ad5e);
        assert_eq!(row_key(text, 1), 0x5f30_798e_2c80_f77f);
    }
}
