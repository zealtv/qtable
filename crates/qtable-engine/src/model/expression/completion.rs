//! What may be typed at a caret in message text (built 2026-12-27): the names on offer there, in the
//! order they are listed, and what each types. Only what the engine takes at that place is offered,
//! from the names the parser reads ([`NAMES`]) and the keys and variables the track's Surfaces hold,
//! so a list built from it can't drift from the language.
//!
//! The text is read as the grammar reads it, forward from the brace or the `=` that opens an
//! expression, but only as far as the caret, and text that wouldn't parse yet is no matter: a line being
//! typed seldom does. The word the caret is in counts whole, to its right too, so a word is never left with
//! the end of another one.
use super::grammar::{Op, ends_run, ident_len, key_len, number_len, read_len};
use super::*;
use crate::model::message::expression_end;
use crate::model::setter::assignment;
use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

/// How many letters open the names where a value starts, other than first of all: a bare word is
/// text there (`pick(n, s, e, w)`), and one letter would open them at each.
const LETTERS: usize = 2;

/// What is on offer at a caret.
#[derive(Clone, Debug, PartialEq)]
pub struct Completion {
    /// The bytes of the line that an offer's text goes in place of.
    pub replaces: Range<usize>,
    /// Where the word being typed starts: after a scope's dot, where it has one.
    pub word: usize,
    /// At least one, best first.
    pub offers: Vec<Offer>,
    /// The offer to light first: the one that is exactly what is typed, else the first that can be taken.
    pub first: usize,
    /// The names of the Surfaces that [`Offer::group`] counts in, where the track has several.
    pub groups: Vec<String>,
    /// What the setter writes, where its values are on offer.
    pub sets: Option<Reference>,
}

/// One name or value on offer.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    /// What taking it types, in place of [`Completion::replaces`].
    pub inserts: String,
    /// What names it in a list: what it types after the scope already there.
    pub shown: String,
    pub kind: OfferKind,
    /// The Surface it is on, in [`Completion::groups`].
    pub group: Option<usize>,
    /// Whether typing it names something: false where two Surfaces of one name both have the key,
    /// or two have a variable of the name, until one is renamed.
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum OfferKind {
    /// A name of the language; a scope with how many names follow its dot on this track.
    Name(&'static Name, Option<usize>),
    /// A Surface's parameter, or one argument of it.
    Parameter {
        reference: Reference,
        /// As the Surface shows it: `Opacity`, `Pos · y`.
        name: String,
        surface: String,
        /// `Int`, `Float`, `Bool` or `String`, or `Enum` for one that chooses.
        gives: &'static str,
    },
    Variable {
        reference: Reference,
        surface: String,
        gives: &'static str,
    },
    /// The name of a Surface on the track.
    Surface,
    /// A value a setter's control chooses from.
    Value {
        /// As its control shows it.
        label: String,
        /// The control's number that holds it.
        number: f64,
    },
}

impl Offer {
    /// What its text is a read of, where it is one of a Surface's.
    pub fn reference(&self) -> Option<&Reference> {
        match &self.kind {
            OfferKind::Parameter { reference, .. } | OfferKind::Variable { reference, .. } => {
                Some(reference)
            }
            _ => None,
        }
    }
}

impl Completion {
    /// `line` with the offer at `index` taken, and the byte the caret goes to, after it.
    pub fn take(&self, line: &str, index: usize) -> Option<(String, usize)> {
        let offer = self.offers.get(index).filter(|offer| offer.available)?;
        let (before, after) = (&line[..self.replaces.start], &line[self.replaces.end..]);
        let text = format!("{before}{}{after}", offer.inserts);
        Some((text, before.len() + offer.inserts.len()))
    }

    /// Whether the offer at `index` is what `line` already holds there.
    pub fn is_typed(&self, line: &str, index: usize) -> bool {
        self.offers
            .get(index)
            .is_some_and(|offer| offer.inserts == line[self.replaces.clone()])
    }
}

/// Where on a line an expression stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    /// Between a message's braces.
    Braces(Place),
    /// What a setter writes: a Surface value alone.
    Left,
    /// What a setter gives it.
    Right,
}

