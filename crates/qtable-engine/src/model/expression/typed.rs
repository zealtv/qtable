//! The word at a place in an expression, for whoever tells what it is. Like `completion` it reads forward from where
//! the expression opens, and text that wouldn't parse yet is no matter.
use super::grammar::{Op, SCOPES, ends_run, ident_len, key_len, named_scope, number_len, read_len};
use super::*;
use std::ops::Range;

/// A word as it stands in an expression.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Typed {
    Name(&'static Name),
    /// A value of the track's Surface, or a variable, and the scope it is read by.
    Read(&'static Name, Reference),
    /// A sign of arithmetic.
    Sign,
    Quoted,
    /// A range, or a bare word: what a set holds.
    Set,
}

/// Whether `word` opens a read, now or kept for a later one.
pub(crate) fn opens_read(word: &str) -> bool {
    SCOPES.contains(&word)
}

/// The word at byte `column` of `line`, in the expression that opens at the start of `within`, and where it stands.
pub(crate) fn typed_at(
    line: &str,
    within: Range<usize>,
    column: usize,
) -> Option<(Range<usize>, Typed)> {
    let mut at = within.start;
    let mut depth = 0usize;
    while at <= column {
        let rest = line.get(at..within.end)?;
        let c = rest.chars().next()?;
        let length = match c {
            '{' | '}' => return None,
            '"' => {
                let length = quoted_len(rest);
                if at + length > column {
                    return Some((at..at + length, Typed::Quoted));
                }
                length
            }
            _ if ends_run(c) => {
                match c {
                    '(' => depth += 1,
                    ')' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                c.len_utf8()
            }
            _ => {
                let (length, typed) = piece(rest, depth > 0);
                if at + length > column {
                    return Some((at..at + length, typed?));
                }
                length
            }
        };
        at += length;
    }
    None
}

/// What stands at a cursor of the names an expression can hold.
pub(crate) enum AtCursor {
    Whole(Range<usize>, &'static Name),
    /// The first letters of one or more.
    Begun(Range<usize>),
}

/// The name that the cursor at byte `column` of `line` stands in or beside, in the expression that opens at `start`.
pub(crate) fn name_at(line: &str, start: usize, column: usize) -> Option<AtCursor> {
    let before = line.get(start..column)?;
    let passed = before.chars().next_back().map(|c| column - c.len_utf8());
    let typed = [Some(column), passed].map(|at| typed_at(line, start..line.len(), at?));
    for (at, typed) in typed.iter().flatten() {
        match typed {
            Typed::Name(name) | Typed::Read(name, _) => {
                return Some(AtCursor::Whole(at.clone(), name));
            }
            Typed::Quoted => return None,
            Typed::Sign | Typed::Set => {}
        }
    }
    let others = |c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.'));
    let from = before.rfind(others).map_or(start, |at| {
        start + at + before[at..].chars().next().map_or(0, char::len_utf8)
    });
    let after = &line[column..];
    let at = from..column + after.find(others).unwrap_or(after.len());
    let begun = !at.is_empty() && begins_a_name(&line[at.clone()]);
    begun.then_some(AtCursor::Begun(at))
}

fn begins_a_name(word: &str) -> bool {
    let mut names = NAMES.iter().chain(ROW_NAMES);
    names.any(|name| name.inserts.starts_with(word))
}

/// How long the quoted text `text` opens with is; all of it where it never closes.
fn quoted_len(text: &str) -> usize {
    let close = super::super::message::unquoted(text).next();
    close.map_or(text.len(), |(at, _)| at)
}

/// What `text` opens with, a letter at least, and what it is where there is more to say than that it is a value.
/// Within a call a bare word is one of a set; by itself one that spells a function is that function, its bracket to come.
fn piece(text: &str, in_call: bool) -> (usize, Option<Typed>) {
    let run = &text[..text.find(ends_run).unwrap_or(text.len())];
    if let Some((scope, surface, rest)) = named_scope(text) {
        let keys = key_len(rest);
        let length = text.len() - rest.len() + keys;
        return (length, read(scope, Some(&surface), &rest[..keys]));
    }
    if let Some(length) = read_len(run) {
        let typed = match Reference::after_scope(&run[..length]) {
            Some((scope, keys)) => read(scope, None, keys),
            None => {
                let mut names = NAMES.iter().chain(ROW_NAMES);
                let name = names.find(|name| name.inserts == &run[..length]);
                name.map(Typed::Name)
            }
        };
        return (length, typed);
    }
    if let Some(length) = number_len(run) {
        return match run[length..].strip_prefix("..") {
            Some(rest) => {
                let end = number_len(rest).unwrap_or(0);
                (length + 2 + end, Some(Typed::Set))
            }
            None => (length, None),
        };
    }
    let first = run.chars().next().map_or(1, char::len_utf8);
    if Op::of(run.as_bytes()[0]).is_some() {
        return (first, Some(Typed::Sign));
    }
    let word = ident_len(run);
    let called = text[word..].trim_start().starts_with('(');
    if word == run.len() && (called || !in_call) {
        let mut names = NAMES.iter().filter(|name| name.is_function());
        let name = names.find(|name| name.name() == run);
        if called || name.is_some() {
            return (word, name.map(Typed::Name));
        }
    }
    // A range's dots stand between two values; anything else is one bare word, whole.
    let length = if run.starts_with("..") { 2 } else { run.len() };
    (length, Some(Typed::Set))
}

fn read(scope: &'static str, surface: Option<&str>, keys: &str) -> Option<Typed> {
    let reference = Reference::parse(scope, surface, keys).ok()?;
    let inserts = match reference.is_variable() {
        true => "var.",
        false => "surface.",
    };
    let name = NAMES.iter().find(|name| name.inserts == inserts)?;
    Some(Typed::Read(name, reference))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The name the whole of `word` is told as, wherever in it is asked, in `text`.
    fn told(text: &str, word: &str) -> Option<String> {
        let start = text.find(word).unwrap();
        let all: Vec<_> = (start..start + word.len())
            .map(|column| typed_at(text, 0..text.len(), column))
            .collect();
        assert!(
            all.iter().all(|one| *one == all[0]),
            "{text}: {word}: {all:?}"
        );
        let (at, typed) = all[0].clone()?;
        assert_eq!(&text[at], word, "{text}");
        Some(match typed {
            Typed::Name(name) => name.form.to_owned(),
            Typed::Read(name, reference) => format!("{} {}", name.form, reference.text()),
            Typed::Sign => "sign".into(),
            Typed::Quoted => "quoted".into(),
            Typed::Set => "set".into(),
        })
    }

    #[test]
    fn a_name_is_found_wherever_it_stands_in_an_expression() {
        for (text, word, wanted) in [
            ("hit.n % 8", "hit.n", Some("hit.n")),
            ("2*pick(0..3)", "pick", Some("pick(set)")),
            ("-round( rand(0, 1.0) )", "rand", Some("rand(a, b)")),
            ("1 + ms (hit.length)", "ms", Some("ms(beats)")),
            ("1 + ms (hit.length)", "hit.length", Some("hit.length")),
            (
                "surface.pos.x*2",
                "surface.pos.x",
                Some("surface.key surface.pos.x"),
            ),
            (
                "1-surface(\"Layer B\").gain",
                "surface(\"Layer B\").gain",
                Some("surface.key surface(\"Layer B\").gain"),
            ),
            ("var.box", "var.box", Some("var.name var.box")),
            ("path.box", "path.box", Some("var.name path.box")),
            // Words that only look like names, and what is no name at all.
            ("pick(a, step-1)", "step-1", Some("set")),
            ("pick(\"rand(1)\")", "\"rand(1)\"", Some("quoted")),
            ("pick(0..1.5, b)", "0..1.5", Some("set")),
            ("2*pick(0..3)", "*", Some("sign")),
            ("hit.nothing", "hit.nothing", None),
            ("3 * 0.5", "0.5", None),
            ("nope(1)", "nope", None),
            ("é(ü)", "é", Some("set")),
            ("rand", "rand", Some("rand(a, b)")),
            ("1 + rand", "rand", Some("rand(a, b)")),
            ("pick(0..3) * rand", "rand", Some("rand(a, b)")),
            ("random", "random", Some("set")),
            ("pick(rand, b)", "rand", Some("set")),
        ] {
            assert_eq!(told(text, word).as_deref(), wanted, "{text}: {word}");
        }
        let bare = typed_at("pick(pick, step-1)", 0..18, 5);
        assert_eq!(bare, Some((5..9, Typed::Set)));
        // Half typed, or past the brace that closes it.
        assert!(typed_at("round(hit.n", 0..11, 7).is_some());
        assert!(typed_at("hit.n} hit.n", 0..12, 8).is_none());
        assert_eq!(typed_at("\"hit.n", 0..6, 3), Some((0..6, Typed::Quoted)));
    }
}
