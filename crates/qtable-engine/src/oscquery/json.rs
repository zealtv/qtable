//! A small strict JSON reader for OSCQuery replies.
//!
//! OSCQuery servers send JSON, and the importer must keep what they sent: numbers stay as the
//! text the server wrote (so a 64-bit integer survives, and `1.0` stays distinct from `1`), objects
//! keep their document order, and unknown keys are retained. The reader refuses what RFC 8259
//! refuses, with a position: trailing commas, comments, `NaN`, single quotes, leading zeros, raw
//! control characters in strings, lone surrogates, a second value after the first, and duplicate
//! keys within one object (a repeated key would otherwise let the last one silently win). Nesting
//! is bounded, so hostile input cannot exhaust the stack.

use std::collections::HashSet;
use std::fmt;

/// A parsed JSON value. Numbers keep their source text.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    /// The number exactly as written, already checked against the JSON number grammar.
    Number(String),
    String(String),
    Array(Vec<Json>),
    /// Members in document order; no key repeats.
    Object(Vec<(String, Json)>),
}

impl Json {
    /// The member `key` of an object; `None` for another kind of value or a missing key.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(members) => members.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Object(members) => Some(members),
            _ => None,
        }
    }

    /// The source text of a number.
    pub fn number_text(&self) -> Option<&str> {
        match self {
            Json::Number(text) => Some(text),
            _ => None,
        }
    }

    /// A number written as a plain integer (no fraction, no exponent) that fits `i64`.
    /// `1.0`, `1e3` and `9223372036854775808` give `None`: the caller sees they are not
    /// exact `i64` integers rather than a rounded value.
    pub fn as_i64(&self) -> Option<i64> {
        // `str::parse` takes plain integer text only: `1.0`, `1e3` and `+1` are refused.
        self.number_text()?.parse().ok()
    }

    /// Like [`Json::as_i64`], for `u64`.
    pub fn as_u64(&self) -> Option<u64> {
        self.number_text()?.parse().ok()
    }

    /// A number as the nearest `f64`; `None` when the text overflows to infinity.
    pub fn as_f64(&self) -> Option<f64> {
        self.number_text()?
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
    }

    /// Compact JSON text for this value: numbers as the source wrote them, members in document
    /// order. Parsing the result gives back an equal value.
    pub fn to_json_string(&self) -> String {
        let mut out = String::new();
        self.write_to(&mut out);
        out
    }

    fn write_to(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(true) => out.push_str("true"),
            Json::Bool(false) => out.push_str("false"),
            Json::Number(text) => out.push_str(text),
            Json::String(text) => write_string(text, out),
            Json::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write_to(out);
                }
                out.push(']');
            }
            Json::Object(members) => {
                out.push('{');
                for (i, (key, value)) in members.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_string(key, out);
                    out.push(':');
                    value.write_to(out);
                }
                out.push('}');
            }
        }
    }
}

fn write_string(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// What went wrong while reading JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JsonErrorKind {
    /// The text holds nothing but whitespace.
    Empty,
    /// The text ended inside a value.
    UnexpectedEnd,
    /// A character that cannot start or continue the value here.
    Unexpected(char),
    /// A `,` directly before `]` or `}`.
    TrailingComma,
    /// A number the JSON grammar does not allow (leading zero, bare `-`, `1.`, `.5`, `+1`).
    BadNumber,
    /// A bad escape, lone surrogate or raw control character in a string.
    BadString(&'static str),
    /// An object repeats a key.
    DuplicateKey(String),
    /// Arrays and objects nest deeper than the limit.
    TooDeep(usize),
    /// A value is followed by more than whitespace.
    TrailingData,
}

/// A JSON error with the 1-based line and column where it was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonError {
    pub kind: JsonErrorKind,
    pub line: usize,
    pub column: usize,
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            JsonErrorKind::Empty => write!(f, "the JSON text is empty")?,
            JsonErrorKind::UnexpectedEnd => write!(f, "the JSON text ends inside a value")?,
            JsonErrorKind::Unexpected(c) => write!(f, "unexpected {c:?}")?,
            JsonErrorKind::TrailingComma => write!(f, "a trailing comma is not JSON")?,
            JsonErrorKind::BadNumber => write!(f, "malformed number")?,
            JsonErrorKind::BadString(why) => write!(f, "malformed string: {why}")?,
            JsonErrorKind::DuplicateKey(key) => write!(f, "duplicate key {key:?} in one object")?,
            JsonErrorKind::TooDeep(limit) => write!(f, "nested deeper than {limit} levels")?,
            JsonErrorKind::TrailingData => write!(f, "extra text after the JSON value")?,
        }
        if self.kind != JsonErrorKind::Empty {
            write!(f, " at line {}, column {}", self.line, self.column)?;
        }
        Ok(())
    }
}

