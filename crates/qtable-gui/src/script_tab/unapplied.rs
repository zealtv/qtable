//! The edits that aren't applied, as the questions and the words about them name their clips.
use super::{Page, say};
use crate::app::App;

pub(crate) struct Unapplied {
    /// The clips, in a sentence.
    clips: String,
    many: bool,
}

/// The clips of the set whose scripts have edits that aren't applied, in the grid's order. An edit whose clip was
/// deleted isn't among them: the status bar said where it stands as the clip went.
pub(crate) fn unapplied(app: &App) -> Option<Unapplied> {
    let edited = |clip: &&qtable_engine::model::Clip| {
        let page = app.scripts.page(clip.id);
        page.is_some_and(Page::edited)
    };
    if app.scripts.pages.is_empty() {
        return None;
    }
    let names: Vec<_> = say::clips(app.project())
        .filter(edited)
        .map(say::name)
        .collect();
    (!names.is_empty()).then(|| Unapplied {
        clips: say::opened(&say::listed(&names)),
        many: names.len() > 1,
    })
}

impl Unapplied {
    /// "Beat has a script edit that isn't applied."
    pub(crate) fn said(&self) -> String {
        format!("{}.", self.start())
    }

    /// "Beat has a script edit that isn't applied, and not saved."
    pub(crate) fn not_saved(&self) -> String {
        format!("{}, and not saved.", self.start())
    }

    /// The word for the edits in the sentence after.
    pub(crate) fn them(&self) -> &'static str {
        if self.many { "them" } else { "it" }
    }

    fn start(&self) -> String {
        let clips = &self.clips;
        match self.many {
            true => format!("{clips} have script edits that aren't applied"),
            false => format!("{clips} has a script edit that isn't applied"),
        }
    }
}
