//! Clip-owned messages and their plain-text OSC syntax.
use super::*;
use std::ops::Range;

/// A clip-local identity, frozen when the lane is created (for example `m1`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MessageKey(pub String);

impl MessageKey {
    /// A key none of `used` holds: `m<n>`, one past the highest such key (`m1` when there is
    /// none), so a deleted lane's key isn't handed straight back while a later one stands.
    pub fn fresh<'a>(used: impl IntoIterator<Item = &'a MessageKey>) -> Self {
        let used: HashSet<&str> = used.into_iter().map(|k| k.0.as_str()).collect();
        let after = used
            .iter()
            .filter_map(|k| k.strip_prefix('m')?.parse::<u64>().ok())
            .max()
            .and_then(|n| n.checked_add(1))
            .unwrap_or(1);
        (after..)
            .chain(1..after)
            .map(|n| format!("m{n}"))
            .find(|k| !used.contains(k.as_str()))
            .map(Self)
            .expect("a clip holds fewer keys than there are numbers")
    }
}

/// One message, played by every bang that names its key. Values live here, so a
/// later per-hit-value rule can use Event's existing arguments without changing identity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MessageLane {
    pub key: MessageKey,
    pub path: MessagePath,
    pub arguments: Vec<MessageArgument>,
}

/// A message lane's address: its text as typed and stored, with any expressions in their
/// braces (`/{pick(0..48)}/debug/id`), and where those expressions sit. It is stored as the
/// address text alone, so a path without one stores exactly as format 24 did.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "OscAddress", into = "OscAddress")]
pub struct MessagePath {
    address: OscAddress,
    /// The address cut into literal text and expressions; empty for a path that holds none.
    parts: Vec<PathPart>,
}

#[derive(Clone, Debug, PartialEq)]
enum PathPart {
    /// Bytes of the address text, as typed.
    Text(Range<usize>),
    Expression(Expression),
}

impl MessagePath {
    /// Read the expressions in `address`. A brace that doesn't open a valid expression is
    /// refused, so every value an expression could give makes a valid address part.
    pub fn parse(address: OscAddress) -> ModelResult<Self> {
        let text = address.text();
        if !text.contains(['{', '}']) {
            return Ok(Self::literal(address));
        }
        let mut parts = Vec::new();
        let mut at = 0;
        while let Some(open) = text[at..].find('{').map(|i| at + i) {
            if open > at {
                parts.push(PathPart::Text(at..open));
            }
            let close = text[open..]
                .find('}')
                .map(|i| open + i)
                .ok_or_else(|| unclosed(&text[open + 1..]))?;
            parts.push(PathPart::Expression(Expression::parse(
                &text[open + 1..close],
                Place::Address,
            )?));
            at = close + 1;
        }
        if at < text.len() {
            parts.push(PathPart::Text(at..text.len()));
        }
        Ok(Self { address, parts })
    }

    /// `address` as literal text: a brace in it stays text, which validation refuses. The
    /// frozen format-24 reader reads paths this way, since format 24 holds no expression.
    pub fn literal(address: OscAddress) -> Self {
        Self {
            address,
            parts: Vec::new(),
        }
    }

    /// The address as typed, expressions in their braces.
    pub fn address(&self) -> &OscAddress {
        &self.address
    }

    /// Whether every send goes to the same address.
    pub fn is_constant(&self) -> bool {
        self.parts.is_empty()
    }

    /// The expressions, in the order they sit.
    pub fn expressions(&self) -> impl Iterator<Item = &Expression> {
        self.parts.iter().filter_map(|part| match part {
            PathPart::Expression(expression) => Some(expression),
            PathPart::Text(_) => None,
        })
    }

    /// The literal text between the expressions (all of it for a constant path).
    fn literals(&self) -> impl Iterator<Item = &str> {
        let text = self.address.text();
        let whole = self.parts.is_empty().then_some(text);
        whole
            .into_iter()
            .chain(self.parts.iter().filter_map(|part| match part {
                PathPart::Text(range) => Some(&text[range.clone()]),
                PathPart::Expression(_) => None,
            }))
    }

