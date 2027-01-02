//! A text as lines: comments gone, the left edge found, and each place told in columns.
use super::super::{MAX_LINES, Mistake, Spot};
use crate::model::unquoted;
use std::ops::Range;

/// One line that holds something, without its comment.
pub(super) struct Line<'a> {
    pub(super) number: u16,
    pub(super) text: &'a str,
    /// Where the left edge every line shares ends, in bytes.
    pub(super) edge: usize,
    /// Whether it is set in further than that.
    pub(super) indented: bool,
    /// How many characters stand before each byte; None where every character is one byte.
    columns: Option<Vec<u32>>,
}

impl<'a> Line<'a> {
    fn new(number: u16, text: &'a str) -> Self {
        let columns = (!text.is_ascii()).then(|| {
            let mut columns = Vec::with_capacity(text.len() + 1);
            let mut before = 0;
            for c in text.chars() {
                columns.extend(std::iter::repeat_n(before, c.len_utf8()));
                before += 1;
            }
            columns.push(before);
            columns
        });
        Self {
            number,
            text,
            edge: 0,
            indented: false,
            columns,
        }
    }

    /// The bytes `at` as the columns a reader counts.
    pub(super) fn spot(&self, at: Range<usize>) -> Spot {
        let before = |byte: usize| match &self.columns {
            Some(columns) => columns[byte.min(columns.len() - 1)],
            None => byte as u32,
        };
        let from = before(at.start) + 1;
        Spot {
            line: self.number,
            from,
            to: before(at.end).max(from),
        }
    }

    pub(super) fn refuse(&self, at: Range<usize>, said: impl Into<String>) -> Mistake {
        Mistake {
            at: self.spot(at),
            said: said.into(),
        }
    }

    /// The line from its left edge on.
    pub(super) fn head(&self) -> &'a str {
        &self.text[self.edge..]
    }

    /// From its left edge to its end.
    pub(super) fn whole(&self) -> Range<usize> {
        self.edge..self.text.len()
    }
}

/// A line that is no script's: a message's own.
pub(super) fn alone(line: &str) -> Line<'_> {
    Line::new(1, line)
}

/// The lines of `text` that hold something.
pub(super) fn lines(text: &str) -> Result<Vec<Line<'_>>, Mistake> {
    let mut lines = Vec::new();
    let mut first = true;
    for (index, line) in text.split('\n').enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.trim().is_empty() {
            continue;
        }
        let Some(number) = u16::try_from(index + 1).ok().filter(|_| index < MAX_LINES) else {
            let last = Line::new(u16::MAX, line);
            let said = format!("a script takes at most {MAX_LINES} lines");
            return Err(last.refuse(0..line.trim_end().len(), said));
        };
        if std::mem::take(&mut first) && says_lua(line) {
            let start = line.len() - line.trim_start().len();
            let said = "this is a Lua script, and qtable doesn't play Lua yet";
            return Err(Line::new(number, line).refuse(start..line.trim_end().len(), said));
        }
        let line = without_comment(line).trim_end();
        if !line.is_empty() {
            lines.push(Line::new(number, line));
        }
    }
    let edge = lines
        .iter()
        .map(|line| indent(line.text))
        .reduce(shared)
        .map_or(0, str::len);
    for line in &mut lines {
        line.edge = edge;
        line.indented = line.head().starts_with(char::is_whitespace);
    }
    Ok(lines)
}

/// Which line makes `text` Lua, counted from 0: the first that holds anything; None where none does.
pub(super) fn lua(text: &str) -> Option<usize> {
    let mut lines = text.split('\n').enumerate();
    let (at, line) = lines.find(|(_, line)| !line.trim().is_empty())?;
    says_lua(line).then_some(at)
}

/// Whether a text's first line makes it Lua: `lua` alone, or `-- lua`.
fn says_lua(line: &str) -> bool {
    let line = line.trim();
    let word = line.strip_prefix("--").map_or(line, str::trim_start);
    word.eq_ignore_ascii_case("lua")
}

/// The white space a line opens with.
fn indent(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

/// The start two indents share.
fn shared<'a>(a: &'a str, b: &str) -> &'a str {
    let same = a.chars().zip(b.chars()).take_while(|(a, b)| a == b);
    &a[..same.map(|(c, _)| c.len_utf8()).sum()]
}

/// The line as far as its comment: `--` where a word starts, outside quotes and braces.
pub(super) fn without_comment(line: &str) -> &str {
    let (mut quoted, mut escaped, mut depth) = (false, false, 0usize);
    let mut word_starts = true;
    for (at, c) in line.char_indices() {
        if quoted {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => quoted = false,
                _ => {}
            }
        } else {
            match c {
                '"' => quoted = true,
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                '-' if depth == 0 && word_starts && line[at..].starts_with("--") => {
                    return &line[..at];
                }
                _ => {}
            }
        }
        word_starts = c.is_whitespace();
    }
    line
}

