//! One address of a strip as a meter that tells kinds apart follows it: by its name, with what it
//! carries (`meter_kinds`), whether it is a flood, and so where it stands among the others. Score and
//! Address bands both read their addresses here, so both keep one order (decided 2026-12-29).
use crate::control::meter_score::{Form, WINDOW};
use crate::meter_kinds::{Kind, Range};
use crate::meter_score::dot;
use qtable_engine::meter::{Arg, Band, LastArgs, Numbers};
use qtable_engine::model::{ColourModel, PickedColour, Rgba};
use qtable_engine::sent::MessageKind;
use qtable_engine::source::Source;
use std::sync::Arc;
use std::time::Instant;

/// More messages a second than this are a flood: the feed keeps one mark for each 1/64 s.
const FLOOD_RATE: f32 = 64.0;

/// What a band's kind was worked out from, so it is worked out again only when one of these changes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Asked {
    source: Source,
    message: MessageKind,
    args: LastArgs,
    revision: u64,
}

impl Asked {
    fn of(band: &Band, revision: u64) -> Self {
        Self {
            source: band.source,
            message: band.kind,
            args: band.last_args,
            revision,
        }
    }

    /// Whether the kind worked out for `self` stands for `other`: it reads the types, not the values.
    fn answers(&self, other: &Self) -> bool {
        (self.source, self.message, self.revision) == (other.source, other.message, other.revision)
            && self.args.types() == other.args.types()
    }
}

/// Whether an address sends too fast to draw message by message. Once it has, it is a flood until it
/// has sent at under half that rate for the whole window, so it doesn't change its place as it starts
/// and stops.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Flood {
    pub on: bool,
    /// Since when it has sent, and slowly.
    slow: Option<Instant>,
}

impl Flood {
    fn next(self, rate: f32, now: Instant) -> Self {
        if rate > FLOOD_RATE {
            return Self {
                on: true,
                slow: None,
            };
        }
        let slowly = self.on && rate > 0.0 && rate < FLOOD_RATE / 2.0;
        let slow = slowly.then(|| self.slow.unwrap_or(now));
        let long = |since: Instant| now.saturating_duration_since(since).as_secs_f64() >= WINDOW;
        Self {
            on: self.on && !slow.is_some_and(long),
            slow,
        }
    }
}

/// One address, or the folded "other".
#[derive(Clone, Debug)]
pub(crate) struct Row {
    /// Empty for "other".
    pub address: Arc<str>,
    /// None for "other", which sums unlike things.
    pub kind: Option<Kind>,
    asked: Asked,
    pub flood: Flood,
}

impl Row {
    /// Whether this is the row of `band`; `other` where that is the folded one.
    pub(crate) fn follows(&self, band: &Band, other: bool) -> bool {
        self.kind.is_none() == other && (other || self.address == band.address)
    }

    /// `band` as of `now`, from its row at the last read. `revision` is the project's.
    pub(crate) fn read(
        band: &Band,
        other: bool,
        was: Option<&Self>,
        revision: u64,
        kind_of: &dyn Fn(&Band) -> Kind,
        now: Instant,
    ) -> Self {
        let asked = Asked::of(band, revision);
        let kind = match was {
            _ if other => None,
            Some(row) if row.asked.answers(&asked) => row.kind,
            _ => Some(kind_of(band)),
        };
        let was = was.filter(|row| row.kind == kind);
        let flood = was.map_or_else(Flood::default, |row| row.flood);
        Self {
            address: Arc::clone(&band.address),
            kind,
            asked,
            flood: flood.next(band.rate, now),
        }
    }

    /// Have its kind asked for again, as a change to the project does.
    #[cfg(test)]
    pub(crate) fn forget(&mut self) {
        self.asked.revision = u64::MAX;
    }

    /// Whether what was drawn for `was` still stands for this one.
    pub(crate) fn draws_as(&self, was: &Self) -> bool {
        self.kind == was.kind && self.flood.on == was.flood.on
    }

    /// What it draws in Score. `numbered` where a message still in sight carried a number.
    pub(crate) fn form(&self, numbered: bool) -> Form {
        match self.kind {
            None => Form::Other,
            Some(Kind::Colour { .. }) => Form::Colour,
            Some(Kind::Switch { .. }) => Form::Switch,
            Some(Kind::Word) => Form::Word,
            Some(_) if self.flood.on => Form::Flood,
            Some(Kind::Number { .. }) => Form::Number,
            Some(Kind::Span { .. }) => Form::Span,
            Some(Kind::Numbers { .. }) => Form::Group,
            Some(Kind::Pad { .. }) => Form::Pad,
            Some(Kind::Hit { .. }) => Form::Hit {
                dotted: numbered
                    || self
                        .asked
                        .args
                        .types()
                        .iter()
                        .any(|t| b"ifhdTFr".contains(t)),
            },
        }
    }

    /// The numbers of its latest message, as a mark would carry them, among what the feed keeps of it.
    pub(crate) fn latest(&self) -> Numbers {
        let mut numbers = Vec::new();
        for arg in self.asked.args.shown() {
            match *arg {
                Arg::Int(v) => numbers.push(v as f32),
                Arg::Long(v) => numbers.push(v as f32),
                Arg::Float(v) => numbers.push(v),
                Arg::Double(v) => numbers.push(v as f32),
                Arg::Bool(v) => numbers.push(f32::from(v)),
                Arg::Colour(colour) => numbers.extend(colour.0.map(f32::from)),
                Arg::Text(text) if !text.is_cut() => {
                    let colour = Rgba::parse(text.as_str());
                    numbers.extend(colour.iter().flat_map(|c| c.0.map(f32::from)));
                }
                Arg::Text(_) | Arg::Other => {}
            }
        }
        Numbers::from_values(&numbers)
    }

    /// The colour it sent last, if it carries one.
    pub(crate) fn colour(&self) -> Option<[f32; 3]> {
        let Some(Kind::Colour { at, model, ranges }) = self.kind else {
            return None;
        };
        colour(self.latest().as_slice().get(at..at + 3)?, model, ranges)
    }
}

/// Three numbers as red, green and blue, each from 0 to 1.
pub(crate) fn colour(parts: &[f32], model: ColourModel, ranges: [Range; 3]) -> Option<[f32; 3]> {
    let [a, b, c] = <[f32; 3]>::try_from(parts).ok()?;
    let part = |value: f32, range| dot(value, Some(range));
    let parts = [part(a, ranges[0]), part(b, ranges[1]), part(c, ranges[2])];
    Some(match model {
        ColourModel::Rgb => parts,
        ColourModel::Hsv => {
            let [hue, saturation, brightness] = parts.map(f64::from);
            let colour = PickedColour::new(hue * 360.0, saturation, brightness);
            colour.rgb().map(|part| part as f32)
        }
    })
}

#[cfg(test)]
mod tests;
