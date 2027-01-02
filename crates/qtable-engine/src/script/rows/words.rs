//! The words after a row's marks, or alone on a line for the rows below: `in`, `swing`, `chance`,
//! `key`, `over` and `octave`.
use super::super::beats::{Beats, Typed, typed};
use super::mark::{self, Key, OCTAVES, is_digits, is_drums, is_number, is_whole, note_head};
use super::text::{Line, Word, braces};
use super::{Halt, Named, Names, Over, unknown};
use crate::model::{Expression, FieldType, PlacedRead, RowReads, read_row_expression};
use std::ops::Range;
use std::sync::Arc;

listed! {
    /// The words of the notation that end a row's marks.
    Keyword {
        In = "in",
        Swing = "swing",
        Chance = "chance",
        Key = "key",
        Over = "over",
        Octave = "octave",
    }
}

listed! {
    /// Words kept for later.
    Kept { On = "on", After = "after", Voice = "voice" }
}

impl Keyword {
    /// How many words after it are its own.
    pub(super) fn values(self) -> usize {
        match self {
            Self::Key => 2,
            Self::In | Self::Swing | Self::Chance | Self::Over | Self::Octave => 1,
        }
    }
}

impl Kept {
    pub(super) fn refusal(self) -> String {
        format!("{} is kept for later, and does nothing yet", self.text())
    }
}

/// What a line's words say.
#[derive(Default)]
pub(super) struct Words {
    pub(super) length: Option<Beats>,
    pub(super) swing: Option<Beats>,
    pub(super) chance: Option<Share>,
    pub(super) key: Option<Key>,
    pub(super) over: Option<Over>,
    pub(super) octave: Option<i64>,
}

/// How often a row's hits play.
pub(super) enum Share {
    Percent(f64),
    Worked {
        expression: Box<Expression>,
        at: Range<usize>,
        /// The controls it reads, and where each stands in the line.
        controls: Vec<PlacedRead>,
    },
}

const IN: &str = "in wants a number of beats above 0: in 8, in 5/4";
const SWING: &str = "swing wants a share of a step, from 0 to under 1: swing 1/3";
const OCTAVE: &str = "octave wants a whole number from -2 to 8: octave 2";
const CHANCE: &str = "chance wants a percentage from 0 to 100, or a value in braces: chance 70, chance {surface.busy}";
const KEY: &str = "key wants a note and a scale: key d minor (major, minor, dorian, phrygian, lydian, mixolydian, locrian)";
const FINE: &str = "a length or a share goes to millionths at most: in 5/4";
/// The most names a refusal lists.
const LISTED: usize = 8;

/// Reads the words of one line.
pub(super) struct Reader<'r, 'a> {
    pub(super) line: &'r Line<'a>,
    pub(super) words: &'r [Word<'a>],
    pub(super) names: &'r Names<'a>,
    /// What the row's marks let its expressions read; None for words alone on a line.
    pub(super) row: Option<RowReads>,
}