    /// The address one send goes to, each expression drawn by `draw`.
    pub fn evaluate(&self, draw: &Draw) -> OscAddress {
        let text = self.address.text();
        let mut address = String::with_capacity(text.len() + 8);
        for part in &self.parts {
            match part {
                PathPart::Text(range) => address.push_str(&text[range.clone()]),
                PathPart::Expression(expression) => expression.write_to(&mut address, draw),
            }
        }
        match self.address {
            OscAddress::Relative(_) => OscAddress::Relative(address),
            OscAddress::Absolute(_) => OscAddress::Absolute(address),
        }
    }

    pub fn validate(&self) -> ModelResult {
        let text = self.address.text();
        validate_stored_address(text)?;
        for literal in self.literals() {
            for part in literal.split('/') {
                validate_address_part(part)?;
            }
        }
        // A literal whitespace character cannot be part of the address token in
        // canonical message text, even where an older path field allowed it.
        require(
            !self.literals().any(|l| l.chars().any(char::is_whitespace)),
            "a message path must not contain whitespace",
        )?;
        // Nor a quote: typed, it would hide a missing space before a quoted argument.
        require(
            !self.literals().any(|l| l.contains('"')),
            "a message path must not contain a quote",
        )
    }
}

impl std::ops::Deref for MessagePath {
    type Target = OscAddress;
    fn deref(&self) -> &OscAddress {
        &self.address
    }
}

impl TryFrom<OscAddress> for MessagePath {
    type Error = ModelError;
    fn try_from(address: OscAddress) -> ModelResult<Self> {
        Self::parse(address)
    }
}

impl From<MessagePath> for OscAddress {
    fn from(path: MessagePath) -> Self {
        path.address
    }
}

fn unclosed(after: &str) -> ModelError {
    let name: String = after
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    ModelError(if name.is_empty() {
        "the brace at the end is never closed".into()
    } else {
        format!("the brace before {name} is never closed")
    })
}

/// What a message's references read as its send is built ([`MessageArgument::evaluate`]): the
/// argument the track's Target sends for the one named then, None where it sends nothing (the
/// reference dangles, or its Enum value selects no option). The planner reads stored values
/// (`Track::reference_value`).
pub type ReadReference<'a> = &'a dyn Fn(&Reference) -> Option<OscArgument>;

/// The reader for a message that can hold no reference (a Triggers row, which no track's Target
/// stands behind): it reads nothing.
pub fn no_references(_: &Reference) -> Option<OscArgument> {
    None
}

/// One argument of a message lane: a typed value, or an expression worked out at each send.
/// The four values store as an event's arguments do (`Int(1)`), and an expression as its
/// text: `Expr("rand(0.2, 0.8)")`, a reference too: `Expr("target.opacity")`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MessageArgument {
    Int(i32),
    Float(f32),
    String(String),
    Bool(bool),
    Expr(Expression),
}

impl MessageArgument {
    /// The value, when it is the same at every send.
    pub fn value(&self) -> Option<OscArgument> {
        Some(match self {
            Self::Int(value) => OscArgument::Int(*value),
            Self::Float(value) => OscArgument::Float(*value),
            Self::String(value) => OscArgument::String(value.clone()),
            Self::Bool(value) => OscArgument::Bool(*value),
            Self::Expr(_) => return None,
        })
    }

    /// The value one send carries: a reference's from `read`, an expression's drawn by `draw`.
    /// None where a reference reads nothing, so the send has nothing to carry.
    pub fn evaluate(&self, draw: &Draw, read: ReadReference) -> Option<OscArgument> {
        match self {
            Self::Expr(expression) => match expression.reference() {
                Some(reference) => read(reference),
                None => expression.evaluate(draw),
            },
            other => other.value(),
        }
    }

    /// What it reads, when it is a reference.
    pub fn reference(&self) -> Option<&Reference> {
        match self {
            Self::Expr(expression) => expression.reference(),
            _ => None,
        }
    }

