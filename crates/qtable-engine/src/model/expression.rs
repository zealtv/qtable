//! Expressions in a clip's message text: one parser and one pure evaluator.
//!
//! Braces in a message hold a function call worked out at each send (decided 2026-12-15):
//! `/{pick(0..48)}/debug/id`, `/trig/gain {rand(0.2, 0.8)}`. The functions are `pick(set)`,
//! `rand(a, b)` and `shuffle(set)`, and each has a `true` twin (`truepick`, `truerand`,
//! `trueshuffle`) that draws from a seed the engine takes from the system once each time it
//! starts. `shuffle` visits every value of its set once in a random order, then a new order,
//! counted per lane: a lane's k-th hit takes the k-th value. `step(set)` (decided 2026-12-16)
//! counts the same way and sends the set in the order typed, then starts again from the first;
//! it draws nothing, so it has no `true` twin, and it may list a value more than once
//! (`step(0..3, 2..1)` goes up and back down), which `pick` and `shuffle` refuse.
//!
//! A range lists its values from the first number typed to the second, both included (decided
//! 2026-12-16): `48..0` holds the values of `0..48`, and `rand(5, 1)` takes its bounds as
//! `rand(1, 5)` does. Another spelling draws apart, so `pick(48..0)` and `pick(0..48)` differ.
//!
//! An expression's type is fixed when it is parsed. In an argument a set is all whole numbers
//! (an Int), Floats and whole numbers (a Float), or names (a String), and `rand` follows its
//! bounds. In an address every value the expression could give is checked against the address
//! part rules when it is parsed, so no send can build a bad address.
//!
//! The evaluator is pure: a value is a function of the expression and a [`Draw`], the key of
//! one send (the set's seed, the voice, the hit's beat and the hit's rank among hits of its lane
//! on the same beat; for `shuffle`, the lane's own count of hits before this one in place of the
//! beat; `step` reads only that count). The expression adds its own key ([`Expression::key`]): its spelling, not the lane or
//! where it sits in its message. So the same expression in the same clip
//! on the same beat sends the same value, on every lane and twice in one message (decided
//! 2026-12-16, before v4.2 shipped expressions): `/{pick(0..48)}/opacity 0.5` and
//! `/{pick(0..48)}/feedback 100` reach one box. The planner may build a packet again in
//! look-ahead, or once per output, and gets the same value each time.
//!
//! A **reference** (decided 2026-12-20) reads a value instead of drawing one: `{target.opacity}`
//! sends what the clip's track's Target would send for its parameter keyed `opacity`, and
//! `{target.pos.y}` the argument keyed `y` of a parameter with several. It names the parameter by
//! its key, which renames and reorders leave alone, and its type is the parameter's own, which only
//! the track can say, so it is checked against the track where it is typed
//! (`Track::resolve_reference`) and read when its send is built. It stands alone as a whole
//! argument: never in an address, in a set or with anything after it. Inside a reference a hyphen
//! belongs to the key (`target.gain-2`), so a later minus needs a space before it.
use super::*;
use std::fmt::Write as _;

mod summary;
pub use summary::Summary;

/// The most values `shuffle` takes; `pick` takes any number.
pub const SHUFFLE_MAX: u64 = 1024;

/// Where an expression sits in a message, which decides what it may give.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// In the address: a whole number of 0 or more, or a name that makes an address part.
    Address,
    /// A whole argument: one OSC type, fixed when it is parsed.
    Argument,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Function {
    Pick,
    Shuffle,
    Step,
    Rand,
    /// `target.` and a key: reads, draws nothing.
    Reference,
}

/// What an expression sends. In an address everything is text, so numbers and names mix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gives {
    Int,
    Float,
    String,
    /// Address text: whole numbers and names.
    Text,
    /// A reference's: the type of the Target argument it reads, which its track decides
    /// (`ResolvedReference::field_type`).
    Target,
}

#[derive(Clone, Debug, PartialEq)]
enum Item {
    /// Whole numbers from the first typed to the second, both included, listed in that
    /// order: `0..48` counts up and `48..0` counts down over the same values; one number is
    /// `n..n`.
    Whole(i32, i32),
    Float(f32),
    Name(String),
}

