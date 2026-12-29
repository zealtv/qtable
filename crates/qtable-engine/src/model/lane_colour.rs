//! A colour over time: how it goes from one point of its lane to the next, and what its arguments
//! hold on the way.
//!
//! A point holds hue, saturation, brightness and alpha, whatever is sent, so that how the colour
//! travels changes no clip and black still knows its hue. The point a stretch leaves says how the
//! colour goes to the next (`Way`): an even blend for the eye (Direct, in Oklab), each channel on its
//! own line (RGB), or round the wheel one way or the other. Two rules follow CSS Color 4: a colour with
//! no saturation or no brightness lends no hue to a way round the wheel, and a blend of light counts
//! each end by its alpha, so that a clear end doesn't tint the middle.
use super::*;

/// Under this much saturation or brightness a colour has no hue to read.
const HUELESS: f64 = 1.0 / 1024.0;
/// Alpha's place among a colour's numbers, and its argument's.
pub(super) const ALPHA: usize = 3;

/// One of the lane's points made ready to blend.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Ready {
    rgb: [f64; 3],
    lab: [f64; 3],
    /// What it counts for in a blend: 1 where no alpha is sent.
    weight: f64,
}

/// A colour on the way: hue and the rest where the way goes round the wheel or stands on a point, else
/// the light itself, with the hue it left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Mixed {
    Wheel(PickedColour),
    Light {
        rgb: [f64; 3],
        alpha: f64,
        left: PickedColour,
    },
}

/// The colour that `point` of a colour's lane holds.
pub fn point_colour(point: &Breakpoint) -> PickedColour {
    colour_of([0, 1, 2, 3].map(|i| point.number(i)))
}

/// The colour whose numbers a lane's reader gives.
pub fn colour_of([hue, saturation, brightness, alpha]: [f64; MAX_LANE_NUMBERS]) -> PickedColour {
    PickedColour {
        alpha,
        ..PickedColour::new(hue, saturation, brightness)
    }
}

impl PickedColour {
    /// The numbers a point of a colour's lane holds, in their order.
    pub fn numbers(&self) -> [f64; MAX_LANE_NUMBERS] {
        [self.hue, self.saturation, self.brightness, self.alpha]
    }

    /// Whether there is a hue to read in it.
    pub fn has_hue(&self) -> bool {
        self.saturation >= HUELESS && self.brightness >= HUELESS
    }
}

impl Ready {
    pub(super) fn new(colour: PickedColour, sends_alpha: bool) -> Self {
        let rgb = colour.rgb();
        Self {
            rgb,
            lab: oklab(rgb),
            weight: if sends_alpha { colour.alpha } else { 1.0 },
        }
    }
}

/// How far round the wheel `way` goes from `from` to `to`, in degrees, less than nothing backwards.
/// None where either has no hue: then the other's holds all the way.
fn turn(from: PickedColour, to: PickedColour, way: Way) -> Option<f64> {
    if !from.has_hue() || !to.has_hue() {
        return None;
    }
    let apart = to.hue - from.hue;
    let round = apart.rem_euclid(360.0);
    let short = if round == 180.0 {
        180.0_f64.copysign(apart)
    } else if round > 180.0 {
        round - 360.0
    } else {
        round
    };
    Some(match way {
        Way::WheelLong if short > 0.0 => short - 360.0,
        // The same hue twice is one whole turn, the way its numbers go.
        Way::WheelLong if short == 0.0 && apart < 0.0 => -360.0,
        Way::WheelLong => short + 360.0,
        _ => short,
    })
}

