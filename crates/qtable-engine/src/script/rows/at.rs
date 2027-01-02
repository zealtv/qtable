//! What stands at a place in a text, for whoever tells its words: the entry of the reference, and what the text knows
//! more of it.
//!
//! It reads afresh, a line at a time, by the functions the reader itself calls, and is asked only by a client: nothing
//! that plays goes through it. A text being typed seldom reads whole, so it asks nothing of the rest of a line, and
//! has no answer for a word it can't place. Whether that word is wrong is the reader's to say.
use super::control::{self, Controls};
use super::line::{LineForm, LineKind, MessageForm};
use super::mark::{Drum, Form, Piece};
use super::text::{self, Line, Word};
use super::words::{Kept, Keyword};
use crate::model::{AtCursor, Reference, Typed, name_at, setter_sides, typed_at, unquoted};
use crate::script::ControlLine;
use crate::script::reference::Entry;
use std::ops::Range;

/// What is told of a place in a text.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub entry: &'static Entry,
    /// The bytes of the line it stands at.
    pub at: Range<usize>,
    pub about: Option<About>,
}

/// What the text itself says of the word.
#[derive(Clone, Debug, PartialEq)]
pub enum About {
    /// It names a control, which a `control` line of the text may give.
    Control {
        reference: Reference,
        given: Option<ControlLine>,
    },
    /// It is the row that line `line` names, counted from 1.
    Row { name: String, line: u16 },
}

/// What the letter at `column` of `line` belongs to, both counted from 0, `column` in bytes: for a pointer. It is the
/// smallest thing around the letter that has an entry (decided 2027-01-02), and a call reaches to its closing bracket: so
/// `ms(1)`'s brackets and its number are `ms`'s, and only what no call holds is the braces'. A gap belongs to the
/// word before it, and one that opens a line to the line. A column inside a letter is that letter's. One past the end tells the line, whatever its last word is, or that
/// word where a line of its kind has no entry.
pub fn at(text: &str, line: usize, column: usize) -> Option<Found> {
    let place = Place::of(text, line)?;
    let column = place.raw.floor_char_boundary(column);
    let end = column == place.raw.len();
    if let Some(line) = end.then(|| place.line()).flatten() {
        return Some(line);
    }
    let gap = end || place.raw[column..].starts_with(char::is_whitespace);
    let word = gap.then(|| place.raw[..column].trim_end().char_indices().last());
    let column = word.flatten().map_or(column, |(letter, _)| letter);
    Some(place.at(column)?.0)
}

/// The same for a cursor, which stands between two letters: the word it is in, else the word or the call it has just
/// passed, else what holds it.
pub fn at_cursor(text: &str, line: usize, column: usize) -> Option<Found> {
    Place::of(text, line)?.at_cursor(column)
}

/// The same in `line`, a line of a message outside a script.
pub fn at_cursor_in_message(line: &str, column: usize) -> Option<Found> {
    Place::alone(line).at_cursor(column)
}

/// How a name goes in at a cursor's place in a line of a message outside a script.
pub fn room_in_message(line: &str, column: usize) -> Option<Room> {
    let place = Place::alone(line);
    Some(place.room(place.raw.floor_char_boundary(column))?.0)
}

/// What [`put`] does in `line`, a line of a message outside a script.
pub fn put_in_message(line: &str, column: usize, name: &str) -> Option<Put> {
    Place::alone(line).put(column, name)
}

/// The messages, setters and comments that `script` has, a line for each, without what rows alone take.
pub(in crate::script) fn messages_of(script: &str) -> String {
    let held = script.split('\n').filter_map(|line| {
        if line.starts_with("--") {
            return Some(line);
        }
        Some(&line[text::words(line, 0).1?..])
    });
    held.collect::<Vec<_>>().join("\n")
}

/// Braces in a row's line, before its message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowBraces {
    /// The bytes they stand at, both included; to the line's end where they never close.
    pub at: Range<usize>,
    pub closed: bool,
    /// Whether the row reads an expression there, as after `chance`. Any others are a mistake.
    pub read: bool,
}

