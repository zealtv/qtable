//! What can be typed in a script and in its messages: one table, which the Info View and the Browser's Reference read.
//!
//! The rows' part is made from the reader's own lists (`rows/entries.rs`), and the names an expression takes from
//! [`NAMES`] and [`ROW_NAMES`]. [`at`] says which entry tells the word at a place in a text.
use crate::model::{NAMES, Name, NameGroup, ROW_NAMES};
use std::sync::LazyLock;

pub use super::rows::{
    About, Found, Put, Room, at, at_cursor, at_cursor_in_message, below, edge, put, put_in_message,
    room, room_in_message,
};

/// What a chord's capital may be followed by, as a refusal lists them.
pub fn chords() -> impl Iterator<Item = &'static str> {
    super::rows::CHORD_NAMES.split(' ')
}

/// The scales a key may name.
pub fn scales() -> impl Iterator<Item = &'static str> {
    super::rows::scales()
}

/// One thing that can be typed, and what a client says of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub group: Group,
    /// How it is written. Several spellings have two spaces between them.
    pub form: &'static str,
    /// A few words, at most 40 characters.
    pub word: &'static str,
    /// What it does, in under 200 bytes.
    pub line: &'static str,
    /// Whole lines that use it; none where nothing that uses it plays.
    pub example: &'static str,
    /// What typing it puts at the cursor, for a name an expression takes; None where the example goes in, on lines
    /// of its own.
    pub inserts: Option<&'static str>,
    pub places: Places,
}

/// The kinds of text that take an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Places {
    /// A clip's script.
    pub script: bool,
    /// A message outside a script: a lane's, or a Triggers row's.
    pub message: bool,
}

impl Places {
    pub(super) const NONE: Self = Self {
        script: false,
        message: false,
    };
    pub(super) const SCRIPT: Self = Self {
        script: true,
        ..Self::NONE
    };
    pub(super) const BOTH: Self = Self {
        script: true,
        message: true,
    };
}

/// What an entry is listed under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Lines,
    Marks,
    Words,
    /// What a message is made of.
    Message,
    Names(NameGroup),
}

/// What groups are listed under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Folder {
    Rows,
    Expressions,
}

impl Folder {
    pub fn title(self) -> &'static str {
        match self {
            Self::Rows => "Rows",
            Self::Expressions => "Expressions",
        }
    }
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Self::Lines => "Lines",
            Self::Marks => "Marks",
            Self::Words => "Words",
            Self::Message => "Message",
            Self::Names(NameGroup::Reads) => "Reads",
            Self::Names(NameGroup::Draws) => "Draws",
            Self::Names(NameGroup::Numbers) => "Numbers",
            Self::Names(NameGroup::Maths) => "Maths",
            Self::Names(NameGroup::Time) => "Time",
        }
    }

    pub fn folder(self) -> Folder {
        match self {
            Self::Lines | Self::Marks | Self::Words => Folder::Rows,
            Self::Message | Self::Names(_) => Folder::Expressions,
        }
    }
}

/// Every entry, each group's together, in the order they are listed.
pub fn all() -> &'static [Entry] {
    static ALL: LazyLock<Vec<Entry>> = LazyLock::new(|| {
        let mut all: Vec<_> = super::rows::entries().collect();
        let of = |group| {
            let in_group = move |name: &&Name| name.group == group;
            let anywhere = NAMES.iter().filter(in_group);
            let in_rows = ROW_NAMES.iter().filter(in_group);
            anywhere
                .map(|name| named(name, Places::BOTH))
                .chain(in_rows.map(|name| named(name, Places::SCRIPT)))
        };
        all.extend(NameGroup::ALL.into_iter().flat_map(of));
        all
    });
    &ALL
}

fn named(name: &Name, places: Places) -> Entry {
    Entry {
        group: Group::Names(name.group),
        form: name.form,
        word: name.word,
        line: name.line,
        example: name.example,
        inserts: Some(name.inserts),
        places,
    }
}

impl Entry {
    /// The entry of `name`, one of [`NAMES`] or [`ROW_NAMES`].
    pub fn of(name: &Name) -> &'static Self {
        let found = all()
            .iter()
            .find(|entry| entry.inserts == Some(name.inserts));
        found.expect("every name has its entry")
    }

    /// Its example as a message outside a script takes it, a line for each message, setter and comment; None for what
    /// only rows take.
    pub fn in_message(&self) -> Option<String> {
        if !self.places.message {
            return None;
        }
        Some(match self.inserts {
            Some(_) => self.example.to_owned(),
            None => super::rows::messages_of(self.example),
        })
    }

    /// The one in the table that is the same.
    pub(super) fn listed(&self) -> &'static Self {
        let found = all().iter().find(|entry| *entry == self);
        found.expect("every entry is in the table")
    }
}
