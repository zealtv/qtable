//! What one word of a row's marks is where its spelling alone says so: drum marks, notes, chords,
//! voicings, numbers and ramps; and the notes, chords and keys they stand for.
use super::super::{Ramp, Spot};
use super::words::{Kept, Keyword};
use crate::model::opens_read;
use std::sync::Arc;

/// Words messages use beside those that open a read, and the one that makes a text Lua.
const MESSAGES: [&str; 4] = ["abs", "true", "false", "lua"];
pub(in crate::script) const CHORD_NAMES: &str =
    "m 7 m7 maj7 6 m6 9 m9 maj9 add9 sus2 sus4 dim dim7 m7b5 aug";
pub(super) const OCTAVES: std::ops::RangeInclusive<i64> = -2..=8;
/// How loud a mark is that doesn't say: 0.7, as an `x` is.
pub(super) const LEVEL: f64 = 0.7;

/// A chord's name, its notes in semitones above the root, and the number each answers to.
type Quality = (&'static str, &'static [u8], &'static [u8]);
const QUALITIES: [Quality; 17] = [
    ("", &[0, 4, 7], &[1, 3, 5]),
    ("m", &[0, 3, 7], &[1, 3, 5]),
    ("7", &[0, 4, 7, 10], &[1, 3, 5, 7]),
    ("m7", &[0, 3, 7, 10], &[1, 3, 5, 7]),
    ("maj7", &[0, 4, 7, 11], &[1, 3, 5, 7]),
    ("6", &[0, 4, 7, 9], &[1, 3, 5, 6]),
    ("m6", &[0, 3, 7, 9], &[1, 3, 5, 6]),
    ("9", &[0, 4, 7, 10, 14], &[1, 3, 5, 7, 2]),
    ("m9", &[0, 3, 7, 10, 14], &[1, 3, 5, 7, 2]),
    ("maj9", &[0, 4, 7, 11, 14], &[1, 3, 5, 7, 2]),
    ("add9", &[0, 4, 7, 14], &[1, 3, 5, 2]),
    ("sus2", &[0, 2, 7], &[1, 2, 5]),
    ("sus4", &[0, 5, 7], &[1, 4, 5]),
    ("dim", &[0, 3, 6], &[1, 3, 5]),
    ("dim7", &[0, 3, 6, 9], &[1, 3, 5, 7]),
    ("m7b5", &[0, 3, 6, 10], &[1, 3, 5, 7]),
    ("aug", &[0, 4, 8], &[1, 3, 5]),
];

const SCALES: [(&str, [i64; 7]); 7] = [
    ("major", [0, 2, 4, 5, 7, 9, 11]),
    ("minor", [0, 2, 3, 5, 7, 8, 10]),
    ("dorian", [0, 2, 3, 5, 7, 9, 10]),
    ("phrygian", [0, 1, 3, 5, 7, 8, 10]),
    ("lydian", [0, 2, 4, 6, 7, 9, 11]),
    ("mixolydian", [0, 2, 4, 5, 7, 9, 10]),
    ("locrian", [0, 1, 3, 5, 6, 8, 10]),
];

/// The names of the scales.
pub(in crate::script) fn scales() -> impl Iterator<Item = &'static str> {
    SCALES.iter().map(|(name, _)| *name)
}

/// A note of the octave, and the octave if it says one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pitch {
    /// Semitones above c: -1 for `cb`.
    pub(super) class: i64,
    pub(super) octave: Option<i64>,
}

#[derive(Debug, PartialEq)]
pub(super) struct Chord {
    class: i64,
    root: String,
    tones: &'static [u8],
    numbers: &'static [u8],
}

/// What one mark does.
#[derive(Debug, PartialEq)]
pub(super) enum Sound {
    /// `half` plays half the time: a `?`.
    Drum {
        level: f64,
        half: bool,
    },
    /// A note or a voicing, by the semitones of its voices above the first.
    Notes {
        pitch: Pitch,
        voices: Vec<i64>,
    },
    Chord(Chord),
    Number {
        value: f64,
        whole: bool,
    },
    /// From the first number.
    Ramp(f64, Ramp),
}

/// A mark as typed, and where.
#[derive(Debug)]
pub(super) struct Mark {
    pub(super) word: String,
    pub(super) spot: Spot,
    pub(super) sound: Sound,
}

