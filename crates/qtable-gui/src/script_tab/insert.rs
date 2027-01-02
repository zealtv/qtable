//! What the Browser's Reference types into the script: a row's example on lines of its own, a name at the caret.
//! It is an edit like any other, heard once it is applied.
use super::{in_sight, mistakes, take_keys, unsay};
use crate::app::App;
use crate::messages::Message;
use crate::status::Severity;
use iced::Task;
use qtable_engine::script::reference::{self, Entry, Places};

/// Whether `entry` does something in the text that shows, or anywhere with none in sight. It is the same all over the
/// text, so that the list holds still as the caret moves.
pub(crate) fn takes(app: &App, entry: &Entry) -> bool {
    match in_sight(app) {
        Some(_) => entry.places.script,
        None => {
            let Places { script, message } = entry.places;
            script || message
        }
    }
}

/// Whether there is a text to type `entry` into.
pub(crate) fn can_insert(app: &App, entry: &Entry) -> bool {
    in_sight(app).is_some() && takes(app, entry)
}

/// Types `entry` into the text that shows and gives it the keys. Where it can't go in, the status bar says why.
pub(crate) fn insert(app: &mut App, entry: &Entry) -> Task<Message> {
    let Some(clip) = in_sight(app) else {
        return Task::none();
    };
    let Some(page) = app.scripts.pages.get(&clip) else {
        return Task::none();
    };
    let typed = page.text.text();
    let refused = if !entry.places.script {
        Some(format!("{} does nothing yet", entry.form))
    } else if mistakes::is_lua(&typed) {
        Some("This script is Lua, which doesn't play yet: nothing typed".into())
    } else if let Some(name) = entry.inserts {
        let caret = page.text.caret().position;
        let put = reference::put(&typed, caret.line, caret.column, name);
        if let Some(put) = &put {
            page.text.put(put.at.clone(), &put.text);
        }
        put.is_none().then(|| {
            format!(
                "{} goes in a message, inside braces: {}",
                entry.form, entry.example
            )
        })
    } else {
        // Never between a row and its set-in lines, which would then be the example's.
        let (line, edge) = reference::below(&typed, page.text.caret().position.line);
        let example = entry.example.split('\n');
        let example: Vec<_> = example.map(|line| format!("{edge}{line}")).collect();
        page.text.put_below(line, &example.join("\n"));
        None
    };
    if let Some(said) = refused {
        app.status.show(said, Severity::Notice);
        return Task::none();
    }
    unsay(app, clip);
    take_keys(app).unwrap_or_else(Task::none)
}
