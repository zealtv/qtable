//! The latest arguments of an address, kept for the meter's popup (decided 2026-12-02: a
//! right-click on an address band names its address and its latest arguments).
//!
//! The feed's slots are copied to readers every few milliseconds, and a slot that held a `Vec`
//! of arguments would allocate on every copy and every message. `LastArgs` is `Copy` and
//! fixed-size instead: the first `SHOWN` arguments, each a number, a flag or a short stretch of
//! text kept inline, and how many arguments there were in all. Reading a message into one takes
//! a few stores and no allocation.
use crate::model::Rgba;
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
    /// An OSC colour: red, green, blue and alpha.
    Colour(Rgba),
    /// An argument of a type the meter does not show (a blob, a time tag).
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
            OscType::Color(c) => Self::Colour(Rgba([c.red, c.green, c.blue, c.alpha])),
            _ => Self::Other,
        }
    }
}

/// Numbers kept with each mark of the raster ring.
pub const NUMBERS: usize = 4;

/// The first `NUMBERS` numbers of one message, for a mark on the raster: `Copy` and fixed-size,
/// as `LastArgs` is, so a mark allocates nothing. A flag counts as 0 or 1, and a colour in one
/// argument as its four parts (red, green, blue, alpha, each 0 to 255), whether it was sent as an
/// OSC colour or as hex text (`#FF8800`, `#FF880080`): a Surface may send its colour either way.
/// Whether such text was meant as a colour is for whoever draws it to say. Other text and the other
/// types are passed over.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Numbers {
    kept: [f32; NUMBERS],
    len: u8,
    /// Whether the first number kept is a colour's red.
    colour: bool,
}

impl Numbers {
    /// Read `args`: numbers past `NUMBERS` are left out.
    pub fn of(args: &[OscType]) -> Self {
        let mut numbers = Self::default();
        for arg in args {
            if usize::from(numbers.len) == NUMBERS {
                break;
            }
            match arg {
                OscType::Float(v) => numbers.push(*v),
                OscType::Double(v) => numbers.push(*v as f32),
                OscType::Int(v) => numbers.push(*v as f32),
                OscType::Long(v) => numbers.push(*v as f32),
                OscType::Bool(v) => numbers.push(f32::from(u8::from(*v))),
                OscType::Color(c) => numbers.push_colour([c.red, c.green, c.blue, c.alpha]),
                // Text that opens with anything but a `#` costs one comparison.
                OscType::String(text) => {
                    if let Some(colour) = Rgba::parse(text) {
                        numbers.push_colour(colour.0);
                    }
                }
                _ => {}
            }
        }
        numbers
    }

    /// Numbers given outright, for a picture or a test with no message behind it.
    pub fn from_values(values: &[f32]) -> Self {
        let mut numbers = Self::default();
        values.iter().for_each(|value| numbers.push(*value));
        numbers
    }

    fn push(&mut self, value: f32) {
        if let Some(slot) = self.kept.get_mut(usize::from(self.len)) {
            *slot = value;
            self.len += 1;
        }
    }

    fn push_colour(&mut self, parts: [u8; 4]) {
        self.colour |= self.len == 0;
        for part in parts {
            self.push(f32::from(part));
        }
    }

    /// The numbers kept, in the message's order.
    pub fn as_slice(&self) -> &[f32] {
        &self.kept[..usize::from(self.len)]
    }

    /// Whether these begin with the parts of a colour sent in one argument.
    pub fn is_colour(&self) -> bool {
        self.colour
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

    /// The type tag characters kept, without the comma: at most `TAG_CHARS`.
    pub fn types(&self) -> &[u8] {
        &self.tag[..self.total().min(TAG_CHARS)]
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
    fn a_mark_keeps_the_first_four_numbers_and_passes_over_the_rest() {
        let kept = Numbers::of(&[
            OscType::String("go".into()),
            OscType::Float(0.5),
            OscType::Int(3),
            OscType::Bool(true),
            OscType::Nil,
            OscType::Double(-2.0),
            OscType::Long(9),
        ]);
        assert_eq!(kept.as_slice(), [0.5, 3.0, 1.0, -2.0]);
        assert!(!kept.is_colour());
        assert!(
            Numbers::of(&[OscType::String("go".into())])
                .as_slice()
                .is_empty()
        );
        assert!(Numbers::of(&[]).as_slice().is_empty());
    }

    #[test]
    fn an_osc_colour_is_kept_as_its_four_parts() {
        let colour = OscType::Color(rosc::OscColor {
            red: 255,
            green: 128,
            blue: 0,
            alpha: 64,
        });
        let kept = Numbers::of(std::slice::from_ref(&colour));
        assert_eq!(kept.as_slice(), [255.0, 128.0, 0.0, 64.0]);
        assert!(kept.is_colour());
        // Behind a number it keeps what fits, and the marks begin with that number.
        let kept = Numbers::of(&[OscType::Float(0.5), colour]);
        assert_eq!(kept.as_slice(), [0.5, 255.0, 128.0, 0.0]);
        assert!(!kept.is_colour());
    }

    #[test]
    fn a_colour_sent_as_hex_text_is_kept_as_its_parts_and_other_text_is_passed_over() {
        let text = |text: &str| Numbers::of(&[OscType::String(text.into())]);
        assert_eq!(text("#FF8000").as_slice(), [255.0, 128.0, 0.0, 255.0]);
        assert_eq!(text("#ff800040").as_slice(), [255.0, 128.0, 0.0, 64.0]);
        assert!(text("#FF8000").is_colour());
        for other in ["", "#", "#FF80", "#GG8000", "FF8000", "#FF80001", "go"] {
            assert!(text(other).as_slice().is_empty(), "{other:?}");
            assert!(!text(other).is_colour(), "{other:?}");
        }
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
