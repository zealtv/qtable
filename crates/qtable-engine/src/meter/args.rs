//! The latest arguments of an address, kept for the meter's popup (decided 2026-12-02: a
//! right-click on an address band names its address and its latest arguments).
//!
//! The feed's slots are copied to readers every few milliseconds, and a slot that held a `Vec`
//! of arguments would allocate on every copy and every message. `LastArgs` is `Copy` and
//! fixed-size instead: the first `SHOWN` arguments, each a number, a flag or a short stretch of
//! text kept inline, and how many arguments there were in all. Reading a message into one takes
//! a few stores and no allocation.
use rosc::OscType;

/// Arguments kept per address; a message with more says how many were left out.
pub const SHOWN: usize = 4;
/// Bytes of a text argument kept; a longer one is cut at a character boundary.
const TEXT_BYTES: usize = 14;

/// A text argument's first bytes, kept inline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Text {
    bytes: [u8; TEXT_BYTES],
    len: u8,
    /// Whether the argument held more than these bytes.
    cut: bool,
}

impl Text {
    fn of(text: &str) -> Self {
        let mut end = text.len().min(TEXT_BYTES);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let mut bytes = [0; TEXT_BYTES];
        bytes[..end].copy_from_slice(&text.as_bytes()[..end]);
        Self {
            bytes,
            len: end as u8,
            cut: end < text.len(),
        }
    }

    /// What was kept.
    pub fn as_str(&self) -> &str {
        // `of` cut at a character boundary, so these bytes are valid UTF-8.
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or("")
    }

    /// Whether the argument was longer than what `as_str` returns.
    pub fn is_cut(&self) -> bool {
        self.cut
    }
}

/// One argument as the feed keeps it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arg {
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Bool(bool),
    Text(Text),
    /// An argument of a type the meter does not show (a blob, a time tag, a colour).
    Other,
}

impl Arg {
    fn of(arg: &OscType) -> Self {
        match arg {
            OscType::Int(v) => Self::Int(*v),
            OscType::Long(v) => Self::Long(*v),
            OscType::Float(v) => Self::Float(*v),
            OscType::Double(v) => Self::Double(*v),
            OscType::Bool(v) => Self::Bool(*v),
            OscType::String(v) => Self::Text(Text::of(v)),
            _ => Self::Other,
        }
    }
}

/// The first `SHOWN` arguments of an address's latest message, and how many it had.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LastArgs {
    shown: [Arg; SHOWN],
    /// Arguments in the message, shown or not.
    total: u16,
    /// The OSC type tag characters of the first `TAG_CHARS` arguments (without the comma).
    tag: [u8; TAG_CHARS],
}

/// Type tag characters kept: eight arguments' worth, as the Monitor's table has room for.
pub const TAG_CHARS: usize = 8;

impl Default for LastArgs {
    fn default() -> Self {
        Self {
            shown: [Arg::Other; SHOWN],
            total: 0,
            tag: [0; TAG_CHARS],
        }
    }
}

/// The OSC 1.0 type tag character of an argument (`T` and `F` for the flags, as the spec has).
fn tag_char(arg: &OscType) -> u8 {
    match arg {
        OscType::Int(_) => b'i',
        OscType::Float(_) => b'f',
        OscType::String(_) => b's',
        OscType::Blob(_) => b'b',
        OscType::Time(_) => b't',
        OscType::Long(_) => b'h',
        OscType::Double(_) => b'd',
        OscType::Char(_) => b'c',
        OscType::Color(_) => b'r',
        OscType::Midi(_) => b'm',
        OscType::Bool(true) => b'T',
        OscType::Bool(false) => b'F',
        OscType::Array(_) => b'[',
        OscType::Nil => b'N',
        OscType::Inf => b'I',
    }
}

impl LastArgs {
    /// Read `args`: the first `SHOWN` of them are kept.
    pub fn of(args: &[OscType]) -> Self {
        let mut kept = Self {
            total: args.len().min(usize::from(u16::MAX)) as u16,
            ..Self::default()
        };
        for (slot, arg) in kept.shown.iter_mut().zip(args) {
            *slot = Arg::of(arg);
        }
        for (slot, arg) in kept.tag.iter_mut().zip(args) {
            *slot = tag_char(arg);
        }
        kept
    }

    /// The message's type tag as written on the wire, such as `,iif`; a tag longer than
    /// `TAG_CHARS` ends in `…`.
    pub fn tag(&self) -> String {
        let kept = self.total().min(TAG_CHARS);
        let mut tag = String::with_capacity(kept + 4);
        tag.push(',');
        tag.extend(self.tag[..kept].iter().map(|c| char::from(*c)));
        if self.total() > TAG_CHARS {
            tag.push('…');
        }
        tag
    }

    /// The arguments kept, in order.
    pub fn shown(&self) -> &[Arg] {
        &self.shown[..usize::from(self.total).min(SHOWN)]
    }

    /// How many arguments the message had; more than `shown().len()` when some were left out.
    pub fn total(&self) -> usize {
        usize::from(self.total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_arguments_are_kept_and_the_rest_counted() {
        let args = [
            OscType::Float(0.5),
            OscType::Int(3),
            OscType::Bool(true),
            OscType::String("go".into()),
            OscType::Float(9.0),
        ];
        let kept = LastArgs::of(&args);
        assert_eq!(kept.total(), 5);
        assert_eq!(kept.shown().len(), SHOWN);
        assert_eq!(kept.shown()[0], Arg::Float(0.5));
        assert_eq!(kept.shown()[1], Arg::Int(3));
        assert_eq!(kept.shown()[2], Arg::Bool(true));
        assert!(matches!(kept.shown()[3], Arg::Text(t) if t.as_str() == "go" && !t.is_cut()));
    }

    #[test]
    fn the_type_tag_reads_as_on_the_wire_and_marks_a_long_one() {
        let kept = LastArgs::of(&[
            OscType::Int(1),
            OscType::Int(2),
            OscType::Float(0.5),
            OscType::String("x".into()),
            OscType::Bool(true),
            OscType::Bool(false),
            OscType::Double(1.0),
            OscType::Long(1),
        ]);
        assert_eq!(kept.tag(), ",iifsTFdh");
        let more = LastArgs::of(&vec![OscType::Nil; 9]);
        assert_eq!(more.tag(), ",NNNNNNNN…");
        assert_eq!(LastArgs::of(&[]).tag(), ",", "no arguments, an empty tag");
    }

    #[test]
    fn a_message_without_arguments_keeps_none() {
        let kept = LastArgs::of(&[]);
        assert_eq!(kept.total(), 0);
        assert!(kept.shown().is_empty());
        assert_eq!(kept, LastArgs::default());
    }

    #[test]
    fn long_text_is_cut_at_a_character_boundary_and_says_so() {
        // 'é' is two bytes, so a cut in the middle of one must back up.
        let text = "ééééééééééé";
        let kept = LastArgs::of(&[OscType::String(text.into())]);
        let Arg::Text(kept) = kept.shown()[0] else {
            panic!("text expected");
        };
        assert!(kept.is_cut());
        assert!(text.starts_with(kept.as_str()));
        assert!(!kept.as_str().is_empty() && kept.as_str().len() <= TEXT_BYTES);
    }

    #[test]
    fn types_the_meter_does_not_show_are_marked_not_dropped() {
        let kept = LastArgs::of(&[OscType::Nil, OscType::Blob(vec![1, 2])]);
        assert_eq!(kept.shown(), [Arg::Other, Arg::Other]);
        assert_eq!(kept.total(), 2);
    }
}