const IN_ADDRESS: Side = Side::Braces(Place::Address);

/// What no address takes. Each is worked out from the tempo of the send and may have no value, and an
/// address needs one at every send.
const NOT_IN_ADDRESS: [&str; 2] = ["ms(", "sec("];

impl Side {
    fn takes(self, field: &FieldDef) -> bool {
        // As a read resolves: an argument that takes a variable has no value of its own, and a
        // Text control's can't be read. An address never takes a String from a Surface.
        field.variable.is_none()
            && field.control != Control::Text
            && !(self == Self::Braces(Place::Address) && field.value_type == FieldType::String)
    }

    fn takes_variable(self, variable: &PathVariable) -> bool {
        matches!(self, Self::Left | Self::Braces(Place::Address))
            || variable.values.read_type() != ReadType::Mixed
    }
}

/// The word at the caret.
struct Word<'a> {
    asks: Asks<'a>,
    replaces: Range<usize>,
    /// Where the part being completed starts.
    start: usize,
}

enum Asks<'a> {
    /// A value's first letters, from the scopes and the functions; `opened` where the
    /// expression opens there, which offers them at once.
    Name { typed: &'a str, opened: bool },
    /// What follows a scope's dot, on the Surface it names where it names one.
    Key {
        scope: &'static str,
        surface: Option<String>,
        typed: &'a str,
    },
    /// The name in `surface("`.
    Surface { scope: &'static str, typed: String },
}

/// The word at `caret` in the expression that `line` holds at `within`.
fn word_at(line: &str, within: Range<usize>, caret: usize, side: Side) -> Option<Word<'_>> {
    let Range { start: open, end } = within;
    let mut at = open;
    // Whether a value may start here, rather than an operator, a comma or the end.
    let mut value = true;
    loop {
        let rest = &line[at..end];
        let next = at + rest.len() - rest.trim_start().len();
        if at == open {
            // Nothing typed yet: straight after the brace, or anywhere before a setter's end.
            let nothing = match side {
                Side::Braces(_) => {
                    caret == open && line[open..end].chars().next().is_none_or(ends_run)
                }
                Side::Right => (open..=next).contains(&caret) && next == end,
                Side::Left => false,
            };
            if nothing {
                return Some(Word {
                    asks: Asks::Name {
                        typed: "",
                        opened: true,
                    },
                    replaces: caret..caret,
                    start: caret,
                });
            }
        }
        // Between braces, only straight after the brace.
        let first = at == open && (next == open || !matches!(side, Side::Braces(_)));
        at = next;
        if at >= caret {
            return None;
        }
        let rest = &line[at..end];
        let c = rest.chars().next()?;
        match c {
            '{' | '}' => return None,
            '"' => {
                at += quote_len(rest)?;
                value = false;
            }
            '(' | ',' => {
                at += 1;
                value = true;
            }
            // A draw name follows a `;`, which names nothing that is there.
            ')' | ';' => {
                at += 1;
                value = false;
            }
            c if !value && c.is_ascii() && Op::of(c as u8).is_some() => {
                at += 1;
                value = true;
            }
            _ => {
                let run = &rest[..rest.find(ends_run).unwrap_or(rest.len())];
                if !value {
                    at += run.len();
                    continue;
                }
                // A minus before a read or a call, which the grammar takes; a number has its own.
                let negated = rest.strip_prefix('-').map(str::trim_start);
                if side != Side::Left
                    && number_len(run).is_none()
                    && negated.is_some_and(|after| !after.starts_with('-'))
                {
                    at += 1;
                    continue;
                }
                value = false;
                let ident = ident_len(run);
                let bracket = rest[run.len()..].trim_start().starts_with('(');
                if let Some(scope) = Reference::scope_of(run)
                    && !Reference::names_variable(scope)
                    && rest[run.len()..].starts_with('(')
                {
                    match named_at(line, at..end, caret, scope)? {
                        Ok(word) => return Some(word),
                        Err(after) => at = after,
                    }
                } else if let Some(len) = read_len(run) {
                    let scope = &run[..run.find('.')?];
                    let key = at + scope.len() + 1;
                    if caret <= at + len {
                        let scope = SCOPES_READ.into_iter().find(|known| *known == scope)?;
                        return (caret >= key).then(|| Word {
                            asks: Asks::Key {
                                scope,
                                surface: None,
                                typed: &line[key..at + len],
                            },
                            replaces: at..at + len,
                            start: key,
                        });
                    }
                    at += len;
                } else if let Some(len) = number_len(run) {
                    at += len;
                } else {
                    // One bare name, taken whole with its hyphens and slashes.
                    if caret <= at + run.len() {
                        return (ident == run.len() && !bracket).then(|| Word {
                            asks: Asks::Name {
                                typed: run,
                                opened: first,
                            },
                            replaces: at..at + run.len(),
                            start: at,
                        });
                    }
                    at += run.len();
                }
            }
        }
        if side == Side::Left {
            // A Surface value alone.
            return None;
        }
    }
}

