//! A colour as a hand picks it, and the numbers it travels as.
//!
//! The arguments hold the numbers and are what is stored and sent; the colour is only ever read from
//! them. Red, green and blue say less than hue, saturation and brightness do: black has no hue to read
//! and white none either, so reading takes the colour last picked and keeps from it what the numbers
//! can't say. Writing leaves a number alone where the colour asks for the same one but for rounding, so a
//! hand on one part of a colour moves no argument that part doesn't reach.
use super::*;

/// How many colours a palette holds.
pub const PALETTE_COLOURS: usize = 8;

/// Two numbers closer than this part of their range are one number, rounded two ways: far finer than a
/// hand's smallest step, and coarser than what a Float argument keeps.
const SAME: f64 = 1e-6;

/// Hue in degrees, the rest from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PickedColour {
    pub hue: f64,
    pub saturation: f64,
    pub brightness: f64,
    /// A control that takes no alpha leaves it at 1, which the set file leaves out.
    #[serde(default = "opaque", skip_serializing_if = "is_opaque")]
    pub alpha: f64,
}

fn opaque() -> f64 {
    1.0
}

fn is_opaque(alpha: &f64) -> bool {
    *alpha == 1.0
}

impl PickedColour {
    pub const fn new(hue: f64, saturation: f64, brightness: f64) -> Self {
        Self {
            hue,
            saturation,
            brightness,
            alpha: 1.0,
        }
    }

    /// Red, green and blue, each from 0 to 1.
    pub fn rgb(&self) -> [f64; 3] {
        let sixth = self.hue.rem_euclid(360.0) / 60.0;
        // How much of the colour's own strength each channel has, by how far round it stands.
        [5.0, 3.0, 1.0].map(|turn: f64| {
            let at = (turn + sixth) % 6.0;
            let pale = at.min(4.0 - at).clamp(0.0, 1.0);
            self.brightness * (1.0 - self.saturation * pale)
        })
    }

    /// The colour `rgb` makes, each channel from 0 to 1. A grey's hue reads as 0, and black's saturation.
    pub fn from_rgb(rgb: [f64; 3]) -> Self {
        let [red, green, blue] = rgb;
        let most = red.max(green).max(blue);
        let spread = most - red.min(green).min(blue);
        let sixth = if spread <= 0.0 {
            0.0
        } else if most == red {
            ((green - blue) / spread).rem_euclid(6.0)
        } else if most == green {
            (blue - red) / spread + 2.0
        } else {
            (red - green) / spread + 4.0
        };
        let saturation = if most > 0.0 { spread / most } else { 0.0 };
        Self::new(sixth * 60.0, saturation, most)
    }

    fn validate(&self) -> ModelResult {
        let part = |value: f64| (0.0..=1.0).contains(&value);
        require(
            (0.0..=360.0).contains(&self.hue)
                && part(self.saturation)
                && part(self.brightness)
                && part(self.alpha),
            "a palette colour's hue is 0 to 360, and its saturation, brightness and alpha 0 to 1",
        )
    }
}

/// What the arguments of a colour control mean, in order; a fourth is alpha either way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColourModel {
    /// Red, green, blue.
    Rgb,
    /// Hue, saturation, brightness.
    Hsv,
}

impl ColourModel {
    pub const ALL: &'static [Self] = &[Self::Rgb, Self::Hsv];

    /// The model as menus write it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Rgb => "RGB",
            Self::Hsv => "HSV",
        }
    }

    /// Each argument's letter.
    pub fn letters(self) -> [&'static str; 4] {
        match self {
            Self::Rgb => ["R", "G", "B", "A"],
            Self::Hsv => ["H", "S", "B", "A"],
        }
    }
}

/// How much of the face a colour control takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColourSize {
    /// The colour as a bar over the palette. The bar opens the picker.
    Swatch,
    /// The picker itself.
    Picker,
}

/// What a colour control is; its palette stands beside it (`JointControl::palette`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColourControl {
    pub size: ColourSize,
    pub model: ColourModel,
    /// Whether the one value it is sent as says its alpha. A Colour argument's always does, and hex
    /// text's may. Over several arguments their number says it instead, and this is left out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alpha: bool,
}

impl ColourControl {
    pub const fn new(size: ColourSize) -> Self {
        Self {
            size,
            model: ColourModel::Rgb,
            alpha: false,
        }
    }
}

/// Colours to set with one press, by their places: up to `PALETTE_COLOURS`, and a place may be empty. A
/// colour here is only one to take, so changing one changes nothing that was set from it.
pub type Palette = Vec<Option<PickedColour>>;

