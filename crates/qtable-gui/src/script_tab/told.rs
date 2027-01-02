//! What the Info View says of a word of the script: the engine's entry of it, and what the clip's track has of the
//! control it names.
use super::{Page, clip_of};
use crate::app::App;
use crate::control::argument_text;
use crate::control::help::Source;
use crate::control::tall_text::{Letter, Pointed};
use crate::info::{Here, Hover, Id, Subject};
use qtable_engine::model::{ClipId, Reference, format_float};
use qtable_engine::script::reference::{self, About, Entry, Found};
use qtable_engine::script::{ControlLine, Kind};
use std::cell::RefCell;

/// A word of a script, as the Info View says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Told {
    /// How it is written.
    pub(crate) head: String,
    pub(crate) line: String,
    /// What the text or the track knows of it.
    pub(crate) about: Option<String>,
    pub(crate) example: String,
}

impl Told {
    fn of(entry: &Entry, about: Option<String>, example: String) -> Self {
        Self {
            head: entry.form.into(),
            line: entry.line.into(),
            about,
            example,
        }
    }
}

/// What stands at the letter last asked about, in the text as it was at a revision: the view asks at every frame.
#[derive(Default)]
pub(super) struct Memo(RefCell<Option<(u64, Letter, Option<Found>)>>);

impl Memo {
    fn of(&self, page: &Page, at: Letter) -> Option<Found> {
        let revision = page.text.revision();
        let mut held = self.0.borrow_mut();
        if let Some((then, letter, found)) = held.as_ref()
            && (*then, *letter) == (revision, at)
        {
            return found.clone();
        }
        let text = &page.changed.of(page).text;
        let ask = if at.caret {
            reference::at_cursor
        } else {
            reference::at
        };
        let found = ask(text, at.line, at.column);
        *held = Some((revision, at, found.clone()));
        found
    }
}

/// The entry of what stands at `letter` of the page, or at the caret.
pub(super) fn entry(page: &Page, letter: Option<Letter>) -> Option<&'static Entry> {
    let caret = page.text.caret().position;
    let caret = Letter {
        line: caret.line,
        column: caret.column,
        caret: true,
    };
    let found = page.pointed.of(page, letter.unwrap_or(caret))?;
    Some(found.entry)
}

/// Has the Info View show what `pointed` is, in the script of `clip`.
pub(super) fn hover(clip: ClipId, source: Source, pointed: Pointed) -> Hover {
    match pointed {
        Pointed::At(letter) => {
            Hover::Enter(source, Id::ScriptText, Some(Subject::Word(clip, letter)))
        }
        Pointed::Page => Hover::Enter(source, Id::ScriptText, None),
        Pointed::Left => Hover::Leave(source),
    }
}

/// The word the Info View is to show. None where it shows something else, and on a blank line or a word with no entry,
/// where the tab's own stands.
pub(crate) fn told(app: &App) -> Option<Told> {
    let (clip, letter) = match app.info.subject()? {
        Subject::Word(clip, letter) => (clip, letter),
        Subject::Entry(entry) => {
            let example = crate::browser::reference::example(app, entry);
            return Some(Told::of(entry, None, example));
        }
        Subject::InMessage(track, line, caret) => {
            let found = reference::at_cursor_in_message(line, *caret)?;
            let here = Here::of(app.project(), *track, &app.snapshot.automation)?;
            let about = match &found.about {
                Some(About::Control { reference, .. }) => Some(control(&here, reference, None)),
                _ => None,
            };
            let example = found.entry.in_message();
            let example = example.unwrap_or_else(|| found.entry.example.into());
            return Some(Told::of(found.entry, about, example));
        }
        _ => return None,
    };
    let page = app.scripts.page(*clip)?;
    let found = page.pointed.of(page, *letter)?;
    let (track, ..) = clip_of(app.project(), *clip)?;
    let here = Here::of(app.project(), track, &app.snapshot.automation)?;
    let about = found.about.as_ref().map(|about| match about {
        About::Row { name, line } => format!("{name} is named on line {line}."),
        About::Control { reference, given } => control(&here, reference, given.as_ref()),
    });
    Some(Told::of(found.entry, about, found.entry.example.into()))
}

/// How the control that `reference` names stands on the track, and what a `control` line gives in its place.
fn control(here: &Here<'_>, reference: &Reference, given: Option<&ControlLine>) -> String {
    let name = &reference.parameter.0;
    if let Some(held) = here.held(reference) {
        return match held.value {
            Some(value) => format!("{name} is {value} on this track's {}.", held.surface),
            None => format!(
                "{name} is on this track's {}, and has no value now.",
                held.surface
            ),
        };
    }
    match given {
        Some(line) => format!(
            "{name} isn't on this track: it reads {}, from line {}. Add controls makes it.",
            default(&line.kind),
            line.line
        ),
        None => format!("{name} isn't on this track, and no control line names it."),
    }
}

/// The value a script reads where the track lacks the control, as its line writes it.
fn default(kind: &Kind) -> String {
    let number = |value: f64| match value.fract() == 0.0 {
        true => value.to_string(),
        false => format_float(value, None),
    };
    match kind {
        Kind::Number { default, .. } => number(*default),
        Kind::Switch { default } => if *default { "on" } else { "off" }.into(),
        Kind::List { options } => options.first().map_or_else(String::new, argument_text),
        Kind::Pad { default, .. } => format!("{} {}", number(default.0), number(default.1)),
    }
}
