//! Clip-owned messages and their plain-text OSC syntax.
use super::*;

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
    pub path: OscAddress,
    pub arguments: Vec<OscArgument>,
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

    /// Whether two lanes send the same message. Floats compare by their bits: `0.0` and
    /// `-0.0` differ on the wire and in the lane's text, so they are two messages.
    pub fn same_message(&self, other: &Self) -> bool {
        self.path == other.path
            && self.arguments.len() == other.arguments.len()
            && self
                .arguments
                .iter()
                .zip(&other.arguments)
                .all(|pair| match pair {
                    (OscArgument::Float(a), OscArgument::Float(b)) => a.to_bits() == b.to_bits(),
                    (a, b) => a == b,
                })
    }

    pub fn validate(&self) -> ModelResult {
        require(
            !self.key.0.is_empty(),
            "a message lane key must not be empty",
        )?;
        self.path.validate()?;
        // A literal whitespace character cannot be part of the address token in
        // canonical message text, even where an older path field allowed it.
        require(
            !self.path.text().chars().any(char::is_whitespace),
            "a message path must not contain whitespace",
        )?;
        // Nor a quote: typed, it would hide a missing space before a quoted argument.
        require(
            !self.path.text().contains('"'),
            "a message path must not contain a quote",
        )?;
        require(
            self.arguments.len() <= 16,
            "a message takes at most 16 arguments",
        )?;
        for argument in &self.arguments {
            match argument {
                OscArgument::String(text) => {
                    require(!text.contains('\0'), "OSC string must not contain NUL")?
                }
                OscArgument::Float(value) => {
                    require(value.is_finite(), "a message Float must be finite")?
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Rust's f32 Debug formatter emits the shortest round-tripping decimal,
    /// including a point or exponent: 2000.0 stays Float rather than becoming Int.
    pub fn text(&self) -> String {
        let mut text = match &self.path {
            OscAddress::Relative(path) => path.clone(),
            OscAddress::Absolute(path) => format!("abs {path}"),
        };
        for argument in &self.arguments {
            text.push(' ');
            text.push_str(&canonical_argument(argument));
        }
        text
    }
}

/// One argument as message text writes it, so that parsing it gives it back: `1` an Int, `1.0` a
/// Float, `true` a Bool, a bare word a String, and quotes around a String that would read as
/// something else (a number, a Bool, nothing, or text with spaces, quotes or backslashes).
pub fn canonical_argument(argument: &OscArgument) -> String {
    match argument {
        OscArgument::Int(value) => value.to_string(),
        OscArgument::Float(value) => format!("{value:?}"),
        OscArgument::Bool(value) => value.to_string(),
        OscArgument::String(value) => {
            let bare = !value.is_empty()
                && !value
                    .chars()
                    .any(|c| c.is_whitespace() || matches!(c, '"' | '\\'))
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
/// type-tag tokens have no special meaning. `abs` opts out of inherited paths.
pub fn parse_message(text: &str) -> ModelResult<(OscAddress, Vec<OscArgument>)> {
    let mut rest = text.trim_start();
    let first = word(&mut rest);
    let absolute = first == "abs";
    let address = if absolute { word(&mut rest) } else { first };
    require(
        address.starts_with('/'),
        "A message starts with its address: /path",
    )?;
    require(
        !address.contains('"'),
        "put a space before a quoted argument",
    )?;
    let path = if absolute {
        OscAddress::Absolute(address.into())
    } else {
        OscAddress::Relative(address.into())
    };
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
            OscArgument::String(value)
        } else {
            let token = word(&mut rest);
            require(
                !token.contains('"'),
                "a quoted argument starts with its quote",
            )?;
            infer(token)?
        };
        if let OscArgument::String(value) = &argument {
            require(!value.contains('\0'), "OSC string must not contain NUL")?;
        }
        arguments.push(argument);
    }
    Ok((path, arguments))
}

fn word<'a>(rest: &mut &'a str) -> &'a str {
    *rest = rest.trim_start();
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let word = &rest[..end];
    *rest = &rest[end..];
    word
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
