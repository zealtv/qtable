//! What a field that takes message text offers as it is typed (built 2026-12-27): the engine's names for
//! the track the text stands on, the values in force now, and what the Info View says of the row lit.
//! `control::completion` is the list.
use crate::app::App;
use crate::control::Theme;
use crate::control::completion::{Completing, Held, Offers};
use crate::control::help::Source;
use crate::info::{Here, Hover, Id, Subject};
use crate::messages::Message;
use qtable_engine::model::{Completion, Offer, OfferKind, Reference, TrackId};

/// The offers for text on the track `here` stands on; `say` takes what the Info View should show.
pub(crate) fn on<'a, M: 'a>(
    here: Option<Here<'a>>,
    theme: Theme,
    say: fn(Hover) -> M,
) -> Option<Completing<'a, M>> {
    here.map(|here| Completing::new(offers(here, say), theme))
}

/// The same, for a text that holds more than messages and asks of those alone.
pub(crate) fn offers<'a, M: 'a>(here: Here<'a>, say: fn(Hover) -> M) -> impl Offers<M> + 'a {
    Typed {
        here,
        say,
        may_fill: false,
    }
}

/// The offers for message text typed on `track` in the app's own messages; none without a track.
pub(crate) fn of_app(app: &App, track: Option<TrackId>) -> Option<Completing<'_, Message>> {
    in_app(app, track, false)
}

/// The offers for a Triggers device's new row.
pub(crate) fn of_new_row(app: &App, track: Option<TrackId>) -> Option<Completing<'_, Message>> {
    in_app(app, track, true)
}

fn in_app(app: &App, track: Option<TrackId>, may_fill: bool) -> Option<Completing<'_, Message>> {
    let here = Here::of(app.project(), track?, &app.snapshot.automation)?;
    let typed = Typed {
        here,
        say: Message::Info,
        may_fill,
    };
    Some(Completing::new(typed, app.theme))
}

struct Typed<'a, M> {
    here: Here<'a>,
    say: fn(Hover) -> M,
    /// Whether braces may also hold a fill, which makes a row of each value (`{1..8}`, `{red, blue}`): the
    /// list then opens at the second letter of a name, not at the brace, where nobody can tell yet.
    may_fill: bool,
}

impl<M> Offers<M> for Typed<'_, M> {
    fn at(&self, line: &str, caret: usize) -> Option<Completion> {
        #[cfg(test)]
        tests::ASKED.set(tests::ASKED.get() + 1);
        let found = self.here.completion(line, caret)?;
        let begun = &line[found.word..found.replaces.end];
        let at_brace = line[..found.word].ends_with('{');
        (!self.may_fill || !at_brace || begun.chars().count() > 1).then_some(found)
    }

    fn held(&self, reference: &Reference) -> Option<Held> {
        self.here.held(reference)
    }

    fn lit(&self, source: Source, lit: Option<(&str, &Completion, usize)>) -> M {
        (self.say)(match lit {
            Some((line, completion, index)) => {
                let told = told(&self.here, line, completion, index);
                Hover::Enter(source, Id::MessageField, Some(Subject::Offer(told.into())))
            }
            None => Hover::Leave(source),
        })
    }

    fn word(&self, source: Source, line: &str, caret: usize) -> Option<M> {
        let subject = Subject::InMessage(self.here.track_id(), line.to_owned(), caret);
        let blank = line.trim().is_empty();
        let hover = Hover::Enter(source, Id::MessageField, (!blank).then_some(subject));
        Some((self.say)(hover))
    }
}

/// What the Info View says of an offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Told {
    pub track: TrackId,
    pub head: String,
    /// A sentence without its stop: the value now goes on after it.
    pub text: String,
    /// What the value now is read of.
    pub reads: Option<Reference>,
    /// What follows the value now.
    pub more: String,
    pub example: String,
}

