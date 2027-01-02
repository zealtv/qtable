//! `control` lines: the controls a text gives its track, each with its kind, default and range.
use super::super::{ControlLine, Kind, Mistake};
use super::line::LineForm;
use super::mark::is_digits;
use super::text::Line;
use crate::model::{FieldType, OscArgument, Reference};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// The controls of a text, by their keys.
#[derive(Default)]
pub(super) struct Controls {
    pub(super) all: Vec<ControlLine>,
    /// The line of each key, and its place in `all` unless its line was refused.
    by_key: HashMap<String, (u16, Option<usize>)>,
}

const WANTS: &str = "control wants a name and a default: control density 0.5";
const OPTIONS: &str =
    "an option is one word, and a comma goes between two: control shape saw, sine, square";

/// Whether the head of a line is a `control` line; `control = x…` is a row with a bad name.
pub(super) fn is_control(head: &str) -> bool {
    head.strip_prefix("control").is_some_and(|rest| {
        rest.is_empty()
            || (rest.starts_with(char::is_whitespace) && !rest.trim_start().starts_with('='))
    })
}

fn in_key(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-')
}

fn is_key(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_lowercase()) && text.chars().all(in_key)
}

/// A number as a control line may write it: signed if wanted, a point with nothing before it allowed.
fn is_number(text: &str) -> bool {
    let text = text.strip_prefix(['+', '-']).unwrap_or(text);
    match text.split_once('.') {
        Some((whole, part)) => (whole.is_empty() || is_digits(whole)) && is_digits(part),
        None => is_digits(text),
    }
}

/// The number `text` is, as a Float or an Int, or why nothing could send it.
fn argument(text: &str, float: bool) -> Result<OscArgument, String> {
    if float {
        return match text.parse::<f32>() {
            Ok(value) if value.is_finite() => Ok(OscArgument::Float(value)),
            _ => Err(format!("{text} is too large for a Float")),
        };
    }
    text.parse().map(OscArgument::Int).map_err(|_| {
        let size = if text.starts_with('-') {
            "small"
        } else {
            "large"
        };
        format!("{text} is too {size} for an Int; write {text}.0")
    })
}

/// A range to offer that holds `values`: 0 or the same below, to 100 or the next power of ten.
fn holding(values: &[f64]) -> String {
    let mut high = 100.0;
    while values.iter().any(|value| value.abs() > high) {
        high *= 10.0;
    }
    let below = values.iter().any(|value| *value < 0.0);
    format!("{}..{high}", if below { -high } else { 0.0 })
}

/// The pieces of `text` between spaces, a quoted one whole, each where it stands in the line.
fn pieces(text: &str, from: usize) -> Vec<(&str, Range<usize>)> {
    let mut pieces = Vec::new();
    let (mut start, mut quoted, mut escaped) = (None, false, false);
    for (at, c) in text.char_indices() {
        if c.is_whitespace() && !quoted {
            if let Some(start) = start.take() {
                pieces.push((&text[start..at], from + start..from + at));
            }
            continue;
        }
        start.get_or_insert(at);
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ => {}
        }
    }
    if let Some(start) = start {
        pieces.push((&text[start..], from + start..from + text.len()));
    }
    pieces
}

impl Controls {
    /// Which of them a reference names by its bare key, if the text gives it.
    pub(super) fn index(&self, reference: &Reference) -> Option<usize> {
        if reference.is_variable() || reference.surface.is_some() {
            return None;
        }
        self.by_key.get(&reference.parameter.0)?.1
    }

    /// The control a reference names, the same way.
    pub(super) fn of(&self, reference: &Reference) -> Option<&ControlLine> {
        self.all.get(self.index(reference)?)
    }

    /// Whether the text gives the control `key`.
    pub(super) fn has(&self, key: &str) -> bool {
        self.by_key.contains_key(key)
    }

