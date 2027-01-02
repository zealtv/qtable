//! A script's words by their kind, one line at a time: its marks, what stands in braces, and its comments. The rest,
//! words and messages, has the text's ordinary ink.
//!
//! It tells the kinds apart as the engine's reader does (`script/rows/text.rs`), whose words it asks for, but asks nothing of a line that is
//! wrong or half typed: what it can't place is a mark.
use crate::control::Theme;
use crate::control::tall_text::Ink;
use iced::font::Weight;
use qtable_engine::script::{ends_marks, row_braces, starts_message};
use std::ops::Range;

const MARK: u8 = 0;
const VALUE: u8 = 1;
const COMMENT: u8 = 2;

/// The ink of each kind. A text in Lua has one ink throughout: nothing here knows its words.
pub(super) fn inks(theme: &Theme, lua: bool) -> Vec<Ink> {
    let ink = |colour, weight| match lua {
        true => Ink {
            colour: theme.control_foreground,
            weight: Weight::Normal,
        },
        false => Ink { colour, weight },
    };
    vec![
        ink(theme.pad_foreground, Weight::Semibold),
        ink(theme.value_ink, Weight::Normal),
        ink(theme.text_disabled, Weight::Normal),
    ]
}

/// The parts of `line` with an ink of their own, in order, where every row of its text starts `edge` bytes in.
pub(super) fn colour(line: &str, edge: usize) -> Vec<(Range<usize>, u8)> {
    let (braces, end) = scan(line);
    let mut parts: Vec<_> = marks(&line[..end])
        .into_iter()
        .map(|at| (at, MARK))
        .collect();
    let row = row_braces(line, edge);
    let read = |at: &Range<usize>| {
        let own = row.iter().find(|own| own.at.start == at.start);
        own.is_none_or(|own| own.read)
    };
    parts.extend(braces.into_iter().filter(read).map(|at| (at, VALUE)));
    if end < line.len() {
        parts.push((end..line.len(), COMMENT));
    }
    parts.sort_by_key(|(at, _)| at.start);
    parts
}

/// What stands in braces outside quotes, and where the line's comment begins: `--` at the start of a word.
fn scan(line: &str) -> (Vec<Range<usize>>, usize) {
    let (mut quoted, mut escaped, mut word_starts) = (false, false, true);
    let mut depth = 0usize;
    let (mut braces, mut opened) = (vec![], 0);
    for (at, letter) in line.char_indices() {
        match letter {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ if quoted => {}
            '{' => {
                if depth == 0 {
                    opened = at;
                }
                depth += 1;
            }
            '}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    braces.push(opened..at + 1);
                }
            }
            '-' if depth == 0 && word_starts && line[at..].starts_with("--") => {
                return (braces, at);
            }
            _ => {}
        }
        word_starts = letter.is_whitespace();
    }
    if depth > 0 {
        braces.push(opened..line.len());
    }
    (braces, line.len())
}

/// The marks of a row: what stands before its words and its message, after its name if it has one. Braces there hold
/// no expression, and are marks like any other word that is wrong.
fn marks(line: &str) -> Vec<Range<usize>> {
    let mut at = named(line);
    let mut marks: Vec<Range<usize>> = vec![];
    loop {
        at += line[at..].len() - line[at..].trim_start().len();
        let rest = &line[at..];
        let Some(first) = rest.chars().next() else {
            return marks;
        };
        let length = match first {
            '(' | ')' => 1,
            _ if starts_message(rest) => return marks,
            '{' => {
                let close = rest.find('}').map(|close| close + 1);
                close
                    .or_else(|| rest.find(char::is_whitespace))
                    .unwrap_or(rest.len())
            }
            _ => rest
                .find(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '{'))
                .unwrap_or(rest.len()),
        };
        if ends_marks(&rest[..length]) {
            return marks;
        }
        marks.push(at..at + length);
        at += length;
    }
}

/// Where the message of a line stands, to its comment: the whole of an indented line, and what follows a row's marks
/// and words.
pub(super) fn message(line: &str) -> Option<Range<usize>> {
    let (_, end) = scan(line);
    let text = &line[..end];
    let mut at = text.len() - text.trim_start().len();
    if at > 0 {
        return Some(at..end);
    }
    loop {
        at += text[at..].len() - text[at..].trim_start().len();
        let rest = &text[at..];
        let first = rest.chars().next()?;
        if starts_message(rest) {
            return Some(at..end);
        }
        at += match first {
            '{' => scan(rest).0.first().map_or(rest.len(), |braces| braces.end),
            _ => rest
                .char_indices()
                .skip(1)
                .find(|(_, c)| c.is_whitespace() || *c == '{')
                .map_or(rest.len(), |(at, _)| at),
        };
    }
}

