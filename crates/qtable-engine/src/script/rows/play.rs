//! Rows as they play: each row's pass, over and over from the launch, its hits given out in the order
//! of time, and at one beat the upper row first.
use super::super::beats::{Beats, Moment, pass_at};
use super::super::{
    ControlLine, Emit, Hit, MAX_EMITS, Marked, Mistake, Named, Program, Script, Spot, Stretch,
    Turn, What,
};
use super::control::type_of;
use super::lay::{Laid, Timeline};
use super::mark::{Key, LEVEL, Mark, Sound, Via, counted};
use super::reach;
use super::seq::Seq;
use crate::model::{BeatTime, Expression, MessageBlock, OscArgument, ReadValue, Reference};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;

/// The most marks looked at in one stretch, those a chance keeps silent among them: past it the rest
/// of the stretch is given up, so no text can hold up its host.
const MAX_LOOKED: usize = 16 * MAX_EMITS;
/// The `hit.note` of a mark that has none, which nothing in its row reads.
const NO_NOTE: i32 = -1;
/// The bar a launch goes by where it is told none.
const BAR: u64 = 4;

/// How often a row's marks play.
pub(super) enum Chance {
    Always,
    Percent(f64),
    /// Worked out for each, with where each control it reads stands among the text's.
    Worked {
        expression: Expression,
        reads: Vec<usize>,
    },
}

/// One pass of a row.
pub(super) struct Hits {
    all: Vec<Placed>,
    /// How many times one pass runs the row's messages.
    each: u64,
}

struct Placed {
    laid: Laid,
    /// The notes its mark says by itself, lowest first.
    notes: Box<[u8]>,
    /// How many times the pass has run the messages before it.
    before: u64,
}

impl Hits {
    pub(super) fn new(laid: Vec<Laid>, octave: i64) -> Self {
        let mut each = 0;
        let all = laid.into_iter().map(|laid| {
            let notes = laid.mark.sound.notes(octave).unwrap_or_default();
            // All of them were held to the range there is as the row was read.
            let notes: Box<[u8]> = notes
                .into_iter()
                .filter_map(|n| n.try_into().ok())
                .collect();
            let before = each;
            each += notes.len().max(1) as u64;
            Placed {
                laid,
                notes,
                before,
            }
        });
        let all = all.collect();
        Self { all, each }
    }
}

/// A row that plays.
pub(super) struct Row {
    pub(super) line: u16,
    /// None for a bar.
    pub(super) length: Option<Beats>,
    pub(super) octave: i64,
    pub(super) chance: Chance,
    pub(super) key: Option<Key>,
    pub(super) over: Option<Arc<Timeline>>,
    /// What tells its draws from another row's.
    pub(super) draws: u64,
    pub(super) block: MessageBlock,
    pub(super) hits: Hits,
    /// Its steps as they are typed.
    pub(super) steps: Arc<Seq>,
    /// A share of a step.
    pub(super) swing: Beats,
    /// Where each line of `block` stands.
    pub(super) places: Vec<Spot>,
}

/// A text in rows, as read.
pub(crate) struct Rows(Arc<Read>);

struct Read {
    rows: Vec<Row>,
    names: Vec<Named>,
    controls: Vec<ControlLine>,
    notices: Vec<Mistake>,
}

impl Rows {
    pub(super) fn new(
        rows: Vec<Row>,
        names: Vec<Named>,
        controls: Vec<ControlLine>,
        notices: Vec<Mistake>,
    ) -> Self {
        Self(Arc::new(Read {
            rows,
            names,
            controls,
            notices,
        }))
    }

    fn row(&self, line: u16) -> Option<&Row> {
        let rows = &self.0.rows;
        let index = rows.binary_search_by_key(&line, |row| row.line).ok()?;
        rows.get(index)
    }
}

impl Program for Rows {
    fn reads(&self) -> &[Named] {
        &self.0.names
    }

    fn controls(&self) -> &[ControlLine] {
        &self.0.controls
    }

    fn notices(&self) -> &[Mistake] {
        &self.0.notices
    }

    fn line(&self, number: u16) -> Option<&MessageBlock> {
        self.row(number).map(|row| &row.block)
    }

    fn mark(&self, line: u16, mark: u16) -> Option<Marked> {
        let laid = &self.row(line)?.hits.all.get(usize::from(mark))?.laid;
        let mut names = Vec::new();
        let mut via: Option<&Arc<Via>> = laid.via.as_ref();
        while let Some(name) = via {
            names.push((name.name.clone(), name.spot));
            via = name.outer.as_ref();
        }
        names.reverse();
        Some(Marked {
            at: laid.mark.spot,
            through: names,
        })
    }

    fn message(&self, line: u16, place: usize) -> Option<Spot> {
        self.row(line)?.places.get(place).copied()
    }

    fn reached(&self, at: BeatTime, bar: BeatTime) -> Vec<Spot> {
        reach::reached(&self.0.rows, at, bar_of(bar))
    }

