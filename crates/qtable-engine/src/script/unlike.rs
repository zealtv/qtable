//! How a track's control differs from what a script's `control` line gives for it, in the words every client
//! shows. Another kind can't be read as the script means it, so the line's default plays in its place. On
//! another scale it is read as it is (decided 2027-01-01).
use super::{ControlLine, Kind};
use crate::model::{Control, Definitions, FieldDef, FieldType, ParameterKey, Track};

#[derive(Clone, Debug, PartialEq)]
pub enum Unlike {
    Kind {
        surface: String,
        is: &'static str,
        expects: &'static str,
    },
    Scale {
        surface: String,
        runs: [f64; 2],
        expects: [f64; 2],
    },
}

impl Unlike {
    /// Of `line`'s control on `track`. None where it is as the line has it, or where no one Surface alone
    /// has it, which the reads themselves tell of.
    pub fn of(track: &Track, definitions: &Definitions, line: &ControlLine) -> Option<Self> {
        let key = ParameterKey(line.name.to_string());
        let mut found = track
            .surfaces(definitions)
            .filter_map(|surface| Some((surface, &*surface.parameter(&key)?.fields)));
        let (surface, fields) = found.next().filter(|_| found.next().is_none())?;
        let surface = || surface.device.name.clone();
        let (is, expects) = (kind(fields), expected(&line.kind));
        if is != expects {
            let surface = surface();
            return Some(Self::Kind {
                surface,
                is,
                expects,
            });
        }
        let (Kind::Number { range, .. } | Kind::Pad { range, .. }) = line.kind else {
            return None;
        };
        let expects = [range.0, range.1];
        let mut ranges = fields.iter().filter_map(|field| field.range);
        Some(Self::Scale {
            runs: ranges.find(|runs| *runs != expects)?,
            surface: surface(),
            expects,
        })
    }

    /// "busy on Kit runs 0 to 1; this script expects 0 to 100".
    pub fn text(&self, control: &str) -> String {
        match self {
            Self::Kind {
                surface,
                is,
                expects,
            } => format!("{control} on {surface} is {is}; this script expects {expects}"),
            Self::Scale {
                surface,
                runs: [low, high],
                expects: [from, to],
            } => format!(
                "{control} on {surface} runs {low} to {high}; this script expects {from} to {to}"
            ),
        }
    }
}

fn kind(fields: &[FieldDef]) -> &'static str {
    match fields {
        [field] => match (field.value_type, field.control) {
            // A switch may send 1 and 0.
            (FieldType::Bool, _) | (_, Control::Toggle) => "a switch",
            (FieldType::Colour, _) | (_, Control::Colour) => "a colour",
            (FieldType::String, _) | (_, Control::Enum) => "a list",
            _ => "a number",
        },
        [_, _] => "a pad",
        _ => "several numbers",
    }
}

fn expected(kind: &Kind) -> &'static str {
    match kind {
        Kind::Number { .. } => "a number",
        Kind::Switch { .. } => "a switch",
        Kind::List { .. } => "a list",
        Kind::Pad { .. } => "a pad",
    }
}