/// Where a row's marks may begin: after `name =`, if it opens with that.
fn named(line: &str) -> usize {
    let start = line.len() - line.trim_start().len();
    let text = &line[start..];
    let sign = text.find(|c: char| c.is_whitespace() || c == '=');
    let rest = sign.and_then(|name| text[name..].trim_start().strip_prefix('='));
    rest.map_or(start, |rest| line.len() - rest.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `line` with each part that has an ink named by it: `m`, `v` or `c`.
    fn painted(line: &str) -> String {
        painted_in(line, 0)
    }

    /// The same in a text whose every row starts `edge` bytes in.
    fn painted_in(line: &str, edge: usize) -> String {
        let mut shown: Vec<char> = line
            .chars()
            .map(|c| if c.is_whitespace() { ' ' } else { '.' })
            .collect();
        for (at, kind) in colour(line, edge) {
            for letter in shown[at].iter_mut().filter(|letter| **letter == '.') {
                *letter = ['m', 'v', 'c'][usize::from(kind)];
            }
        }
        shown.into_iter().collect()
    }

    #[test]
    fn each_word_has_the_ink_of_its_kind() {
        for (line, kinds) in [
            ("x..x x(xx) /kick 1", "mmmm mmmmm ..... ."),
            ("x... in 4 /kick 1", "mmmm .. . ..... ."),
            ("x... -- a /b {c}", "mmmm cc c cc ccc"),
            ("-- x... /kick", "cc cccc ccccc"),
            ("hats = x.x.", ".... . mmmm"),
            ("hats x... swing 60", "mmmm mmmm ..... .."),
            ("  /tom {vel * 2} 1", "  .... vvvv v vv ."),
            ("x {bar % 2} x /a", "m mmmm m mm m .."),
            ("x {rand /a 1", "m mmmmm .. ."),
            ("x rand{ /a 1", "m mmmmm .. ."),
            ("x in 4 {bar} /a", "m .. . ..... .."),
            ("x chance {bar} /a {c}", "m ...... vvvvv .. vvv"),
            ("x chance {ba", "m ...... vvv"),
            ("control busy 70", "....... .... .."),
            ("in 8", ".. ."),
            ("c4 e4 surface.gain = 1", "mm mm ............ . ."),
            ("x abs /a", "m ... .."),
            ("x /a \"-- {b}\" 2", "m .. ... .... ."),
            ("x /a--b", "m ....."),
            ("x /a {b", "m .. vv"),
            ("", ""),
        ] {
            assert_eq!(painted(line), kinds, "{line:?}");
        }
    }

    /// Set in throughout, as one pasted from a guide may be, a text has the inks it has at the left.
    #[test]
    fn a_text_set_in_throughout_has_the_same_inks() {
        for line in [
            "x {bar % 2} x /a {c}",
            "x in 4 {bar} /a",
            "x chance {bar} /a {c}",
            "x {ba",
            "hats = x {1} x",
            "  /tom {vel * 2} 1",
            "x... -- a {c}",
        ] {
            for edge in ["  ", "\t"] {
                let wanted = format!("{}{}", " ".repeat(edge.len()), painted(line));
                let set_in = format!("{edge}{line}");
                assert_eq!(painted_in(&set_in, edge.len()), wanted, "{line:?}");
            }
        }
    }

    #[test]
    fn the_message_of_a_line_is_found() {
        for (line, message) in [
            ("x... /kick {a} -- b", Some("/kick {a} ")),
            ("x {bar / 2} chance {c} /a 1", Some("/a 1")),
            ("x... surface.gain = 1", Some("surface.gain = 1")),
            ("x... abs /a", Some("abs /a")),
            ("  surf", Some("surf")),
            ("x... chance {a", None),
            ("-- /a", None),
            ("x(xx) é", None),
            ("", None),
        ] {
            let found = super::message(line).map(|at| &line[at]);
            assert_eq!(found, message, "{line:?}");
        }
    }

    #[test]
    fn any_letters_at_all_can_be_coloured() {
        for line in [
            "é(ü{ö}) /å {ß} -- ø",
            "= x",
            "====",
            "{{}",
            "}}x",
            "\"",
            "\\\"",
            "(",
        ] {
            for (line, edge) in [(line.to_owned(), 0), (format!("  {line}"), 2)] {
                let mut end = 0;
                for (at, _) in colour(&line, edge) {
                    assert!(at.start >= end && at.end <= line.len(), "{line:?}: {at:?}");
                    assert!(line.get(at.clone()).is_some(), "{line:?}: {at:?}");
                    end = at.end;
                }
            }
        }
    }
}