/// A name a mark came through.
#[derive(Debug)]
pub(super) struct Via {
    pub(super) name: Arc<str>,
    pub(super) spot: Spot,
    pub(super) outer: Option<Arc<Via>>,
}

listed! {
    /// A mark of one letter, which runs together with others of its kind: each has its entry in the reference.
    Drum {
        Hit,
        Loud,
        Soft,
        /// A hit that plays half the time.
        Maybe,
        Rest,
        Hold,
    }
}

impl Drum {
    pub(super) fn of(mark: char) -> Option<Self> {
        Some(match mark {
            'x' => Self::Hit,
            'X' => Self::Loud,
            'o' => Self::Soft,
            '?' => Self::Maybe,
            '.' => Self::Rest,
            '_' => Self::Hold,
            _ => return None,
        })
    }

    /// The sound of one that hits; None for a rest or a hold.
    pub(super) fn sound(self) -> Option<Sound> {
        let (level, half) = match self {
            Self::Hit => (LEVEL, false),
            Self::Loud => (1.0, false),
            Self::Soft => (0.3, false),
            Self::Maybe => (LEVEL, true),
            Self::Rest | Self::Hold => return None,
        };
        Some(Sound::Drum { level, half })
    }
}

pub(super) fn is_drums(word: &str) -> bool {
    !word.is_empty() && word.chars().all(|c| Drum::of(c).is_some())
}

/// What one word among a row's marks is, before it is read: what the reader does with it, and what is told of it,
/// hang on this.
pub(super) enum Piece<'a> {
    Open,
    Close,
    Keyword,
    Drums,
    /// `x*3`, and every other word with a `*` in it.
    Counted {
        of: &'a str,
        count: &'a str,
    },
    /// Anything else: a mark that stands alone, or a name.
    One,
}

impl<'a> Piece<'a> {
    pub(super) fn of(word: &'a str) -> Self {
        match word {
            "(" => Self::Open,
            ")" => Self::Close,
            // No mark, whatever it holds.
            _ if word.starts_with('{') => Self::One,
            _ if Keyword::of(word).is_some() => Self::Keyword,
            _ if is_drums(word) => Self::Drums,
            _ => match word.split_once('*') {
                Some((of, count)) => Self::Counted { of, count },
                None => Self::One,
            },
        }
    }
}

listed! {
    /// What a step of a row can be written as beside the drum marks: each has its entry in the reference.
    Form {
        Note,
        Chord,
        Voicing,
        Number,
        Ramp,
        Smooth,
        Bracket,
        Count,
        Name,
    }
}

impl Form {
    /// What `word` is where its spelling alone says so.
    pub(super) fn of(word: &str) -> Option<Self> {
        Some(match plain(word).ok()?? {
            // `plain` leaves those out.
            Sound::Drum { .. } => return None,
            Sound::Notes { .. } if word.contains('.') => Self::Voicing,
            Sound::Notes { .. } => Self::Note,
            Sound::Chord(_) => Self::Chord,
            Sound::Number { .. } => Self::Number,
            Sound::Ramp(_, Ramp { smooth: false, .. }) => Self::Ramp,
            Sound::Ramp(_, Ramp { smooth: true, .. }) => Self::Smooth,
        })
    }
}

pub(super) fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|c| c.is_ascii_digit())
}

/// Digits, with a `-` in front if wanted.
pub(super) fn is_whole(text: &str) -> bool {
    is_digits(text.strip_prefix('-').unwrap_or(text))
}

/// Digits, with a point and more digits if wanted, and a `-` in front if wanted.
pub(super) fn is_number(text: &str) -> bool {
    match text.split_once('.') {
        Some((whole, part)) => is_whole(whole) && is_digits(part),
        None => is_whole(text),
    }
}

/// The note `word` opens with, its letter from `letters`, and what follows it.
pub(super) fn note_head(
    word: &str,
    letters: std::ops::RangeInclusive<char>,
) -> Option<(i64, &str)> {
    let letter = word.chars().next().filter(|c| letters.contains(c))?;
    let class = match letter.to_ascii_lowercase() {
        'c' => 0,
        'd' => 2,
        'e' => 4,
        'f' => 5,
        'g' => 7,
        'a' => 9,
        _ => 11,
    };
    Some(match word.as_bytes().get(1) {
        Some(b'#') => (class + 1, &word[2..]),
        Some(b'b') => (class - 1, &word[2..]),
        _ => (class, &word[1..]),
    })
}