/// The braces of `line`, one line of a script, outside its message and its comment, where every row of the script
/// starts `edge` bytes in.
pub fn row_braces(line: &str, edge: usize) -> Vec<RowBraces> {
    let held = text::without_comment(line);
    let set_in = |row: &str| row.starts_with(char::is_whitespace);
    if held.get(edge..).is_none_or(set_in) {
        return Vec::new();
    }
    let words = text::words(held, edge).0;
    let before = std::iter::once(None).chain(words.iter().map(Some));
    let braces = before.zip(&words).filter(|(_, word)| is_braces(word));
    let braces = braces.map(|(before, word)| RowBraces {
        at: word.at.clone(),
        closed: text::braces(word.text).is_some(),
        read: before.is_some_and(|word| takes_braces(Keyword::of(word.text))),
    });
    braces.collect()
}

impl RowBraces {
    /// Whether a cursor at the byte `column` stands between them.
    pub fn hold(&self, column: usize) -> bool {
        self.at.start < column && (column < self.at.end || !self.closed)
    }
}

fn is_braces(word: &Word) -> bool {
    word.text.starts_with('{')
}

fn takes_braces(keyword: Option<Keyword>) -> bool {
    matches!(keyword, Some(Keyword::Chance))
}

/// How an expression's name can go in at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    /// As it is: braces or a setter's sign stand before it.
    Bare,
    /// With braces of its own: the place is a message's, outside any.
    Braces,
}

/// How a name goes in at a cursor's place, counted as for [`at_cursor`]; None where a line takes none, as among the
/// marks of a row.
pub fn room(text: &str, line: usize, column: usize) -> Option<Room> {
    let place = Place::of(text, line)?;
    Some(place.room(place.raw.floor_char_boundary(column))?.0)
}

/// An edit of a line: `text` in place of the bytes `at`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Put {
    pub at: Range<usize>,
    pub text: String,
}

/// How what an entry inserts, `name`, goes in at a cursor's place: it completes the name begun there, or goes in the
/// place of the one that stands there. Where that is its own there is nothing to add. None where a line takes no name.
pub fn put(text: &str, line: usize, column: usize, name: &str) -> Option<Put> {
    Place::of(text, line)?.put(column, name)
}

/// The white space that every row of `text` opens with.
pub fn edge(text: &str) -> &str {
    let lines = text::lines(text).unwrap_or_default();
    lines.first().map_or("", |line| &line.text[..line.edge])
}

/// Where a new row goes in under `line` of a script: the line to put it after, counted from 0, and the white space it
/// opens with, as every row of the text does. A row ends with the lines set in under it, whatever blank lines and
/// comments stand among them.
pub fn below(text: &str, line: usize) -> (usize, &str) {
    let edge = edge(text);
    let mut last = line;
    for (at, below) in text.split('\n').enumerate().skip(line + 1) {
        let held = below.trim_start();
        if held.is_empty() {
            continue;
        }
        if below.len() - held.len() > edge.len() {
            last = at;
        } else if !held.starts_with("--") {
            break;
        }
    }
    (last, edge)
}

/// Whether what was found is the word asked about, the call that holds it, or the line it has a gap in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Is {
    Word,
    Call,
    Gap,
}

/// A line to be asked about.
struct Place<'a> {
    /// The line as typed, its comment too.
    raw: &'a str,
    lua: bool,
    /// It is a message's, and no script's.
    message: bool,
    /// The lines of the text that hold something.
    lines: Vec<Line<'a>>,
    /// Which of them it is; None for one that holds a comment alone, or nothing.
    own: Option<usize>,
}

type Answer = Option<(Found, Is)>;

fn answer(entry: Entry, at: Range<usize>, is: Is) -> Answer {
    with(entry.listed(), at, None, is)
}

fn with(entry: &'static Entry, at: Range<usize>, about: Option<About>, is: Is) -> Answer {
    Some((Found { entry, at, about }, is))
}

impl<'a> Place<'a> {
    fn of(text: &'a str, line: usize) -> Option<Self> {
        let raw = text.split('\n').nth(line)?;
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(first) = text::lua(text) {
            return (first == line).then(|| Self {
                raw,
                lua: true,
                message: false,
                lines: Vec::new(),
                own: None,
            });
        }
        let lines = text::lines(text).ok()?;
        let number = u16::try_from(line + 1).ok()?;
        let own = lines.binary_search_by_key(&number, |line| line.number).ok();
        Some(Self {
            raw,
            lua: false,
            message: false,
            lines,
            own,
        })
    }

