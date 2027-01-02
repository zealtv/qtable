//! Rows, qtable's own notation for rhythm (decided 2026-12-31 and 2027-01-01): one line for each thing
//! that plays, its marks first, then words, then the message it sends. `x... x...  in 8  /kick 1`.
//!
//! A text is read in three goes, each in a module of its own. The lines, in order: what each row's
//! marks and words say ([`seq`], [`words`], [`control`]). Then the messages, which can only be read once
//! the marks have said what `hit.value` is ([`check`]). Then each row is laid out in one pass
//! ([`lay`]), and its marks are held against what its messages read. What plays is in [`play`].
//!
//! The first mistake on each line is told, and reading goes on at the next, so a pasted text shows all
//! its bad lines at once.
//!
//! Where each row stands at a beat, for whoever lights the text, is [`reach`]'s.
use super::beats::Beats;
use super::{MAX_HITS_A_BEAT, MAX_STEPS, MAX_STEPS_IN_TEXT, Mistake};
use control::Controls;
use line::LineKind;
use mark::{Key, Mark, Sound};
use seq::{Marks, Seq};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::Arc;
use text::{Line, Word};
use words::{Kept, Keyword, Share, Words};

/// An enum and the list of all of it, so that nothing can be left out of the list; with its spelling, one for each,
/// where it has one.
macro_rules! listed {
    ($(#[$about:meta])* $name:ident { $($(#[$each:meta])* $variant:ident),* $(,)? }) => {
        $(#[$about])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(super) enum $name {
            $($(#[$each])* $variant),*
        }
        impl $name {
            pub(super) const ALL: &[Self] = &[$(Self::$variant),*];
        }
    };
    ($(#[$about:meta])* $name:ident { $($variant:ident = $text:literal),* $(,)? }) => {
        listed! { $(#[$about])* $name { $($variant),* } }
        impl $name {
            /// The one that is spelled `text`.
            pub(super) fn of(text: &str) -> Option<Self> {
                match text {
                    $($text => Some(Self::$variant),)*
                    _ => None,
                }
            }
            pub(super) const fn text(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),*
                }
            }
        }
    };
}

mod at;
mod check;
mod control;
mod entries;
mod lay;
mod line;
mod mark;
mod play;
mod reach;
mod seq;
mod text;
mod unknown;
mod words;

pub(super) use at::messages_of;
pub use at::{
    About, Found, Put, Room, RowBraces, at, at_cursor, at_cursor_in_message, below, edge, put,
    put_in_message, room, room_in_message, row_braces,
};
pub(super) use entries::entries;
pub(super) use mark::{CHORD_NAMES, scales};
pub(super) use play::Rows;
pub(super) use text::starts_message;

/// The most messages and setters one row may have, as a block of a clip's.
const MAX_MESSAGES: usize = crate::model::MAX_MESSAGE_LINES;
/// The octave of a mark that says none, where no line above gives one.
const OCTAVE: i64 = 3;

/// Why a line went no further.
enum Halt {
    Said(Mistake),
    /// It uses a name whose own line was refused, which has been told.
    Skip,
}

impl From<Mistake> for Halt {
    fn from(mistake: Mistake) -> Self {
        Self::Said(mistake)
    }
}

/// A row that has a name, as the rows below use it.
struct Named {
    name: Arc<str>,
    seq: Arc<Seq>,
    length: Option<Beats>,
    swing: Beats,
    /// Each chord among its marks, once.
    chords: Vec<Arc<Mark>>,
}

struct Given {
    line: u16,
    /// None where its line was refused.
    row: Option<Arc<Named>>,
}

/// The names of a text.
#[derive(Default)]
struct Names<'a> {
    /// The line that gives each, known ahead, so a name used too early can be told where it is.
    lines: HashMap<&'a str, u16>,
    read: HashMap<&'a str, Given>,
    /// Those that were read, in order.
    rows: Vec<Arc<Named>>,
}

impl<'a> Names<'a> {
    fn ahead(lines: &[Line<'a>]) -> Self {
        let mut names = Self::default();
        for line in lines.iter().filter(|line| !line.indented) {
            let head = line.head();
            if let Some((name, _)) = text::naming(head)
                && text::assigned(head, false).is_none()
                && !text::starts_message(head)
            {
                names.lines.entry(name).or_insert(line.number);
            }
        }
        names
    }

    fn get(&self, name: &str) -> Option<&Given> {
        self.read.get(name)
    }

    fn given_below(&self, name: &str, line: u16) -> Option<u16> {
        self.lines.get(name).copied().filter(|below| *below > line)
    }

    fn rows(&self) -> impl Iterator<Item = &Arc<Named>> {
        self.rows.iter()
    }

    /// Take `name` as given by a line that isn't read yet, or won't be.
    fn give(&mut self, name: &'a str, line: u16) {
        self.read.entry(name).or_insert(Given { line, row: None });
    }
}

/// The row whose chords a row's numbers count from.
#[derive(Clone)]
enum Over {
    Row(Arc<Named>),
    /// The name was refused on its own line.
    Refused,
}

/// A row as its own line says it, before its messages are read.
struct Draft<'a> {
    line: u16,
    name: Option<&'a str>,
    /// Its messages and setters: which of the text's lines each is on, and where it starts.
    messages: Vec<(usize, usize)>,
    /// How many were typed, as far as it matters: at least 1 where any was, a refused one too, and one
    /// past the most where there were too many.
    typed: usize,
    /// None where its own line was refused.
    read: Option<Read>,
}

struct Read {
    /// Where its marks stand in the line.
    marks: Range<usize>,
    seq: Arc<Seq>,
    length: Option<Beats>,
    swing: Beats,
    octave: i64,
    chance: Option<Share>,
    key: Option<Key>,
    over: Option<Arc<Named>>,
    /// A `key` or an `over` it goes by was refused, so nothing is said of its numbers.
    unsure: bool,
}

/// What lines of words alone set for the rows below them.
struct Held {
    length: Option<Beats>,
    swing: Beats,
    key: Option<Key>,
    octave: i64,
    bad_key: bool,
    bad_over: bool,
}

/// The first mistake of each line.
#[derive(Default)]
struct Mistakes(BTreeMap<u16, Mistake>);

impl Mistakes {
    fn keep(&mut self, mistake: Mistake) {
        self.0.entry(mistake.at.line).or_insert(mistake);
    }
}

pub(super) fn read(text: &str) -> Result<Rows, Vec<Mistake>> {
    let lines = text::lines(text).map_err(|mistake| vec![mistake])?;
    let mut mistakes = Mistakes::default();
    let mut controls = Controls::default();
    for line in lines.iter().filter(|line| is_control(line)) {
        if let Err(mistake) = controls.read(line) {
            mistakes.keep(mistake);
        }
    }
    let mut reader = Reader {
        names: Names::ahead(&lines),
        lines: &lines,
        drafts: Vec::new(),
        open: false,
        steps: 0,
        held: Held {
            length: None,
            swing: Beats::ZERO,
            key: None,
            octave: OCTAVE,
            bad_key: false,
            bad_over: false,
        },
    };
    for index in 0..lines.len() {
        if let Err(Halt::Said(mistake)) = reader.line(index) {
            mistakes.keep(mistake);
        }
        if reader.steps > MAX_STEPS_IN_TEXT {
            break;
        }
    }
    check::finish(&lines, reader.drafts, controls, mistakes)
}

/// Whether `word` ends a row's marks, or opens a line that has none.
pub(super) fn ends_marks(word: &str) -> bool {
    Keyword::of(word).is_some() || Kept::of(word).is_some() || control::is_control(word)
}

fn is_control(line: &Line) -> bool {
    !line.indented && control::is_control(line.head())
}

/// Reads the lines in order.
struct Reader<'r, 'a> {
    lines: &'r [Line<'a>],
    names: Names<'a>,
    drafts: Vec<Draft<'a>>,
    /// Whether an indented line would belong to the last of `drafts`.
    open: bool,
    /// The steps of the rows so far, opened out.
    steps: u64,
    held: Held,
}

impl<'a> Reader<'_, 'a> {
    fn line(&mut self, index: usize) -> Result<(), Halt> {
        let line = &self.lines[index];
        let kind = LineKind::of(line);
        if let LineKind::SetIn = kind {
            return self.indented(index).map_err(Halt::from);
        }
        self.open = false;
        let (name, marks) = match kind {
            // Read above, or before any other line.
            LineKind::SetIn | LineKind::Control => return Ok(()),
            LineKind::Kept { word, at, name } => {
                if let Some(name) = name {
                    self.names.give(name, line.number);
                }
                return Err(line.refuse(at, word.refusal()).into());
            }
            LineKind::Message => {
                self.draft(line, None);
                return Err(no_marks(line, line.edge).into());
            }
            LineKind::Assigned(assigned) => {
                let end = line.edge + assigned.end;
                let said = assigned.fix(&line.text[end..]);
                return Err(line.refuse(line.edge..end, said).into());
            }
            LineKind::Words => {
                let (words, message) = text::words(line.text, line.edge);
                return self.alone(line, &words, message);
            }
            LineKind::Row => {
                let (words, message) = text::words(line.text, line.edge);
                self.draft(line, None);
                return self.row(index, None, &words, message);
            }
            LineKind::Named { name, marks } => (name, marks),
        };
        self.draft(line, Some(name));
        let at = line.edge..line.edge + name.len();
        if let Some(said) = mark::name_problem(name) {
            self.names.give(name, line.number);
            return Err(line.refuse(at, said).into());
        }
        if let Some(given) = self.names.get(name) {
            let said = format!("{name} is named already, on line {}", given.line);
            return Err(line.refuse(at, said).into());
        }
        // Given, and refused until the whole line reads.
        self.names.give(name, line.number);
        let (words, message) = text::words(line.text, line.edge + marks);
        if words.is_empty() && message.is_none() {
            return Err(line.refuse(line.whole(), wants_marks(name)).into());
        }
        self.row(index, Some(name), &words, message)
    }

    /// Open a row that indented lines may follow.
    fn draft(&mut self, line: &Line, name: Option<&'a str>) {
        self.open = true;
        self.drafts.push(Draft {
            line: line.number,
            name,
            messages: Vec::new(),
            typed: 0,
            read: None,
        });
    }

    /// A message or setter of the row above.
    fn indented(&mut self, index: usize) -> Result<(), Mistake> {
        let line = &self.lines[index];
        let start = line.text.len() - line.text.trim_start().len();
        let whole = start..line.text.len();
        let Some(row) = self.drafts.last_mut().filter(|_| self.open) else {
            let said =
                "an indented line is a message for the row above, and no row stands above this one";
            return Err(line.refuse(whole, said));
        };
        if row.typed > MAX_MESSAGES {
            // Told once, at the first too many.
            return Ok(());
        }
        // Even a line that isn't read shows that the row was meant to send something.
        row.typed = row.typed.max(1);
        let text = &line.text[start..];
        if !text::starts_message(text) {
            if let Some(assigned) = text::assigned(text, true)
                && (assigned.sign != "=" || is_value(text[assigned.end..].trim_start()))
            {
                let end = start + assigned.end;
                return Err(line.refuse(start..end, assigned.fix(&line.text[end..])));
            }
            let said =
                "an indented line is a message for the row above; a row starts at the left edge";
            return Err(line.refuse(whole, said));
        }
        row.typed = row.messages.len() + 1;
        if row.messages.len() == MAX_MESSAGES {
            return Err(line.refuse(
                whole,
                format!("a row takes {MAX_MESSAGES} messages at most"),
            ));
        }
        row.messages.push((index, start));
        Ok(())
    }

    /// Words alone on a line, for the rows below.
    fn alone(
        &mut self,
        line: &Line,
        words: &[Word<'a>],
        message: Option<usize>,
    ) -> Result<(), Halt> {
        let has = |text: &str| words.iter().any(|word| word.text == text);
        let reader = words::Reader {
            line,
            words,
            names: &self.names,
            row: None,
        };
        let said = reader.read(0).inspect_err(|_| {
            self.held.bad_key |= has("key");
            self.held.bad_over |= has("over");
        })?;
        if let Some(at) = message {
            self.draft(line, None);
            return Err(no_marks(line, at).into());
        }
        let held = &mut self.held;
        held.length = said.length.or(held.length);
        held.swing = said.swing.unwrap_or(held.swing);
        held.octave = said.octave.unwrap_or(held.octave);
        if said.key.is_some() {
            held.key = said.key;
            held.bad_key = false;
        }
        Ok(())
    }

    /// A row's marks, words and first message: the last of `drafts`, which it fills.
    fn row(
        &mut self,
        index: usize,
        name: Option<&'a str>,
        words: &[Word<'a>],
        message: Option<usize>,
    ) -> Result<(), Halt> {
        let line = &self.lines[index];
        let marks = Marks {
            line,
            words,
            names: &self.names,
            own: name,
        };
        let mut at = 0;
        let seq = marks.steps(&mut at, 0)?;
        if seq.steps.is_empty() {
            return Err(match (words.first(), message, name) {
                (Some(hold), ..) if seq.tie > 0 => {
                    let said = "nothing before this _ to hold: a row wants a mark as well";
                    line.refuse(hold.at.start..hold.at.start + 1, said)
                }
                (_, Some(message), _) => no_marks(line, message),
                (.., name) => line.refuse(line.whole(), wants_marks(name.unwrap_or("beat"))),
            }
            .into());
        }
        let typed = words[0].at.start..words[at - 1].at.end;
        let refuse = |said: String| Err(Halt::from(line.refuse(typed.clone(), said)));
        if seq.opened > MAX_STEPS {
            let count = seq.opened;
            return refuse(format!(
                "this row holds {count} steps, opened out; a row takes {MAX_STEPS} at most"
            ));
        }
        if seq.deep > super::MAX_DEEP {
            return refuse(seq::too_deep());
        }
        self.steps += seq.opened;
        if self.steps > MAX_STEPS_IN_TEXT {
            return refuse(format!(
                "with this row the text holds more than {MAX_STEPS_IN_TEXT} steps, opened out, the most it may"
            ));
        }
        let reader = words::Reader {
            line,
            words,
            names: &self.names,
            row: Some(seq.reads()),
        };
        let Words {
            length,
            swing,
            chance,
            key,
            over,
            octave,
        } = reader.read(at)?;
        let length = length.or(self.held.length);
        if let Some(length) = length
            && seq.hits as f64 > length.as_f64() * MAX_HITS_A_BEAT as f64
        {
            let count = (seq.hits as f64 / length.as_f64()).round();
            return refuse(format!(
                "this row asks for {count} hits a beat; a row takes {MAX_HITS_A_BEAT} at most"
            ));
        }
        let held = &self.held;
        let unsure = (key.is_none() && held.bad_key)
            || matches!(over, Some(Over::Refused))
            || (over.is_none() && held.bad_over);
        let swing = swing.unwrap_or(held.swing);
        let seq = Arc::new(seq);
        let read = Read {
            marks: typed.clone(),
            seq: seq.clone(),
            length,
            swing,
            octave: octave.unwrap_or(held.octave),
            chance,
            key: key.or_else(|| held.key.clone()),
            over: match over {
                Some(Over::Row(row)) => Some(row),
                _ => None,
            },
            unsure,
        };
        if let Some(name) = name {
            let mut chords: Vec<Arc<Mark>> = Vec::new();
            seq.each_mark(&mut |mark| {
                if matches!(mark.sound, Sound::Chord(_))
                    && !chords.iter().any(|known| known.sound == mark.sound)
                {
                    chords.push(mark.clone());
                }
            });
            let named = Arc::new(Named {
                name: name.into(),
                seq,
                length,
                swing,
                chords,
            });
            self.names.rows.push(named.clone());
            let line = line.number;
            self.names.read.insert(
                name,
                Given {
                    line,
                    row: Some(named),
                },
            );
        }
        if let Some(row) = self.drafts.last_mut() {
            row.read = Some(read);
            if let Some(at) = message {
                row.messages.push((index, at));
                row.typed = 1;
            }
        }
        Ok(())
    }
}

/// Whether what follows a bare name and its `=` looks like a value rather than a row's marks.
fn is_value(text: &str) -> bool {
    let word = text
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.')))
        .unwrap_or(text.len());
    text.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '"' | '-'))
        || (word > 0 && text[word..].starts_with(['(', '[']))
}

fn no_marks(line: &Line, message: usize) -> Mistake {
    let text = &line.text[message..];
    let said = format!("a message wants marks before it: x... {text}");
    line.refuse(message..line.text.len(), said)
}

fn wants_marks(name: &str) -> String {
    format!("{name} = wants its marks: {name} = x... x...")
}