/// The octave `text` is; None for none, and for no octave at all an error.
fn octave(text: &str) -> Result<Option<i64>, ()> {
    if text.is_empty() {
        return Ok(None);
    }
    if !is_whole(text) {
        return Err(());
    }
    // Too many digits for a number are still an octave there isn't.
    Ok(Some(text.parse().unwrap_or(i64::MAX)))
}

fn number(word: &str) -> Result<Sound, String> {
    let whole = !word.contains('.');
    if whole && word.parse::<i32>().is_err() {
        let size = if word.starts_with('-') {
            "small"
        } else {
            "large"
        };
        return Err(format!("{word} is too {size} for an Int; write {word}.0"));
    }
    match word.parse::<f64>() {
        Ok(value) if (value as f32).is_finite() => Ok(Sound::Number { value, whole }),
        _ => Err(format!("{word} is too large for a Float")),
    }
}

/// What `word` is, drum marks and names aside; None where its spelling says nothing, and an error
/// for a number nothing could send.
pub(super) fn plain(word: &str) -> Result<Option<Sound>, String> {
    if let Some((class, rest)) = note_head(word, 'a'..='g') {
        let (at, digits) = match rest.split_once('.') {
            Some((at, digits)) => (at, Some(digits)),
            None => (rest, None),
        };
        if let Ok(octave) = octave(at)
            && digits.is_none_or(|d| is_digits(d) && !d.contains('0'))
        {
            let mut voices = vec![0];
            for digit in digits.unwrap_or_default().bytes() {
                voices.push(voices[voices.len() - 1] + i64::from(digit - b'0'));
            }
            let pitch = Pitch { class, octave };
            return Ok(Some(Sound::Notes { pitch, voices }));
        }
        return Ok(None);
    }
    if let Some((class, name)) = note_head(word, 'A'..='G') {
        let quality = QUALITIES.iter().find(|(known, ..)| *known == name);
        return Ok(quality.map(|(_, tones, numbers)| {
            Sound::Chord(Chord {
                class,
                root: word[..word.len() - name.len()].to_owned(),
                tones,
                numbers,
            })
        }));
    }
    if is_number(word) {
        return number(word).map(Some);
    }
    let Some(at) = word.find(['>', '~']) else {
        return Ok(None);
    };
    let (from, to) = (&word[..at], &word[at + 1..]);
    if !is_number(from) || !is_number(to) {
        return Ok(None);
    }
    let end = |text: &str| match text.parse::<f64>() {
        Ok(value) if (value as f32).is_finite() => Ok(value),
        _ => Err(format!("{text} is too large for a Float")),
    };
    let from = end(from)?;
    Ok(Some(Sound::Ramp(
        from,
        Ramp {
            to: end(to)?,
            smooth: word.as_bytes()[at] == b'~',
        },
    )))
}

/// The number of `octave`'s c.
fn base(octave: i64) -> i64 {
    12 * (octave + 2)
}

impl Sound {
    /// The notes it sends, lowest first, in a row whose octave is `octave`, whether or not there are
    /// such notes; None for a mark that has none of its own.
    pub(super) fn notes(&self, octave: i64) -> Option<Vec<i64>> {
        match self {
            Self::Notes { pitch, voices } => {
                let root = base(pitch.octave.unwrap_or(octave)) + pitch.class;
                Some(voices.iter().map(|above| root + above).collect())
            }
            Self::Chord(chord) => {
                let root = base(octave) + chord.class;
                Some(
                    chord
                        .tones
                        .iter()
                        .map(|tone| root + i64::from(*tone))
                        .collect(),
                )
            }
            Self::Drum { .. } | Self::Number { .. } | Self::Ramp(..) => None,
        }
    }
}

/// What is said of notes there aren't; None where all are there. `mark` is how the mark reads.
pub(super) fn out_of_range(notes: &[i64], mark: &str) -> Option<String> {
    notes.iter().find_map(|note| match note {
        0..=127 => None,
        128.. => Some(format!("{mark} goes above the highest note, g8")),
        _ => Some(format!("{mark} goes below the lowest note, c-2")),
    })
}

