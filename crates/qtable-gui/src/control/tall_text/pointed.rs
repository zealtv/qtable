//! Which letter of a page is asked about: the one under the pointer or the one at the caret, whichever moved last.
//!
//! It says where, not what stands there: whoever listens knows what the text means. Nothing is worked out here while
//! nobody listens.
use super::TallEditor;
use super::draw::Page;
use super::state::State as Kept;
use crate::control::help::Source;
use iced::advanced::Shell;
use iced::advanced::text::editor::Position;
use iced::{Event, Point, Rectangle, mouse, window};

/// A letter of the page, its line from 0 and its column in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Letter {
    pub(crate) line: usize,
    pub(crate) column: usize,
    /// The caret stands before it. Otherwise the pointer is on it.
    pub(crate) caret: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pointed {
    At(Letter),
    /// The page, where no line is.
    Page,
    /// The pointer left the page.
    Left,
}

pub(super) type OnPoint<'a, M> = dyn Fn(Source, Pointed) -> M + 'a;

#[derive(Default)]
pub(super) struct State {
    source: Option<Source>,
    /// What was last said; None where something else has been said since, or another text came.
    said: Option<Pointed>,
    /// Where each was when last looked at. The text's revision goes with the caret: typing moves it, if only to
    /// where it was.
    pointer: Option<Pointed>,
    caret: Option<(Position, u64)>,
}

impl State {
    /// What it keeps for another text in the same place: who it speaks as.
    pub(super) fn of_another(&self) -> Self {
        Self {
            source: self.source,
            ..Self::default()
        }
    }
}

impl<M> TallEditor<'_, M> {
    /// Says what is asked about, after `event`, where that is news. `over` is the pointer, where it is on the page and
    /// nothing covers it.
    pub(super) fn point(
        &self,
        kept: &mut Kept,
        event: &Event,
        bounds: Rectangle,
        over: Option<Point>,
        shell: &mut Shell<'_, M>,
    ) {
        let Some(on_point) = self.on_point.as_ref().filter(|_| !self.quiet) else {
            return;
        };
        let keys = kept.keys.is_some();
        let state = &mut kept.pointed;
        if kept.names.is_open() {
            // The row lit there is told of. As the list closes, the word is again.
            state.said = None;
            return;
        }
        let held = self.content.held();
        let caret = keys.then(|| (held.caret().position, held.revision));
        let caret_moved = caret.is_some() && state.caret != caret;
        if caret_moved && state.caret.is_none() {
            // The keys are back from elsewhere, where something else may have been told of.
            state.said = None;
        }
        state.caret = caret;
        let moves = matches!(
            event,
            Event::Mouse(
                mouse::Event::CursorMoved { .. }
                    | mouse::Event::CursorEntered
                    | mouse::Event::CursorLeft
                    | mouse::Event::WheelScrolled { .. }
            ) | Event::Window(window::Event::Unfocused)
        );
        let mut pointer_moved = false;
        if moves {
            let gone = matches!(
                event,
                Event::Mouse(mouse::Event::CursorLeft) | Event::Window(window::Event::Unfocused)
            );
            let page = Page::new(bounds, &self.theme, held.along());
            let pointer = match over.filter(|_| !gone) {
                None => Pointed::Left,
                Some(at) if !page.view.contains(at) => Pointed::Page,
                Some(at) => held.under(page.in_text(at)).map_or(Pointed::Page, |at| {
                    Pointed::At(Letter {
                        line: at.line,
                        column: at.column,
                        caret: false,
                    })
                }),
            };
            let was = state.pointer.replace(pointer);
            pointer_moved = was.unwrap_or(Pointed::Left) != pointer;
        }
        let at_caret = caret.map(|(at, _)| {
            Pointed::At(Letter {
                line: at.line,
                column: at.column,
                caret: true,
            })
        });
        let on_page = state.pointer.filter(|pointer| *pointer != Pointed::Left);
        let next = if caret_moved {
            at_caret
        } else if pointer_moved {
            state.pointer
        } else if state.said.is_none() {
            at_caret.or(on_page)
        } else {
            None
        };
        if let Some(next) = next
            && state.said != Some(next)
        {
            state.said = Some(next);
            let source = *state.source.get_or_insert_with(Source::new);
            shell.publish(on_point(source, next));
        }
    }
}
