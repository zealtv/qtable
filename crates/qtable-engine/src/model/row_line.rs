//! A line of messages in a script's row, read by the parser a clip's message goes through, with the
//! row's own reads let in and each refusal told where it stands.
use super::*;
use std::ops::Range;

/// A control as a text names it, and where it is typed.
pub(crate) type PlacedRead = (Range<usize>, Reference);

/// One message or setter of a row.
pub(crate) struct RowLine {
    pub line: MessageLine,
    /// The control a setter writes, where it is typed in the line.
    pub target: Option<PlacedRead>,
    /// Each control it reads, the same way.
    pub controls: Vec<PlacedRead>,
    /// Each expression, where its text stands in the line.
    pub expressions: Vec<(Range<usize>, Expression)>,
    /// Its bare words, which go out as text, and whether each is spelled as a read, so was likely
    /// meant for one.
    pub bare: Vec<(Range<usize>, bool)>,
}

/// Why a line isn't read, and the part of it at fault.
pub(crate) struct Misread {
    pub at: Range<usize>,
    pub said: String,
}

/// Read `text`, a message or a setter with nothing round it, for a row whose marks say `row`.
pub(crate) fn read_row_line(text: &str, row: RowReads) -> Result<RowLine, Misread> {
    let setter = super::setter::is_setter(text);
    let spots = if setter {
        setter_spots(text)
    } else {
        brace_spots(text)
    };
    let line =
        super::message_block::parse_line(text, Some(row)).map_err(|ModelError(said)| Misread {
            at: fault(text, &spots, &said, row),
            said,
        })?;
    let mut read = RowLine {
        target: None,
        controls: Vec::new(),
        expressions: Vec::new(),
        bare: if setter { Vec::new() } else { bare_words(text) },
        line,
    };
    let held: Vec<Expression> = match &read.line {
        MessageLine::Message(message) => message.expressions().cloned().collect(),
        MessageLine::Setter(setter) => setter.expressions().cloned().collect(),
        MessageLine::Comment(_) => Vec::new(),
    };
    for (index, ((spot, _), expression)) in spots.into_iter().zip(held).enumerate() {
        let mut controls = controls_in(&expression, spot.start).into_iter();
        if setter && index == 0 {
            read.target = controls.next();
        }
        read.controls.extend(controls);
        read.expressions.push((spot, expression));
    }
    Ok(read)
}

/// Read `text`, what a pair of braces holds outside any message, for a row whose marks say `row`.
/// The controls it names come with where each stands in it.
pub(crate) fn read_row_expression(
    text: &str,
    row: RowReads,
) -> Result<(Expression, Vec<PlacedRead>), Misread> {
    let whole = 0..text.len();
    let expression =
        Expression::parse_in_row(text, Place::Argument, row).map_err(|ModelError(said)| {
            Misread {
                at: narrowed(text, &whole, &said),
                said,
            }
        })?;
    let controls = controls_in(&expression, 0);
    Ok((expression, controls))
}

fn controls_in(expression: &Expression, from: usize) -> Vec<PlacedRead> {
    // It was read from the same text, so its reads are found in it.
    let placed = expression.placed_reads().unwrap_or_default();
    placed
        .into_iter()
        .map(|(at, read)| (from + at.start..from + at.end, read))
        .collect()
}

/// The words of a message after its address that stand outside quotes and braces.
fn bare_words(text: &str) -> Vec<(Range<usize>, bool)> {
    let mut words = Vec::new();
    let mut depth = 0usize;
    let mut start = None;
    let mut last = 0;
    let mut end = |start: &mut Option<usize>, at: usize| {
        if let Some(start) = start.take() {
            let word = &text[start..at];
            let of_row = RowRead::ALL.iter().any(|read| read.text() == word);
            words.push((
                start..at,
                of_row || super::expression::spelled_as_read(word),
            ));
        }
    };
    for (at, c) in super::message::unquoted(text) {
        // What was passed over was quoted.
        if at > last || matches!(c, '"' | '{' | '}') {
            start = None;
        }
        last = at + c.len_utf8();
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if depth > 0 || c == '"' => {}
            _ if c.is_whitespace() => end(&mut start, at),
            _ if text[..at].ends_with(char::is_whitespace) => start = Some(at),
            _ => {}
        }
    }
    end(&mut start, last);
    words
}

/// Where the text of each expression of the message `text` stands, in the order a message gives its
/// expressions, and which place it is read for.
fn brace_spots(text: &str) -> Vec<(Range<usize>, Place)> {
    let mut spots = Vec::new();
    let mut at = 0;
    let mut address = None;
    loop {
        let rest = &text[at..];
        let mut space = None;
        let mut open = None;
        for (index, c) in super::message::unquoted(rest) {
            if c == '{' {
                open = Some(at + index);
                break;
            }
            // `abs` stands before the address, which its first `/` opens.
            if c == '/' && address.is_none() {
                address = Some(at + index);
            }
            if c.is_whitespace() && address.is_some() {
                space.get_or_insert(at + index);
            }
        }
        let Some(open) = open else { return spots };
        let Some(length) = super::message::expression_end(&text[open + 1..]) else {
            return spots;
        };
        let in_address = space.is_none() && !matches!(spots.last(), Some((_, Place::Argument)));
        let place = if in_address {
            Place::Address
        } else {
            Place::Argument
        };
        spots.push((open + 1..open + 1 + length, place));
        at = open + 1 + length + 1;
    }
}

/// Where the two sides of `text` stand, where it is typed as a setter: what it writes, and what it gives it. One with
/// no sign yet is all left side.
pub(crate) fn setter_sides(text: &str) -> Option<(Range<usize>, Range<usize>)> {
    if !super::setter::is_setter(text) {
        return None;
    }
    let end = text.trim_end().len();
    Some(match &setter_spots(text)[..] {
        [(left, _), (right, _)] => (left.clone(), right.clone()),
        _ => (0..end, end..end),
    })
}

/// The two sides of a setter, as [`brace_spots`] gives a message's.
fn setter_spots(text: &str) -> Vec<(Range<usize>, Place)> {
    let Some((at, _)) = super::setter::assignment(text) else {
        return Vec::new();
    };
    let trimmed = |range: Range<usize>| {
        let side = &text[range.clone()];
        let start = range.start + side.len() - side.trim_start().len();
        start..start + side.trim().len()
    };
    vec![
        (trimmed(0..at.start), Place::Argument),
        (trimmed(at.end..text.len()), Place::Argument),
    ]
}

/// The part of `text` that `said` refuses: the first expression refused in those words, and in it the
/// read they open with; else all of it.
fn fault(text: &str, spots: &[(Range<usize>, Place)], said: &str, row: RowReads) -> Range<usize> {
    spots
        .iter()
        .find(|(at, place)| {
            Expression::parse_in_row(&text[at.clone()], *place, row)
                .is_err_and(|error| error.0 == said)
        })
        .map_or(0..text.trim_end().len(), |(at, _)| narrowed(text, at, said))
}

/// The read `said` opens with, where it stands in `within`; else all of `within`.
fn narrowed(text: &str, within: &Range<usize>, said: &str) -> Range<usize> {
    let read = said.split(' ').next().unwrap_or_default();
    let inside = &text[within.clone()];
    if read.contains('.')
        && let Some(at) = inside.find(read)
    {
        return within.start + at..within.start + at + read.len();
    }
    let lead = inside.len() - inside.trim_start().len();
    let start = within.start + lead;
    start..start + inside.trim().len()
}