/// The scopes with names after their dot: every one the parser reads.
const SCOPES_READ: [&str; 7] = ["surface", "target", "var", "path", "hit", "clip", "set"];

/// The length of the quoted text `text` opens with, its quotes included; None where it never closes.
fn quote_len(text: &str) -> Option<usize> {
    let mut escaped = false;
    text.char_indices().skip(1).find_map(|(at, c)| {
        let closes = c == '"' && !escaped;
        escaped = c == '\\' && !escaped;
        closes.then_some(at + 1)
    })
}

/// Quoted text without its escapes, as far as it is typed.
fn unescaped(text: &str) -> String {
    let mut chars = text.chars();
    let mut plain = String::new();
    while let Some(c) = chars.next() {
        plain.extend(if c == '\\' { chars.next() } else { Some(c) });
    }
    plain
}

/// The word at `caret` in the read that names its Surface (`surface("Layer B").opacity`) at the
/// start of `within`, or the byte after the read where the caret is past it.
fn named_at<'a>(
    line: &'a str,
    within: Range<usize>,
    caret: usize,
    scope: &'static str,
) -> Option<Result<Word<'a>, usize>> {
    let Range { start, end } = within;
    let quote = start + scope.len() + 1;
    let quoted = line[quote..end]
        .starts_with('"')
        .then(|| &line[quote..end])?;
    let name = quote + 1;
    let word = |typed: &str, end: usize| Word {
        asks: Asks::Surface {
            scope,
            typed: unescaped(typed),
        },
        replaces: start..end,
        start: name,
    };
    let Some(len) = quote_len(quoted) else {
        // Not closed yet: what is typed ends at the caret.
        return (caret >= name).then(|| Ok(word(&line[name..caret], caret)));
    };
    let closed = quote + len;
    let after = &line[closed..end];
    if caret < closed {
        let tail = [").", ")"].into_iter().find(|tail| after.starts_with(tail));
        return (caret >= name).then(|| {
            Ok(word(
                &line[name..closed - 1],
                closed + tail.map_or(0, str::len),
            ))
        });
    }
    let Some(keys) = after.strip_prefix(").") else {
        return Some(Err(closed));
    };
    let key = closed + 2;
    let after = key + key_len(keys);
    if caret > after {
        return Some(Err(after));
    }
    (caret >= key).then(|| {
        Ok(Word {
            asks: Asks::Key {
                scope,
                surface: Some(unescaped(&line[name..closed - 1])),
                typed: &line[key..after],
            },
            replaces: start..after,
            start: key,
        })
    })
}

