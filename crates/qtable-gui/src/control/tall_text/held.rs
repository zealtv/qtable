//! What a page of text holds from one frame to the next.
//!
//! The text is iced's own editor, the one under its `text_editor` widget, which keeps the text, moves the caret
//! and shapes the letters. Three of its methods panic on a line that isn't laid out yet, so `perform` here lays
//! the text out after every change, and nothing asks the editor itself where the caret or the selection stands:
//! `x_of` and `y_of` read that from the letters (read in iced_graphics 0.14, 2027-01-01).
//!
//! A selection is always one from a letter to a letter. cosmic-text's own "by word" and "by line" selections
//! say of themselves only where they were begun, which an undo couldn't put back.
use super::colour::Painter;
use super::steps::Steps;
use crate::style::detail::{TALL_TEXT_ROW, TALL_TEXT_SIZE};
use iced::advanced::graphics::text::{cosmic_text::LayoutLine as Row, font_system};
use iced::advanced::text::editor::{Action, Cursor, Edit, Editor as _, Motion, Position};
use iced::advanced::text::{self, LineHeight, Wrapping};
use iced::{Font, Pixels, Point, Renderer, Size};
use std::ops::Range;
use std::sync::{Arc, Once};

pub(super) type Editor = <Renderer as text::Renderer>::Editor;

pub(super) const FONT: Font = Font::MONOSPACE;
/// How much shows beyond the caret where it would leave the page to the left or right.
const LEAD: f32 = 3.0 * TALL_TEXT_SIZE;
/// The size of a page that was never laid out.
const UNSEEN: Size = Size::new(400.0, 10.0 * TALL_TEXT_ROW);

pub(super) struct Held {
    pub(super) editor: Editor,
    /// What is in sight of the text.
    size: Size,
    /// How far the text is scrolled to the right. iced scrolls none that way: the page is drawn that much further left.
    along: f32,
    pub(super) revision: u64,
    pub(super) steps: Steps,
    pub(super) painter: Painter,
}

static LEFT_OUT: Once = Once::new();

/// Takes a font out of iced's that can't be drawn. macOS has one of pictures alone, `GB18030Bitmap`, which says that no
/// unit makes its height; cosmic-text 0.15 divides by that, and picks the font for Chinese letters among letters of one
/// width, as here. They and the rest of their line then stand infinitely far to the right, and a build that checks its
/// sums panics (macOS 14, 2027-01-01). Without it they come from PingFang, as in the rest of the window.
fn leave_out() {
    let mut fonts = font_system()
        .write()
        .expect("the fonts are never left half written");
    let fonts = fonts.raw();
    let faces = fonts.db().faces();
    let broken: Vec<_> = faces
        .filter(|face| face.post_script_name == "GB18030Bitmap")
        .map(|face| face.id)
        .collect();
    for face in broken {
        fonts.db_mut().remove_face(face);
    }
}

/// `text` with every line ended the one way. Whatever Unicode ends a paragraph with ends a line: cosmic-text 0.15
/// panics as it shapes a line that holds two paragraphs running different ways.
pub(crate) fn plain_ends(text: &str) -> String {
    const ENDS: [char; 6] = ['\r', '\u{1c}', '\u{1d}', '\u{1e}', '\u{85}', '\u{2029}'];
    text.replace("\r\n", "\n").replace(ENDS, "\n")
}

/// `column` of `line`, or the nearest before it that a letter begins at.
pub(super) fn whole_letters(line: &str, column: usize) -> usize {
    let column = column.min(line.len());
    (0..=column)
        .rev()
        .find(|at| line.is_char_boundary(*at))
        .unwrap_or(0)
}

/// A part of the text, the earlier end first.
pub(super) fn in_order(cursor: Cursor) -> Option<Range<Position>> {
    let (a, b) = (cursor.position, cursor.selection?);
    let before = (a.line, a.column) <= (b.line, b.column);
    let (start, end) = if before { (a, b) } else { (b, a) };
    (start != end).then_some(start..end)
}

impl Held {
    pub(super) fn new(text: &str) -> Self {
        LEFT_OUT.call_once(leave_out);
        let mut held = Self {
            editor: Editor::with_text(text),
            size: UNSEEN,
            along: 0.0,
            revision: 0,
            steps: Steps::new(text.split('\n').map(Into::into).collect()),
            painter: Painter::default(),
        };
        held.lay_out();
        held
    }