    fn start(&self, bar: BeatTime) -> Box<dyn Script> {
        let bar = bar_of(bar);
        let read = self.0.clone();
        let heads: Vec<Head> = read
            .rows
            .iter()
            .map(|row| Head::new(row.length.unwrap_or(bar)))
            .collect();
        let due = heads
            .iter()
            .enumerate()
            .filter_map(|(row, head)| Some(Reverse((head.next(&read.rows[row])?, row))))
            .collect();
        Box::new(Playing {
            read,
            bar,
            heads,
            due,
        })
    }
}

/// A bar in beats; four where it is nothing, or nothing a row could be laid over.
fn bar_of(bar: BeatTime) -> Beats {
    Beats::from_ticks(bar)
        .filter(|bar| *bar > Beats::ZERO)
        .or_else(|| Beats::whole(BAR))
        .unwrap_or(Beats::ONE)
}

/// How far one row has got.
struct Head {
    length: Beats,
    pass: u64,
    mark: usize,
    /// The tick of its last mark, how many of its marks stand there, and how many times they run its
    /// messages.
    last: Option<(BeatTime, u32, u32)>,
}

impl Head {
    fn new(length: Beats) -> Self {
        Self {
            length,
            pass: 0,
            mark: 0,
            last: None,
        }
    }

    fn moment(&self, row: &Row) -> Option<Moment> {
        Some(Moment {
            pass: self.pass,
            part: row.hits.all.get(self.mark)?.laid.start,
            length: self.length,
        })
    }

    /// When its next mark falls; None for a row with none.
    fn next(&self, row: &Row) -> Option<BeatTime> {
        self.moment(row).map(Moment::ticks)
    }

    fn step(&mut self, row: &Row) {
        self.mark += 1;
        if self.mark == row.hits.all.len() {
            self.mark = 0;
            self.pass += 1;
        }
    }

    /// Go straight to its first mark at `to` or after, and say how many times its messages would have
    /// run on the way.
    fn skip(&mut self, row: &Row, to: BeatTime) -> u64 {
        let hits = &row.hits;
        let ran = |head: &Self| {
            let before = hits.all.get(head.mark).map_or(0, |hit| hit.before);
            head.pass.saturating_mul(hits.each).saturating_add(before)
        };
        let from = ran(self);
        // A mark carried over the loop, or rounded up, may stand in the pass before.
        self.pass = self.pass.max(pass_at(to, self.length).saturating_sub(1));
        loop {
            let (pass, length) = (self.pass, self.length);
            self.mark = hits.all.partition_point(|hit| {
                let part = hit.laid.start;
                Moment { pass, part, length }.ticks() < to
            });
            if self.mark < hits.all.len() || hits.all.is_empty() {
                break;
            }
            self.pass += 1;
        }
        ran(self).saturating_sub(from)
    }
}

/// Rows from one launch on.
struct Playing {
    read: Arc<Read>,
    bar: Beats,
    heads: Vec<Head>,
    /// Each row's next mark, the soonest first, and at one tick the upper row's.
    due: BinaryHeap<Reverse<(BeatTime, usize)>>,
}

impl Script for Playing {
    fn render(&mut self, turn: &mut Turn<'_>) {
        let Stretch { from, to, .. } = *turn.stretch();
        // Nothing stands before a stretch but at the first of a clip that took over part-way.
        self.pass_over(from);
        let mut looked = 0;
        while let Some(Reverse((at, index))) = self.due.peek().copied() {
            if at >= to {
                return;
            }
            if looked == MAX_LOOKED {
                break;
            }
            looked += 1;
            let (row, head) = (&self.read.rows[index], &mut self.heads[index]);
            self.due.pop();
            play(row, head, at, self.bar, turn);
            head.step(row);
            self.due
                .extend(head.next(row).map(|next| Reverse((next, index))));
        }
        let count = self.pass_over(to);
        turn.give_up(u32::try_from(count).unwrap_or(u32::MAX));
    }
}

impl Playing {
    /// Go past everything still due before `to`, and say how many times messages would have run.
    fn pass_over(&mut self, to: BeatTime) -> u64 {
        let mut count = 0u64;
        while let Some(Reverse((at, index))) = self.due.peek().copied() {
            if at >= to {
                break;
            }
            let (row, head) = (&self.read.rows[index], &mut self.heads[index]);
            self.due.pop();
            count = count.saturating_add(head.skip(row, to));
            self.due
                .extend(head.next(row).map(|next| Reverse((next, index))));
        }
        count
    }
}

/// A mark as it stands on one pass: what each of its notes says, or what it says once without any.
pub(super) struct Sounded<'a> {
    first: Hit,
    notes: &'a [u8],
    /// The note a number counts to, in place of `notes`.
    counted: Option<u8>,
}

impl Sounded<'_> {
    /// How many times it runs its row's messages.
    pub(super) fn times(&self) -> u32 {
        self.notes.len().max(1) as u32
    }

    /// The hit of one of those times.
    pub(super) fn hit(&self, index: u32) -> Hit {
        let note = self.counted.or(self.notes.get(index as usize).copied());
        Hit {
            n: self.first.n.saturating_add(index),
            tie: self.first.tie.saturating_add(index),
            note: note.map_or(NO_NOTE, i32::from),
            ..self.first
        }
    }
}