/// The braces of a message that `caret` is between: what they hold, and where they stand.
fn braces_at(line: &str, caret: usize) -> Option<(Range<usize>, Place)> {
    let mut at = line.len() - line.trim_start().len();
    if line[at..].split_whitespace().next() == Some("abs") {
        at += "abs".len();
        at += line[at..].len() - line[at..].trim_start().len();
    }
    // The bytes the braces opened at `open` hold. Where they never close, what follows the word at
    // the caret is taken for the rest of the message, which stood there before the brace was typed.
    let held = |open: usize| {
        let close = expression_end(&line[open + 1..]).map(|close| open + 1 + close);
        open + 1..close.unwrap_or_else(|| {
            let end = caret + key_len(&line[caret..]);
            let quoted = ["\").", "\")"].into_iter();
            end + quoted
                .filter(|close| line[end..].starts_with(close))
                .map(str::len)
                .max()
                .unwrap_or(0)
        })
    };
    while at < caret {
        let c = line[at..].chars().next()?;
        if c.is_whitespace() {
            break;
        }
        if c == '{' {
            let held = held(at);
            if caret <= held.end {
                return Some((held, Place::Address));
            }
            at = held.end;
        }
        at += c.len_utf8();
    }
    while at < caret {
        let rest = &line[at..];
        at += match rest.chars().next()? {
            c if c.is_whitespace() => c.len_utf8(),
            '"' => quote_len(rest)?,
            '{' => {
                let held = held(at);
                if caret <= held.end {
                    return Some((held, Place::Argument));
                }
                held.end + 1 - at
            }
            _ => rest.find(char::is_whitespace)?,
        };
    }
    None
}

/// How well a name answers what is typed.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Match {
    /// It begins with it.
    Begins,
    /// The name it is shown by, or a later part of its key, does.
    Inside,
}

fn begins(name: &str, typed: &str) -> bool {
    name.get(..typed.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(typed))
}

/// How a Surface's key, shown as `name`, answers `typed`.
fn key_match(key: &str, name: &str, typed: &str) -> Option<Match> {
    if begins(key, typed) {
        return Some(Match::Begins);
    }
    let inside = begins(name, typed) || key.split(['-', '_', '.']).any(|part| begins(part, typed));
    inside.then_some(Match::Inside)
}

type Ranked = Vec<(Match, Offer)>;

impl Track {
    /// What may be typed at byte `caret` of `line`, one line of a message's text on this track; None
    /// where nothing is on offer, or where what is typed is already the only name that begins so.
    pub fn completion(
        &self,
        definitions: &Definitions,
        line: &str,
        caret: usize,
    ) -> Option<Completion> {
        if !line.is_char_boundary(caret) {
            return None;
        }
        let start = line.trim_start();
        if start.starts_with("--") {
            return None;
        }
        if start.starts_with('/') || start.split_whitespace().next() == Some("abs") {
            let (held, place) = braces_at(line, caret)?;
            let side = Side::Braces(place);
            let word = word_at(line, held, caret, side)?;
            return self.answer(definitions, line, word, side, Values::default());
        }
        let left = line.len() - start.len();
        let Some((at, assign)) = assignment(line) else {
            let word = word_at(line, left..line.len(), caret, Side::Left)?;
            return self.answer(definitions, line, word, Side::Left, Values::default());
        };
        if caret <= at.start {
            let word = word_at(line, left..at.start, caret, Side::Left)?;
            return self.answer(definitions, line, word, Side::Left, Values::default());
        }
        if caret < at.end || line[at.end..].starts_with('=') {
            return None;
        }
        let values = if assign == Assign::Set {
            self.values_of(definitions, line[left..at.start].trim())
        } else {
            Values::default()
        };
        let word = word_at(line, at.end..line.len(), caret, Side::Right);
        // A value may hold what ends a name (`two-step`, `0.5`), so it is matched by all that is typed.
        let typed = line[at.end..].trim();
        let from = line.len() - line[at.end..].trim_start().len();
        let within = (from + 1..=from + typed.len()).contains(&caret);
        let word = match word {
            Some(word) => word,
            None if within && !values.choices.is_empty() && !typed.starts_with('"') => Word {
                asks: Asks::Name {
                    typed,
                    opened: false,
                },
                replaces: from..from + typed.len(),
                start: from,
            },
            None => return None,
        };
        self.answer(definitions, line, word, Side::Right, values)
    }

