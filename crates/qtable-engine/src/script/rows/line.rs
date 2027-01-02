//! What kind of line a line of a text is, told from its first words.
use super::control;
use super::text::{self, Assigned, Line};
use super::words::{Kept, Keyword};
use std::ops::Range;

/// What a line is, before it is read: what the reader does with it, and what is told of it, hang on this.
pub(super) enum LineKind<'a> {
    /// Set in: a message or a setter for the row above.
    SetIn,
    Control,
    /// It opens with a word kept for later, which may have been meant to name a row.
    Kept {
        word: Kept,
        at: Range<usize>,
        name: Option<&'a str>,
    },
    /// A message with no marks before it.
    Message,
    /// It sets something by its bare name.
    Assigned(Assigned<'a>),
    /// A row with a name, and where its marks may start, counted from the left edge.
    Named {
        name: &'a str,
        marks: usize,
    },
    /// Words alone, for the rows below.
    Words,
    Row,
}

impl<'a> LineKind<'a> {
    pub(super) fn of(line: &Line<'a>) -> Self {
        if line.indented {
            return Self::SetIn;
        }
        let head = line.head();
        if control::is_control(head) {
            return Self::Control;
        }
        let assigned = text::assigned(head, false);
        let naming = match assigned {
            None => text::naming(head),
            Some(_) => None,
        };
        let (words, _) = text::words(line.text, line.edge);
        let first = words.first();
        if let Some((word, kept)) = first.and_then(|word| Some((word, Kept::of(word.text)?))) {
            return Self::Kept {
                word: kept,
                at: word.at.clone(),
                name: naming.map(|(name, _)| name),
            };
        }
        if text::starts_message(head) {
            return Self::Message;
        }
        if let Some(assigned) = assigned {
            return Self::Assigned(assigned);
        }
        if let Some((name, marks)) = naming {
            return Self::Named { name, marks };
        }
        if first.is_some_and(|word| Keyword::of(word.text).is_some()) {
            return Self::Words;
        }
        Self::Row
    }
}

listed! {
    /// What a message is made of: each has its entry in the reference.
    MessageForm {
        Path,
        Values,
        Quoted,
        Absolute,
        Braces,
        Arithmetic,
        Set,
        Steps,
    }
}

listed! {
    /// What a line can be written as: each has its entry in the reference.
    LineForm {
        Row,
        SetIn,
        Setter,
        Named,
        Number,
        Range,
        Switch,
        List,
        Pad,
        Comment,
        Lua,
    }
}