impl Item {
    fn count(&self) -> u64 {
        match self {
            Self::Whole(first, last) => (i64::from(*last) - i64::from(*first)).unsigned_abs() + 1,
            Self::Float(_) | Self::Name(_) => 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Body {
    /// `pick`, `shuffle` or `step`: the items in the order typed, and how many values they hold.
    Set { items: Vec<Item>, count: u64 },
    /// `rand` of two whole numbers: both ends included.
    WholeRange(i32, i32),
    /// `rand` with either end a Float: low ≤ x < high.
    FloatRange(f32, f32),
    /// `target.` and a key: the value its track's Target sends.
    Reference(Reference),
}

/// What a reference names (`target.pos.y`): a parameter of its track's Target by key, and, for a
/// parameter with several arguments, one of them by key. Which Target is the track's business
/// (`Track::resolve_reference`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Reference {
    pub parameter: EntryKey,
    /// The argument; None names a parameter's only one.
    pub field: Option<FieldKey>,
}

impl Reference {
    /// The first word of every reference: the scope, the track's Target.
    pub const SCOPE: &str = "target";

    /// The reference as it is spelled: `target.opacity`, `target.pos.y`.
    pub fn text(&self) -> String {
        match &self.field {
            Some(field) => format!("{}.{}.{}", Self::SCOPE, self.parameter.0, field.0),
            None => format!("{}.{}", Self::SCOPE, self.parameter.0),
        }
    }

    /// Whether the text between a pair of braces is spelled as a reference: `target` then a dot,
    /// as [`Expression::parse`] reads it, so a group that a fill would otherwise take as a name
    /// (`{target.opacity}`) is left for the message parser to read or refuse.
    pub fn spelled(inner: &str) -> bool {
        inner
            .trim_start()
            .strip_prefix(Self::SCOPE)
            .is_some_and(|rest| rest.starts_with('.'))
    }

    /// Read a reference from `rest`, the text after `target.`.
    fn parse(rest: &str) -> ModelResult<Self> {
        let usage = "a reference names a parameter by its key: {target.opacity}, or one of its \
                     arguments: {target.pos.y}";
        let keys: Vec<&str> = rest.split('.').collect();
        if let Some(stray) =
            rest.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
        {
            let c = rest[stray..].chars().next().unwrap_or(' ');
            return Err(ModelError(match c {
                ';' => "a reference draws nothing, so it takes no name".to_owned(),
                ',' => "a Target value can't sit in a set yet".to_owned(),
                '(' | ')' => format!(
                    "a reference takes no brackets: {{target.{}}}",
                    &rest[..stray]
                ),
                c if c.is_whitespace() => format!(
                    "nothing may follow target.{} inside its braces",
                    rest[..stray].trim_end()
                ),
                c => format!("a key can't hold '{c}': target.{rest}"),
            }));
        }
        require(
            keys.len() <= 2 && keys.iter().all(|key| !key.is_empty()),
            usage,
        )?;
        let parameter = EntryKey(keys[0].to_owned());
        parameter.validate().map_err(|_| key_error(keys[0]))?;
        let field = match keys.get(1) {
            Some(key) => {
                let field = FieldKey((*key).to_owned());
                field.validate().map_err(|_| key_error(key))?;
                Some(field)
            }
            None => None,
        };
        Ok(Self { parameter, field })
    }
}

fn key_error(key: &str) -> ModelError {
    ModelError(if key.bytes().any(|c| c.is_ascii_uppercase()) {
        format!("a key is lowercase: {}", key.to_ascii_lowercase())
    } else {
        format!("'{key}' isn't a key a parameter can have")
    })
}

/// Whether a bare name in a set is spelled as a reference (`target.opacity`), which a set refuses
/// rather than send as text.
fn spelled_as_reference(name: &str) -> bool {
    name.strip_prefix(Reference::SCOPE)
        .and_then(|rest| rest.strip_prefix('.'))
        .is_some_and(|rest| Reference::parse(rest).is_ok())
}

/// One expression, as typed between its braces and as parsed. Only [`Expression::parse`]
/// makes one, so every expression held is valid for the place it was parsed for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Expression {
    text: String,
    function: Function,
    /// Drawn from the session's seed as well as the set's: different every engine start.
    fresh: bool,
    body: Body,
    gives: Gives,
    /// What its draws are keyed on in place of a lane: its spelling ([`expression_key`]).
    key: u64,
}

const FUNCTIONS: &str = "pick, shuffle, step, rand, truepick, trueshuffle, truerand";

impl Expression {
    /// Parse the text between an expression's braces, for `place`.
    pub fn parse(text: &str, place: Place) -> ModelResult<Self> {
        let inner = text.trim();
        let name_end = inner
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(inner.len());
        let name = &inner[..name_end];
        let after = inner[name_end..].trim_start();
        if name == Reference::SCOPE
            && let Some(rest) = inner[name_end..].strip_prefix('.')
        {
            return Self::parse_reference(text, rest.trim_end(), place);
        }
        if name == Reference::SCOPE && after.is_empty() {
            return Err(ModelError(
                "target needs a parameter's key: {target.opacity}".into(),
            ));
        }
        let Some(call) = after.strip_prefix('(') else {
            return Err(bare(inner));
        };
        if name.is_empty() {
            return Err(bare("0..48"));
        }
        let (function, fresh) = match name {
            "pick" => (Function::Pick, false),
            "shuffle" => (Function::Shuffle, false),
            "step" => (Function::Step, false),
            "rand" => (Function::Rand, false),
            "truepick" => (Function::Pick, true),
            "trueshuffle" => (Function::Shuffle, true),
            "truerand" => (Function::Rand, true),
            _ => {
                return Err(ModelError(format!("no function '{name}': {FUNCTIONS}")));
            }
        };
        let close = closing_bracket(call)
            .ok_or_else(|| ModelError(format!("the bracket after {name} is never closed")))?;
        let trailing = call[close + 1..].trim();
        require(
            trailing.is_empty(),
            &format!("nothing may follow {name}(…) inside its braces: {trailing}"),
        )?;
        let items = split_items(&call[..close])
            .ok_or_else(|| ModelError(format!("the quote inside {name}(…) is never closed")))?;
        let usage = match function {
            Function::Rand => format!("{name} takes two numbers: {name}(0.2, 0.8)"),
            _ => format!("{name} takes a set: {name}(0..48)"),
        };
        require(
            !items.is_empty() && items.iter().all(|item| !item.is_empty()),
            &usage,
        )?;
        let (body, gives) = match function {
            Function::Rand => rand_body(name, &items, place, &usage)?,
            Function::Pick | Function::Shuffle => set_body(inner, &items, place, false)?,
            Function::Step => set_body(inner, &items, place, true)?,
            Function::Reference => unreachable!("no function name is a reference"),
        };
        if function == Function::Shuffle
            && let Body::Set { count, .. } = body
        {
            require(
                count <= SHUFFLE_MAX,
                &format!("{name} takes up to {SHUFFLE_MAX} values; use pick"),
            )?;
        }
        let key = expression_key(inner);
        Ok(Self {
            text: text.to_owned(),
            function,
            fresh,
            body,
            gives,
            key,
        })
    }

