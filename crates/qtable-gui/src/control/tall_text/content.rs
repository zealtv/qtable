//! What the app keeps for each text being edited, and lends to the widget: the text, its caret and selection, how
//! far it is scrolled, and the steps that take it back. `held` holds it all.
use super::held::{Held, plain_ends, whole_letters};
use super::steps::Kind;
use iced::advanced::text::editor::{Cursor, Position};
use std::cell::{Ref, RefCell, RefMut};
use std::ops::Range;

/// A text being edited. Its methods take `&self`, as iced's `Content` does: the widget that edits it is made by
/// the app's view, which only reads.
pub(crate) struct TallText(RefCell<Held>);

impl TallText {
    pub(crate) fn new(text: &str) -> Self {
        Self(RefCell::new(Held::new(&plain_ends(text))))
    }

    pub(crate) fn text(&self) -> String {
        self.held().text()
    }

    /// The caret, and where the selection began if there is one; a column counts bytes.
    pub(crate) fn caret(&self) -> Cursor {
        self.held().caret()
    }

    /// Rises with every change of the text.
    pub(crate) fn revision(&self) -> u64 {
        self.held().revision
    }

    pub(crate) fn line(&self, at: usize) -> String {
        self.held().line(at).to_owned()
    }

    pub(crate) fn line_count(&self) -> usize {
        self.held().line_count()
    }

    /// Puts another text in place of this one, and drops every step. The caret stays as near as it can to where it
    /// was, and so does what is in sight.
    pub(crate) fn set_text(&self, text: &str) {
        let mut held = self.hold();
        let text = plain_ends(text);
        if held.text() != text {
            let (caret, top) = (held.caret().position, held.in_sight().start);
            held.start_over(&text);
            let line = caret.line.min(held.line_count() - 1);
            let column = whole_letters(held.line(line), caret.column);
            held.place(Cursor {
                position: Position { line, column },
                selection: None,
            });
            let now = held.in_sight().start;
            held.scroll(top as i32 - now as i32);
        }
        held.steps.settle();
    }

    /// Selects some bytes of a line, and scrolls to them.
    pub(crate) fn select(&self, line: usize, bytes: Range<usize>) {
        let mut held = self.hold();
        held.steps.close();
        let line = line.min(held.line_count() - 1);
        let [start, end] = [bytes.start, bytes.end].map(|byte| Position {
            line,
            column: whole_letters(held.line(line), byte),
        });
        held.select(&(start..end), &(start..end));
    }

    /// Puts `text` in place of whole lines, as one step, and keeps the caret where it is in them.
    pub(crate) fn replace_lines(&self, range: Range<usize>, text: &str) {
        self.hold()
            .edit(Kind::Whole, |held| held.replace_lines(range, text));
    }

    pub(crate) fn can_undo(&self) -> bool {
        self.held().steps.can_undo()
    }

    pub(crate) fn can_redo(&self) -> bool {
        self.held().steps.can_redo()
    }

    pub(crate) fn undo(&self) -> bool {
        self.hold().undo()
    }

    pub(crate) fn redo(&self) -> bool {
        self.hold().redo()
    }

    /// Drops every step: undo stops at the text as it is now.
    pub(crate) fn settle(&self) {
        self.hold().steps.settle();
    }

    /// The selected letters, for the clipboard.
    pub(crate) fn copy(&self) -> Option<String> {
        self.held().selected()
    }

    /// Takes out the selected letters, for the clipboard.
    pub(crate) fn cut(&self) -> Option<String> {
        let text = self.copy()?;
        self.hold().edit(Kind::Whole, |held| held.delete(None));
        Some(text)
    }

    /// Puts `text` in place of the selection, or at the caret.
    pub(crate) fn paste(&self, text: &str) {
        self.hold().edit(Kind::Whole, |held| held.insert(text));
    }

    /// Puts `text` in place of the bytes `at` of the caret's line, as one step. What was selected stays, and is so no
    /// more.
    pub(crate) fn put(&self, at: Range<usize>, text: &str) {
        let line = self.caret().position.line;
        if at.is_empty() && text.is_empty() {
            return self.select(line, at);
        }
        self.hold().edit(Kind::Whole, |held| {
            held.place(Cursor {
                position: Position {
                    line,
                    column: at.end,
                },
                selection: (!at.is_empty()).then_some(Position {
                    line,
                    column: at.start,
                }),
            });
            held.insert(text);
        });
    }

    /// Puts `text` on lines of its own under `line`, or in place of it where it is blank, and selects it, as one step.
    pub(crate) fn put_below(&self, line: usize, text: &str) {
        self.hold().edit(Kind::Whole, |held| {
            let blank = held.line(line).trim().is_empty();
            let own = held.line(line).to_owned();
            match blank {
                true => held.put_lines(line..line + 1, text),
                false => held.put_lines(line..line + 1, &format!("{own}\n{text}")),
            }
            let start = Position {
                line: line + usize::from(!blank),
                column: 0,
            };
            held.place(Cursor {
                position: held.caret().position,
                selection: Some(start),
            });
        });
    }

    pub(crate) fn select_all(&self) {
        let mut held = self.hold();
        held.steps.close();
        held.select_all();
    }

    pub(super) fn held(&self) -> Ref<'_, Held> {
        self.0.borrow()
    }

    pub(super) fn hold(&self) -> RefMut<'_, Held> {
        self.0.borrow_mut()
    }
}