    /// Read one `control` line.
    pub(super) fn read(&mut self, line: &Line) -> Result<(), Mistake> {
        let whole = line.whole();
        let from = line.edge + "control".len();
        let rest = &line.text[from..];
        let start = from + rest.len() - rest.trim_start().len();
        let typed = line.text[start..].split_whitespace().next();
        let Some(typed) = typed else {
            return Err(line.refuse(whole, WANTS));
        };
        let at = start..start + typed.len();
        let bare = ["surface.", "target."]
            .iter()
            .find_map(|scope| typed.strip_prefix(scope))
            .and_then(|key| key.split(|c| !in_key(c)).next())
            .filter(|key| is_key(key));
        if let Some(key) = bare {
            return Err(line.refuse(at, format!("the name is bare here: control {key}")));
        }
        if !is_key(typed) {
            let said = "a control's name is small letters, digits, _ and -, starting with a letter: control density 0.5";
            return Err(line.refuse(at, said));
        }
        if let Some((above, _)) = self.by_key.get(typed) {
            let said = format!("control {typed} is here already, on line {above}");
            return Err(line.refuse(at, said));
        }
        self.by_key.insert(typed.to_owned(), (line.number, None));
        let body = &line.text[at.end..];
        let from = at.end + body.len() - body.trim_start().len();
        let body = body.trim_start();
        if body.is_empty() {
            return Err(line.refuse(whole, WANTS));
        }
        let kind = kind(typed, body, from).map_err(|(at, said)| line.refuse(at, said))?;
        self.by_key
            .insert(typed.to_owned(), (line.number, Some(self.all.len())));
        self.all.push(ControlLine {
            name: typed.into(),
            line: line.number,
            kind,
        });
        Ok(())
    }
}

/// A `control` line as it is typed, whether or not it reads yet.
pub(super) struct TypedControl<'a> {
    pub(super) key: Option<&'a str>,
    pub(super) form: LineForm,
}

pub(super) fn typed<'a>(line: &Line<'a>) -> TypedControl<'a> {
    let rest = line.head()["control".len()..].trim_start();
    let key = &rest[..rest.find(char::is_whitespace).unwrap_or(rest.len())];
    let body = rest[key.len()..].trim();
    // One that doesn't read yet is told as the plainest.
    let form = kind(key, body, 0).map_or(LineForm::Number, |kind| match kind {
        Kind::Number { .. } if body.contains("..") => LineForm::Range,
        Kind::Number { .. } => LineForm::Number,
        Kind::Switch { .. } => LineForm::Switch,
        Kind::List { .. } => LineForm::List,
        Kind::Pad { .. } => LineForm::Pad,
    });
    TypedControl {
        key: Some(key).filter(|key| is_key(key)),
        form,
    }
}

/// The type a read of `control`, or of its `field`, gives.
pub(super) fn field_type(control: &ControlLine, field: Option<&str>) -> Option<FieldType> {
    Some(type_of(&control.default(field)?))
}

pub(super) fn type_of(argument: &OscArgument) -> FieldType {
    match argument {
        OscArgument::Int(_) => FieldType::Int,
        OscArgument::Float(_) => FieldType::Float,
        OscArgument::Bool(_) => FieldType::Bool,
        OscArgument::String(_) => FieldType::String,
        OscArgument::Colour(_) => FieldType::Colour,
    }
}

type Wrong = (Range<usize>, String);