    /// A reference, from the text after `target.` (`rest`), for `place`.
    fn parse_reference(text: &str, rest: &str, place: Place) -> ModelResult<Self> {
        let reference = Reference::parse(rest)?;
        require(
            place == Place::Argument,
            "a Target value can't sit in an address",
        )?;
        Ok(Self {
            text: text.to_owned(),
            function: Function::Reference,
            fresh: false,
            key: expression_key(text.trim()),
            body: Body::Reference(reference),
            gives: Gives::Target,
        })
    }

    /// What it reads, when it is a reference (`{target.opacity}`).
    pub fn reference(&self) -> Option<&Reference> {
        match &self.body {
            Body::Reference(reference) => Some(reference),
            _ => None,
        }
    }

    /// The text between the braces, as typed.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// What its draws are keyed on: its text, spaces outside quotes aside, so two expressions
    /// spelled alike draw alike and any other spelling draws apart.
    pub fn key(&self) -> u64 {
        self.key
    }

    /// What it sends.
    pub fn gives(&self) -> Gives {
        self.gives
    }

    /// Whether it draws from the session's seed too (`truepick`, `truerand`, `trueshuffle`).
    pub fn is_fresh(&self) -> bool {
        self.fresh
    }

    /// Whether it is `shuffle` or `trueshuffle`.
    pub fn is_shuffle(&self) -> bool {
        self.function == Function::Shuffle
    }

    /// Whether it reads its lane's count of hits ([`Draw::count`]): `shuffle`, `trueshuffle`
    /// and `step`.
    pub fn counts_hits(&self) -> bool {
        matches!(self.function, Function::Shuffle | Function::Step)
    }

    /// The type an argument expression sends: Text (an address's) reads as a String. None for a
    /// reference, whose type its track decides (`ResolvedReference::field_type`).
    pub fn field_type(&self) -> Option<FieldType> {
        Some(match self.gives {
            Gives::Int => FieldType::Int,
            Gives::Float => FieldType::Float,
            Gives::String | Gives::Text => FieldType::String,
            Gives::Target => return None,
        })
    }

    /// How many values a set holds; None for `rand`.
    pub fn count(&self) -> Option<u64> {
        match self.body {
            Body::Set { count, .. } => Some(count),
            _ => None,
        }
    }