    /// A line of a message outside a script.
    fn alone(raw: &'a str) -> Self {
        Self {
            raw,
            lua: false,
            message: true,
            lines: vec![text::alone(raw)],
            own: Some(0),
        }
    }

    /// The line itself, where its kind has an entry that isn't a word's.
    fn line(&self) -> Option<Found> {
        let line = &self.lines[self.own?];
        let (from, entry) = match LineKind::of(line) {
            LineKind::SetIn => (None, LineForm::SetIn.entry()),
            LineKind::Named { marks, .. } => (Some(line.edge + marks), LineForm::Row.entry()),
            LineKind::Kept { .. } | LineKind::Row | LineKind::Message => {
                (Some(line.edge), LineForm::Row.entry())
            }
            LineKind::Control | LineKind::Words | LineKind::Assigned(_) => return None,
        };
        let message = match from {
            Some(from) => text::words(line.text, from).1,
            None => Some(line.text.len() - line.text.trim_start().len()),
        };
        let sets = message.is_some_and(|start| setter_sides(&line.text[start..]).is_some());
        let entry = if sets {
            LineForm::Setter.entry()
        } else {
            entry
        };
        answer(entry, line.whole(), Is::Gap).map(|(found, _)| found)
    }

    fn at_cursor(&self, column: usize) -> Option<Found> {
        let column = self.raw.floor_char_boundary(column);
        let here = self.at(column);
        if matches!(here, Some((_, Is::Word))) {
            return here.map(|(found, _)| found);
        }
        let before = self.raw.get(..column).and_then(|text| text.chars().last());
        let passed = before.and_then(|c| self.at(column - c.len_utf8()));
        // Braces just passed, or open still, say more than the row they stand in.
        let braces = MessageForm::Braces.entry();
        let passed = passed.filter(|(found, is)| *is != Is::Gap || *found.entry == braces);
        passed.or(here).map(|(found, _)| found)
    }

    fn at(&self, column: usize) -> Answer {
        let whole = 0..self.raw.len();
        if self.lua {
            return answer(LineForm::Lua.entry(), whole, Is::Word);
        }
        if self.message {
            let line = &self.lines[0];
            let start = self.raw.len() - self.raw.trim_start().len();
            return match &self.raw[start..] {
                "" => None,
                text if text.starts_with("--") => {
                    answer(LineForm::Comment.entry(), whole, Is::Word)
                }
                _ => self.message(line, start, column, MessageForm::Path.entry()),
            };
        }
        let comment = text::without_comment(self.raw).len();
        if (comment..self.raw.len()).contains(&column) {
            return answer(LineForm::Comment.entry(), comment..whole.end, Is::Word);
        }
        let line = &self.lines[self.own?];
        match LineKind::of(line) {
            LineKind::SetIn => {
                let start = line.text.len() - line.text.trim_start().len();
                self.message(line, start, column, LineForm::SetIn.entry())
            }
            LineKind::Control => self.control(line),
            LineKind::Named { marks, .. } => {
                let marks = line.edge + marks;
                let named = line.edge..marks;
                if named.contains(&column) {
                    return answer(LineForm::Named.entry(), named, Is::Word);
                }
                self.row(line, marks, column)
            }
            LineKind::Kept { .. } | LineKind::Row | LineKind::Message => {
                self.row(line, line.edge, column)
            }
            LineKind::Words => {
                let found = self.row(line, line.edge, column);
                found.filter(|(_, is)| *is == Is::Word)
            }
            LineKind::Assigned(_) => None,
        }
    }