/// A key to count numbers in.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Key {
    class: i64,
    scale: [i64; 7],
    name: String,
}

impl Key {
    /// `d` and `minor`; None where either isn't one.
    pub(super) fn new(note: &str, scale: &str) -> Option<Self> {
        let (class, "") = note_head(note, 'a'..='g')? else {
            return None;
        };
        let (_, steps) = SCALES.iter().find(|(name, _)| *name == scale)?;
        Some(Self {
            class,
            scale: *steps,
            name: format!("{note} {scale}"),
        })
    }

    pub(super) fn is_scale(name: &str) -> bool {
        SCALES.iter().any(|(known, _)| *known == name)
    }
}

/// The note the number `value` counts to, in a row whose octave is `octave`: in `key`, or from the
/// root of `chord` where there is one, or why it counts to none.
pub(super) fn counted(
    value: i64,
    octave: i64,
    key: Option<&Key>,
    chord: Option<(&Chord, &str)>,
) -> Result<i64, String> {
    let place = (value - 1).rem_euclid(7);
    let octaves = 12 * (value - 1).div_euclid(7);
    let Some((chord, chord_word)) = chord else {
        let key = key.ok_or_else(|| {
            format!("{value} has no note without a key or over: say a key on a line above, as in key d minor")
        })?;
        return Ok(base(octave) + key.class + key.scale[place as usize] + octaves);
    };
    let root = base(octave) + chord.class;
    if let Some(at) = chord
        .numbers
        .iter()
        .position(|n| i64::from(*n) == place + 1)
    {
        return Ok(root + i64::from(chord.tones[at]) % 12 + octaves);
    }
    let missing = format!("{value} isn't one of {chord_word}'s notes, and");
    let Some(key) = key else {
        return Err(format!(
            "{missing} there is no key to count in: say a key, as in key d minor"
        ));
    };
    let above_key = (chord.class - key.class).rem_euclid(12);
    let Some(from) = key.scale.iter().position(|step| *step == above_key) else {
        return Err(format!(
            "{missing} {} isn't in {}, so the key can't count it: write the note",
            chord.root, key.name
        ));
    };
    let to = from + place as usize;
    Ok(root + key.scale[to % 7] + 12 * (to / 7) as i64 - key.scale[from] + octaves)
}

/// Why `name` can't name a row; None where it can.
pub(super) fn name_problem(name: &str) -> Option<String> {
    let taken = |why: &str| Some(format!("{name} can't name a row: {why}"));
    if is_drums(name) {
        return taken("it reads as marks");
    }
    match plain(name) {
        Ok(Some(Sound::Notes { voices, .. })) if voices.len() == 1 => {
            return taken("it is a note");
        }
        Ok(Some(Sound::Chord(_))) => return taken("it is a chord"),
        _ => {}
    }
    if Keyword::of(name).is_some() || name == "control" {
        return taken("it is one of the notation's words");
    }
    if let Some(kept) = Kept::of(name) {
        return Some(kept.refusal());
    }
    if MESSAGES.contains(&name) || opens_read(name) {
        return taken("messages use it");
    }
    let letter = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if name.starts_with(|c: char| c.is_ascii_alphabetic()) && name.chars().all(letter) {
        return None;
    }
    let parts: Vec<&str> = name
        .split(|c| !letter(c))
        .filter(|part| !part.is_empty())
        .collect();
    let mut fixed = parts.join("_").trim_matches('_').to_owned();
    if fixed.is_empty() {
        fixed = "beat".to_owned();
    } else if !fixed.starts_with(|c: char| c.is_ascii_alphabetic())
        // Letters, digits and _ by now, so this asks only whether it is taken.
        || name_problem(&fixed).is_some()
    {
        fixed = format!("row_{fixed}");
    }
    Some(format!(
        "a name is letters, digits and _, starting with a letter: {fixed}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_name_is_offered_one_that_works() {
        for (name, fixed) in [
            ("9", "row_9"),
            ("my-beat", "my_beat"),
            ("é", "beat"),
            ("in-", "row_in"),
            ("d!", "row_d"),
            ("2nd", "row_2nd"),
        ] {
            let said = name_problem(name).unwrap();
            assert!(said.ends_with(&format!(": {fixed}")), "{name}: {said}");
            assert_eq!(name_problem(fixed), None, "{fixed}");
        }
    }
}
