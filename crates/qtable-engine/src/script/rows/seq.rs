//! A row's marks as steps: brackets, counts and named rows kept as they are typed, with what each
//! comes to once opened out.
use super::super::{MAX_DEEP, Spot};
use super::mark::{self, Drum, Mark, Piece, Sound, is_digits, is_drums};
use super::text::{Line, Word};
use super::{Halt, Names, unknown};
use crate::model::{RowReads, RowValue};
use std::sync::Arc;

/// Some steps: a row's, or a bracket's.
#[derive(Debug, Default)]
pub(super) struct Seq {
    pub(super) steps: Vec<Step>,
    /// The holds it opens with, which carry on what it ends on.
    pub(super) tie: u64,
    /// Whether a name stands anywhere in it, so swing goes to the named rows and not to its own steps.
    pub(super) names: bool,
    /// Its hits, and its steps with holds and rests, opened out.
    pub(super) hits: u64,
    pub(super) opened: u64,
    /// How many brackets and names stand inside each other in it.
    pub(super) deep: usize,
    /// Where each of its steps is typed, rests and holds among them: one for each step it counts.
    pub(super) places: Vec<Spot>,
    values: Option<Values>,
}

#[derive(Debug)]
pub(super) struct Step {
    pub(super) node: Node,
    /// Itself and the holds after it.
    pub(super) span: u64,
}

#[derive(Debug)]
pub(super) enum Node {
    Rest,
    Hit(Arc<Mark>),
    Group(Seq),
    Count(Box<Node>, u64),
    Ref {
        name: Arc<str>,
        seq: Arc<Seq>,
        spot: Spot,
    },
}

/// The numbers its marks send: how far they reach, and whether any is a Float.
#[derive(Clone, Copy, Debug)]
struct Values {
    low: f64,
    high: f64,
    floats: bool,
}

impl Values {
    fn with(self, other: Option<Self>) -> Self {
        other.map_or(self, |other| Self {
            low: self.low.min(other.low),
            high: self.high.max(other.high),
            floats: self.floats || other.floats,
        })
    }
}

/// What one node comes to, opened out.
struct Sum {
    hits: u64,
    opened: u64,
    deep: usize,
    named: bool,
    values: Option<Values>,
}

impl Node {
    fn sum(&self) -> Sum {
        let of = |seq: &Seq, named| Sum {
            hits: seq.hits,
            opened: seq.opened,
            deep: seq.deep + 1,
            named,
            values: seq.values,
        };
        let one = |hits, values| Sum {
            hits,
            opened: 1,
            deep: 0,
            named: false,
            values,
        };
        match self {
            Self::Rest => one(0, None),
            Self::Hit(mark) => one(
                1,
                match &mark.sound {
                    Sound::Number { value, whole } => Some(Values {
                        low: *value,
                        high: *value,
                        floats: !whole,
                    }),
                    Sound::Ramp(from, ramp) => Some(Values {
                        low: from.min(ramp.to),
                        high: from.max(ramp.to),
                        floats: true,
                    }),
                    _ => None,
                },
            ),
            Self::Group(seq) => of(seq, seq.names),
            Self::Ref { seq, .. } => of(seq, true),
            Self::Count(node, count) => {
                let one = node.sum();
                Sum {
                    hits: one.hits.saturating_mul(*count),
                    opened: one.opened.saturating_mul(*count),
                    ..one
                }
            }
        }
    }
}

impl Seq {
    fn push(&mut self, node: Node, place: Spot) {
        let sum = node.sum();
        self.hits = self.hits.saturating_add(sum.hits);
        self.opened = self.opened.saturating_add(sum.opened);
        self.deep = self.deep.max(sum.deep);
        self.names |= sum.named;
        self.values = sum.values.map(|own| own.with(self.values)).or(self.values);
        self.steps.push(Step { node, span: 1 });
        self.places.push(place);
    }