    /// Takes another text, at its start and with no steps.
    pub(super) fn start_over(&mut self, text: &str) {
        let (size, revision) = (self.size, self.revision + 1);
        *self = Self {
            revision,
            ..Self::new(text)
        };
        self.fit(size);
    }

    pub(super) fn line(&self, at: usize) -> &str {
        let lines = &self.editor.buffer().lines;
        lines.get(at).map_or("", |line| line.text())
    }

    pub(super) fn caret(&self) -> Cursor {
        self.editor.cursor()
    }

    pub(super) fn line_count(&self) -> usize {
        self.editor.line_count()
    }

    pub(super) fn text(&self) -> String {
        let lines = self.editor.buffer().lines.iter();
        lines.map(|line| line.text()).collect::<Vec<_>>().join("\n")
    }

    /// Gives the text `size` to show in.
    pub(super) fn fit(&mut self, size: Size) {
        if self.size != size {
            self.size = size;
            self.lay_out();
        }
    }

    fn lay_out(&mut self) {
        self.editor.update(
            self.size,
            FONT,
            Pixels(TALL_TEXT_SIZE),
            LineHeight::Absolute(Pixels(TALL_TEXT_ROW)),
            Wrapping::None,
            &mut self.painter,
        );
    }

    fn perform(&mut self, action: Action) {
        self.revision += u64::from(action.is_edit());
        self.editor.perform(action);
        self.lay_out();
    }

    /// The selected letters, if there are any.
    pub(super) fn selected(&self) -> Option<String> {
        self.editor.copy().filter(|text| !text.is_empty())
    }

    /// Puts the caret at `position`, with a selection from `selection` to it.
    pub(super) fn place(&mut self, cursor: Cursor) {
        if self.caret().selection.is_some() {
            // `move_to` leaves a selection standing where it is given none.
            self.editor.perform(Action::Move(Motion::DocumentStart));
        }
        self.editor.move_to(cursor);
        self.lay_out();
        self.follow();
    }

    pub(super) fn go(&mut self, motion: Motion, selecting: bool) {
        self.perform(if selecting {
            Action::Select(motion)
        } else {
            Action::Move(motion)
        });
        self.follow();
    }

    pub(super) fn select_all(&mut self) {
        self.perform(Action::SelectAll);
        self.follow();
    }

    /// Puts `text` in place of the selection, or at the caret.
    pub(super) fn insert(&mut self, text: &str) {
        self.perform(Action::Edit(Edit::Paste(Arc::new(plain_ends(text)))));
        self.follow();
    }

    /// A new line, as far in as the one it comes from.
    pub(super) fn split_line(&mut self) {
        let cursor = self.caret();
        let start = in_order(cursor).map_or(cursor.position, |range| range.start);
        let before = &self.line(start.line)[..start.column];
        let indent = before.len() - before.trim_start().len();
        let text = format!("\n{}", &before[..indent]);
        self.insert(&text);
    }

    /// Takes out the selection, or what `motion` would pass over, or the letter before the caret.
    pub(super) fn delete(&mut self, motion: Option<Motion>) {
        if self.selected().is_none()
            && let Some(motion) = motion
        {
            self.go(motion, true);
            // Already at the end it goes to: nothing to take out.
            if self.selected().is_none() {
                return;
            }
        }
        self.perform(Action::Edit(Edit::Backspace));
        self.follow();
    }

    /// Whether the selection runs over the end of a line.
    pub(super) fn selects_lines(&self) -> bool {
        in_order(self.caret()).is_some_and(|range| range.start.line != range.end.line)
    }

    /// The lines the caret or the selection stands in.
    fn lines_of_caret(&self) -> Range<usize> {
        let cursor = self.caret();
        let at = cursor.position;
        let range = in_order(cursor).unwrap_or(at..at);
        range.start.line..range.end.line + 1
    }

    /// Puts `put` before each of the caret's lines, but for the empty ones.
    pub(super) fn indent(&mut self, put: &str) {
        self.change_lines(|line| match line {
            "" => String::new(),
            _ => format!("{put}{line}"),
        });
    }

    /// Takes up to `most` spaces from the start of each of the caret's lines.
    pub(super) fn outdent(&mut self, most: usize) {
        self.change_lines(|line| {
            let spaces = line.len() - line.trim_start_matches(' ').len();
            line[spaces.min(most)..].to_owned()
        });
    }