    fn put(&self, column: usize, name: &str) -> Option<Put> {
        let column = self.raw.floor_char_boundary(column);
        let (room, start) = self.room(column)?;
        let put = |at: Range<usize>, text: &str| {
            let text = text.to_owned();
            Some(Put { at, text })
        };
        if room == Room::Braces {
            return put(column..column, &format!("{{{name}"));
        }
        let called = |end: usize| self.raw[end..].trim_start().starts_with('(');
        // A bracket that stands there already isn't typed again.
        let in_place = |at: Range<usize>| {
            let open = name.find('(').filter(|_| called(at.end));
            put(at, &name[..open.unwrap_or(name.len())])
        };
        match name_at(self.raw, start, column) {
            Some(AtCursor::Whole(at, own)) if own.inserts == name => {
                if !own.is_function() || called(at.end) {
                    return put(column..column, "");
                }
                in_place(at)
            }
            Some(AtCursor::Begun(at)) if name.starts_with(&self.raw[at.clone()]) => in_place(at),
            // Before another's first letter it goes in, as around what stands there.
            Some(AtCursor::Whole(at, _) | AtCursor::Begun(at)) if at.start < column => in_place(at),
            _ => put(column..column, name),
        }
    }

    /// How a name goes in, and where the expression opens that it goes in.
    fn room(&self, column: usize) -> Option<(Room, usize)> {
        if self.message {
            let start = self.raw.len() - self.raw.trim_start().len();
            let comment = self.raw[start..].starts_with("--");
            return (!comment).then(|| Self::room_in_message(self.raw, start, column))?;
        }
        // To its comment, with the spaces after its last letter: a cursor stands there too.
        let held = text::without_comment(self.raw);
        if column > held.len() {
            return None;
        }
        let line = &self.lines[self.own?];
        let from = match LineKind::of(line) {
            LineKind::Control | LineKind::Assigned(_) => return None,
            LineKind::SetIn => {
                let start = line.text.len() - line.text.trim_start().len();
                return Self::room_in_message(held, start, column);
            }
            LineKind::Named { marks, .. } => line.edge + marks,
            LineKind::Kept { .. } | LineKind::Row | LineKind::Message | LineKind::Words => {
                line.edge
            }
        };
        let message = text::words(line.text, from).1;
        // A word's value, as in `chance {…}`.
        let braces = row_braces(line.text, line.edge);
        let within = |braces: &&RowBraces| braces.hold(column);
        if let Some(braces) = braces.iter().find(within) {
            return braces.read.then_some((Room::Bare, braces.at.start + 1));
        }
        Self::room_in_message(held, message?, column)
    }

    /// The same, in the message or setter that starts at `start`.
    fn room_in_message(line: &str, start: usize, column: usize) -> Option<(Room, usize)> {
        let text = &line[start..];
        let at = column.checked_sub(start).filter(|at| *at > 0)?;
        if let Some((target, value)) = setter_sides(text) {
            let sign = text[target.end..value.start].trim_end().len();
            let from = target.end + sign;
            return (sign > 0 && at >= from).then_some((Room::Bare, start + from));
        }
        Some(match text::open_braces(text, at) {
            Some(open) => (Room::Bare, start + open + 1),
            None => (Room::Braces, column),
        })
    }

    /// A `control` line, told whole by the kind it gives.
    fn control(&self, line: &Line) -> Answer {
        let typed = control::typed(line);
        let about = typed.key.map(|key| {
            let key = crate::model::EntryKey(key.to_owned());
            self.about(Reference::new(key, None))
        });
        with(typed.form.entry().listed(), line.whole(), about, Is::Word)
    }

    /// What the text says of the control `reference` names.
    fn about(&self, reference: Reference) -> About {
        let named = |line: &&Line| {
            super::is_control(line) && control::typed(line).key == Some(&*reference.parameter.0)
        };
        let given = self.lines.iter().find(named).and_then(|line| {
            let mut controls = Controls::default();
            controls.read(line).ok()?;
            controls.of(&reference).cloned()
        });
        About::Control { reference, given }
    }

