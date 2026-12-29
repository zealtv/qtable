//! A colour as one value: what an argument of type Colour holds, and the hex text one is written as.
use super::*;
use serde::{Deserializer, Serializer, de::Error};

/// Red, green, blue and alpha, eight bits each: OSC's `r`. Written `#RRGGBBAA`, or `#RRGGBB` for one
/// that is opaque.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    pub const BLACK: Self = Self([0, 0, 0, u8::MAX]);

    /// The least and the most of `number`.
    pub(crate) const RANGE: [f64; 2] = [0.0, u32::MAX as f64];

    /// The one number a control holds for it. It says which colour, and nothing else about it is a
    /// number: it has no between, and no more or less.
    pub fn number(self) -> f64 {
        f64::from(u32::from_be_bytes(self.0))
    }

    /// The colour that `number` was made from.
    pub fn of_number(number: f64) -> Self {
        // `as` holds it to what 32 bits hold.
        Self((number.round() as u32).to_be_bytes())
    }

    /// The colour `text` writes, six or eight hex digits after a `#`. None for any other text.
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('#')?;
        if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let number = u32::from_str_radix(digits, 16).ok()?;
        Some(Self(if digits.len() == 6 {
            (number << 8 | 0xff).to_be_bytes()
        } else {
            number.to_be_bytes()
        }))
    }

    /// As text, with its alpha or without it.
    pub fn hex(self, alpha: bool) -> String {
        let [red, green, blue, clear] = self.0;
        if alpha {
            format!("#{red:02X}{green:02X}{blue:02X}{clear:02X}")
        } else {
            format!("#{red:02X}{green:02X}{blue:02X}")
        }
    }

    pub fn opaque(self) -> Self {
        let [red, green, blue, _] = self.0;
        Self([red, green, blue, u8::MAX])
    }

    /// The nearest to `parts`, red, green, blue and alpha from 0 to 1.
    pub fn of_parts(parts: [f64; 4]) -> Self {
        Self(parts.map(|part| (part.clamp(0.0, 1.0) * 255.0).round() as u8))
    }

    /// Red, green, blue and alpha from 0 to 1.
    pub fn parts(self) -> [f64; 4] {
        self.0.map(|part| f64::from(part) / 255.0)
    }
}

/// The shortest text that says all of it.
impl PickedColour {
    /// The colour as it is sent, eight bits a channel.
    pub fn rgba(self) -> Rgba {
        Rgba::of_parts(ColourModel::Rgb.parts(self))
    }

    /// The colour `sent` says: `last` where that is sent so, and else what a grey or a black can't say is
    /// taken from it.
    pub fn of_rgba(sent: Rgba, last: Option<Self>) -> Self {
        last.filter(|last| last.rgba() == sent)
            .unwrap_or_else(|| ColourModel::Rgb.read(sent.parts(), last))
    }
}

impl std::fmt::Display for Rgba {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.hex(self.0[3] != u8::MAX))
    }
}

impl Serialize for Rgba {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.hex(true))
    }
}

impl<'de> Deserialize<'de> for Rgba {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| D::Error::custom("a colour is written #RRGGBBAA"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_reads_back_from_its_number_and_from_its_text() {
        for bytes in [[0; 4], [255; 4], [0xff, 0x88, 0, 0xcc], [1, 2, 3, 255]] {
            let colour = Rgba(bytes);
            assert_eq!(Rgba::of_number(colour.number()), colour);
            assert_eq!(Rgba::parse(&colour.to_string()), Some(colour));
            assert_eq!(Rgba::parse(&colour.hex(true)), Some(colour));
            assert_eq!(Rgba::of_parts(colour.parts()), colour);
            let text = ron::to_string(&colour).unwrap();
            assert_eq!(ron::from_str::<Rgba>(&text).unwrap(), colour);
        }
        assert_eq!(Rgba([0xff, 0x88, 0, 255]).to_string(), "#FF8800");
        assert_eq!(Rgba([0xff, 0x88, 0, 0x0c]).to_string(), "#FF88000C");
        assert_eq!(Rgba::parse("#ff8800"), Some(Rgba([0xff, 0x88, 0, 255])));
    }

    #[test]
    fn other_text_is_no_colour() {
        for text in [
            "",
            "#",
            "FF8800",
            "#F80",
            "#FF880",
            "#FF88000",
            "#GG8800",
            "#+F8800",
            "#FF8800FF0",
            "#é8800",
        ] {
            assert_eq!(Rgba::parse(text), None, "{text}");
        }
        assert!(ron::from_str::<Rgba>("\"red\"").is_err());
    }
}