    /// The values that `=` chooses from for the setter whose left side is `left`.
    fn values_of(&self, definitions: &Definitions, left: &str) -> Values {
        let target = Expression::parse(left, Place::Argument).ok();
        let Some(reference) = target.as_ref().and_then(Expression::reference) else {
            return Values::default();
        };
        let choices = self
            .resolve_setter(definitions, reference)
            .map(|setter| setter.choices())
            .unwrap_or_default();
        Values {
            sets: Some(reference.clone()),
            choices,
        }
    }

    fn answer(
        &self,
        definitions: &Definitions,
        line: &str,
        word: Word<'_>,
        side: Side,
        values: Values,
    ) -> Option<Completion> {
        let mut groups = Vec::new();
        let mut sets = None;
        let ranked = match &word.asks {
            Asks::Name { typed, opened } => {
                // `true` and `false` are whole as they stand.
                if matches!(*typed, "true" | "false") && values.choices.is_empty() {
                    return None;
                }
                // The values of the control come first, and alone until something is typed.
                let mut ranked = ranked(values.offers(typed));
                if !ranked.is_empty() {
                    sets = values.sets;
                }
                let whole = ident_len(typed) == typed.len();
                let enough = *opened || typed.chars().count() >= LETTERS;
                if whole && enough && !(typed.is_empty() && !ranked.is_empty()) {
                    ranked.extend(self.names(definitions, typed, side));
                }
                ranked
            }
            Asks::Surface { scope, typed } => ranked(self.surface_names(definitions, scope, typed)),
            Asks::Key {
                scope,
                surface,
                typed,
            } => match *scope {
                "hit" | "clip" | "set" if side == Side::Left => return None,
                "hit" | "clip" | "set" => reads_of_scope(scope, typed),
                _ => {
                    let surfaces: Vec<_> = self.surfaces(definitions).collect();
                    let mut held = if Reference::names_variable(scope) {
                        variables(&surfaces, scope, typed, side)
                    } else {
                        self.keys(
                            definitions,
                            &surfaces,
                            (scope, surface.as_deref()),
                            typed,
                            side,
                        )
                    };
                    // Each Surface's stand together, the one with the best answer first.
                    let mut order: Vec<_> = (0..surfaces.len())
                        .filter_map(|at| {
                            let own = held.iter().filter(|(_, offer)| offer.group == Some(at));
                            Some((own.map(|(rank, _)| *rank).min()?, at))
                        })
                        .collect();
                    order.sort();
                    let place =
                        |offer: &Offer| order.iter().position(|(_, at)| offer.group == Some(*at));
                    held.sort_by_key(|(rank, offer)| (place(offer), *rank));
                    let several = surfaces.len() > 1 && surface.is_none();
                    for (_, offer) in &mut held {
                        offer.group = place(offer).filter(|_| several);
                    }
                    if several {
                        let names = order
                            .iter()
                            .map(|(_, at)| surfaces[*at].device.name.clone());
                        groups = names.collect();
                    }
                    held
                }
            },
        };
        let typed = &line[word.replaces.clone()];
        let exact = ranked.iter().position(|(_, offer)| offer.inserts == typed);
        let begin = ranked.iter().filter(|(rank, _)| *rank == Match::Begins);
        if ranked.is_empty() || (exact.is_some() && begin.count() == 1) {
            return None;
        }
        let offers: Vec<_> = ranked.into_iter().map(|(_, offer)| offer).collect();
        let first = exact
            .or_else(|| offers.iter().position(|offer| offer.available))
            .unwrap_or(0);
        Some(Completion {
            replaces: word.replaces,
            word: word.start,
            offers,
            first,
            groups,
            sets,
        })
    }

