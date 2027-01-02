//! The names on offer where a script takes an expression: in its messages, those a message field offers and what a
//! row lends its messages; in the braces after `chance`, those of them that give a number. Nothing is offered among a
//! row's marks and other words.
use super::colour;
use crate::control::completion::{Completing, Held, Offers};
use crate::control::help::Source;
use crate::control::tall_text::TallText;
use crate::drafts::Controls;
use crate::info::Here;
use crate::inspector::Message;
use qtable_engine::model::{Completion, Name, Offer, OfferKind, ROW_NAMES, Reference};
use qtable_engine::script::{reference::edge, row_braces};
use std::borrow::Cow;

/// The read that every message has, beside which the row's stand in the list.
const COUNT: &str = "hit.n";
const SCOPE: &str = "hit.";

/// The offers for the text of a clip on the track `here` stands on.
pub(super) fn of<'a>(
    here: Option<Here<'a>>,
    controls: &Controls<'_>,
    text: &'a TallText,
) -> Option<Completing<'a, Message>> {
    let message = crate::completion::offers(here?, Message::Info);
    let edge = || edge(&text.text()).len();
    Some(Completing::new(InMessages(message, edge), controls.theme()))
}

/// The offers of a message's line, `T`, for the messages and expressions that stand in a script's lines, and how far in
/// each of its rows starts.
pub(super) struct InMessages<T, E>(pub(super) T, pub(super) E);

impl<T, E: Fn() -> usize> InMessages<T, E> {
    /// The whole text is read for it, so only where `line` is set in at all.
    fn edge(&self, line: &str) -> usize {
        match line.starts_with(char::is_whitespace) {
            true => (self.1)(),
            false => 0,
        }
    }
}

/// The part of a script's line that an expression stands in, as the line of a message.
struct Part<'a> {
    message: Cow<'a, str>,
    /// The bytes of the line before it.
    before: usize,
    /// Whether it must give a number.
    number: bool,
}

/// A message's value, whose braces follow.
const VALUE: &str = "/ ";

/// The part that the caret stands in, at the byte `caret`, where the script's rows start `edge` bytes in.
fn part(line: &str, caret: usize, edge: usize) -> Option<Part<'_>> {
    let braces = row_braces(line, edge);
    if let Some(own) = braces.iter().find(|braces| braces.hold(caret)) {
        return own.read.then(|| Part {
            message: format!("{VALUE}{}", &line[own.at.clone()]).into(),
            // `chance` stands before them.
            before: own.at.start - VALUE.len(),
            number: true,
        });
    }
    let message = colour::message(line).filter(|at| at.contains(&caret) || at.end == caret)?;
    Some(Part {
        before: message.start,
        message: line[message].into(),
        number: false,
    })
}

/// Whether what `offer` types can be a number; a Surface's name says nothing of it yet.
fn gives_number(offer: &Offer) -> bool {
    let gives = match &offer.kind {
        OfferKind::Name(name, _) => name.gives,
        OfferKind::Parameter { gives, .. } | OfferKind::Variable { gives, .. } => gives,
        OfferKind::Surface => return true,
        OfferKind::Value { .. } => return false,
    };
    !matches!(gives, "Bool" | "String" | "Enum")
}

/// Leaves what gives a number, with the same one lit where it is still there; None where nothing is left.
fn numbers(mut found: Completion) -> Option<Completion> {
    let lit = found.offers.get(found.first).cloned();
    found.offers.retain(gives_number);
    let again = |offer: &Offer| Some(offer) == lit.as_ref();
    let first = found.offers.iter().position(again);
    found.first = first
        .or_else(|| found.offers.iter().position(|offer| offer.available))
        .unwrap_or(0);
    (!found.offers.is_empty()).then_some(found)
}

impl<M, T: Offers<M>, E: Fn() -> usize> Offers<M> for InMessages<T, E> {
    fn at(&self, line: &str, caret: usize) -> Option<Completion> {
        let part = part(line, caret, self.edge(line))?;
        let start = part.before;
        let mut found = with_lent(&self.0, &part.message, caret - start)?;
        if part.number {
            found = numbers(found)?;
        }
        Some(Completion {
            replaces: found.replaces.start + start..found.replaces.end + start,
            word: found.word + start,
            ..found
        })
    }

    fn held(&self, reference: &Reference) -> Option<Held> {
        self.0.held(reference)
    }

    fn lit(&self, source: Source, lit: Option<(&str, &Completion, usize)>) -> M {
        // Of the message alone, as the list of a message field tells of it.
        let Some((line, completion, index)) = lit else {
            return self.0.lit(source, None);
        };
        let part = part(line, completion.replaces.end, self.edge(line));
        let (message, start) = part
            .filter(|part| part.before <= completion.replaces.start)
            .map_or((line.into(), 0), |part| (part.message, part.before));
        let own = Completion {
            replaces: completion.replaces.start - start..completion.replaces.end - start,
            word: completion.word - start,
            ..completion.clone()
        };
        self.0.lit(source, Some((&message, &own, index)))
    }
}

/// What is on offer in `message`, with the row's reads wherever `hit.n` may stand.
fn with_lent<M>(offers: &impl Offers<M>, message: &str, caret: usize) -> Option<Completion> {
    let letters = |text: &str| text.bytes().take_while(u8::is_ascii_lowercase).count();
    let before = message.get(..caret)?;
    let typed = before.bytes().rev().take_while(u8::is_ascii_lowercase);
    let from = caret - typed.count();
    if !message[..from].ends_with(SCOPE) {
        let mut found = offers.at(message, caret)?;
        if let Some(at) = count(&found) {
            let whole = found.word == found.replaces.start;
            let lent = ROW_NAMES.iter().map(|name| offer(name, whole));
            found.offers.splice(at + 1..at + 1, lent);
            if found.first > at {
                found.first += ROW_NAMES.len();
            }
        }
        return Some(found);
    }
    // After the dot: what may stand there is asked with nothing typed yet, since the names typed may be the row's.
    let to = from + letters(&message[from..]);
    let bare = format!("{}{}", &message[..from], &message[to..]);
    let mut found = offers.at(&bare, from)?;
    count(&found)?;
    let typed = &message[from..to];
    found
        .offers
        .extend(ROW_NAMES.iter().map(|name| offer(name, false)));
    found.offers.retain(|offer| offer.shown.starts_with(typed));
    found.replaces.end = to;
    found.first = (found.offers.iter())
        .position(|offer| offer.shown == typed)
        .unwrap_or(0);
    // Nothing is left to type of the only one.
    let done = matches!(&found.offers[..], [only] if only.shown == typed);
    (!found.offers.is_empty() && !done).then_some(found)
}

fn count(found: &Completion) -> Option<usize> {
    let mut offers = found.offers.iter();
    offers.position(|offer| offer.inserts == COUNT)
}

fn offer(name: &'static Name, whole: bool) -> Offer {
    let shown = match whole {
        true => name.inserts,
        false => name.inserts.trim_start_matches(SCOPE),
    };
    Offer {
        inserts: name.inserts.into(),
        shown: shown.into(),
        kind: OfferKind::Name(name, None),
        group: None,
        available: true,
    }
}