    /// The marks from `from` on, then the words, then the message.
    fn row(&self, line: &Line, from: usize, column: usize) -> Answer {
        let (words, message) = text::words(line.text, from);
        if let Some(start) = message.filter(|start| *start <= column) {
            return self.message(line, start, column, LineForm::Row.entry());
        }
        let ends = |word: &Word| Keyword::of(word.text).is_some() || Kept::of(word.text).is_some();
        let marks = words.iter().position(ends).unwrap_or(words.len());
        if let Some(word) = words[..marks].iter().find(|word| word.at.contains(&column)) {
            return self.mark(line, word, column);
        }
        let mut at = marks;
        while let Some(word) = words.get(at) {
            at += 1;
            if let Some(kept) = Kept::of(word.text) {
                if word.at.contains(&column) {
                    return answer(kept.entry(), word.at.clone(), Is::Word);
                }
                continue;
            }
            let Some(keyword) = Keyword::of(word.text) else {
                if word.at.contains(&column) {
                    return is_braces(word).then(|| Self::misplaced(word))?;
                }
                continue;
            };
            let values = words[at..].iter().take(keyword.values());
            let values = values.take_while(|word| !ends(word)).count();
            let last = &words[at - 1 + values];
            at += values;
            let whole = word.at.start..last.at.end;
            if whole.contains(&column) {
                let braces = is_braces(last) && last.at.contains(&column);
                if braces && !takes_braces(Some(keyword)) {
                    return Self::misplaced(last);
                }
                let inside =
                    braces.then(|| self.typed(line, last.at.start + 1..line.text.len(), column));
                return inside
                    .flatten()
                    .or_else(|| answer(keyword.entry(), whole, Is::Word));
            }
        }
        answer(LineForm::Row.entry(), line.whole(), Is::Gap)
    }

    /// Braces where no row takes them: what is told is where they go.
    fn misplaced(word: &Word) -> Answer {
        answer(MessageForm::Braces.entry(), word.at.clone(), Is::Word)
    }

    /// One word of a row's marks.
    fn mark(&self, line: &Line, word: &Word, column: usize) -> Answer {
        if is_braces(word) {
            return Self::misplaced(word);
        }
        let whole = word.at.clone();
        match Piece::of(word.text) {
            Piece::Open | Piece::Close => answer(Form::Bracket.entry(), whole, Is::Word),
            Piece::Keyword => None,
            Piece::Drums => {
                let drum = line.text[column..].chars().next().and_then(Drum::of)?;
                answer(drum.entry(), column..column + 1, Is::Word)
            }
            Piece::Counted { of, .. } => {
                let star = whole.start + of.len();
                if column >= star {
                    return answer(Form::Count.entry(), star..whole.end, Is::Word);
                }
                self.one(line, of, whole.start..star)
            }
            Piece::One => self.one(line, word.text, whole),
        }
    }

    /// One mark that stands alone, or the name of a row above.
    fn one(&self, line: &Line, text: &str, at: Range<usize>) -> Answer {
        let mut letters = text.chars();
        if let (Some(drum), None) = (letters.next().and_then(Drum::of), letters.next()) {
            return answer(drum.entry(), at, Is::Word);
        }
        if let Some(form) = Form::of(text) {
            return answer(form.entry(), at, Is::Word);
        }
        let above = self
            .lines
            .iter()
            .take_while(|above| above.number < line.number);
        let named = above
            .filter(
                |above| matches!(LineKind::of(above), LineKind::Named { name, .. } if name == text),
            )
            .map(|above| above.number)
            .next()?;
        let about = About::Row {
            name: text.to_owned(),
            line: named,
        };
        with(Form::Name.entry().listed(), at, Some(about), Is::Word)
    }

    /// The message or setter that starts at `start`. Its gaps tell `line_entry`, the line's own.
    fn message(&self, line: &Line, start: usize, column: usize, line_entry: Entry) -> Answer {
        if column < start {
            return answer(line_entry, line.whole(), Is::Gap);
        }
        let text = &line.text[start..];
        if let Some(sides) = setter_sides(text) {
            return self.setter(line, start, column, sides);
        }
        // A set-in line's address says that it is one more message; every other says what a message is.
        let address = match line_entry {
            entry if entry == LineForm::SetIn.entry() => entry,
            _ => MessageForm::Path.entry(),
        };
        let mut at = 0;
        let mut first = true;
        loop {
            let rest = &text[at..];
            at += rest.len() - rest.trim_start().len();
            let rest = &text[at..];
            let whole = start + at..start + at + part_len(rest);
            if rest.is_empty() || column < whole.start {
                // Past the end of a line whose braces are open still.
                if text::open_braces(text, column - start).is_some() {
                    return answer(MessageForm::Braces.entry(), line.whole(), Is::Gap);
                }
                return answer(line_entry, line.whole(), Is::Gap);
            }
            if !whole.contains(&column) {
                at = whole.end - start;
                first &= rest.starts_with("abs") && whole.len() == 3;
                continue;
            }
            if let Some(open) = text::open_braces(text, column - start) {
                let within = start + open + 1..whole.end;
                let typed = self.typed(line, within, column);
                return typed.or_else(|| answer(MessageForm::Braces.entry(), whole, Is::Gap));
            }
            return match line.text[column..].chars().next() {
                Some('{' | '}') => answer(MessageForm::Braces.entry(), whole, Is::Gap),
                _ if first && &line.text[whole.clone()] == "abs" => {
                    answer(MessageForm::Absolute.entry(), whole, Is::Word)
                }
                _ if first => answer(address, whole, Is::Word),
                _ if rest.starts_with('"') => answer(MessageForm::Quoted.entry(), whole, Is::Word),
                _ => answer(MessageForm::Values.entry(), whole, Is::Word),
            };
        }
    }

