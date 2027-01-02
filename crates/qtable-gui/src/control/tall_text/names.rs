//! The names on offer at the caret: what `completion`'s list needs to know of a page of text.
//!
//! The list is asked for the caret's line alone, and types into that line, as in a field of one line.
use super::steps::Kind;
use super::{TallEditor, TallText};
use crate::control::completion::{self, Completing};
use iced::advanced::Shell;
use iced::advanced::text::editor::{Cursor, Position};

pub(super) struct Names<'b, 'a, M> {
    content: &'b TallText,
    completing: &'b Completing<'a, M>,
    on_change: Option<&'b M>,
    /// Whether the page has the keyboard.
    keys: bool,
}

impl<'a, M> TallEditor<'a, M> {
    /// The page as its list of names sees it, if it offers any.
    pub(super) fn names(&self, keys: bool) -> Option<Names<'_, 'a, M>> {
        Some(Names {
            content: self.content,
            completing: self.completing.as_ref()?,
            on_change: self.on_change.as_ref(),
            keys,
        })
    }
}

impl<M> Names<'_, '_, M> {
    /// Has the list follow what was just done. An edit may open it.
    pub(super) fn follow(
        &self,
        list: &mut completion::State,
        edited: bool,
        shell: &mut Shell<'_, M>,
    ) {
        if edited || list.is_open() {
            let held = self.content.held();
            let Cursor {
                position,
                selection,
            } = held.caret();
            let caret = (self.keys && selection.is_none()).then_some(position.column);
            list.follow(self.completing, held.line(position.line), caret, edited);
        }
        self.tell(list, shell);
    }

    pub(super) fn tell(&self, list: &mut completion::State, shell: &mut Shell<'_, M>) {
        list.tell(self.completing, shell);
    }
}

impl<'a, M: Clone> completion::Host<'a, M> for Names<'_, 'a, M> {
    fn completing(&self) -> &Completing<'a, M> {
        self.completing
    }

    fn line(&self) -> Option<String> {
        let held = self.content.held();
        let line = held.caret().position.line;
        self.keys.then(|| held.line(line).to_owned())
    }

    /// As one step, so the first undo brings back what was typed of the name.
    fn put(&mut self, line: &str, caret: usize, shell: &mut Shell<'_, M>) {
        let mut held = self.content.hold();
        let (at, revision) = (held.caret().position.line, held.revision);
        held.edit(Kind::Whole, |held| {
            held.put_lines(at..at + 1, line);
            held.place(Cursor {
                position: Position {
                    line: at,
                    column: caret,
                },
                selection: None,
            });
        });
        if held.revision != revision
            && let Some(message) = self.on_change
        {
            shell.publish(message.clone());
        }
    }
}