/// What `body`, which starts at `from` in the line, says of the control `name`.
fn kind(name: &str, body: &str, from: usize) -> Result<Kind, Wrong> {
    let end = from + body.len();
    let words = pieces(body, from);
    // `body` opens with something, so there is a first.
    let Some((first, _)) = words.first() else {
        return Err((from..end, WANTS.into()));
    };
    let nothing_after = |count: usize, after: &str| match words.get(count) {
        Some((_, at)) => Err((at.start..end, format!("nothing may follow {after}"))),
        None => Ok(()),
    };
    if matches!(*first, "on" | "off") {
        nothing_after(1, first)?;
        return Ok(Kind::Switch {
            default: *first == "on",
        });
    }
    if !is_number(first) || body.contains(',') {
        return list(name, body, first).map_err(|said| (from..end, said));
    }
    let count = words.iter().take_while(|(word, _)| is_number(word)).count();
    let numbers = &words[..count];
    if count > 2 {
        let said = "a control takes one number, or two for a pad: control pos 0.5 0.5";
        return Err((numbers[2].1.start..numbers[count - 1].1.end, said.into()));
    }
    let typed: Vec<&str> = numbers.iter().map(|(word, _)| *word).collect();
    let typed = typed.join(" ");
    let value = |word: &str| word.parse::<f64>().unwrap_or(f64::INFINITY);
    let mut range = (0.0, 1.0);
    let mut float = true;
    let given = words.get(count);
    if let Some((word, at)) = given {
        let part = |text: &str| {
            let text = text.strip_prefix(['+', '-']).unwrap_or(text);
            text.chars().all(|c| c.is_ascii_digit() || c == '.')
        };
        let Some((low, high)) = word
            .split_once("..")
            .filter(|(low, high)| part(low) && part(high))
        else {
            return Err((at.start..end, format!("nothing may follow {typed}")));
        };
        if !is_number(low) || !is_number(high) || value(low) >= value(high) {
            let said = "a range is two numbers, low then high: 0..100";
            return Err((at.clone(), said.into()));
        }
        nothing_after(count + 1, word)?;
        range = (value(low), value(high));
        float = [low, high, &typed].iter().any(|text| text.contains('.'));
        for end in [low, high] {
            argument(end, float).map_err(|said| (at.clone(), said))?;
        }
    }
    let mut defaults = Vec::with_capacity(2);
    for (word, at) in numbers {
        let refuse = |said| (at.clone(), said);
        argument(word, float).map_err(refuse)?;
        defaults.push(value(word));
        if (range.0..=range.1).contains(&value(word)) {
            continue;
        }
        return Err(refuse(match given {
            Some((range, _)) => format!("{word} is outside {range}"),
            None => {
                let values: Vec<f64> = numbers.iter().map(|(word, _)| value(word)).collect();
                let wider = holding(&values);
                format!(
                    "{word} is outside 0 to 1: say the range, as in control {name} {typed} {wider}"
                )
            }
        }));
    }
    let mut defaults = defaults.into_iter();
    match (defaults.next(), defaults.next()) {
        (Some(x), Some(y)) => Ok(Kind::Pad {
            default: (x, y),
            range,
            whole: !float,
        }),
        (Some(default), None) => Ok(Kind::Number {
            default,
            range,
            whole: !float,
        }),
        (None, _) => Err((from..end, WANTS.into())),
    }
}

fn list(name: &str, body: &str, first: &str) -> Result<Kind, String> {
    let odd = |text: &str| text.contains(['{', '}', '(', ')']) || text.contains("..");
    if odd(first) || first.starts_with('#') {
        return Err(
            "a control's default is a number, on or off, or a list: control density 0.5".into(),
        );
    }
    let options: Vec<&str> = body.split(',').map(str::trim).collect();
    let bad = |text: &&str| text.is_empty() || text.contains(char::is_whitespace) || odd(text);
    if options.iter().any(bad) {
        return Err(OPTIONS.into());
    }
    if options.len() < 2 {
        return Err(format!(
            "a list wants two options or more, with commas between: control {name} {first}, other"
        ));
    }
    let numbers = options.iter().filter(|text| is_number(text)).count();
    if numbers > 0 && numbers < options.len() {
        return Err("a list is all names or all numbers".into());
    }
    let float = options.iter().any(|text| text.contains('.'));
    let mut seen = HashSet::new();
    let mut read = Vec::with_capacity(options.len());
    for text in options {
        let (key, option) = if numbers > 0 {
            let value = text.parse::<f64>().unwrap_or(f64::INFINITY) + 0.0;
            (value.to_bits().to_string(), argument(text, float)?)
        } else {
            (text.to_owned(), OscArgument::String(text.to_owned()))
        };
        if !seen.insert(key) {
            return Err(format!("{text} is there twice"));
        }
        read.push(option);
    }
    Ok(Kind::List { options: read })
}
