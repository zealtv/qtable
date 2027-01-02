//! Undo and redo in a page of text.
//!
//! A step is the lines an edit took out and those it put in. It is found by comparing the text with a copy from
//! before, from both ends, so every edit is a step without saying what it did, and none can be forgotten.
use super::held::Held;
use iced::advanced::text::editor::Cursor;
use std::ops::Range;
use std::time::{Duration, Instant};

/// Typing that stops for this long begins a new step.
const PAUSE: Duration = Duration::from_millis(700);

/// What an edit is. Those of one kind that follow each other are undone together, but for `Whole`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Typing,
    Deleting,
    /// A step of its own.
    Whole,
}

struct Step {
    /// The first line that changed.
    at: usize,
    /// The lines taken out, and those in their place. Neither is ever empty: a line next to them comes along.
    out: Vec<String>,
    put: Vec<String>,
    before: Cursor,
    after: Cursor,
    kind: Kind,
    when: Instant,
}

impl Step {
    /// Whether `next` goes on from this one.
    fn goes_on(&self, next: &Step) -> bool {
        self.kind == next.kind
            && self.kind != Kind::Whole
            && self.at == next.at
            && [self.put.len(), next.out.len(), next.put.len()] == [1, 1, 1]
            && self.after == next.before
            && next.when.saturating_duration_since(self.when) < PAUSE
    }
}

pub(super) struct Steps {
    /// The text as of the last step.
    lines: Vec<String>,
    done: Vec<Step>,
    undone: Vec<Step>,
    /// The next edit may join the last step: nothing else has happened since.
    open: bool,
}

impl Steps {
    pub(super) fn new(lines: Vec<String>) -> Self {
        Self {
            lines,
            done: vec![],
            undone: vec![],
            open: false,
        }
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// The next edit begins a step: the caret was moved, or the selection.
    pub(super) fn close(&mut self) {
        self.open = false;
    }

    /// Drops every step. What the text is now is where undo stops.
    pub(super) fn settle(&mut self) {
        self.done.clear();
        self.undone.clear();
        self.open = false;
    }

    /// Takes in an edit that left `count` lines, `line` giving each. Whether any of them is another than before.
    fn record<'a>(
        &mut self,
        kind: Kind,
        [before, after]: [Cursor; 2],
        count: usize,
        line: impl Fn(usize) -> &'a str,
    ) -> bool {
        let had = self.lines.len();
        let least = had.min(count);
        let start = (0..least)
            .take_while(|at| self.lines[*at] == line(*at))
            .count();
        if start == had && had == count {
            return false;
        }
        let end = (1..=least - start)
            .take_while(|back| self.lines[had - back] == line(count - back))
            .count();
        let (mut out, mut put) = (start..had - end, start..count - end);
        if out.is_empty() || put.is_empty() {
            if start > 0 {
                (out.start, put.start) = (start - 1, start - 1);
            } else {
                (out.end, put.end) = (out.end + 1, put.end + 1);
            }
        }
        let at = out.start;
        let put: Vec<_> = put.map(|at| line(at).to_owned()).collect();
        let step = Step {
            at,
            out: self.lines.splice(out, put.iter().cloned()).collect(),
            put,
            before,
            after,
            kind,
            when: crate::gesture_clock::now(),
        };
        self.undone.clear();
        match self.done.last_mut() {
            Some(last) if self.open && last.goes_on(&step) => {
                last.put = step.put;
                last.after = step.after;
                last.when = step.when;
            }
            _ => self.done.push(step),
        }
        self.open = true;
        true
    }
}

impl Held {
    /// Makes an edit, and keeps how to take it back. One that leaves the text as it was is none.
    pub(super) fn edit(&mut self, kind: Kind, act: impl FnOnce(&mut Self)) {
        let (before, revision) = (self.caret(), self.revision);
        act(self);
        if self.revision == revision {
            return;
        }
        let carets = [before, self.caret()];
        let lines = &self.editor.buffer().lines;
        let changed = (self.steps).record(kind, carets, lines.len(), |at| lines[at].text());
        self.revision = revision + u64::from(changed);
    }

    /// Takes back the last step, and puts the caret and the selection where they were. Whether there was one.
    pub(super) fn undo(&mut self) -> bool {
        let Some(step) = self.steps.done.pop() else {
            return false;
        };
        self.turn(step.at..step.at + step.put.len(), &step.out, step.before);
        self.steps.undone.push(step);
        true
    }

    /// Makes the step last taken back again. Whether there was one.
    pub(super) fn redo(&mut self) -> bool {
        let Some(step) = self.steps.undone.pop() else {
            return false;
        };
        self.turn(step.at..step.at + step.out.len(), &step.put, step.after);
        self.steps.done.push(step);
        true
    }

    fn turn(&mut self, range: Range<usize>, lines: &[String], caret: Cursor) {
        self.put_lines(range.clone(), &lines.join("\n"));
        self.steps.lines.splice(range, lines.iter().cloned());
        self.steps.open = false;
        self.place(caret);
    }
}