/// The colour `pace` of the way between two points, 0 to 1.
pub(super) fn mix(
    (from, a): (&Breakpoint, &Ready),
    (to, b): (&Breakpoint, &Ready),
    pace: f64,
) -> Mixed {
    let (left, right) = (point_colour(from), point_colour(to));
    let line = |a: f64, b: f64| a + (b - a) * pace;
    let alpha = line(left.alpha, right.alpha);
    if matches!(from.way, Way::WheelShort | Way::WheelLong) {
        let hue = match turn(left, right, from.way) {
            Some(turn) => left.hue + turn * pace,
            None if !left.has_hue() && right.has_hue() => right.hue,
            None => left.hue,
        };
        return Mixed::Wheel(PickedColour {
            // 360 stands as it is, so that a hue held there goes out as the number it was.
            hue: if (0.0..=360.0).contains(&hue) {
                hue
            } else {
                hue.rem_euclid(360.0)
            },
            saturation: line(left.saturation, right.saturation),
            brightness: line(left.brightness, right.brightness),
            alpha,
        });
    }
    let whole = line(a.weight, b.weight);
    let share = if whole > 0.0 {
        b.weight * pace / whole
    } else {
        pace
    };
    let blend = |a: [f64; 3], b: [f64; 3]| -> [f64; 3] {
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * share)
    };
    let rgb = match from.way {
        Way::Rgb => blend(a.rgb, b.rgb),
        _ => from_oklab(blend(a.lab, b.lab)),
    };
    // A blend for the eye can pass just outside what a screen shows: each channel is held.
    let rgb = rgb.map(|channel| channel.clamp(0.0, 1.0));
    Mixed::Light { rgb, alpha, left }
}

impl Mixed {
    pub(super) fn colour(self) -> PickedColour {
        match self {
            Self::Wheel(colour) => colour,
            Self::Light { rgb, alpha, left } => {
                let mut colour = PickedColour::from_rgb(rgb);
                if !colour.has_hue() {
                    colour.hue = left.hue;
                }
                PickedColour { alpha, ..colour }
            }
        }
    }

    /// Its parts as `model` sends them, each from 0 to 1.
    fn parts(self, model: ColourModel) -> [f64; MAX_LANE_NUMBERS] {
        match (self, model) {
            (Self::Light { rgb, alpha, .. }, ColourModel::Rgb) => [rgb[0], rgb[1], rgb[2], alpha],
            _ => model.parts(self.colour()),
        }
    }
}

/// How a colour's numbers travel: the model its arguments speak, and each one's own range and steps.
#[derive(Clone, Debug, PartialEq)]
pub struct ColourForm {
    pub(super) model: ColourModel,
    /// One for each channel, or one that holds the whole colour.
    pub(super) arguments: Vec<LaneNumber>,
    /// Whether that one says its alpha.
    pub(super) alpha: bool,
}

impl ColourForm {
    pub(super) fn unrounded(&self) -> Self {
        Self {
            model: self.model,
            arguments: self.arguments.iter().map(LaneNumber::unrounded).collect(),
            alpha: self.alpha,
        }
    }

    /// The same colour said channel by channel, each from 0 to 1.
    pub(super) fn by_channel(&self) -> Self {
        let channel = LaneNumber {
            spec: ParameterSpec {
                name: "Channel".into(),
                min: 0.0,
                max: 1.0,
                default: 0.0,
                kind: ParameterKind::Continuous,
                unit: Unit::None,
            },
            axis: Axis::Continuous,
        };
        let count = if self.sends_alpha() { 4 } else { 3 };
        Self {
            arguments: vec![channel; count],
            ..self.clone()
        }
    }

    pub fn model(&self) -> ColourModel {
        self.model
    }

    pub fn sends_alpha(&self) -> bool {
        self.alpha || self.arguments.len() == MAX_LANE_NUMBERS
    }

    /// Whether one argument holds the whole colour.
    pub(super) fn is_one(&self) -> bool {
        self.arguments.len() == 1
    }

    fn values(&self, parts: [f64; MAX_LANE_NUMBERS]) -> [f64; MAX_LANE_NUMBERS] {
        let mut values = [0.0; MAX_LANE_NUMBERS];
        if self.is_one() {
            values[0] = surface::packed(parts, self.alpha);
            return values;
        }
        for ((value, argument), part) in values.iter_mut().zip(&self.arguments).zip(parts) {
            *value = surface::part_of(part, argument.spec.min, argument.spec.max);
            if argument.axis != Axis::Continuous {
                *value = value.round();
            }
        }
        values
    }

    /// What each argument holds for `colour`.
    pub(super) fn sent(&self, colour: PickedColour) -> [f64; MAX_LANE_NUMBERS] {
        self.values(self.model.parts(colour))
    }

    pub(super) fn sent_mixed(&self, mixed: Mixed) -> [f64; MAX_LANE_NUMBERS] {
        self.values(mixed.parts(self.model))
    }

