//! The script contract: what a text in a clip becomes when it is read, what it is handed as its clip
//! plays, and what it gives back. Rows, qtable's own notation ([`rows`]), are the first language to
//! fill it.
//!
//! **Reading** ([`read`]) gives a [`Program`]: the controls the text names, and each row's messages,
//! parsed once, all known without playing anything. Or it gives [`Mistake`]s, each with its place
//! and its fix in words, and then nothing of the text plays.
//!
//! **Playing** is a [`Script`], one for each launch, asked for one [`Stretch`] of beats after another.
//! It answers in beats since its voice's origin, through the [`Turn`] it is handed, which holds it to the
//! limits below. What it gives depends on the text, the controls and the launch's draws, and never on
//! how the stretches fall, so a host may ask in whatever lengths suit it.
//!
//! Like the generator contract beside it, this holds no thread and reads no clock, and names neither
//! the scheduler nor the engine: they import it, never the reverse (`tests/module_boundaries.rs`).
use crate::model::{BeatTime, MessageBlock, OscArgument, Reference};
use std::sync::Arc;

mod beats;
pub mod reference;
mod rows;
mod turn;
mod unlike;

pub use turn::{Charge, Emit, Hit, Outputs, Place, Ramp, Run, Stretch, Turn, What};
pub use unlike::Unlike;

/// The most steps one row may hold, once its counts, brackets and named rows are opened out.
pub const MAX_STEPS: u64 = 4096;
/// The most steps the rows of one text may hold between them, opened out the same way.
pub const MAX_STEPS_IN_TEXT: u64 = 16 * MAX_STEPS;
/// How deep brackets and named rows may stand inside each other.
pub const MAX_DEEP: usize = 16;
/// The most hits a row may ask for in one beat: one to a tick.
pub const MAX_HITS_A_BEAT: u64 = crate::model::TICKS_PER_BEAT;
/// The most lines a text may have: what an [`Emit`] can name.
pub const MAX_LINES: usize = u16::MAX as usize;
/// The most a script may emit in one stretch.
pub const MAX_EMITS: usize = 256;
/// The most arguments one message of a script may carry.
pub const MAX_ARGS: usize = 512;
/// The most messages and sets a second one clip's script may ask for, and how many it may save up.
pub const RATE: f64 = 1000.0;
pub const BURST: f64 = 256.0;

/// Read a text. Every mistake in it comes back, one to a line, in the order of the lines.
pub fn read(text: &str) -> Result<Arc<dyn Program>, Vec<Mistake>> {
    rows::read(text).map(|rows| -> Arc<dyn Program> { Arc::new(rows) })
}

/// Whether a message starts at the head of `text`, in a row: with its address, `abs`, or a control it sets.
pub fn starts_message(text: &str) -> bool {
    rows::starts_message(text)
}

/// Whether `word` ends a row's marks: a word of the notation, one kept for later, or `control`.
pub fn ends_marks(word: &str) -> bool {
    rows::ends_marks(word)
}

pub use rows::{RowBraces, row_braces};

/// A part of one line of a text: columns count from 1, a tab as one, both ends included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Spot {
    pub line: u16,
    pub from: u32,
    pub to: u32,
}

/// What is wrong at a place in a text, or only worth saying, in plain words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mistake {
    pub at: Spot,
    pub said: String,
}

/// Where a mark that plays stands in the text.
#[derive(Clone, Debug, PartialEq)]
pub struct Marked {
    pub at: Spot,
    /// The names it came through, and where each is used, outermost first.
    pub through: Vec<(Arc<str>, Spot)>,
}

/// A text as read: shared, and never changed.
pub trait Program: Send + Sync {
    /// Its `control` lines, in the order typed: what Add controls makes, and where defaults come from.
    fn controls(&self) -> &[ControlLine];
    /// Every control the text reads or sets, with a line or without, once for each way it spells one,
    /// in the order typed.
    fn reads(&self) -> &[Named];
    /// What is worth saying of a text that plays all the same.
    fn notices(&self) -> &[Mistake];
    /// The messages and setters of the row on line `number`, parsed once.
    fn line(&self, number: u16) -> Option<&MessageBlock>;
    /// Where the mark an [`Emit`] came from stands.
    fn mark(&self, line: u16, mark: u16) -> Option<Marked>;
    /// Where line `place` of that row's messages and setters stands, without its comment.
    fn message(&self, line: u16, place: usize) -> Option<Spot>;
    /// Where the steps stand that the rows have reached `at` after the beat they count from, rests and
    /// holds as much as marks, and the names they came through: each once. `bar` is as `start` has it.
    fn reached(&self, at: BeatTime, bar: BeatTime) -> Vec<Spot>;
    /// A launch, with memory of its own. `bar` is for a row with no `in`.
    fn start(&self, bar: BeatTime) -> Box<dyn Script>;
}

/// A script as one launch plays it. Pure but for `self`: no clock, no I/O. Stretches come in order,
/// end to start and never twice, each from empty to a second long; the first may begin part-way, where
/// its clip took over from another.
pub trait Script: Send {
    fn render(&mut self, turn: &mut Turn<'_>);
}

/// A control as a `control` line gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlLine {
    /// Its key, bare: `busy`.
    pub name: Box<str>,
    pub line: u16,
    pub kind: Kind,
}

/// What kind of control a `control` line gives, as the value written says, its default with it.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// `whole`: it holds and sends Ints, not Floats.
    Number {
        default: f64,
        range: (f64, f64),
        whole: bool,
    },
    Switch {
        default: bool,
    },
    /// All names or all numbers; the first is the default.
    List {
        options: Vec<OscArgument>,
    },
    Pad {
        default: (f64, f64),
        range: (f64, f64),
        whole: bool,
    },
}

impl ControlLine {
    /// What a read of it, or of its `field` (`x` or `y` of a pad), gives by default; None where it
    /// has no such argument.
    pub fn default(&self, field: Option<&str>) -> Option<OscArgument> {
        let number = |value: f64, whole: bool| {
            if whole {
                OscArgument::Int(value as i32)
            } else {
                OscArgument::Float(value as f32)
            }
        };
        match (&self.kind, field) {
            (Kind::Number { default, whole, .. }, None) => Some(number(*default, *whole)),
            (Kind::Switch { default }, None) => Some(OscArgument::Bool(*default)),
            (Kind::List { options }, None) => options.first().cloned(),
            (Kind::Pad { default, whole, .. }, Some("x")) => Some(number(default.0, *whole)),
            (Kind::Pad { default, whole, .. }, Some("y")) => Some(number(default.1, *whole)),
            _ => None,
        }
    }
}

/// A control as a text names it.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    /// As it is spelled: `surface.busy`, `surface.pos.x`, `surface("Layer B").busy`, `var.box`.
    pub name: Reference,
    /// Which of [`Program::controls`] gives it; None where none does.
    pub control: Option<u16>,
    pub read: bool,
    pub set: bool,
}