impl<'a> Reader<'_, 'a> {
    /// The words from `at` to the end.
    pub(super) fn read(&self, mut at: usize) -> Result<Words, Halt> {
        let mut said = Words::default();
        let mut seen: Vec<Keyword> = Vec::new();
        while let Some(word) = self.words.get(at) {
            let text = word.text;
            let Some(keyword) = Keyword::of(text) else {
                return Err(self.stray(word).into());
            };
            if seen.contains(&keyword) {
                return self.refuse(word.at.clone(), format!("{} is here twice", keyword.text()));
            }
            seen.push(keyword);
            let value = self.value(at + 1);
            at += 1 + usize::from(value.is_some());
            let whole = word.at.start..value.unwrap_or(word).at.end;
            let wrong = |said: &str| Halt::from(self.line.refuse(whole.clone(), said));
            let number = || match value.map_or(Typed::Other, |value| typed(value.text)) {
                Typed::Number(number) => Ok(Some(number)),
                Typed::TooFine => Err(wrong(FINE)),
                Typed::Other => Ok(None),
            };
            match keyword {
                Keyword::In => match number()? {
                    Some(length) if length > Beats::ZERO => said.length = Some(length),
                    _ => return Err(wrong(IN)),
                },
                Keyword::Swing => match number()? {
                    Some(share) if share < Beats::ONE => said.swing = Some(share),
                    _ => return Err(wrong(SWING)),
                },
                Keyword::Octave => {
                    let octave = value
                        .filter(|value| is_whole(value.text))
                        .and_then(|value| value.text.parse().ok())
                        .filter(|octave| OCTAVES.contains(octave));
                    match octave {
                        Some(octave) => said.octave = Some(octave),
                        None => return Err(wrong(OCTAVE)),
                    }
                }
                Keyword::Chance => said.chance = Some(self.chance(value, whole)?),
                Keyword::Key => {
                    let scale = value.and_then(|_| self.value(at));
                    at += usize::from(scale.is_some());
                    said.key = Some(self.key(word, value, scale)?);
                }
                Keyword::Over => said.over = Some(self.over(value, whole)?),
            }
        }
        Ok(said)
    }

    fn refuse<T>(&self, at: Range<usize>, said: impl Into<String>) -> Result<T, Halt> {
        Err(self.line.refuse(at, said).into())
    }

    /// The word at `at`, unless it is one of the notation's own.
    fn value(&self, at: usize) -> Option<&Word<'a>> {
        self.words
            .get(at)
            .filter(|word| Keyword::of(word.text).is_none())
    }

    /// What is said of a word that isn't one of these.
    fn stray(&self, word: &Word) -> super::super::Mistake {
        let text = word.text;
        let counts = text
            .rsplit_once('*')
            .is_some_and(|(of, count)| !of.is_empty() && is_digits(count));
        let is_mark = is_drums(text)
            || text == "("
            || !matches!(mark::plain(text), Ok(None))
            || self.names.get(text).is_some()
            || counts;
        if is_mark && Kept::of(text).is_none() && !text.starts_with('{') {
            let said = format!(
                "\"{text}\" comes after the row's words: marks go first, then words, then the message"
            );
            return self.line.refuse(word.at.clone(), said);
        }
        unknown::refusal(self.line, text, word, self.names)
    }

    fn chance(&self, value: Option<&Word>, whole: Range<usize>) -> Result<Share, Halt> {
        let Some(row) = self.row else {
            let said = "chance belongs on a row, after its marks: x.x. chance 70 /hat 1";
            return self.refuse(whole, said);
        };
        let Some(value) = value else {
            return self.refuse(whole, CHANCE);
        };
        if value.text.starts_with('{') {
            if braces(value.text).is_none() {
                return self.refuse(whole, CHANCE);
            }
            let at = value.at.start + 1..value.at.end - 1;
            let (expression, controls) = read_row_expression(&self.line.text[at.clone()], row)
                .map_err(|misread| {
                    let wrong = at.start + misread.at.start..at.start + misread.at.end;
                    self.line.refuse(wrong, misread.said)
                })?;
            if !gives_number(expression.field_type()) {
                return self.refuse(whole, CHANCE);
            }
            let moved =
                |(spot, read): PlacedRead| (at.start + spot.start..at.start + spot.end, read);
            return Ok(Share::Worked {
                expression: Box::new(expression),
                controls: controls.into_iter().map(moved).collect(),
                at,
            });
        }
        match value.text.parse() {
            Ok(percent) if is_number(value.text) && (0.0..=100.0).contains(&percent) => {
                Ok(Share::Percent(percent))
            }
            _ => self.refuse(whole, CHANCE),
        }
    }

    fn key(&self, word: &Word, note: Option<&Word>, scale: Option<&Word>) -> Result<Key, Halt> {
        let name = scale
            .map(|scale| scale.text)
            .filter(|name| Key::is_scale(name));
        if let Some(note) = note
            && let Some((_, "")) = note_head(note.text, 'A'..='G')
        {
            let small = note.text[..1].to_ascii_lowercase() + &note.text[1..];
            let scale = name.unwrap_or("minor");
            let said = format!("a key's note is written small: key {small} {scale}");
            return self.refuse(note.at.clone(), said);
        }
        let key = note
            .zip(name)
            .and_then(|(note, name)| Key::new(note.text, name));
        let last = scale.or(note).unwrap_or(word);
        key.map_or_else(|| self.refuse(word.at.start..last.at.end, KEY), Ok)
    }

    fn over(&self, value: Option<&Word>, whole: Range<usize>) -> Result<Over, Halt> {
        if self.row.is_none() {
            let said =
                "over belongs on a row, after its marks: 1 . 1 5 over changes /bass {hit.note}";
            return self.refuse(whole, said);
        }
        let is_name = |text: &str| {
            text.starts_with(|c: char| c.is_ascii_alphabetic())
                && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        };
        let Some(value) = value.filter(|value| is_name(value.text)) else {
            let mut those = self.with_chords();
            if those.is_empty() {
                those = "none is named yet".into();
            }
            let said = format!("over wants the name of a row above that has chords: {those}");
            return self.refuse(whole, said);
        };
        let name = value.text;
        let Some(given) = self.names.get(name) else {
            let mut those = self.with_chords();
            if !those.is_empty() {
                those.insert_str(0, ": ");
            }
            return self.refuse(
                value.at.clone(),
                format!("no row above is named {name}{those}"),
            );
        };
        let Some(row) = &given.row else {
            return Ok(Over::Refused);
        };
        if row.chords.is_empty() {
            let said = format!("{name} has no chord names to count from");
            return self.refuse(value.at.clone(), said);
        }
        Ok(Over::Row(row.clone()))
    }

    /// The names of the rows above that have chords, as a refusal lists them.
    fn with_chords(&self) -> String {
        let has = |row: &&Arc<Named>| !row.chords.is_empty();
        let mut rows = self.names.rows().filter(has);
        let named: Vec<&str> = rows.by_ref().take(LISTED).map(|row| &*row.name).collect();
        let more = if rows.next().is_some() { ", …" } else { "" };
        named.join(", ") + more
    }
}

/// Whether an expression may be a percentage, as far as its type is known.
pub(super) fn gives_number(ty: Option<FieldType>) -> bool {
    matches!(ty, None | Some(FieldType::Int | FieldType::Float))
}