    /// The scopes and functions that begin with `typed`.
    fn names(&self, definitions: &Definitions, typed: &str, side: Side) -> Ranked {
        let offer = |name: &'static Name| {
            let count = name.is_scope().then(|| {
                let surfaces = self.surfaces(definitions);
                if Reference::names_variable(name.name()) {
                    surfaces
                        .flat_map(|surface| surface.variables())
                        .filter(|variable| side.takes_variable(variable))
                        .count()
                } else {
                    surfaces
                        .flat_map(|surface| surface.parameters())
                        .flat_map(|parameter| &parameter.fields)
                        .filter(|field| side.takes(field))
                        .count()
                }
            });
            let named = Offer {
                inserts: name.inserts.to_owned(),
                shown: name.inserts.to_owned(),
                kind: OfferKind::Name(name, count),
                group: None,
                available: true,
            };
            // A scope with nothing to name on this track isn't one to type.
            (count != Some(0)).then_some((Match::Begins, named))
        };
        NAMES
            .iter()
            .filter(|name| side != Side::Left || name.is_scope())
            .filter(|name| side != IN_ADDRESS || !NOT_IN_ADDRESS.contains(&name.inserts))
            .filter(|name| name.inserts.starts_with(typed))
            .filter_map(offer)
            .collect()
    }

    /// The names of this track's Surfaces, each once.
    fn surface_names(&self, definitions: &Definitions, scope: &str, typed: &str) -> Ranked {
        let mut seen = HashSet::new();
        self.surfaces(definitions)
            .filter(|surface| Reference::can_name(&surface.device.name))
            .filter(|surface| seen.insert(surface.device.name.as_str()))
            .filter_map(|surface| {
                let name = &surface.device.name;
                let offer = Offer {
                    inserts: format!("{}.", opening(scope, Some(name))),
                    shown: name.clone(),
                    kind: OfferKind::Surface,
                    group: None,
                    available: self.surface_name(definitions, surface.id()).is_some(),
                };
                Some((key_match(name, name, typed)?, offer))
            })
            .collect()
    }

    /// The parameters of `surfaces`, or of the one `scope` names, that answer `typed`: a row for each
    /// argument that has a value to read.
    fn keys(
        &self,
        definitions: &Definitions,
        surfaces: &[SurfaceView<'_>],
        (scope, named): (&'static str, Option<&str>),
        typed: &str,
        side: Side,
    ) -> Ranked {
        let mut ranked = Vec::new();
        // How many Surfaces hold each key: one that several do needs its Surface's name.
        let mut holders: HashMap<&str, usize> = HashMap::new();
        for parameter in surfaces.iter().flat_map(SurfaceView::parameters) {
            *holders.entry(&parameter.key.0).or_default() += 1;
        }
        let known = surfaces
            .iter()
            .map(|s| self.surface_name(definitions, s.id()));
        for (at, (surface, unique)) in surfaces.iter().zip(known).enumerate() {
            if named.is_some() && unique != named {
                continue;
            }
            for parameter in surface.parameters() {
                let shared = holders
                    .get(parameter.key.0.as_str())
                    .is_some_and(|n| *n > 1);
                let several = parameter.fields.len() > 1;
                let only = FieldDef::only_control(&parameter.fields);
                for (position, field) in parameter.fields.iter().enumerate() {
                    if !side.takes(field) {
                        continue;
                    }
                    let key = match several {
                        true => Cow::Owned(format!("{}.{}", parameter.key.0, field.key.0)),
                        false => Cow::Borrowed(parameter.key.0.as_str()),
                    };
                    let mut name = parameter.display_name().to_owned();
                    // As the face labels it (`ParameterDef::field_spec`): the only one with a control
                    // by the parameter's name alone, else with its own name, or `Arg 2` without one.
                    if several && only != Some(position) {
                        name = format!("{name} · {}", field.display_name(position));
                    }
                    let Some(rank) = key_match(&key, &name, typed) else {
                        continue;
                    };
                    let by_name = named.is_some() || shared;
                    let reference = Reference {
                        parameter: parameter.key.clone(),
                        field: several.then(|| field.key.clone()),
                        scope,
                        surface: unique.filter(|_| by_name).map(str::to_owned),
                    };
                    let inserts = reference.text();
                    let shown = if shared && named.is_none() && unique.is_some() {
                        inserts.clone()
                    } else {
                        key.into_owned()
                    };
                    let gives = match field.control {
                        Control::Enum => "Enum",
                        _ => type_name(field.value_type),
                    };
                    let kind = OfferKind::Parameter {
                        reference,
                        name,
                        surface: surface.device.name.clone(),
                        gives,
                    };
                    let offer = Offer {
                        inserts,
                        shown,
                        kind,
                        group: Some(at),
                        available: unique.is_some() || !by_name,
                    };
                    ranked.push((rank, offer));
                }
            }
        }
        ranked
    }
}

/// The values a setter's control chooses from, and what the setter writes.
#[derive(Default)]
struct Values {
    sets: Option<Reference>,
    choices: Vec<crate::model::setter::Choice>,
}

impl Values {
    fn offers(&self, typed: &str) -> Ranked {
        self.choices
            .iter()
            .filter_map(|choice| {
                let bare = choice.text.trim_start_matches('"');
                let rank = if begins(bare, typed) {
                    Match::Begins
                } else {
                    begins(&choice.label, typed).then_some(Match::Inside)?
                };
                let offer = Offer {
                    inserts: choice.text.clone(),
                    shown: choice.text.clone(),
                    kind: OfferKind::Value {
                        label: choice.label.clone(),
                        number: choice.number,
                    },
                    group: None,
                    available: true,
                };
                Some((rank, offer))
            })
            .collect()
    }
}

/// `offers` best first, otherwise in the order they came.
fn ranked(mut offers: Ranked) -> Ranked {
    offers.sort_by_key(|(rank, _)| *rank);
    offers
}

/// The reads of `scope` (`hit`, `clip` or `set`) that begin with `typed`.
fn reads_of_scope(scope: &str, typed: &str) -> Ranked {
    NAMES
        .iter()
        .filter(|name| !name.is_function())
        .filter_map(|name| {
            let key = name.inserts.strip_prefix(scope)?.strip_prefix('.')?;
            let offer = Offer {
                inserts: name.inserts.to_owned(),
                shown: key.to_owned(),
                kind: OfferKind::Name(name, None),
                group: None,
                available: true,
            };
            key.starts_with(typed).then_some((Match::Begins, offer))
        })
        .collect()
}

/// The variables of `surfaces` that answer `typed`.
fn variables(surfaces: &[SurfaceView<'_>], scope: &'static str, typed: &str, side: Side) -> Ranked {
    let mut holders: HashMap<&str, usize> = HashMap::new();
    for variable in surfaces.iter().flat_map(SurfaceView::variables) {
        *holders.entry(&variable.name).or_default() += 1;
    }
    let mut ranked = Vec::new();
    for (at, surface) in surfaces.iter().enumerate() {
        for variable in surface.variables() {
            let Some(rank) = key_match(&variable.name, &variable.name, typed)
                .filter(|_| side.takes_variable(variable))
            else {
                continue;
            };
            let reference = Reference {
                scope,
                ..Reference::variable(&variable.name)
            };
            let offer = Offer {
                inserts: reference.text(),
                shown: variable.name.clone(),
                kind: OfferKind::Variable {
                    reference,
                    surface: surface.device.name.clone(),
                    gives: type_name(variable.values.read_type().field_type()),
                },
                group: Some(at),
                available: holders.get(variable.name.as_str()) == Some(&1),
            };
            ranked.push((rank, offer));
        }
    }
    ranked
}

fn type_name(ty: FieldType) -> &'static str {
    match ty {
        FieldType::Int => "Int",
        FieldType::Float => "Float",
        FieldType::Bool => "Bool",
        FieldType::String => "String",
        FieldType::Colour => "Colour",
    }
}

#[cfg(test)]
mod tests;