impl std::error::Error for JsonError {}

/// The deepest nesting [`parse`] will accept, whatever limit the caller asks for. Reading is
/// recursive, so this keeps a huge caller limit from overflowing the stack.
pub const MAX_DEPTH: usize = 512;

/// Objects with at least this many members check for repeated keys through a hash set instead of
/// comparing each new key with every earlier one, which would take quadratic time.
const HASHED_KEYS_FROM: usize = 16;

/// Parse `text` as exactly one JSON value, nesting arrays and objects at most `max_depth` deep
/// (and never more than [`MAX_DEPTH`]).
pub fn parse(text: &str, max_depth: usize) -> Result<Json, JsonError> {
    let max_depth = max_depth.min(MAX_DEPTH);
    let mut reader = Reader {
        text,
        bytes: text.as_bytes(),
        at: 0,
        max_depth,
    };
    reader.skip_space();
    if reader.at >= reader.bytes.len() {
        return Err(reader.error_at(0, JsonErrorKind::Empty));
    }
    let value = reader.value(0)?;
    reader.skip_space();
    if reader.at < reader.bytes.len() {
        return Err(reader.error(JsonErrorKind::TrailingData));
    }
    Ok(value)
}

struct Reader<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
    max_depth: usize,
}

impl Reader<'_> {
    fn error(&self, kind: JsonErrorKind) -> JsonError {
        self.error_at(self.at, kind)
    }

    fn error_at(&self, offset: usize, kind: JsonErrorKind) -> JsonError {
        let before = &self.text[..offset.min(self.text.len())];
        let line = before.bytes().filter(|&b| b == b'\n').count() + 1;
        let column = match before.rfind('\n') {
            Some(newline) => before[newline + 1..].chars().count() + 1,
            None => before.chars().count() + 1,
        };
        JsonError { kind, line, column }
    }

    /// The error for the character at the cursor, or the end of the text.
    fn unexpected(&self) -> JsonError {
        match self.text[self.at..].chars().next() {
            Some(c) => self.error(JsonErrorKind::Unexpected(c)),
            None => self.error(JsonErrorKind::UnexpectedEnd),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn skip_space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json, JsonError> {
        match self.peek() {
            None => Err(self.error(JsonErrorKind::UnexpectedEnd)),
            Some(b'{') => self.object(depth + 1),
            Some(b'[') => self.array(depth + 1),
            Some(b'"') => Ok(Json::String(self.string()?)),
            Some(b't') => self.word("true", Json::Bool(true)),
            Some(b'f') => self.word("false", Json::Bool(false)),
            Some(b'n') => self.word("null", Json::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => Err(self.unexpected()),
        }
    }

    fn word(&mut self, word: &str, value: Json) -> Result<Json, JsonError> {
        for expected in word.bytes() {
            if self.peek() != Some(expected) {
                return Err(self.unexpected());
            }
            self.at += 1;
        }
        // `trueish` and `nullx` are not words.
        if self.peek().is_some_and(|b| b.is_ascii_alphanumeric()) {
            return Err(self.unexpected());
        }
        Ok(value)
    }

    fn enter(&self, depth: usize) -> Result<(), JsonError> {
        if depth > self.max_depth {
            return Err(self.error(JsonErrorKind::TooDeep(self.max_depth)));
        }
        Ok(())
    }

    fn array(&mut self, depth: usize) -> Result<Json, JsonError> {
        self.enter(depth)?;
        self.at += 1; // [
        let mut items = Vec::new();
        self.skip_space();
        if self.peek() == Some(b']') {
            self.at += 1;
            return Ok(Json::Array(items));
        }
        loop {
            self.skip_space();
            items.push(self.value(depth)?);
            self.skip_space();
            match self.peek() {
                Some(b',') => {
                    self.at += 1;
                    self.skip_space();
                    if self.peek() == Some(b']') {
                        return Err(self.error(JsonErrorKind::TrailingComma));
                    }
                }
                Some(b']') => {
                    self.at += 1;
                    return Ok(Json::Array(items));
                }
                _ => return Err(self.unexpected()),
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<Json, JsonError> {
        self.enter(depth)?;
        self.at += 1; // {
        let mut members: Vec<(String, Json)> = Vec::new();
        let mut seen: Option<HashSet<String>> = None;
        self.skip_space();
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Ok(Json::Object(members));
        }
        loop {
            self.skip_space();
            if self.peek() != Some(b'"') {
                return Err(self.unexpected());
            }
            let key_at = self.at;
            let key = self.string()?;
            let repeated = match &mut seen {
                Some(seen) => !seen.insert(key.clone()),
                None => members.iter().any(|(existing, _)| *existing == key),
            };
            if repeated {
                return Err(self.error_at(key_at, JsonErrorKind::DuplicateKey(key)));
            }
            if seen.is_none() && members.len() + 1 >= HASHED_KEYS_FROM {
                let mut keys: HashSet<String> = members
                    .iter()
                    .map(|(existing, _)| existing.clone())
                    .collect();
                keys.insert(key.clone());
                seen = Some(keys);
            }
            self.skip_space();
            if self.peek() != Some(b':') {
                return Err(self.unexpected());
            }
            self.at += 1;
            self.skip_space();
            members.push((key, self.value(depth)?));
            self.skip_space();
            match self.peek() {
                Some(b',') => {
                    self.at += 1;
                    self.skip_space();
                    if self.peek() == Some(b'}') {
                        return Err(self.error(JsonErrorKind::TrailingComma));
                    }
                }
                Some(b'}') => {
                    self.at += 1;
                    return Ok(Json::Object(members));
                }
                _ => return Err(self.unexpected()),
            }
        }
    }

    fn number(&mut self) -> Result<Json, JsonError> {
        let start = self.at;
        let bad = |reader: &Self| reader.error_at(start, JsonErrorKind::BadNumber);
        if self.peek() == Some(b'-') {
            self.at += 1;
        }
        match self.peek() {
            Some(b'0') => {
                self.at += 1;
                if self.peek().is_some_and(|b| b.is_ascii_digit()) {
                    return Err(bad(self));
                }
            }
            Some(b'1'..=b'9') => self.digits(),
            _ => return Err(bad(self)),
        }
        if self.peek() == Some(b'.') {
            self.at += 1;
            if !self.peek().is_some_and(|b| b.is_ascii_digit()) {
                return Err(bad(self));
            }
            self.digits();
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if !self.peek().is_some_and(|b| b.is_ascii_digit()) {
                return Err(bad(self));
            }
            self.digits();
        }
        Ok(Json::Number(self.text[start..self.at].to_string()))
    }

    fn digits(&mut self) {
        while self.peek().is_some_and(|b| b.is_ascii_digit()) {
            self.at += 1;
        }
    }

    fn string(&mut self) -> Result<String, JsonError> {
        self.at += 1; // opening quote
        let mut out = String::new();
        loop {
            let run_start = self.at;
            while let Some(b) = self.peek() {
                if b == b'"' || b == b'\\' || b < 0x20 {
                    break;
                }
                self.at += 1;
            }
            out.push_str(&self.text[run_start..self.at]);
            match self.peek() {
                None => return Err(self.error(JsonErrorKind::UnexpectedEnd)),
                Some(b'"') => {
                    self.at += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.at += 1;
                    out.push(self.escape()?);
                }
                Some(_) => {
                    return Err(self.error(JsonErrorKind::BadString(
                        "a raw control character must be escaped",
                    )));
                }
            }
        }
    }

    fn escape(&mut self) -> Result<char, JsonError> {
        let Some(b) = self.peek() else {
            return Err(self.error(JsonErrorKind::UnexpectedEnd));
        };
        self.at += 1;
        Ok(match b {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => return self.unicode_escape(),
            _ => {
                self.at -= 1;
                return Err(self.error(JsonErrorKind::BadString("unknown escape")));
            }
        })
    }

    fn unicode_escape(&mut self) -> Result<char, JsonError> {
        let first = self.hex4()?;
        if (0xDC00..0xE000).contains(&first) {
            return Err(self.error(JsonErrorKind::BadString("a lone low surrogate")));
        }
        if !(0xD800..0xDC00).contains(&first) {
            // Not a surrogate, so a scalar value.
            return Ok(char::from_u32(first).expect("a non-surrogate BMP value"));
        }
        if self.peek() != Some(b'\\') || self.bytes.get(self.at + 1) != Some(&b'u') {
            return Err(self.error(JsonErrorKind::BadString("a lone high surrogate")));
        }
        self.at += 2;
        let second = self.hex4()?;
        if !(0xDC00..0xE000).contains(&second) {
            return Err(self.error(JsonErrorKind::BadString(
                "a high surrogate without its low surrogate",
            )));
        }
        let scalar = 0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00);
        Ok(char::from_u32(scalar).expect("a surrogate pair gives a scalar value"))
    }

    fn hex4(&mut self) -> Result<u32, JsonError> {
        let mut value = 0;
        for _ in 0..4 {
            let digit = self
                .peek()
                .and_then(|b| (b as char).to_digit(16))
                .ok_or_else(|| self.error(JsonErrorKind::BadString("expected four hex digits")))?;
            value = value * 16 + digit;
            self.at += 1;
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(text: &str) -> Json {
        parse(text, 64).unwrap_or_else(|e| panic!("{text:?}: {e}"))
    }

    fn kind(text: &str) -> JsonErrorKind {
        parse(text, 64).expect_err(text).kind
    }

    #[test]
    fn reads_every_kind_of_value() {
        let value = ok(r#" {"a": [1, 2.5, -0, 1e3, true, false, null, "x"], "b": {}} "#);
        assert_eq!(
            value.get("a").and_then(Json::as_array).map(<[Json]>::len),
            Some(8)
        );
        assert_eq!(value.get("b"), Some(&Json::Object(vec![])));
    }

    #[test]
    fn keeps_numbers_as_written() {
        let value =
            ok("[9223372036854775807, 18446744073709551615, 1.0, 1, 3.4028234663852886e+38]");
        let items = value.as_array().unwrap();
        assert_eq!(items[0].as_i64(), Some(i64::MAX));
        assert_eq!(items[1].as_i64(), None);
        assert_eq!(items[1].as_u64(), Some(u64::MAX));
        assert_eq!(items[2].number_text(), Some("1.0"));
        assert_eq!(items[2].as_i64(), None, "1.0 is not written as an integer");
        assert_eq!(items[3].as_i64(), Some(1));
        assert_eq!(items[4].as_f64(), Some(3.4028234663852886e38));
        assert_eq!(
            ok("1e999").as_f64(),
            None,
            "overflow is not a finite number"
        );
    }

    #[test]
    fn refuses_integers_past_i64_rather_than_rounding_them() {
        assert_eq!(ok("9223372036854775808").as_i64(), None);
        assert_eq!(ok("-9223372036854775809").as_i64(), None);
        assert_eq!(ok("-9223372036854775808").as_i64(), Some(i64::MIN));
    }

    #[test]
    fn keeps_member_order() {
        let value = ok(r#"{"z": 1, "a": 2, "m": 3}"#);
        let keys: Vec<_> = value
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, _)| k.as_str())
            .collect();
        assert_eq!(keys, ["z", "a", "m"]);
    }

    #[test]
    fn refuses_trailing_commas() {
        assert_eq!(kind("[1,]"), JsonErrorKind::TrailingComma);
        assert_eq!(kind(r#"{"a":1,}"#), JsonErrorKind::TrailingComma);
        assert_eq!(kind("[1, 2,\n]"), JsonErrorKind::TrailingComma);
    }

    #[test]
    fn refuses_duplicate_keys_in_one_object_only() {
        let error = parse(r#"{"a": 1, "b": {"a": 2}, "a": 3}"#, 64).unwrap_err();
        assert_eq!(error.kind, JsonErrorKind::DuplicateKey("a".into()));
        assert_eq!((error.line, error.column), (1, 25));
        ok(r#"{"a": {"a": 1}, "b": {"a": 2}}"#);
    }

    #[test]
    fn refuses_malformed_numbers() {
        for text in [
            "01", "-", "1.", ".5", "+1", "1e", "1e+", "--1", "0x10", "-01",
        ] {
            assert!(parse(text, 64).is_err(), "{text}");
        }
        assert_eq!(kind("01"), JsonErrorKind::BadNumber);
        assert_eq!(kind("[NaN]"), JsonErrorKind::Unexpected('N'));
        assert_eq!(kind("[Infinity]"), JsonErrorKind::Unexpected('I'));
        assert_eq!(kind("[-Infinity]"), JsonErrorKind::BadNumber);
    }

    #[test]
    fn refuses_what_is_not_json() {
        assert_eq!(kind(""), JsonErrorKind::Empty);
        assert_eq!(kind("  \n"), JsonErrorKind::Empty);
        assert_eq!(kind("{'a': 1}"), JsonErrorKind::Unexpected('\''));
        assert_eq!(kind("// c\n{}"), JsonErrorKind::Unexpected('/'));
        assert_eq!(kind("{} {}"), JsonErrorKind::TrailingData);
        assert_eq!(kind("{} x"), JsonErrorKind::TrailingData);
        assert_eq!(kind("{\"a\" 1}"), JsonErrorKind::Unexpected('1'));
        assert_eq!(kind("{a: 1}"), JsonErrorKind::Unexpected('a'));
        assert_eq!(kind("\u{feff}{}"), JsonErrorKind::Unexpected('\u{feff}'));
        assert_eq!(kind("[1 2]"), JsonErrorKind::Unexpected('2'));
        assert_eq!(kind("trueish"), JsonErrorKind::Unexpected('i'));
        assert_eq!(kind("{\"a\": 1"), JsonErrorKind::UnexpectedEnd);
        assert_eq!(kind("[1,"), JsonErrorKind::UnexpectedEnd);
        assert_eq!(kind("\"abc"), JsonErrorKind::UnexpectedEnd);
    }

    #[test]
    fn reads_string_escapes_and_refuses_bad_ones() {
        assert_eq!(ok(r#""a\n\t\"\\\/é😀""#).as_str(), Some("a\n\t\"\\/é😀"));
        assert!(matches!(kind(r#""\ud83d""#), JsonErrorKind::BadString(_)));
        assert!(matches!(kind(r#""\ude00""#), JsonErrorKind::BadString(_)));
        assert!(matches!(kind(r#""\ud83dx""#), JsonErrorKind::BadString(_)));
        assert!(matches!(kind(r#""\ud83dA""#), JsonErrorKind::BadString(_)));
        assert!(matches!(kind(r#""\x""#), JsonErrorKind::BadString(_)));
        assert!(matches!(kind(r#""\u12""#), JsonErrorKind::BadString(_)));
        assert!(matches!(kind("\"a\nb\""), JsonErrorKind::BadString(_)));
        assert!(matches!(kind("\"a\u{1}b\""), JsonErrorKind::BadString(_)));
    }

    #[test]
    fn bounds_nesting() {
        let nested = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert!(parse(&nested(8), 8).is_ok());
        assert_eq!(
            parse(&nested(9), 8).unwrap_err().kind,
            JsonErrorKind::TooDeep(8)
        );
        // Far past any sensible limit, and no stack overflow.
        let deep = "[".repeat(1_000_000);
        assert_eq!(
            parse(&deep, 64).unwrap_err().kind,
            JsonErrorKind::TooDeep(64)
        );
        let deep_object = r#"{"a":"#.repeat(100_000);
        assert_eq!(
            parse(&deep_object, 64).unwrap_err().kind,
            JsonErrorKind::TooDeep(64)
        );
    }

    #[test]
    fn reports_line_and_column() {
        let error = parse("{\n  \"a\": 1,\n  \"b\": ?\n}", 64).unwrap_err();
        assert_eq!((error.line, error.column), (3, 8));
        assert_eq!(error.to_string(), "unexpected '?' at line 3, column 8");
    }

    #[test]
    fn writes_what_it_reads() {
        let text = r#"{"a":[1,2.50,"x\ny",null,true],"b":{"c":18446744073709551615}}"#;
        assert_eq!(ok(text).to_json_string(), text);
        assert_eq!(ok(&ok(text).to_json_string()), ok(text));
    }

    #[test]
    fn decodes_each_escape_and_raw_utf8() {
        assert_eq!(ok(r#""\b""#).as_str(), Some("\u{8}"));
        assert_eq!(ok(r#""\f""#).as_str(), Some("\u{c}"));
        assert_eq!(ok(r#""\r""#).as_str(), Some("\r"));
        assert_eq!(ok(r#""\n""#).as_str(), Some("\n"));
        assert_eq!(ok(r#""\t""#).as_str(), Some("\t"));
        assert_eq!(ok(r#""\u00e9""#).as_str(), Some("é"));
        assert_eq!(ok(r#""\u00E9""#).as_str(), Some("é"));
        assert_eq!(ok(r#""\u20ac""#).as_str(), Some("€"));
        assert_eq!(ok(r#""\ud83d\ude00""#).as_str(), Some("😀"));
        assert_eq!(ok(r#""\ud800\udc00""#).as_str(), Some("\u{10000}"));
        assert_eq!(ok(r#""\udbff\udfff""#).as_str(), Some("\u{10ffff}"));
        assert_eq!(ok("\"é😀\"").as_str(), Some("é😀"));
        assert_eq!(ok(r#""\u0000""#).as_str(), Some("\0"));
        assert_eq!(
            ok(r#"{"k\u00e9":1}"#).get("ké"),
            Some(&Json::Number("1".into()))
        );
    }

    #[test]
    fn writes_control_characters_escaped() {
        let text = Json::String("a\u{1}\u{8}\u{c}\u{1f}\"\\\n\r\t/é".to_string());
        let written = text.to_json_string();
        assert_eq!(written, r#""a\u0001\u0008\u000c\u001f\"\\\n\r\t/é""#);
        assert_eq!(ok(&written), text);
        assert!(written.bytes().all(|b| b >= 0x20), "no raw control byte");
        let key = Json::Object(vec![("k\u{2}".into(), Json::Null)]);
        assert_eq!(ok(&key.to_json_string()), key);
    }

    #[test]
    fn finds_duplicate_keys_in_big_objects_quickly() {
        let started = std::time::Instant::now();
        let members: Vec<String> = (0..200_000).map(|i| format!(r#""key{i}":{i}"#)).collect();
        let big = format!("{{{}}}", members.join(","));
        let value = parse(&big, 64).expect("200k unique keys");
        assert_eq!(value.as_object().unwrap().len(), 200_000);
        // A repeat of an early key, a late key, and a key just past the point where the check
        // switches from comparing to hashing.
        for repeat in ["key0", "key3", "key16", "key17", "key199999"] {
            let text = format!("{{{},\"{repeat}\":0}}", members.join(","));
            let error = parse(&text, 64).unwrap_err();
            assert_eq!(error.kind, JsonErrorKind::DuplicateKey(repeat.into()));
        }
        // Quadratic comparison of 200k keys takes minutes; hashing takes well under a second
        // (a debug build included). The ceiling is loose so a busy machine does not trip it.
        assert!(
            started.elapsed() < std::time::Duration::from_secs(20),
            "took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn finds_a_repeat_on_both_sides_of_the_hashing_threshold() {
        for count in [1, 2, 14, 15, 16, 17, 40] {
            let keys: Vec<String> = (0..count).map(|i| format!(r#""k{i}":0"#)).collect();
            let unique = format!("{{{}}}", keys.join(","));
            assert!(parse(&unique, 8).is_ok(), "{count} unique keys");
            let repeated = format!("{{{},\"k0\":1}}", keys.join(","));
            assert_eq!(
                parse(&repeated, 8).unwrap_err().kind,
                JsonErrorKind::DuplicateKey("k0".into()),
                "{count} keys then a repeat"
            );
        }
    }

    #[test]
    fn clamps_a_huge_depth_limit() {
        let nested = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert!(parse(&nested(MAX_DEPTH), usize::MAX).is_ok());
        assert_eq!(
            parse(&nested(MAX_DEPTH + 1), usize::MAX).unwrap_err().kind,
            JsonErrorKind::TooDeep(MAX_DEPTH)
        );
        assert_eq!(
            parse(&"[".repeat(1_000_000), usize::MAX).unwrap_err().kind,
            JsonErrorKind::TooDeep(MAX_DEPTH)
        );
        assert_eq!(
            parse("[[]]", 0).unwrap_err().kind,
            JsonErrorKind::TooDeep(0)
        );
    }
}