    /// A setter that starts at `start`, whose two sides stand at `target` and `value` from there.
    fn setter(
        &self,
        line: &Line,
        start: usize,
        column: usize,
        (target, value): (Range<usize>, Range<usize>),
    ) -> Answer {
        let whole = start..line.text.len();
        let setter = LineForm::Setter.entry();
        let target = start + target.start..start + target.end;
        let value = start + value.start..start + value.end;
        if target.contains(&column) {
            let typed = typed_at(line.text, target.clone(), column);
            let about = typed.and_then(|(_, typed)| match typed {
                Typed::Read(_, reference) => Some(self.about(reference)),
                _ => None,
            });
            return with(setter.listed(), target, about, Is::Word);
        }
        let between = &line.text[target.end..value.start];
        let sign = between.trim();
        let from = target.end + between.len() - between.trim_start().len();
        let sign_at = from..from + sign.len();
        if sign_at.contains(&column) && sign != "=" {
            return answer(MessageForm::Steps.entry(), sign_at, Is::Word);
        }
        match typed_at(line.text, value.clone(), column) {
            // One of a control's own choices, unless a function takes it.
            Some((at, Typed::Set)) if !line.text[value.start..at.start].contains('(') => {
                answer(setter, whole, Is::Gap)
            }
            _ => self
                .typed(line, value, column)
                .or_else(|| answer(setter, whole, Is::Gap)),
        }
    }

    /// The word at `column`, in the expression `within` opens, or else the innermost call around it.
    fn typed(&self, line: &Line, within: Range<usize>, column: usize) -> Answer {
        let Some((at, typed)) = typed_at(line.text, within.clone(), column) else {
            return Self::call(line, within, column);
        };
        let form = match typed {
            Typed::Name(name) => return with(Entry::of(name), at, None, Is::Word),
            Typed::Read(name, reference) => {
                let about = self.about(reference);
                return with(Entry::of(name), at, Some(about), Is::Word);
            }
            Typed::Sign => MessageForm::Arithmetic,
            Typed::Quoted => MessageForm::Quoted,
            Typed::Set => MessageForm::Set,
        };
        answer(form.entry(), at, Is::Word)
    }

    /// The innermost function whose brackets hold the letter at `column`, or are it. Brackets that only group are passed
    /// over.
    fn call(line: &Line, within: Range<usize>, column: usize) -> Answer {
        let text = line.text.get(within.clone())?;
        let mut open = Vec::new();
        for (at, letter) in unquoted(text) {
            let at = within.start + at;
            match letter {
                _ if at > column => break,
                '(' => open.push(at),
                ')' if at < column => drop(open.pop()),
                _ => {}
            }
        }
        open.into_iter().rev().find_map(|bracket| {
            let before = line.text[within.start..bracket].trim_end();
            let (last, _) = before.char_indices().last()?;
            match typed_at(line.text, within.clone(), within.start + last)? {
                (at, Typed::Name(name)) if name.is_function() => {
                    with(Entry::of(name), at, None, Is::Call)
                }
                _ => None,
            }
        })
    }
}

/// How long the part of a message is that `text` opens with: up to a space that no quotes and no braces hold.
fn part_len(text: &str) -> usize {
    let mut depth = 0usize;
    let ends = unquoted(text).find(|(_, c)| {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0 && c.is_whitespace()
    });
    ends.map_or(text.len(), |(at, _)| at)
}