    fn change_lines(&mut self, change: impl Fn(&str) -> String) {
        let range = self.lines_of_caret();
        let old: Vec<_> = range.clone().map(|at| self.line(at).to_owned()).collect();
        let new: Vec<_> = old.iter().map(|line| change(line)).collect();
        if old != new {
            self.replace_lines(range, &new.join("\n"));
        }
    }

    /// Puts `text` in place of whole lines. The caret and the selection stay as far from the ends of their lines
    /// as they were, since what changes in a line kept is most often its start.
    pub(super) fn replace_lines(&mut self, range: Range<usize>, text: &str) {
        let count = self.line_count();
        let start = range.start.min(count - 1);
        let last = range.end.clamp(start + 1, count) - 1;
        let held = self.caret();
        let to_end = |held: &Self, at: Position| held.line(at.line).len() - at.column;
        let ends = [Some(held.position), held.selection].map(|at| at.map(|at| to_end(self, at)));
        let position = |line, column| Position { line, column };
        self.put_lines(start..last + 1, text);
        let back = |at: Position, end: Option<usize>| {
            let line = at.line.min(self.line_count() - 1);
            let text = self.line(line);
            position(
                line,
                whole_letters(text, text.len().saturating_sub(end.unwrap_or(0))),
            )
        };
        let cursor = Cursor {
            position: back(held.position, ends[0]),
            selection: held.selection.map(|at| back(at, ends[1])),
        };
        self.place(cursor);
    }

    /// Puts `text` in place of whole lines, one at the least. The caret goes to its end.
    pub(super) fn put_lines(&mut self, range: Range<usize>, text: &str) {
        let last = range.end - 1;
        let start = Position {
            line: range.start,
            column: 0,
        };
        let end = Position {
            line: last,
            column: self.line(last).len(),
        };
        self.place(Cursor {
            position: end,
            selection: (start != end).then_some(start),
        });
        self.insert(text);
    }

    /// Puts the caret at the letter nearest to `at`, counted from the text's corner.
    pub(super) fn press(&mut self, at: Point) {
        self.perform(Action::Click(at));
        self.follow();
    }

    /// Selects to `at`, from where the selection began or the caret stands.
    pub(super) fn drag(&mut self, at: Point) {
        self.perform(Action::Drag(at));
        self.follow();
    }

    /// The letter nearest to `at`.
    fn letter_at(&self, at: Point) -> Position {
        let hit = self.editor.buffer().hit(at.x, at.y);
        hit.map_or(self.caret().position, |hit| Position {
            line: hit.line,
            column: hit.index,
        })
    }

    /// Whether the letter nearest to `at` is in the selection.
    pub(super) fn selects(&self, at: Point) -> bool {
        let order = |at: Position| (at.line, at.column);
        let at = order(self.letter_at(at));
        in_order(self.caret())
            .is_some_and(|range| (order(range.start)..=order(range.end)).contains(&at))
    }

    /// The word at `at`, or the spaces or the marks between two.
    pub(super) fn word_at(&self, at: Point) -> Range<Position> {
        let line = self.letter_at(at).line;
        let text = self.line(line);
        // The letter under the pointer: the nearest gap between two may be the one after it.
        let column = self.letter_under(line, at.x).unwrap_or(text.len());
        let kind = |letter: char| match letter {
            _ if letter.is_alphanumeric() || letter == '_' => 0,
            _ if letter.is_whitespace() => 1,
            _ => 2,
        };
        let before = text[..column].chars().next_back();
        let Some(here) = text[column..].chars().next().or(before).map(kind) else {
            return Position { line, column }..Position { line, column };
        };
        let other = |letter: char| kind(letter) != here;
        let start = text[..column]
            .trim_end_matches(|letter| !other(letter))
            .len();
        let end = text[column..]
            .find(other)
            .map_or(text.len(), |at| column + at);
        Position {
            line,
            column: start,
        }..Position { line, column: end }
    }

    /// The line at `at`.
    pub(super) fn line_at(&self, at: Point) -> Range<Position> {
        let line = self.letter_at(at).line;
        let end = self.line(line).len();
        Position { line, column: 0 }..Position { line, column: end }
    }

