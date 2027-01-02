//! The Browser's Reference section: everything that can be typed in a script and in its messages, by the engine's own
//! table (`qtable_engine::script::reference`). Each row is an entry, its form and a few words; the Info View says the
//! rest of the one the keys or the pointer are on.
//!
//! ⌘? in a script's text comes here, to the word at the cursor, and Escape goes back. Return types the row's example
//! there, or its name.
use super::{Item, tree_row};
use crate::app::App;
use crate::context_menu::{self, MenuTarget, OpenMenu};
use crate::control::help::{Help, Source};
use crate::focus::Focus;
use crate::info::{Hover, Id, Subject};
use crate::messages::Message;
use crate::overlay::Overlay;
use crate::sidebar::{self, ColumnView};
use iced::widget::{column, container};
use iced::{Element, Task};
use qtable_engine::script::reference::{self, Entry, Folder, Group};

mod message;

pub(crate) use message::{Asked, ask, back, follow as follow_field, leave as leave_field, waits};

/// A row of the section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    Folder(Folder),
    Group(Group),
    Entry(&'static Entry),
}

impl Row {
    /// The row it stands under.
    fn above(self) -> Option<Self> {
        match self {
            Self::Folder(_) => None,
            Self::Group(group) => Some(Self::Folder(group.folder())),
            Self::Entry(entry) => Some(Self::Group(entry.group)),
        }
    }

    fn is_under(self, above: Self) -> bool {
        std::iter::successors(self.above(), |row| row.above()).any(|row| row == above)
    }

    pub(super) fn opens(self) -> bool {
        !matches!(self, Self::Entry(_))
    }

    /// What it is called, or how it is written.
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Folder(folder) => folder.title(),
            Self::Group(group) => group.title(),
            Self::Entry(entry) => entry.form,
        }
    }

    fn about(self) -> (Id, Option<Subject>) {
        match self {
            Self::Entry(entry) => (Id::ReferenceEntry, Some(Subject::Entry(entry))),
            _ => (Id::ReferenceFolder, None),
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    /// The folders that are open.
    open: Vec<Row>,
    /// Who the Info View hears from as the keys move.
    source: Option<Source>,
    waiting: Option<message::Waiting>,
}

/// Every row there is, each under its folder.
fn all() -> impl Iterator<Item = Row> {
    let mut last = (None, None);
    reference::all().iter().flat_map(move |entry| {
        let (folder, group) = (entry.group.folder(), entry.group);
        let new_folder = last.0.replace(folder) != Some(folder);
        let new_group = last.1.replace(group) != Some(group);
        [
            new_folder.then_some(Row::Folder(folder)),
            new_group.then_some(Row::Group(group)),
            Some(Row::Entry(entry)),
        ]
        .into_iter()
        .flatten()
    })
}

/// The rows shown, top to bottom.
pub(super) fn rows(app: &App) -> Vec<Item> {
    let open = &app.browser.reference.open;
    let shown = |row: &Row| {
        std::iter::successors(row.above(), |row| row.above()).all(|above| open.contains(&above))
    };
    all().filter(shown).map(Item::Reference).collect()
}

pub(super) fn view(app: &App) -> Element<'_, Message> {
    let rows = rows(app).into_iter().filter_map(|item| match item {
        Item::Reference(row) => Some(self::row(app, row)),
        _ => None,
    });
    column(rows).into()
}

fn row(app: &App, row: Row) -> Element<'_, Message> {
    let item = Item::Reference(row);
    let chosen = app.browser.selected.as_ref() == Some(&item);
    let depth = std::iter::successors(row.above(), |row| row.above()).count();
    let opens = row.opens().then(|| {
        let open = app.browser.reference.open.contains(&row);
        (open, Message::Browser(super::Action::Toggle(item.clone())))
    });
    let drawn = tree_row::view(
        app,
        tree_row::TreeRow {
            depth,
            opens,
            name: row.title().to_owned(),
            words: match row {
                Row::Entry(entry) => Some(entry.word),
                _ => None,
            },
            aside: None,
            chosen,
            dim: matches!(row, Row::Entry(entry) if !takes(app, entry)),
            press: Message::Browser(super::Action::Press(item)),
            menu: match row {
                Row::Entry(entry) => Some(Message::Browser(super::Action::Menu(entry))),
                _ => None,
            },
        },
    );
    let drawn = match chosen {
        true => container(drawn).id(chosen_id()).into(),
        false => container(drawn).into(),
    };
    let drawn: Element<'_, Message> = drawn;
    match row.about() {
        (id, Some(subject)) => drawn.info_about(id, subject, Message::Info),
        (id, None) => drawn.info(id, Message::Info),
    }
}

pub(super) fn menu(app: &mut App, entry: &'static Entry) {
    app.focus = Focus::Browser;
    app.control_focus.clear();
    super::choose(app, Item::Reference(Row::Entry(entry)));
    app.open_overlay(Overlay::Context(OpenMenu {
        at: app.cursor,
        target: MenuTarget::Reference(entry),
    }));
}