    /// The value one send draws, as an argument. None for a reference, which reads its track's
    /// Target instead (`MessageArgument::evaluate`).
    pub fn evaluate(&self, draw: &Draw) -> Option<OscArgument> {
        Some(match &self.body {
            Body::WholeRange(low, high) => {
                OscArgument::Int(whole_in(draw.raw(self.key, self.fresh), *low, *high))
            }
            Body::FloatRange(low, high) => {
                OscArgument::Float(float_in(draw.raw(self.key, self.fresh), *low, *high))
            }
            Body::Set { items, count } => match nth(items, self.place(draw, *count)) {
                Value::Whole(value) if self.gives == Gives::Float => {
                    OscArgument::Float(value as f32)
                }
                Value::Whole(value) => OscArgument::Int(value),
                Value::Float(value) => OscArgument::Float(value),
                Value::Name(name) => OscArgument::String(name.to_owned()),
            },
            Body::Reference(_) => return None,
        })
    }

    /// Append the value one send takes to `address`, as address text.
    pub fn write_to(&self, address: &mut String, draw: &Draw) {
        let raw = || draw.raw(self.key, self.fresh);
        let _ = match &self.body {
            Body::WholeRange(low, high) => write!(address, "{}", whole_in(raw(), *low, *high)),
            // Refused in an address when parsed; kept total for the type.
            Body::FloatRange(low, high) => write!(address, "{:?}", float_in(raw(), *low, *high)),
            Body::Set { items, count } => match nth(items, self.place(draw, *count)) {
                Value::Whole(value) => write!(address, "{value}"),
                Value::Float(value) => write!(address, "{value:?}"),
                Value::Name(name) => {
                    address.push_str(name);
                    Ok(())
                }
            },
            // Refused in an address when parsed.
            Body::Reference(_) => Ok(()),
        };
    }
}

impl Expression {
    /// Which of a set's `count` values one send takes: `pick` any, evenly; `shuffle` the
    /// value its lane's count of hits reaches in the round's order; `step` the value its
    /// lane's count of hits reaches in the order typed, wrapping at the end.
    fn place(&self, draw: &Draw, count: u64) -> u64 {
        match self.function {
            Function::Shuffle => draw.shuffled(self.key, self.fresh, count),
            Function::Step => draw.count % count.max(1),
            Function::Pick | Function::Rand | Function::Reference => {
                scale(draw.raw(self.key, self.fresh), count)
            }
        }
    }
}

impl TryFrom<String> for Expression {
    type Error = ModelError;
    fn try_from(text: String) -> ModelResult<Self> {
        Self::parse(&text, Place::Argument)
    }
}

impl From<Expression> for String {
    fn from(expression: Expression) -> Self {
        expression.text
    }
}

/// Braces that hold no function call. A set (a range or a list, as Fill spells one) is offered
/// back inside `pick`, so `{0..49}` hints `{pick(0..49)}`; anything else gets the example.
fn bare(inner: &str) -> ModelError {
    let set =
        (inner.contains("..") || inner.contains(',')) && !inner.contains(['(', ')', '{', '}']);
    let example = if set { inner } else { "0..48" };
    ModelError(format!(
        "braces in a message hold a function: {{pick({example})}}"
    ))
}

enum Value<'a> {
    Whole(i32),
    Float(f32),
    Name(&'a str),
}

/// The `index`-th value of a set, counting through its items in the order typed.
fn nth(items: &[Item], mut index: u64) -> Value<'_> {
    for item in items {
        let count = item.count();
        if index < count {
            return match item {
                Item::Whole(first, last) => {
                    let offset = index as i64;
                    let offset = if last < first { -offset } else { offset };
                    Value::Whole((i64::from(*first) + offset) as i32)
                }
                Item::Float(value) => Value::Float(*value),
                Item::Name(name) => Value::Name(name),
            };
        }
        index -= count;
    }
    unreachable!("a draw is scaled below the set's count")
}

/// Maps a raw draw onto `0..bound` (multiply-shift, as follow actions scale theirs).
fn scale(raw: u64, bound: u64) -> u64 {
    ((u128::from(raw) * u128::from(bound)) >> 64) as u64
}

fn whole_in(raw: u64, low: i32, high: i32) -> i32 {
    let span = (i64::from(high) - i64::from(low) + 1) as u64;
    (i64::from(low) + scale(raw, span) as i64) as i32
}

/// A Float with low ≤ x < high, from the draw's top 53 bits.
fn float_in(raw: u64, low: f32, high: f32) -> f32 {
    let unit = (raw >> 11) as f64 / (1u64 << 53) as f64;
    let value = (f64::from(low) + (f64::from(high) - f64::from(low)) * unit) as f32;
    if value >= high {
        high.next_down().max(low)
    } else {
        value.max(low)
    }
}

/// The byte index of the bracket that closes a call whose text starts after its `(`, skipping
/// quoted text.
fn closing_bracket(call: &str) -> Option<usize> {
    let mut quoted = false;
    let mut escaped = false;
    for (index, c) in call.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ')' if !quoted => return Some(index),
            _ => {}
        }
    }
    None
}