    /// Selects `first` and `last`, and what lies between. The caret goes to the far end of `last`.
    pub(super) fn select(&mut self, first: &Range<Position>, last: &Range<Position>) {
        let order = |at: Position| (at.line, at.column);
        let back = order(last.start) < order(first.start);
        let (from, to) = if back {
            (first.end, last.start)
        } else {
            (first.start, last.end)
        };
        self.place(Cursor {
            position: to,
            selection: (from != to).then_some(from),
        });
    }

    /// Scrolls down by `rows`.
    pub(super) fn scroll(&mut self, rows: i32) {
        self.perform(Action::Scroll { lines: rows });
    }

    /// Scrolls right by `points`, as far as the longest line in sight and a little more.
    pub(super) fn scroll_along(&mut self, points: f32) {
        let longest = (self.in_sight())
            .map(|line| self.x_of(line, usize::MAX))
            .fold(0.0, f32::max);
        let most = (longest + LEAD - self.size.width).max(0.0);
        self.along = (self.along + points).clamp(0.0, most.max(self.along));
    }

    pub(super) fn along(&self) -> f32 {
        self.along
    }

    /// Scrolls sideways until the caret shows. Down and up, the editor does so itself.
    fn follow(&mut self) {
        let at = self.caret().position;
        let (x, width) = (self.x_of(at.line, at.column), self.size.width - LEAD);
        if x < self.along {
            self.along = (x - LEAD).max(0.0);
        } else if x > self.along + width {
            self.along = x - width.max(0.0);
        }
    }

    /// The lines in sight.
    pub(super) fn in_sight(&self) -> Range<usize> {
        let first = self.editor.buffer().scroll().line;
        let rows = (self.size.height / TALL_TEXT_ROW).ceil() as usize;
        first..(first + rows).min(self.line_count())
    }

    /// How far below the text's corner a line stands.
    pub(super) fn y_of(&self, line: usize) -> f32 {
        let scroll = self.editor.buffer().scroll();
        (line as f32 - scroll.line as f32) * TALL_TEXT_ROW - scroll.vertical
    }

    /// The letters of `line` where they stand. None in a line that isn't laid out, which is never in sight.
    pub(super) fn row(&self, line: usize) -> Option<&Row> {
        self.editor.buffer().lines.get(line)?.layout_opt()?.first()
    }

    /// The byte of the letter of `line` that `x` is on; None right of them all.
    fn letter_under(&self, line: usize, x: f32) -> Option<usize> {
        let mut letters = self.row(line)?.glyphs.iter();
        let under = letters.find(|glyph| x < glyph.x + glyph.w);
        under.map(|glyph| glyph.start)
    }

    /// The letter under `at`, or the end of the line it is right of; None below the last line.
    pub(super) fn under(&self, at: Point) -> Option<Position> {
        let row = |line: &usize| (0.0..TALL_TEXT_ROW).contains(&(at.y - self.y_of(*line)));
        let line = self.in_sight().find(row)?;
        let column = self.letter_under(line, at.x);
        let column = column.unwrap_or_else(|| self.line(line).len());
        Some(Position { line, column })
    }

    /// How far right of the text's corner the letter at `byte` begins; the line's end, past its last. In letters that
    /// run right to left, one begins at its right.
    pub(super) fn x_of(&self, line: usize, byte: usize) -> f32 {
        let Some(row) = self.row(line) else {
            return 0.0;
        };
        let after = row.glyphs.iter().filter(|glyph| glyph.start >= byte);
        let letter = after.min_by_key(|glyph| glyph.start);
        let x = letter.map_or(row.w, |glyph| {
            glyph.x + if glyph.level.is_rtl() { glyph.w } else { 0.0 }
        });
        // A font may say anything of its letters' widths, and how far the page is scrolled is made of this.
        if x.is_finite() { x } else { 0.0 }
    }

    /// Where the letters that lie whole within `bytes` stand, from left to right: one stretch, or more where the line
    /// turns from one direction to the other.
    pub(super) fn stretches(&self, line: usize, bytes: &Range<usize>) -> Vec<Range<f32>> {
        let mut stretches: Vec<Range<f32>> = vec![];
        let mut joined = false;
        for glyph in self.row(line).map_or(&[][..], |row| &row.glyphs) {
            let within = bytes.start <= glyph.start && glyph.end <= bytes.end;
            if within {
                let right = glyph.x + glyph.w;
                match stretches.last_mut() {
                    Some(last) if joined => last.end = right,
                    _ => stretches.push(glyph.x..right),
                }
            }
            joined = within;
        }
        stretches
    }
}
