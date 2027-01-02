//! What is said of a word that is no mark, no word of the notation and no name: the likeliest slip it
//! looks like, with the fix as something to type.
use super::super::Mistake;
use super::Names;
use super::mark::{CHORD_NAMES, is_digits, is_number, is_whole, note_head, plain};
use super::text::{Line, Word, assigned};
use super::words::Kept;
use crate::model::{NAMES, ROW_NAMES};

/// Digits after a point with nothing before it: `.5`, `-.5`.
fn is_pointed(text: &str) -> bool {
    text.strip_prefix('-')
        .unwrap_or(text)
        .strip_prefix('.')
        .is_some_and(is_digits)
}

/// `text` with a 0 before each point that has no digit there.
fn with_zeros(text: &str) -> String {
    let mut fixed = String::with_capacity(text.len() + 2);
    for c in text.chars() {
        if c == '.' && !fixed.ends_with(|c: char| c.is_ascii_digit()) {
            fixed.push('0');
        }
        fixed.push(c);
    }
    fixed
}

/// Whether what follows a capital looks like a chord's name in somebody's spelling.
fn is_chordish(name: &str) -> bool {
    const PIECES: [&str; 14] = [
        "min", "maj", "dim", "aug", "sus", "add", "mi", "ma", "m", "M", "-", "+", "°", "ø",
    ];
    // Whether the pieces reach each byte: `madd9` is m, add, 9 and not ma, dd9.
    let mut reached = vec![false; name.len() + 1];
    reached[0] = true;
    for at in 0..name.len() {
        if !reached[at] {
            continue;
        }
        let rest = &name[at..];
        for piece in PIECES {
            if rest.starts_with(piece) {
                reached[at + piece.len()] = true;
            }
        }
        let number = rest.strip_prefix(['#', 'b']).unwrap_or(rest);
        if number.starts_with(|c: char| c.is_ascii_digit()) {
            reached[at + rest.len() - number.len() + 1] = true;
        }
    }
    !name.is_empty() && reached[name.len()]
}

/// A note as far as its octave, and what follows its point.
fn voicing(text: &str) -> Option<(&str, &str)> {
    let (note, digits) = text.split_once('.')?;
    let (_, octave) = note_head(note, 'a'..='g')?;
    (octave.is_empty() || is_whole(octave)).then_some((note, digits))
}

/// The refusal `text`, all or part of `word`, earns.
pub(super) fn refusal(line: &Line, text: &str, word: &Word, names: &Names) -> Mistake {
    if let Some(assigned) = assigned(&line.text[word.at.start..], true)
        && slip(text, line, names).is_none()
    {
        let end = word.at.start + assigned.end;
        return line.refuse(word.at.start..end, assigned.fix(&line.text[end..]));
    }
    if let Some(mistake) = expression(line, text, word, names) {
        return mistake;
    }
    let said = slip(text, line, names).unwrap_or_else(|| {
        format!("\"{text}\" isn't a mark, a word of the notation or the name of a row above")
    });
    line.refuse(word.at.clone(), said)
}

/// An expression among a row's marks or words, in braces or without them, is told where it goes.
fn expression(line: &Line, text: &str, word: &Word, names: &Names) -> Option<Mistake> {
    let braces = word.text.starts_with('{');
    let named = || {
        let opens = line.text[word.at.end..].starts_with('{');
        let known = NAMES.iter().chain(ROW_NAMES);
        opens || known.into_iter().any(|name| name.name() == text)
    };
    if !braces && (names.given_below(text, line.number).is_some() || !named()) {
        return None;
    }
    // Braces that never close hold the rest of the line, and only the first of it is meant.
    let length = match super::text::braces(word.text) {
        None if braces => word.text.find(char::is_whitespace),
        _ => None,
    };
    let length = length.unwrap_or(word.text.len());
    let said = format!(
        "\"{}\": an expression goes in the message, in braces, or after chance: x.x. /hat {{rand(0, 1)}}",
        &word.text[..length]
    );
    Some(line.refuse(word.at.start..word.at.start + length, said))
}