fn a(gives: &str) -> String {
    let article = if gives.starts_with(['A', 'E', 'I', 'O', 'U']) {
        "an"
    } else {
        "a"
    };
    format!("{article} {gives}")
}

fn told(here: &Here<'_>, line: &str, completion: &Completion, index: usize) -> Told {
    let offer: &Offer = &completion.offers[index];
    // A setter's left side writes what it names; everything else reads it.
    let before = &line[..completion.replaces.start];
    let writes = !line.trim_start().starts_with('/')
        && line.split_whitespace().next() != Some("abs")
        && !before.contains('=');
    let typed = &offer.inserts;
    let example = if writes {
        format!("{typed} = …")
    } else {
        format!("{{{typed}}}")
    };
    let does = if writes {
        "A setter writes it"
    } else {
        "Reads the value in force at the hit's beat"
    };
    let reads = offer.reference().cloned();
    let blank = Told {
        track: here.track_id(),
        head: typed.clone(),
        text: String::new(),
        reads,
        more: String::new(),
        example,
    };
    // The other Surfaces with this key.
    let others = |own: &Reference| -> Vec<&str> {
        let theirs = completion
            .offers
            .iter()
            .filter_map(|other| match &other.kind {
                OfferKind::Parameter {
                    reference, surface, ..
                } if reference.parameter == own.parameter && reference.surface != own.surface => {
                    Some(surface.as_str())
                }
                _ => None,
            });
        let mut names: Vec<&str> = theirs.collect();
        names.dedup();
        names
    };
    match &offer.kind {
        OfferKind::Name(name, _) => Told {
            head: if name.is_scope() {
                name.inserts.to_owned()
            } else {
                name.form.to_owned()
            },
            text: name.line.trim_end_matches('.').to_owned(),
            example: name.example.to_owned(),
            ..blank
        },
        OfferKind::Parameter { surface, .. } | OfferKind::Variable { surface, .. }
            if !offer.available =>
        {
            Told {
                text: format!(
                    "Two Surfaces on this track have it, and nothing tells them apart. To type it, rename one: {surface}"
                ),
                reads: None,
                example: String::new(),
                ..blank
            }
        }
        OfferKind::Parameter {
            name,
            surface,
            gives,
            reference,
            ..
        } => Told {
            text: format!("{name} on {surface}, {}. {does}", a(gives)),
            more: match others(reference).as_slice() {
                [] => String::new(),
                [one] => format!(
                    " {one} has this key too, so each row writes the form that names its Surface."
                ),
                several => format!(
                    " {} have this key too, so each row writes the form that names its Surface.",
                    several.join(", ")
                ),
            },
            ..blank
        },
        OfferKind::Variable { surface, gives, .. } => Told {
            text: format!("A variable of {surface}, {}. {does}", a(gives)),
            ..blank
        },
        OfferKind::Surface => Told {
            head: offer.shown.clone(),
            text: "A Surface on this track. Its parameters follow".to_owned(),
            ..blank
        },
        OfferKind::Value { .. } => {
            let sets = completion.sets.as_ref();
            let left = sets.map_or_else(String::new, Reference::text);
            // Every one of them, however few what is typed leaves on offer.
            let setter = format!("{left} =");
            let all = here.completion(&setter, setter.len());
            let all = all.as_ref().map_or(&completion.offers, |all| &all.offers);
            let values: Vec<&str> = (all.iter())
                .filter(|offer| matches!(offer.kind, OfferKind::Value { .. }))
                .map(|offer| offer.shown.as_str())
                .collect();
            let name = sets.and_then(|sets| here.held(sets)).map_or_else(
                || left.clone(),
                |held| {
                    let kind = if held.chooses { ", an Enum" } else { "" };
                    format!("{} on {}{kind}", held.name, held.surface)
                },
            );
            Told {
                text: format!(
                    "{name}. A setter takes one of its options: {}",
                    values.join(", ")
                ),
                reads: sets.cloned(),
                example: format!("{left} = {typed}"),
                head: left,
                ..blank
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