/// Add `text` to `into` with each run of white space outside quotes made one space.
pub(super) fn spaced(text: &str, into: &mut String) {
    let (mut quoted, mut escaped) = (false, false);
    let mut space = false;
    for c in text.trim().chars() {
        if c.is_whitespace() && !quoted {
            space = true;
            continue;
        }
        if std::mem::take(&mut space) {
            into.push(' ');
        }
        into.push(c);
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ => {}
        }
    }
}

/// Whether a message starts at the head of `text`: with its address, `abs`, or a control it sets.
pub(in crate::script) fn starts_message(text: &str) -> bool {
    const OPENINGS: [&str; 7] = [
        "/", "surface.", "target.", "var.", "path.", "surface(", "target(",
    ];
    let abs = text
        .strip_prefix("abs")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace));
    abs || OPENINGS.iter().any(|opening| text.starts_with(opening))
}

/// One word of a row, and where it stands in the line.
#[derive(Clone, Debug)]
pub(super) struct Word<'a> {
    pub(super) text: &'a str,
    pub(super) at: Range<usize>,
}

/// The words of `line` from `from` on, as far as its message, and where that starts.
pub(super) fn words(line: &str, from: usize) -> (Vec<Word<'_>>, Option<usize>) {
    let mut words = Vec::new();
    let mut at = from;
    loop {
        let rest = &line[at..];
        at += rest.len() - rest.trim_start().len();
        let rest = &line[at..];
        let Some(first) = rest.chars().next() else {
            return (words, None);
        };
        let length = match first {
            '(' | ')' => 1,
            _ if starts_message(rest) => return (words, Some(at)),
            '{' => braces(rest).unwrap_or(rest.len()),
            _ => rest
                .find(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '{'))
                .unwrap_or(rest.len()),
        };
        words.push(Word {
            text: &rest[..length],
            at: at..at + length,
        });
        at += length;
    }
}

/// How long the braces `text` opens with are, both included; None where they never close.
pub(super) fn braces(text: &str) -> Option<usize> {
    let (mut quoted, mut escaped, mut depth) = (false, false, 0usize);
    for (at, c) in text.char_indices() {
        if quoted {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(at + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// Where in `text`, a message, the braces open that `at` stands inside; None outside any. Those that never close hold
/// its end too, and what may be typed after it.
pub(super) fn open_braces(text: &str, at: usize) -> Option<usize> {
    let mut from = 0;
    while let Some((open, _)) = unquoted(&text[from..]).find(|(_, c)| *c == '{') {
        let open = from + open;
        let end = braces(&text[open..]).map_or(usize::MAX, |length| open + length);
        if at < end {
            return (at > open).then_some(open);
        }
        from = end;
    }
    None
}

/// A line, or what is left of one, that sets something by its bare name.
pub(super) struct Assigned<'a> {
    pub(super) key: &'a str,
    pub(super) sign: &'a str,
    /// Where its sign ends.
    pub(super) end: usize,
}

impl Assigned<'_> {
    /// How to write it, with `rest` what follows the sign.
    pub(super) fn fix(&self, rest: &str) -> String {
        let fixed = format!("surface.{} {} {}", self.key, self.sign, rest.trim());
        format!(
            "a line that sets a control starts with surface. or var.: {}",
            fixed.trim_end()
        )
    }
}

/// The name and the sign `text` opens with: `cutoff +=`, and `cutoff =` where `plain` lets it.
pub(super) fn assigned(text: &str, plain: bool) -> Option<Assigned<'_>> {
    text.starts_with(|c: char| c.is_ascii_alphabetic())
        .then_some(())?;
    let mut key = text
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')))
        .unwrap_or(text.len());
    // `gain-=1`: the minus is the sign's.
    if text[..key].ends_with('-') && text[key..].starts_with('=') {
        key -= 1;
    }
    let after = text[key..].trim_start();
    let sign = ["+=", "-=", "*=", "/=", "="]
        .into_iter()
        .find(|sign| after.starts_with(sign))
        .filter(|sign| plain || *sign != "=")?;
    Some(Assigned {
        key: &text[..key],
        sign,
        end: text.len() - after.len() + sign.len(),
    })
}

/// The name a row opens with, before its `=`, and where its marks may start.
pub(super) fn naming(text: &str) -> Option<(&str, usize)> {
    let name = text.find(|c: char| c.is_whitespace() || c == '=')?;
    let after = text[name..].trim_start().strip_prefix('=')?;
    (name > 0).then(|| (&text[..name], text.len() - after.len()))
}