    /// The type it sends, fixed when typed. None for a reference, whose type its track decides
    /// (`ResolvedReference::field_type`).
    pub fn field_type(&self) -> Option<FieldType> {
        Some(match self {
            Self::Int(_) => FieldType::Int,
            Self::Float(_) => FieldType::Float,
            Self::String(_) => FieldType::String,
            Self::Bool(_) => FieldType::Bool,
            Self::Expr(expression) => return expression.field_type(),
        })
    }

    /// The argument as message text writes it, so that parsing it gives it back
    /// ([`canonical_argument`]; an expression in its braces, as typed).
    pub fn text(&self) -> String {
        match self {
            Self::Expr(expression) => format!("{{{}}}", expression.text()),
            other => canonical_argument(&other.value().expect("a value argument has a value")),
        }
    }
}

impl From<OscArgument> for MessageArgument {
    fn from(argument: OscArgument) -> Self {
        match argument {
            OscArgument::Int(value) => Self::Int(value),
            OscArgument::Float(value) => Self::Float(value),
            OscArgument::String(value) => Self::String(value),
            OscArgument::Bool(value) => Self::Bool(value),
        }
    }
}

impl PartialEq<OscArgument> for MessageArgument {
    fn eq(&self, other: &OscArgument) -> bool {
        self.value().as_ref() == Some(other)
    }
}

impl MessageLane {
    pub fn parse(key: MessageKey, text: &str) -> ModelResult<Self> {
        let (path, arguments) = parse_message(text)?;
        Ok(Self {
            key,
            path,
            arguments,
        })
    }

    /// Whether the lane draws anything at each send.
    pub fn has_expressions(&self) -> bool {
        !self.path.is_constant()
            || self
                .arguments
                .iter()
                .any(|a| matches!(a, MessageArgument::Expr(_)))
    }

    /// The Target values the lane reads, in the order its arguments sit.
    pub fn references(&self) -> impl Iterator<Item = &Reference> {
        self.arguments.iter().filter_map(MessageArgument::reference)
    }

    /// Whether an expression in the lane shuffles or steps, so its hits count their place in
    /// the lane ([`Draw::count`]).
    pub fn counts_hits(&self) -> bool {
        message_counts_hits(&self.path, &self.arguments)
    }

    /// Whether two lanes send the same message. Floats compare by their bits: `0.0` and
    /// `-0.0` differ on the wire and in the lane's text, so they are two messages. Two
    /// expressions are the same when typed the same.
    pub fn same_message(&self, other: &Self) -> bool {
        self.path.address() == other.path.address()
            && self.arguments.len() == other.arguments.len()
            && self
                .arguments
                .iter()
                .zip(&other.arguments)
                .all(|pair| match pair {
                    (MessageArgument::Float(a), MessageArgument::Float(b)) => {
                        a.to_bits() == b.to_bits()
                    }
                    (MessageArgument::Expr(a), MessageArgument::Expr(b)) => a.text() == b.text(),
                    (a, b) => a == b,
                })
    }

    pub fn validate(&self) -> ModelResult {
        require(
            !self.key.0.is_empty(),
            "a message lane key must not be empty",
        )?;
        validate_message(&self.path, &self.arguments)
    }

    /// Rust's f32 Debug formatter emits the shortest round-tripping decimal,
    /// including a point or exponent: 2000.0 stays Float rather than becoming Int.
    pub fn text(&self) -> String {
        message_text(&self.path, &self.arguments)
    }
}

/// Whether a whole message, wherever it is kept (a clip's message lane, a Triggers row), shuffles
/// or steps in its path or an argument, so its sends count their place ([`Draw::count`]).
pub(crate) fn message_counts_hits(path: &MessagePath, arguments: &[MessageArgument]) -> bool {
    path.expressions().any(Expression::counts_hits)
        || arguments
            .iter()
            .any(|a| matches!(a, MessageArgument::Expr(e) if e.counts_hits()))
}