fn slip(text: &str, line: &Line, names: &Names) -> Option<String> {
    if let Some(kept) = Kept::of(text) {
        return Some(kept.refusal());
    }
    if let Some(below) = names.given_below(text, line.number) {
        return Some(format!(
            "{text} is named on line {below}, below this row: name a row above where it is used"
        ));
    }
    let chord = note_head(text, 'A'..='G').map(|(_, rest)| rest);
    if let Some(rest) = chord {
        if text
            .split_once('/')
            .is_some_and(|(_, bass)| !bass.is_empty())
        {
            return Some(format!(
                "\"{text}\": a chord over another bass is written as a voicing, its lowest note first: e.534"
            ));
        }
        if is_whole(rest) {
            let small = text[..1].to_ascii_lowercase() + &text[1..];
            return Some(format!(
                "\"{text}\" isn't a chord; a note is written small: {small}"
            ));
        }
    }
    if let Some((from, to)) = text.split_once(['>', '~']) {
        if to.contains(['>', '~']) {
            return Some("one ramp to a step: 0>1 1>0".into());
        }
        let ends = [from, to];
        if ends.iter().any(|end| is_pointed(end))
            && ends.iter().all(|end| is_pointed(end) || is_number(end))
        {
            let fixed = with_zeros(text);
            return Some(format!("\"{text}\": a number starts with a digit: {fixed}"));
        }
        return Some("a ramp wants a number each side: 0>1".into());
    }
    if is_pointed(text) {
        let fixed = with_zeros(text);
        return Some(format!("\"{text}\": a number starts with a digit: {fixed}"));
    }
    let signs = |c: char| matches!(c, '#' | 'b');
    let (before, after) = (text.trim_start_matches(signs), text.trim_end_matches(signs));
    if (before.len() < text.len() && is_whole(before))
        || (after.len() < text.len() && is_whole(after))
    {
        return Some(format!(
            "\"{text}\": a number can't be raised or lowered: write the note"
        ));
    }
    if text.starts_with(|c| ('a'..='g').contains(&c)) {
        let octave = text[1..].trim_start_matches(signs);
        if text.len() - octave.len() > 2 && (octave.is_empty() || is_whole(octave)) {
            return Some(format!("\"{text}\": a note takes one # or b"));
        }
    }
    let is_mark = |text: &str| !matches!(plain(text), Ok(None));
    if text.contains('?') && is_mark(&text.replace('?', "")) {
        return Some(format!(
            "\"{text}\": ? is a mark of its own; to make a note come and go, give the row a chance"
        ));
    }
    let head = text.trim_end_matches(['.', '_']);
    if let Some(tail) = text[head.len()..].chars().next()
        && (is_mark(head) || names.get(head).is_some())
    {
        return Some(format!(
            "\"{text}\": only drum marks run together; put a space before the {tail}"
        ));
    }
    if let Some((note, digits)) = voicing(text) {
        if !is_digits(digits) {
            return Some(format!("a voicing wants its digits: {note}.754"));
        }
        let mut fixed = digits.replace('0', "");
        if fixed.is_empty() {
            fixed = "754".into();
        }
        return Some(format!(
            "each digit of a voicing is 1 to 9 semitones above the voice before: {note}.{fixed}"
        ));
    }
    if chord.is_some_and(is_chordish) {
        return Some(format!(
            "\"{text}\" isn't a chord qtable reads, or the name of a row above; the chords: {CHORD_NAMES}"
        ));
    }
    let odd = |c: char| !(c.is_ascii_alphanumeric() || c == '_');
    (text.starts_with(['x', 'X', 'o', '?', '.', '_']) && text.contains(odd))
        .then(|| format!("\"{text}\": drum marks run together only with each other"))
}