pub(crate) fn menu_entries(app: &App, entry: &'static Entry) -> Vec<context_menu::Entry> {
    let on = can_insert(app, entry);
    let insert = match on {
        true => Id::ReferenceInsert,
        false => Id::ReferenceInsertNone,
    };
    let row = |label, keys, action, info, enabled| {
        context_menu::command(label, keys, Message::Browser(action), info, enabled)
    };
    vec![
        row(
            "Insert at Cursor",
            "",
            super::Action::Insert(entry),
            insert,
            on,
        ),
        row(
            "Copy Example",
            "⌘C",
            super::Action::CopyExample(entry),
            Id::ReferenceCopy,
            !entry.example.is_empty(),
        ),
    ]
}

/// Whether `entry` does something in the kind of text the list was asked from: a message that waits for it, else the
/// script on screen. It is the same all over the text, so that the list holds still.
fn takes(app: &App, entry: &Entry) -> bool {
    match waits(app) {
        true => entry.places.message,
        false => crate::script_tab::takes(app, entry),
    }
}

pub(crate) fn can_insert(app: &App, entry: &Entry) -> bool {
    match waits(app) {
        true => entry.places.message,
        false => crate::script_tab::can_insert(app, entry),
    }
}

/// Types `entry` into that text.
pub(super) fn insert(app: &mut App, entry: &Entry) -> Task<Message> {
    let given = match waits(app) {
        true => message::insert(app, entry),
        false => crate::script_tab::insert(app, entry),
    };
    give_back(app, given)
}

/// Escape: the keys go back to the text, with nothing typed. None with no text in sight.
pub(super) fn leave(app: &mut App) -> Option<Task<Message>> {
    let given = back(app).or_else(|| crate::script_tab::take_keys(app))?;
    Some(give_back(app, given))
}

/// Return held on would type over the example it has just typed: where the keys went to a field, it is spent.
fn give_back(app: &App, given: Task<Message>) -> Task<Message> {
    match app.focus {
        Focus::Browser => given,
        _ => iced::advanced::widget::operate(crate::control::key_gate::HandBack).chain(given),
    }
}

/// The example of `entry` in that kind of text.
pub(crate) fn example(app: &App, entry: &Entry) -> String {
    let in_message = waits(app).then(|| entry.in_message()).flatten();
    in_message.unwrap_or_else(|| entry.example.to_owned())
}

/// ⌘C: the chosen row's example, for the clipboard.
pub(crate) fn copy_chosen(app: &App) -> Task<Message> {
    match app.browser.selected {
        Some(Item::Reference(Row::Entry(entry))) if sidebar::shows(app, ColumnView::Browser) => {
            copy(app, entry)
        }
        _ => Task::none(),
    }
}

pub(super) fn copy(app: &App, entry: &Entry) -> Task<Message> {
    match example(app, entry) {
        example if example.is_empty() => Task::none(),
        example => iced::clipboard::write(example),
    }
}

fn chosen_id() -> iced::widget::Id {
    iced::widget::Id::new("browser-reference-chosen")
}

/// Opens or closes a folder (`open` None: whichever it isn't). Closing one over the chosen row chooses the folder.
pub(super) fn expand(app: &mut App, row: Row, open: Option<bool>) {
    if !row.opens() {
        return;
    }
    let rows = &mut app.browser.reference.open;
    let was = rows.contains(&row);
    let open = open.unwrap_or(!was);
    if open && !was {
        rows.push(row);
    } else if !open {
        rows.retain(|known| *known != row);
        if let Some(Item::Reference(chosen)) = app.browser.selected
            && chosen.is_under(row)
        {
            app.browser.selected = Some(Item::Reference(row));
        }
    }
}

/// After the keys moved: has the Info View tell the row they are on, and scrolls to it.
pub(super) fn follow(app: &mut App) -> Task<Message> {
    let Some(Item::Reference(row)) = app.browser.selected else {
        // Another section's row: what was told of here is no longer chosen.
        if let Some(source) = app.browser.reference.source {
            app.info.update(Hover::Leave(source));
        }
        return Task::none();
    };
    let source = *(app.browser.reference.source).get_or_insert_with(Source::new);
    let (id, subject) = row.about();
    app.info.update(Hover::Enter(source, id, subject));
    iced::advanced::widget::operate(crate::control::viewport::reveal_row(
        super::list_id(),
        chosen_id(),
    ))
}

/// Shows `entry` in the column, chosen, with the keys: Show in Reference. With none, what a script begins with.
pub(crate) fn show(app: &mut App, entry: Option<&'static Entry>) -> Task<Message> {
    let Some(entry) = entry.or_else(|| reference::all().first()) else {
        return Task::none();
    };
    let row = Row::Entry(entry);
    for above in std::iter::successors(row.above(), |row| row.above()) {
        expand(app, above, Some(true));
    }
    app.close_overlay();
    app.browser.reference.waiting = None;
    sidebar::show(app, ColumnView::Browser);
    super::cancel(app);
    super::choose(app, Item::Reference(row));
    app.focus = Focus::Browser;
    app.control_focus.clear();
    // The arrows are the list's from here.
    iced::advanced::widget::operate(crate::control::key_gate::HandOver).chain(follow(app))
}

#[cfg(test)]
mod tests;