    /// The colour the arguments' `values` make: `last` where that still makes them, and else what they
    /// can't say (`ColourModel::read`) is taken from it.
    pub(super) fn colour(&self, values: &[f64], last: Option<PickedColour>) -> PickedColour {
        if let Some(last) = last
            && self.sent(last)[..self.arguments.len()] == *values
        {
            return last;
        }
        if self.is_one() {
            return self.model.read(Rgba::of_number(values[0]).parts(), last);
        }
        let mut parts = [0.0, 0.0, 0.0, 1.0];
        for ((part, argument), value) in parts.iter_mut().zip(&self.arguments).zip(values) {
            let (min, max) = (argument.spec.min, argument.spec.max);
            *part = ((value - min) / (max - min)).clamp(0.0, 1.0);
        }
        self.model.read(parts, last)
    }

    /// The way of a stretch whose arguments each go on a line of their own from `from` to `to`: what
    /// keeps a set's messages as they were when its lanes become one. RGB does for red, green and blue.
    /// Hue on its own line goes round the wheel, by whichever way is as long.
    pub(super) fn lined(&self, from: PickedColour, to: PickedColour) -> Way {
        match self.model {
            ColourModel::Rgb => Way::Rgb,
            ColourModel::Hsv => wheel(from, to),
        }
    }

    /// Whether every argument goes on a line of its own between two points, by the stretch's own pace.
    pub(super) fn is_line(&self, from: &Breakpoint, to: &Breakpoint) -> bool {
        is_line(self.model, self.sends_alpha(), from, to)
    }
}

/// Whether every part `model` has goes straight from one point to the next.
pub(super) fn is_line(
    model: ColourModel,
    sends_alpha: bool,
    from: &Breakpoint,
    to: &Breakpoint,
) -> bool {
    let (left, right) = (point_colour(from), point_colour(to));
    let still = PickedColour { alpha: 0.0, ..left }
        == PickedColour {
            alpha: 0.0,
            ..right
        };
    match (from.way, model) {
        (Way::WheelLong, _) if still => !left.has_hue(),
        (Way::WheelShort | Way::WheelLong, ColourModel::Hsv) if !still => {
            turn(left, right, from.way) == Some(right.hue - left.hue)
        }
        (Way::Rgb, ColourModel::Rgb) => still || !sends_alpha || left.alpha == right.alpha,
        _ => still,
    }
}

/// The way round the wheel on which hue goes straight from one number to the other.
pub(super) fn wheel(from: PickedColour, to: PickedColour) -> Way {
    if (to.hue - from.hue).abs() > 180.0 {
        Way::WheelLong
    } else {
        Way::WheelShort
    }
}

/// The way for the part of a stretch between the shares `since` and `until` of its pace. Half of a way
/// round the long side is no longer the long side itself.
pub(super) fn part_way(from: &Breakpoint, to: &Breakpoint, since: f64, until: f64) -> Way {
    if from.way != Way::WheelLong {
        return from.way;
    }
    let Some(turn) = turn(point_colour(from), point_colour(to), from.way) else {
        return from.way;
    };
    let part = turn * (until - since);
    // Half a turn is as long either way: there the numbers say which it is (`turn`).
    let half = (part.abs() - 180.0).abs() < 1e-9;
    let hue = |pace: f64| (from.value + turn * pace).rem_euclid(360.0);
    let backward = hue(until) < hue(since);
    if part.abs() < 180.0 - 1e-9 || (half && backward == (part < 0.0)) {
        Way::WheelShort
    } else {
        from.way
    }
}

/// Light as sRGB writes it, in Oklab (Björn Ottosson, 2020, the matrices of CSS Color 4's revision).
fn oklab(rgb: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = rgb.map(|v| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

/// The light at a place in Oklab. A channel can come out under 0 or over 1.
fn from_oklab([l, a, b]: [f64; 3]) -> [f64; 3] {
    let cube = |v: f64| v * v * v;
    let (l, m, s) = (
        cube(l + 0.3963377774 * a + 0.2158037573 * b),
        cube(l - 0.1055613458 * a - 0.0638541728 * b),
        cube(l - 0.0894841775 * a - 1.2914855480 * b),
    );
    [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    ]
    .map(|v| {
        if v <= 0.0031308 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    })
}

#[cfg(test)]
mod tests;