    /// What its marks let its messages read.
    pub(super) fn reads(&self) -> RowReads {
        let Some(Values { low, high, floats }) = self.values else {
            return RowReads::UNKNOWN;
        };
        let value = if floats {
            RowValue::Float(low, high)
        } else {
            RowValue::Whole(low as i32, high as i32)
        };
        RowReads {
            value,
            ..RowReads::UNKNOWN
        }
    }

    /// Every mark in it, in order, a counted one once.
    pub(super) fn each_mark(&self, visit: &mut dyn FnMut(&Arc<Mark>)) {
        for step in &self.steps {
            let mut node = &step.node;
            while let Node::Count(of, _) = node {
                node = of;
            }
            match node {
                Node::Hit(mark) => visit(mark),
                Node::Group(seq) => seq.each_mark(visit),
                Node::Ref { seq, .. } => seq.each_mark(visit),
                Node::Rest | Node::Count(..) => {}
            }
        }
    }
}

/// Reads the marks of one row, whose name is `own`.
pub(super) struct Marks<'r, 'a> {
    pub(super) line: &'r Line<'a>,
    pub(super) words: &'r [Word<'a>],
    pub(super) names: &'r Names<'a>,
    pub(super) own: Option<&'a str>,
}

impl<'a> Marks<'_, 'a> {
    /// The steps from word `at` on, as far as a bracket that closes or the row's words. `at` is left
    /// there.
    pub(super) fn steps(&self, at: &mut usize, depth: usize) -> Result<Seq, Halt> {
        let mut seq = Seq::default();
        while let Some(word) = self.words.get(*at) {
            let refuse = |said: String| Err(Halt::from(self.line.refuse(word.at.clone(), said)));
            let text = word.text;
            match Piece::of(text) {
                Piece::Close if depth == 0 => return refuse("this ) closes nothing".into()),
                Piece::Close => return Ok(seq),
                Piece::Keyword if depth == 0 => return Ok(seq),
                Piece::Keyword => return refuse(format!("{text} can't stand inside brackets")),
                Piece::Open => {
                    let close = self.bracket(*at, depth)?;
                    *at += 1;
                    let inside = self.steps(at, depth + 1)?;
                    debug_assert_eq!(*at, close);
                    seq.push(Node::Group(inside), self.line.spot(word.at.clone()));
                }
                Piece::Drums => self.drums(word, depth, &mut seq)?,
                Piece::Counted { of, count } => {
                    let counted = self.counted(word, of, count)?;
                    seq.push(counted, self.line.spot(word.at.clone()));
                }
                Piece::One => {
                    let one = self.one(text, word)?;
                    seq.push(one, self.line.spot(word.at.clone()));
                }
            }
            *at += 1;
        }
        Ok(seq)
    }

    /// Where the bracket that opens at `open` closes, or what is wrong with it.
    fn bracket(&self, open: usize, depth: usize) -> Result<usize, Halt> {
        let mut deep = 0usize;
        let closes = self.words[open..].iter().position(|word| {
            match word.text {
                "(" => deep += 1,
                ")" => deep -= 1,
                _ => {}
            }
            deep == 0
        });
        let first = &self.words[open].at;
        let refuse = |at, said: String| Err(Halt::from(self.line.refuse(at, said)));
        let Some(close) = closes.map(|after| open + after) else {
            return refuse(first.clone(), "this ( is never closed".into());
        };
        let end = self.words[close].at.end;
        if close == open + 1 {
            return refuse(first.start..end, "nothing between these brackets".into());
        }
        if depth == MAX_DEEP {
            return refuse(first.clone(), too_deep());
        }
        if let Some(next) = self.words.get(close + 1)
            && next.at.start == end
            && next.text.starts_with('*')
        {
            let said = "a bracket can't take a count: name the row, and count the name";
            return refuse(first.start..next.at.end, said.into());
        }
        Ok(close)
    }

    /// A word of drum marks, each a step.
    fn drums(&self, word: &Word, depth: usize, seq: &mut Seq) -> Result<(), Halt> {
        for (index, c) in word.text.char_indices() {
            let at = word.at.start + index..word.at.start + index + 1;
            if c == '_' {
                match seq.steps.last_mut() {
                    Some(step) => step.span += 1,
                    None if depth == 0 => seq.tie += 1,
                    None => {
                        let said = "nothing before this _ to hold: it can't start a bracket";
                        return Err(self.line.refuse(at, said).into());
                    }
                }
                seq.opened = seq.opened.saturating_add(1);
                seq.places.push(self.line.spot(at));
                continue;
            }
            let spot = self.line.spot(at);
            let node = match Drum::of(c).and_then(Drum::sound) {
                Some(sound) => Node::Hit(Arc::new(Mark {
                    word: c.to_string(),
                    spot,
                    sound,
                })),
                None => Node::Rest,
            };
            seq.push(node, spot);
        }
        Ok(())
    }

    /// `x*3`: one mark or name, so many times in its step.
    fn counted(&self, word: &Word, of: &str, count: &str) -> Result<Node, Halt> {
        let refuse = |said: &str| Err(Halt::from(self.line.refuse(word.at.clone(), said)));
        if count.contains('*') || of.is_empty() {
            return refuse("a count goes after one mark: x*3");
        }
        let node = match of {
            "." => return refuse("a rest can't take a count"),
            "_" => return refuse("a hold can't take a count"),
            _ if is_drums(of) => {
                let Some(sound) = of
                    .chars()
                    .next()
                    .filter(|_| of.len() == 1)
                    .and_then(Drum::of)
                    .and_then(Drum::sound)
                else {
                    return refuse("a count goes after one mark: x*3");
                };
                Node::Hit(Arc::new(Mark {
                    word: of.to_owned(),
                    spot: self.line.spot(word.at.clone()),
                    sound,
                }))
            }
            _ => self.one(of, word)?,
        };
        // Too many digits to hold are still too many steps, which the row is told.
        match count.parse().unwrap_or(u64::MAX) {
            times if is_digits(count) && times > 0 => Ok(Node::Count(Box::new(node), times)),
            _ => refuse("a count is a whole number from 1 up: x*7"),
        }
    }

    /// `text`, the one step `word` is, or the refusal it earns.
    fn one(&self, text: &str, word: &Word) -> Result<Node, Halt> {
        let refuse = |said: String| Err(Halt::from(self.line.refuse(word.at.clone(), said)));
        match mark::plain(text) {
            Err(said) => return refuse(said),
            Ok(Some(sound)) => {
                if let Sound::Notes { pitch, .. } = &sound
                    && let Some(octave) = pitch.octave
                {
                    if !mark::OCTAVES.contains(&octave) {
                        return refuse(format!("{text}: an octave runs from -2 to 8"));
                    }
                    let notes = sound.notes(octave).unwrap_or_default();
                    if let Some(said) = mark::out_of_range(&notes, text) {
                        return refuse(said);
                    }
                }
                return Ok(Node::Hit(Arc::new(Mark {
                    word: text.to_owned(),
                    spot: self.line.spot(word.at.clone()),
                    sound,
                })));
            }
            Ok(None) => {}
        }
        if self.own == Some(text) {
            return refuse(format!("{text} can't stand inside itself"));
        }
        if let Some(given) = self.names.get(text) {
            let row = given.row.as_ref().ok_or(Halt::Skip)?;
            if row.seq.tie > 0 {
                return refuse(format!(
                    "nothing before the _ that starts {text} to hold: {text} can't stand inside a row"
                ));
            }
            return Ok(Node::Ref {
                name: row.name.clone(),
                seq: row.seq.clone(),
                spot: self.line.spot(word.at.clone()),
            });
        }
        Err(unknown::refusal(self.line, text, word, self.names).into())
    }
}

pub(super) fn too_deep() -> String {
    format!("brackets and names go {MAX_DEEP} deep at most")
}