/// What a new colour control offers.
pub(super) fn new_palette() -> Palette {
    [
        (0.0, 1.0, 1.0),
        (32.0, 1.0, 1.0),
        (55.0, 0.9, 1.0),
        (130.0, 0.85, 0.9),
        (190.0, 1.0, 1.0),
        (235.0, 0.85, 1.0),
        (300.0, 0.7, 1.0),
        (0.0, 0.0, 1.0),
    ]
    .map(|(hue, saturation, brightness)| Some(PickedColour::new(hue, saturation, brightness)))
    .into()
}

pub(super) fn validate_palette(palette: &Palette) -> ModelResult {
    require(
        palette.len() <= PALETTE_COLOURS,
        &format!("a palette holds up to {PALETTE_COLOURS} colours"),
    )?;
    let mut colours = palette.iter().flatten();
    colours.try_for_each(PickedColour::validate)
}

/// `part` of the way from `min` to `max`, exact at both ends.
pub(in crate::model) fn part_of(part: f64, min: f64, max: f64) -> f64 {
    if part >= 1.0 {
        max
    } else {
        min + part.max(0.0) * (max - min)
    }
}

impl ColourModel {
    /// The colour that `numbers`, one for each argument of `fields`, make. Where `last`, the colour last
    /// picked, still makes them, it is that colour, and else what they can't say is taken from it.
    pub fn colour(
        self,
        fields: &[FieldDef],
        numbers: &[f64],
        last: Option<PickedColour>,
    ) -> PickedColour {
        if let Some(last) = last
            && self.numbers(fields, last, numbers) == numbers
        {
            return last;
        }
        if let ([field], [number]) = (fields, numbers)
            && field.is_colour()
        {
            return self.read(Rgba::of_number(*number).parts(), last);
        }
        let mut parts = [0.0, 0.0, 0.0, 1.0];
        for ((part, field), number) in parts.iter_mut().zip(fields).zip(numbers) {
            let [min, max] = field.range.unwrap_or([0.0, 1.0]);
            *part = ((number - min) / (max - min)).clamp(0.0, 1.0);
        }
        self.read(parts, last)
    }

    /// The colour that `parts`, each argument from 0 to 1 of its range, make. What they can't say is
    /// taken from `last`.
    pub(in crate::model) fn read(
        self,
        [a, b, c, alpha]: [f64; 4],
        last: Option<PickedColour>,
    ) -> PickedColour {
        let mut colour = match self {
            Self::Rgb => PickedColour::from_rgb([a, b, c]),
            Self::Hsv => PickedColour::new(a * 360.0, b, c),
        };
        if let (Self::Rgb, Some(last)) = (self, last) {
            if colour.brightness == 0.0 {
                colour.saturation = last.saturation;
            }
            if colour.brightness == 0.0 || colour.saturation == 0.0 {
                colour.hue = last.hue;
            }
        }
        PickedColour { alpha, ..colour }
    }

    /// What each argument carries of `colour`, from 0 to 1 of its range.
    pub(in crate::model) fn parts(self, colour: PickedColour) -> [f64; 4] {
        let [a, b, c] = match self {
            Self::Rgb => colour.rgb(),
            Self::Hsv => [colour.hue / 360.0, colour.saturation, colour.brightness],
        };
        [a, b, c, colour.alpha]
    }

    /// The numbers that make `colour`, one for each argument of `fields`, in its own range and on its own
    /// steps. An argument that holds the number already, but for rounding, keeps the one of `now`.
    pub fn numbers(self, fields: &[FieldDef], colour: PickedColour, now: &[f64]) -> Vec<f64> {
        if let [field] = fields
            && field.is_colour()
        {
            return vec![packed(self.parts(colour), field.conversion().alpha)];
        }
        let arguments = fields.iter().zip(self.parts(colour)).zip(now);
        arguments
            .map(|((field, part), &now)| {
                let [min, max] = field.range.unwrap_or([0.0, 1.0]);
                let number = part_of(part, min, max);
                let number = field.spec().check(number).unwrap_or(now);
                if (number - now).abs() <= (max - min) * SAME {
                    now
                } else {
                    number
                }
            })
            .collect()
    }
}

/// The number of the one value that says a colour of these `parts`.
pub(in crate::model) fn packed(parts: [f64; 4], alpha: bool) -> f64 {
    let colour = Rgba::of_parts(parts);
    if alpha { colour } else { colour.opaque() }.number()
}

#[cfg(test)]
#[path = "picked_tests.rs"]
mod tests;