/// Split a call's arguments at the commas outside quotes, each trimmed. None if a quote is
/// never closed.
fn split_items(arguments: &str) -> Option<Vec<&str>> {
    if arguments.trim().is_empty() {
        return Some(Vec::new());
    }
    let mut items = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    let mut escaped = false;
    for (index, c) in arguments.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ',' if !quoted => {
                items.push(arguments[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    if quoted {
        return None;
    }
    items.push(arguments[start..].trim());
    Some(items)
}

/// One item of a call as typed: a quoted name, a range, a number or a bare name.
enum Typed {
    Whole(i32, i32),
    Float(f32),
    Name(String),
    Quoted(String),
    Bool(bool),
}

fn item(text: &str) -> ModelResult<Typed> {
    if let Some(quoted) = text.strip_prefix('"') {
        let mut value = String::new();
        let mut chars = quoted.chars();
        loop {
            match chars.next() {
                Some('"') => break,
                Some('\\') => match chars.next() {
                    Some(c @ ('"' | '\\')) => value.push(c),
                    _ => {
                        return Err(ModelError(
                            "inside quotes, escape only a quote or a backslash".into(),
                        ));
                    }
                },
                Some(c) => value.push(c),
                None => return Err(ModelError(format!("the quote in {text} is never closed"))),
            }
        }
        require(
            chars.as_str().is_empty(),
            &format!("put a comma after a quoted value: {text}"),
        )?;
        require(!value.contains('\0'), "OSC string must not contain NUL")?;
        return Ok(Typed::Quoted(value));
    }
    if let Some((low, high)) = text.split_once("..") {
        let bound = |end: &str| -> ModelResult<i32> {
            let end = end.trim();
            match infer_number(end)? {
                Some(Typed::Whole(value, _)) => Ok(value),
                _ => Err(ModelError(format!(
                    "{text}: a range takes whole numbers, as in 0..48"
                ))),
            }
        };
        // Typed order is kept: `48..0` lists the values of `0..48` downwards.
        return Ok(Typed::Whole(bound(low)?, bound(high)?));
    }
    if let Some(number) = infer_number(text)? {
        return Ok(number);
    }
    if text == "true" || text == "false" {
        return Ok(Typed::Bool(text == "true"));
    }
    if let Some(c) = text
        .chars()
        .find(|c| c.is_whitespace() || matches!(c, '(' | ')' | '{' | '}' | '"'))
    {
        return Err(ModelError(if c.is_whitespace() {
            format!("quote a name with a space: \"{text}\"")
        } else {
            format!("a name can't hold '{c}': {text}")
        }));
    }
    Ok(Typed::Name(text.to_owned()))
}

/// A number as a message infers one: digits an Int, digits with a point or exponent a Float.
fn infer_number(text: &str) -> ModelResult<Option<Typed>> {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if !unsigned.is_empty() && unsigned.bytes().all(|c| c.is_ascii_digit()) {
        let value = text.parse::<i32>().map_err(|_| {
            let size = if text.starts_with('-') {
                "small"
            } else {
                "large"
            };
            ModelError(format!("{text} is too {size} for an Int"))
        })?;
        return Ok(Some(Typed::Whole(value, value)));
    }
    if unsigned.bytes().any(|c| c.is_ascii_digit())
        && unsigned.contains(['.', 'e', 'E'])
        && unsigned
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'))
        && let Ok(value) = text.parse::<f32>()
    {
        require(
            value.is_finite(),
            &format!("{text} is too large for a Float"),
        )?;
        return Ok(Some(Typed::Float(value)));
    }
    Ok(None)
}

fn rand_body(name: &str, items: &[&str], place: Place, usage: &str) -> ModelResult<(Body, Gives)> {
    let [low_text, high_text] = items else {
        return Err(ModelError(usage.into()));
    };
    let number = |text: &str| match item(text)? {
        Typed::Whole(low, high) if low == high && !text.contains("..") => {
            Ok(Typed::Whole(low, high))
        }
        Typed::Float(value) => Ok(Typed::Float(value)),
        _ => Err(ModelError(usage.into())),
    };
    let empty = || ModelError(format!("{name}({low_text}, {high_text}) holds no values"));
    match (number(low_text)?, number(high_text)?) {
        (Typed::Whole(low, _), Typed::Whole(high, _)) => {
            if place == Place::Address {
                for (value, text) in [(low, low_text), (high, high_text)] {
                    require(value >= 0, &format!("an address can't take {text}"))?;
                }
            }
            // Either order draws from the same values; the body keeps them low to high.
            let (low, high) = (low.min(high), low.max(high));
            let gives = match place {
                Place::Address => Gives::Text,
                Place::Argument => Gives::Int,
            };
            Ok((Body::WholeRange(low, high), gives))
        }
        (low, high) => {
            if place == Place::Address {
                let text = if matches!(low, Typed::Float(_)) {
                    low_text
                } else {
                    high_text
                };
                return Err(ModelError(format!("an address can't take {text}")));
            }
            let float = |typed: Typed| match typed {
                Typed::Whole(value, _) => value as f32,
                Typed::Float(value) => value,
                _ => unreachable!("rand's bounds are numbers"),
            };
            let (low, high) = (float(low), float(high));
            // Either order spans the same values: the lower bound up to just under the higher.
            // Equal bounds span no width and hold nothing.
            require(low != high, &empty().0)?;
            let (low, high) = (low.min(high), low.max(high));
            Ok((Body::FloatRange(low, high), Gives::Float))
        }
    }
}

/// A set's body; `repeats` lets it list a value more than once (`step` only).
fn set_body(call: &str, items: &[&str], place: Place, repeats: bool) -> ModelResult<(Body, Gives)> {
    let mut parsed = Vec::with_capacity(items.len());
    for text in items {
        let typed = item(text)?;
        let item = match (place, typed) {
            (_, Typed::Name(name)) if spelled_as_reference(&name) => {
                return Err(ModelError("a Target value can't sit in a set yet".into()));
            }
            (Place::Address, Typed::Whole(first, last)) if first.min(last) < 0 => {
                // The end that is negative: the first typed when both are.
                let mut ends = text.split("..").map(str::trim);
                let (first_text, last_text) = (ends.next().unwrap_or(text), ends.next());
                let shown = match last_text {
                    Some(last_text) if first >= 0 => last_text,
                    _ => first_text,
                };
                return Err(ModelError(format!("an address can't take {shown}")));
            }
            (Place::Address, Typed::Float(_)) => {
                return Err(ModelError(format!("an address can't take {text}")));
            }
            (Place::Address, Typed::Quoted(_)) => {
                return Err(ModelError(format!(
                    "an address can't take a quoted name: {text}"
                )));
            }
            (Place::Address, Typed::Bool(value)) => Item::Name(value.to_string()),
            (Place::Address, Typed::Name(name)) => {
                validate_address_part(&name)
                    .map_err(|e| ModelError(format!("an address can't take {name}: {e}")))?;
                Item::Name(name)
            }
            (Place::Argument, Typed::Bool(value)) => {
                return Err(ModelError(format!(
                    "a set can't send {value} as a Bool; quote it to send text: \"{value}\""
                )));
            }
            (_, Typed::Whole(low, high)) => Item::Whole(low, high),
            (_, Typed::Float(value)) => Item::Float(value),
            (_, Typed::Name(name) | Typed::Quoted(name)) => Item::Name(name),
        };
        parsed.push(item);
    }
    let gives = match place {
        Place::Address => Gives::Text,
        Place::Argument => {
            let names = parsed.iter().filter(|i| matches!(i, Item::Name(_))).count();
            let floats = parsed
                .iter()
                .filter(|i| matches!(i, Item::Float(_)))
                .count();
            if names == parsed.len() {
                Gives::String
            } else if names > 0 {
                return Err(ModelError(
                    "pick from one type of value in an argument".into(),
                ));
            } else if floats > 0 {
                Gives::Float
            } else {
                Gives::Int
            }
        }
    };
    if !repeats && let Some(twice) = repeated(&parsed, items) {
        return Err(ModelError(format!("{call}: {twice} is there twice")));
    }
    let count = parsed.iter().map(Item::count).sum();
    Ok((
        Body::Set {
            items: parsed,
            count,
        },
        gives,
    ))
}

/// A value the set holds twice, as text, if any. A whole number and a Float of the same value
/// are one value: a Float set sends both as the same Float.
fn repeated(items: &[Item], texts: &[&str]) -> Option<String> {
    let mut wholes: Vec<(i32, i32)> = items
        .iter()
        .filter_map(|item| match item {
            Item::Whole(first, last) => Some(((*first).min(*last), (*first).max(*last))),
            _ => None,
        })
        .collect();
    // Ranges compare by their lower end, whichever way they were typed.
    wholes.sort_unstable();
    if let Some(pair) = wholes.windows(2).find(|pair| pair[1].0 <= pair[0].1) {
        return Some(pair[1].0.to_string());
    }
    let mut floats: Vec<(f32, &str)> = items
        .iter()
        .zip(texts)
        .filter_map(|(item, text)| match item {
            Item::Float(value) => Some((*value, *text)),
            _ => None,
        })
        .collect();
    for (value, text) in &floats {
        if value.fract() == 0.0
            && wholes
                .iter()
                .any(|(low, high)| (*low as f32..=*high as f32).contains(value))
        {
            return Some((*text).to_owned());
        }
    }
    floats.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let Some(pair) = floats.windows(2).find(|pair| pair[0].0 == pair[1].0) {
        return Some(pair[1].1.to_owned());
    }
    let mut names: Vec<&str> = items
        .iter()
        .filter_map(|item| match item {
            Item::Name(name) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    names.sort_unstable();
    names
        .windows(2)
        .find(|pair| pair[0] == pair[1])
        .map(|pair| pair[0].to_owned())
}

/// The key of one send's draws: pure, so a packet built again (in look-ahead, or for another
/// output) draws the same values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Draw {
    /// The set's seed (`Project::random_seed`): the same launches after loading draw the same.
    pub seed: u64,
    /// Taken from the system once each time the engine starts; only `true` functions mix it in.
    pub session: u64,
    /// The voice playing the hit: each launch draws afresh.
    pub voice: u64,
    /// The absolute beat this pass of the hit falls on: each pass draws afresh, and an edit to
    /// another hit moves no beat.
    pub beat: BeatTime,
    /// How many hits of the same lane sit on the same position before this one.
    pub tie: u64,
    /// The lane's own count of hits before this one (its k): those the voice's timeline puts
    /// before this hit's beat, then its tie rank. Only `shuffle` and `step` read it; it is
    /// worked out only for a lane that holds one ([`MessageLane::counts_hits`]), and is 0
    /// elsewhere.
    pub count: u64,
}

impl Draw {
    /// The draw of a Triggers row fired by hand, by a note or by a key (decided 2026-12-20): no
    /// voice plays it and it falls on no beat, so the row's own fire count stands in for both.
    /// `row` keys the row (its track, device and key, [`fire_key`]) in the voice's place, so
    /// each row draws its own run of values; `count` is how many times the row was fired before
    /// since the engine took the set (its k for `shuffle` and `step`), in the beat's place, so
    /// every fire draws afresh. The engine keeps the count, so a load starts it again.
    pub fn fired(seed: u64, session: u64, row: u64, count: u64) -> Self {
        Self {
            seed,
            session,
            voice: mix(row ^ FIRE_TAG),
            beat: BeatTime(count),
            tie: 0,
            count,
        }
    }

    /// The raw draw of the expression keyed `expression` ([`Expression::key`]); `fresh` mixes
    /// in the session's seed.
    pub fn raw(&self, expression: u64, fresh: bool) -> u64 {
        fold(
            self.seed(fresh),
            [self.voice, self.beat.0, expression, self.tie],
        )
    }

    fn seed(&self, fresh: bool) -> u64 {
        if fresh {
            mix(self.seed ^ mix(self.session ^ 0x7472_7565_7069_636b))
        } else {
            self.seed
        }
    }

    /// Where in a set of `count` values (at most [`SHUFFLE_MAX`]) the expression keyed
    /// `expression` lands when it shuffles: the lane's k-th hit ([`Draw::count`]) takes place
    /// `k mod count` of round `k / count`'s order. Each round's order is a permutation keyed on
    /// the voice, the expression and the round, never the beat or the lane, so every value comes
    /// once per round, and two lanes shuffling the same set that hit together stay in step. If a round would start with the value the round before ended on, its first two
    /// swap, so no value comes twice in a row across a reshuffle.
    pub fn shuffled(&self, expression: u64, fresh: bool, count: u64) -> u64 {
        let count = count.clamp(1, SHUFFLE_MAX);
        let order = |round: u64| {
            fold(
                self.seed(fresh),
                [SHUFFLE_TAG, self.voice, expression, round],
            )
        };
        let (round, place) = (self.count / count, self.count % count);
        if count <= 2 {
            // One value repeats whatever happens; of two, only the first round's order
            // repeated never sends one twice in a row.
            return permuted(order(0), count, place);
        }
        if round > 0 && place < 2 {
            let first = permuted(order(round), count, 0);
            let last = permuted(order(round - 1), count, count - 1);
            if first == last {
                return permuted(order(round), count, 1 - place);
            }
            if place == 0 {
                return first;
            }
        }
        permuted(order(round), count, place)
    }
}

/// An expression's draw key: FNV-1a over its text as typed, without the spaces outside quotes,
/// the same on every platform and every run. The spelling defines the draw (decided 2026-12-16):
/// `pick(0..48)` and `pick(0..47, 48)` draw apart, `pick(0..48)` and `pick( 0..48 )` alike.
fn expression_key(text: &str) -> u64 {
    let mut quoted = false;
    let mut escaped = false;
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for c in text.chars() {
        if quoted {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                quoted = false;
            }
        } else if c == '"' {
            quoted = true;
        } else if c.is_whitespace() {
            continue;
        }
        let mut utf8 = [0; 4];
        for byte in c.encode_utf8(&mut utf8).bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

/// Keeps a fired row's draws apart from a clip voice's.
const FIRE_TAG: u64 = 0x6669_7265_6420_726f;

/// What a fired row's draws are keyed on in a voice's place ([`Draw::fired`]): FNV-1a over its
/// track, its device and its key.
pub fn fire_key(track: TrackId, event: &EventRef) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let bytes = track
        .0
        .to_le_bytes()
        .into_iter()
        .chain(event.device.0.to_le_bytes())
        .chain(event.key.0.bytes());
    for byte in bytes {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Keeps a shuffle's round keys apart from every other draw's.
const SHUFFLE_TAG: u64 = 0x7368_7566_666c_6521;

/// Fold key parts into a seed, one SplitMix64 finaliser per part.
fn fold<const N: usize>(seed: u64, parts: [u64; N]) -> u64 {
    parts.into_iter().fold(seed, |hash, part| {
        mix(hash.wrapping_add(0x9e37_79b9_7f4a_7c15) ^ part)
    })
}

/// The value at `place` of the permutation of `0..count` (at most [`SHUFFLE_MAX`]) that `key`
/// makes: a Fisher–Yates shuffle run only as far as `place`, with no table kept between
/// sends, so the draw stays pure.
fn permuted(key: u64, count: u64, place: u64) -> u64 {
    let count = count.clamp(1, SHUFFLE_MAX) as usize;
    let place = (place as usize).min(count - 1);
    let mut values = [0u16; SHUFFLE_MAX as usize];
    for (index, value) in values[..count].iter_mut().enumerate() {
        *value = index as u16;
    }
    for index in 0..=place {
        let step = mix(key.wrapping_add((index as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15)));
        let swap = index + scale(step, (count - index) as u64) as usize;
        values.swap(index, swap);
    }
    u64::from(values[place])
}

/// Where one send of a clip's hit falls, as the planner knows it: what a lane's draws are
/// keyed on.
#[derive(Clone, Copy, Debug, Default)]
pub struct SendAt<'a> {
    /// The set's seed (`Project::random_seed`).
    pub seed: u64,
    /// The engine's session seed ([`session_seed`]).
    pub session: u64,
    /// The voice playing the hit.
    pub voice: u64,
    /// The absolute beat of this pass of the hit.
    pub beat: BeatTime,
    /// The hit's index in its clip's `events`.
    pub hit: usize,
    /// The clip's event indices sorted by position, ties in index order (the voice's order).
    pub by_position: &'a [usize],
    /// How many of the lane's hits the voice's timeline puts before this hit's beat; worked out
    /// only for a lane that shuffles or steps ([`MessageLane::counts_hits`]), else 0.
    pub lane_before: u64,
}

impl SendAt<'_> {
    /// The draw of a hit of the lane `hit` names in `clip`: a message lane's, or a device
    /// event's, which only a Triggers row's expressions read (a row's hits draw as a message
    /// lane's do, decided 2026-12-20). Its tie rank counts the hits of the same lane on the same
    /// position before it, so two hits stacked on one beat draw apart.
    pub fn draw_for(&self, clip: &Clip, lane: &HitRef) -> Draw {
        let events = &clip.events;
        let tie = events.get(self.hit).map_or(0, |hit| {
            let start = self
                .by_position
                .partition_point(|&i| events.get(i).is_some_and(|e| e.position < hit.position));
            self.by_position[start..]
                .iter()
                .take_while(|&&i| {
                    i != self.hit && events.get(i).is_some_and(|e| e.position == hit.position)
                })
                .filter(|&&i| events[i].definition == *lane)
                .count() as u64
        });
        Draw {
            seed: self.seed,
            session: self.session,
            voice: self.voice,
            beat: self.beat,
            tie,
            count: self.lane_before.saturating_add(tie),
        }
    }
}

/// SplitMix64's finaliser.
fn mix(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

/// A seed for the session, from the system: the standard library's per-process random hash
/// keys (the operating system's entropy), the clock and a counter. Read once when an engine
/// starts.
pub fn session_seed() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static STARTS: AtomicU64 = AtomicU64::new(0);
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u64(STARTS.fetch_add(1, Ordering::Relaxed));
    if let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        hasher.write_u128(now.as_nanos());
    }
    hasher.write_u32(std::process::id());
    mix(hasher.finish())
}

#[cfg(test)]
mod tests;