/// The mark `head` stands at, `tie` of its row's hits before it on the same tick.
fn sounded<'a>(row: &'a Row, head: &Head, tie: u32, bar: Beats) -> Option<Sounded<'a>> {
    let placed = row.hits.all.get(head.mark)?;
    let laid = &placed.laid;
    let sound = &laid.mark.sound;
    let counted = match sound {
        Sound::Number { value, whole: true } => counted_note(row, *value, head.moment(row)?, bar),
        _ => None,
    };
    let length = laid.span.times(head.length);
    let (value, ramp, level) = match sound {
        Sound::Number { value, .. } => (*value, None, LEVEL),
        Sound::Ramp(from, ramp) => (*from, Some(*ramp), LEVEL),
        Sound::Drum { level, .. } => (0.0, None, *level),
        Sound::Notes { .. } | Sound::Chord(_) => (0.0, None, LEVEL),
    };
    let before = head.pass.saturating_mul(row.hits.each);
    let before = before.saturating_add(placed.before);
    Some(Sounded {
        first: Hit {
            n: u32::try_from(before).unwrap_or(u32::MAX),
            tie,
            value,
            ramp,
            note: NO_NOTE,
            length: length.map_or_else(|| laid.span.as_f64() * head.length.as_f64(), Beats::as_f64),
            level,
        },
        notes: &placed.notes,
        counted,
    })
}

/// Play the mark `head` stands at, which falls at `at`, unless a chance keeps it silent.
fn play(row: &Row, head: &mut Head, at: BeatTime, bar: Beats, turn: &mut Turn<'_>) {
    let (marks, tie) = match head.last {
        Some((last, marks, ran)) if last == at => (marks, ran),
        _ => (0, 0),
    };
    let (Some(sounded), Some(placed)) = (sounded(row, head, tie, bar), row.hits.all.get(head.mark))
    else {
        return;
    };
    head.last = Some((at, marks + 1, tie.saturating_add(sounded.times())));
    let share = share(row, &placed.laid.mark.sound, turn, at, &sounded.hit(0));
    // A chance with no value now plays nothing, and what always plays isn't drawn for.
    let plays = share
        .is_some_and(|share| share >= 100.0 || turn.chance(row.draws, at, marks) * 100.0 < share);
    if !plays {
        return;
    }
    for index in 0..sounded.times() {
        turn.emit(Emit {
            at,
            line: row.line,
            // A row holds fewer marks than that.
            mark: u16::try_from(head.mark).unwrap_or(u16::MAX),
            hit: sounded.hit(index),
            what: What::Line,
        });
    }
}

/// How often a mark plays, in hundredths; None where its chance has no value now.
fn share(row: &Row, sound: &Sound, turn: &Turn<'_>, at: BeatTime, hit: &Hit) -> Option<f64> {
    let share = match &row.chance {
        Chance::Always => 100.0,
        Chance::Percent(percent) => *percent,
        Chance::Worked { expression, reads } => {
            let read = |reference: &Reference| {
                let index = expression
                    .references()
                    .iter()
                    .position(|own| own == reference)?;
                let value = turn.control(*reads.get(index)?)?.clone();
                Some(ReadValue {
                    ty: type_of(&value),
                    value: Some(value),
                })
            };
            match expression.evaluate_with(&turn.draw(at, hit), &read)? {
                OscArgument::Int(value) => f64::from(value),
                OscArgument::Float(value) => f64::from(value),
                _ => return None,
            }
        }
    };
    let half = matches!(sound, Sound::Drum { half: true, .. });
    Some(share.clamp(0.0, 100.0) * if half { 0.5 } else { 1.0 })
}

/// The note a number counts to at `moment`, in the chord that counts then or in the key.
fn counted_note(row: &Row, value: f64, moment: Moment, bar: Beats) -> Option<u8> {
    let chord: Option<&Arc<Mark>> = match &row.over {
        None => {
            row.key.as_ref()?;
            None
        }
        Some(over) => {
            let length = over.length.unwrap_or(bar);
            let reached = over
                .chords
                .partition_point(|(start, _)| moment.has_reached(*start, length));
            // Before the row's first chord, its last still counts.
            let index = reached.checked_sub(1).unwrap_or(over.chords.len() - 1);
            over.chords.get(index).map(|(_, mark)| mark)
        }
    };
    let chord = match chord.map(|mark| (&mark.sound, &mark.word)) {
        Some((Sound::Chord(chord), word)) => Some((chord, word.as_str())),
        _ => None,
    };
    let note = counted(value as i64, row.octave, row.key.as_ref(), chord).ok()?;
    u8::try_from(note).ok().filter(|note| *note <= 127)
}

#[cfg(test)]
#[path = "cases_tests.rs"]
mod cases_tests;