/// The checks every whole message passes, wherever it is kept (a clip's message lane, a
/// Triggers row): its path, at most 16 arguments, no NUL in a String, no Float that isn't
/// finite.
pub(crate) fn validate_message(path: &MessagePath, arguments: &[MessageArgument]) -> ModelResult {
    path.validate()?;
    require(
        arguments.len() <= 16,
        "a message takes at most 16 arguments",
    )?;
    for argument in arguments {
        match argument {
            MessageArgument::String(text) => {
                require(!text.contains('\0'), "OSC string must not contain NUL")?
            }
            MessageArgument::Float(value) => {
                require(value.is_finite(), "a message Float must be finite")?
            }
            _ => {}
        }
    }
    Ok(())
}

/// A whole message as its text writes it, so that `parse_message` gives it back: `abs` before
/// an absolute address, then each argument ([`MessageArgument::text`]).
pub fn message_text(path: &MessagePath, arguments: &[MessageArgument]) -> String {
    let mut text = match path.address() {
        OscAddress::Relative(path) => path.clone(),
        OscAddress::Absolute(path) => format!("abs {path}"),
    };
    for argument in arguments {
        text.push(' ');
        text.push_str(&argument.text());
    }
    text
}

/// One argument as message text writes it, so that parsing it gives it back: `1` an Int, `1.0` a
/// Float, `true` a Bool, a bare word a String, and quotes around a String that would read as
/// something else (a number, a Bool, nothing, an expression, or text with spaces, quotes,
/// backslashes or braces).
pub fn canonical_argument(argument: &OscArgument) -> String {
    match argument {
        OscArgument::Int(value) => value.to_string(),
        OscArgument::Float(value) => format!("{value:?}"),
        OscArgument::Bool(value) => value.to_string(),
        OscArgument::String(value) => {
            let bare = !value.is_empty()
                && !value
                    .chars()
                    .any(|c| c.is_whitespace() || matches!(c, '"' | '\\' | '{' | '}'))
                && matches!(infer(value), Ok(OscArgument::String(_)));
            if bare {
                return value.clone();
            }
            let mut text = String::from('"');
            for c in value.chars() {
                if matches!(c, '"' | '\\') {
                    text.push('\\');
                }
                text.push(c);
            }
            text.push('"');
            text
        }
    }
}

/// Parse an address followed by inferred values. Quotes force a String; OSC
/// type-tag tokens have no special meaning. `abs` opts out of inherited paths. Braces hold an
/// expression, in the address or as a whole argument: `/{pick(0..48)}/id {rand(0.2, 0.8)}`.
pub fn parse_message(text: &str) -> ModelResult<(MessagePath, Vec<MessageArgument>)> {
    let mut rest = text.trim_start();
    let first = address_word(&mut rest)?;
    let absolute = first == "abs";
    let address = if absolute {
        address_word(&mut rest)?
    } else {
        first
    };
    require(
        address.starts_with('/'),
        "A message starts with its address: /path",
    )?;
    let path = if absolute {
        OscAddress::Absolute(address.into())
    } else {
        OscAddress::Relative(address.into())
    };
    let path = MessagePath::parse(path)?;
    require(
        !path.literals().any(|l| l.contains('"')),
        "put a space before a quoted argument",
    )?;
    path.validate()?;
    let mut arguments = Vec::new();
    while !rest.trim_start().is_empty() {
        rest = rest.trim_start();
        require(arguments.len() < 16, "a message takes at most 16 arguments")?;
        let argument = if let Some(quoted) = rest.strip_prefix('"') {
            let mut value = String::new();
            let mut chars = quoted.char_indices();
            let mut end = None;
            while let Some((index, c)) = chars.next() {
                match c {
                    '"' => {
                        end = Some(index + 1);
                        break;
                    }
                    '\\' => match chars.next() {
                        Some((_, c @ ('"' | '\\'))) => value.push(c),
                        _ => {
                            return Err(ModelError(
                                "inside quotes, escape only a quote or a backslash".into(),
                            ));
                        }
                    },
                    _ => value.push(c),
                }
            }
            let end = end.ok_or_else(|| {
                ModelError(match value.split_whitespace().next() {
                    Some(word) => format!("the quote before {word} is never closed"),
                    None => "the quote at the end is never closed".into(),
                })
            })?;
            rest = &quoted[end..];
            require(
                rest.is_empty() || rest.starts_with(char::is_whitespace),
                "put a space after a quoted argument",
            )?;
            MessageArgument::String(value)
        } else if let Some(group) = rest.strip_prefix('{') {
            let close = expression_end(group).ok_or_else(|| unclosed(group))?;
            let expression = Expression::parse(&group[..close], Place::Argument)?;
            rest = &group[close + 1..];
            require(
                rest.is_empty() || rest.starts_with(char::is_whitespace),
                "put a space after an expression's closing brace",
            )?;
            MessageArgument::Expr(expression)
        } else {
            let token = word(&mut rest);
            require(
                !token.contains('"'),
                "a quoted argument starts with its quote",
            )?;
            require(
                !token.contains(['{', '}']),
                &format!(
                    "an expression is a whole argument; quote text that holds a brace: \"{token}\""
                ),
            )?;
            infer(token)?.into()
        };
        if let MessageArgument::String(value) = &argument {
            require(!value.contains('\0'), "OSC string must not contain NUL")?;
        }
        arguments.push(argument);
    }
    Ok((path, arguments))
}

/// The byte index of the brace that closes an expression whose text starts after its `{`:
/// the first `}` outside quotes.
fn expression_end(group: &str) -> Option<usize> {
    unquoted(group)
        .find(|&(_, c)| c == '}')
        .map(|(index, _)| index)
}

/// The characters of `text` outside quoted text, with their byte indices, as the message is
/// read: a `"` opens or closes a quote, and inside one a backslash escapes the next character.
/// The quotes themselves are left out.
pub(crate) fn unquoted(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let mut quoted = false;
    let mut escaped = false;
    text.char_indices().filter(move |&(_, c)| {
        if escaped {
            escaped = false;
            return false;
        }
        match c {
            '\\' if quoted => {
                escaped = true;
                false
            }
            '"' => {
                quoted = !quoted;
                false
            }
            _ => !quoted,
        }
    })
}

fn word<'a>(rest: &mut &'a str) -> &'a str {
    *rest = rest.trim_start();
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let word = &rest[..end];
    *rest = &rest[end..];
    word
}

/// The address token: up to whitespace outside braces, so an expression in the address may
/// hold spaces (`/{pick(a, b)}/cue`).
fn address_word<'a>(rest: &mut &'a str) -> ModelResult<&'a str> {
    *rest = rest.trim_start();
    let mut braced = None;
    let mut end = rest.len();
    for (index, c) in rest.char_indices() {
        match c {
            '{' if braced.is_none() => braced = Some(index),
            '}' => braced = None,
            c if c.is_whitespace() && braced.is_none() => {
                end = index;
                break;
            }
            _ => {}
        }
    }
    if let Some(open) = braced {
        return Err(unclosed(&rest[open + 1..]));
    }
    let word = &rest[..end];
    *rest = &rest[end..];
    Ok(word)
}

fn infer(token: &str) -> ModelResult<OscArgument> {
    if token == "true" || token == "false" {
        return Ok(OscArgument::Bool(token == "true"));
    }
    let unsigned = token.strip_prefix(['+', '-']).unwrap_or(token);
    if !unsigned.is_empty() && unsigned.bytes().all(|c| c.is_ascii_digit()) {
        return token.parse::<i32>().map(OscArgument::Int).map_err(|_| {
            let size = if token.starts_with('-') {
                "small"
            } else {
                "large"
            };
            ModelError(format!("{token} is too {size} for an Int; write {token}.0"))
        });
    }
    // parse::<f32> also accepts NaN/inf; those are words here. Only decimal numeric
    // tokens with a point or exponent infer Float, and overflow is an error.
    if unsigned.bytes().any(|c| c.is_ascii_digit())
        && unsigned.contains(['.', 'e', 'E'])
        && unsigned
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'))
        && let Ok(value) = token.parse::<f32>()
    {
        require(
            value.is_finite(),
            &format!("{token} is too large for a Float"),
        )?;
        return Ok(OscArgument::Float(value));
    }
    Ok(OscArgument::String(token.into()))
}
