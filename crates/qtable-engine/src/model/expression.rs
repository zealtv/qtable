//! Expressions in a clip's message text: one parser and one pure evaluator.
//!
//! Braces in a message hold a function call worked out at each send (decided 2026-12-15):
//! `/{pick(0..48)}/debug/id`, `/trig/gain {rand(0.2, 0.8)}`. The functions are `pick(set)`,
//! `rand(a, b)` and `shuffle(set)`, and each has a `true` twin (`truepick`, `truerand`,
//! `trueshuffle`) that draws from a seed the engine takes from the system once each time it
//! starts. `shuffle` visits every value of its set once in a random order, then a new order,
//! counted per lane: a lane's k-th hit takes the k-th value. `step(set)` (decided 2026-12-16)
//! counts the same way and sends the set in the order typed, then starts again from the first;
//! it draws nothing, so it has no `true` twin, and it may list a value more than once
//! (`step(0..3, 2..1)` goes up and back down), which `pick` and `shuffle` refuse.
//!
//! A range lists its values from the first number typed to the second, both included (decided
//! 2026-12-16): `48..0` holds the values of `0..48`, and `rand(5, 1)` takes its bounds as
//! `rand(1, 5)` does. Another spelling draws apart, so `pick(48..0)` and `pick(0..48)` differ.
//!
//! From format 29 (decided 2026-12-21) an expression may do arithmetic: `+ - * / %` with the usual
//! precedence, brackets, calls inside calls and set items that are expressions
//! (`{60 + pick(0, 3, 7, 10)}`, `{pick(0, pick(1..3) * 10)}`). [`grammar`] holds the reader, the
//! tree and its evaluator. An operator splits the text only beside a number, a call or a read; a
//! bare name is taken whole (`kick-1`, `a/b`), so a name typed before stays a name, and a set item
//! made only of numbers and operators (`1/4`) is arithmetic. A set saved by format 28 or earlier
//! has such items quoted as it opens ([`quote_older`]), so it sends what it sent.
//!
//! The functions of numbers (decided 2026-12-14, built 2026-12-22) draw nothing: `min`, `max`,
//! `clamp`, `scale`, `round`, `floor`, `ceil`, `int`, `float` and `abs` work a number out of
//! numbers, each typed by its arguments and bounded by theirs, so an address may hold them. `rand`
//! takes any two numbers as its bounds, worked out at each send where one of them draws. The maths
//! (built 2026-12-22) gives Floats: `sin`, `cos` and `tan` counting cycles, `sqrt`, `pow`, `exp`,
//! `log`, `pi()` and `mix`, with `sign` an Int and `not` a Bool; each comes from `libm`, so every platform sends the
//! same bits. A call that draws may end with a draw name (decided 2026-12-16, built 2026-12-22),
//! `pick(0..48; box)`, which keys its draw in place of its spelling, so calls with one name share
//! a draw and calls spelled alike with two names draw apart.
//!
//! `hit.n` (decided 2026-12-21, built 2026-12-22) reads the count `shuffle` and `step` use: an Int,
//! this lane's hits since the launch from 0, or a fired row's fires. It is worked out from the
//! [`Draw`] alone, so it may sit in arithmetic and in an address (`/{hit.n % 8}/on`), and a lane
//! that reads it counts its hits as a lane that steps does. `hit` has no other read,
//! except in a message a script's row sends, which may also read what the row says of the hit
//! ([`row`]).
//!
//! `chance(percent)` (decided 2026-12-21, built 2026-12-22) gives a Bool, `true` that often: the
//! percentage is any number, held between 0 and 100, and the Bool counts as 1 or 0 in arithmetic
//! (`{chance(25) * 127}`). Every function that draws has a `true` form, made by the prefix, as a
//! rule: `truechance` is one, and `step` and the functions of numbers, which draw nothing, have
//! none.
//!
//! An expression's type is fixed when it is parsed. In an argument a set is all whole numbers
//! (an Int), Floats and whole numbers (a Float), names (a String) or Bools, and `rand` follows its
//! bounds. Arithmetic gives an Int from two Ints and a Float otherwise, `/` always a Float, and
//! `%` takes the sign of its right side; a Bool counts as 1 or 0, text is refused, and an Int
//! stops at the ends of its range. A result that isn't a finite number has no value: typed
//! outright it is refused, and drawn it skips its send ([`Expression::evaluate`] gives `None`).
//! In an address every value the expression could give is checked against the address part rules
//! when it is parsed, arithmetic by the range it can reach ([`Expression::reach`]), so no send can
//! build a bad address.
//!
//! The evaluator is pure: a value is a function of the expression and a [`Draw`], the key of
//! one send (the set's seed, the voice, the hit's beat and the hit's rank among hits of its lane
//! on the same beat; for `shuffle`, the lane's own count of hits before this one in place of the
//! beat; `step` reads only that count). The expression adds its own key ([`Expression::key`]): its spelling, not the lane or
//! where it sits in its message. Each call inside arithmetic keys on its own spelling, so
//! `{rand(0, 1.0)}` and `{100 + rand(0, 1.0) * 100}` on one beat move together. So the same expression in the same clip
//! on the same beat sends the same value, on every lane and twice in one message (decided
//! 2026-12-16, before v4.2 shipped expressions): `/{pick(0..48)}/opacity 0.5` and
//! `/{pick(0..48)}/feedback 100` reach one box. In a clip's script a spelling reaches no further than
//! its row, whose key goes in with it ([`RowReads::draws`], decided 2027-01-02). The planner may build a packet again in
//! look-ahead, or once per output, and gets the same value each time.
//!
//! A **reference** (decided 2026-12-20) reads a value instead of drawing one: `{surface.opacity}`
//! sends what the clip's track's Control Surface would send for its parameter keyed `opacity`, and
//! `{surface.pos.y}` the argument keyed `y` of a parameter with several. `target.`, the scope
//! release 4.5.0 shipped, reads the same and stays as typed (decided 2026-12-21). It names the parameter by
//! its key, which renames and reorders leave alone, and its type is the parameter's own, which only
//! the track can say, so it is checked against the track where it is typed
//! (`Track::resolve_reference`) and read when its send is built. It may stand wherever a number
//! may (built 2026-12-22): alone as a whole argument, in arithmetic, as a function's argument or a
//! set's item, and in an address where the arithmetic round it keeps the part a whole number of 0
//! or more. What an expression round it sends is the track's to say too ([`Expression::typed_on`]).
//! Inside a reference a hyphen belongs to the key (`surface.gain-2`), so a later minus needs a
//! space before it.
//!
//! `{var.box}` (decided 2026-12-22, spelled `path.` in release 4.6.0; `var.` since 2026-12-23) reads
//! the path variable that its track's Surface shows as `box`: by **name**, as the Target Path's
//! braces do, and a rename rewrites the messages that read it ([`Expression::renaming_reads`]).
//! `path.` reads the same and stays as typed. It gives a whole number where all the variable's
//! values are numbers and text where all are names; one that mixes them may only stand in an
//! address. Its numbers are bounded by the variable's values ([`ReadType`]), so arithmetic on it can
//! be shown safe in an address.
//!
//! `{surface("Layer B").opacity}` (accepted 2026-12-21, built 2026-12-22) names the Surface too, by the
//! name its title bar shows, for a track where two have the key. A rename of that Surface rewrites the
//! messages on its track that name it, as a path variable's does (decided 2026-12-22).
use super::*;
use std::fmt::Write as _;

mod completion;
mod grammar;
mod names;
mod row;
mod summary;
mod typed;
pub use completion::{Completion, Offer, OfferKind};
use grammar::{Body, Call, Function, Node, Reader, Reading, Type, Value, scale};
pub use names::{NAMES, Name, NameGroup, ROW_NAMES};
pub(crate) use row::row_key;
pub use row::{RowHit, RowRead, RowReads, RowValue};
pub use summary::Summary;
pub(crate) use typed::{AtCursor, Typed, name_at, opens_read, typed_at};

/// The most values `shuffle` takes; `pick` takes any number.
pub const SHUFFLE_MAX: u64 = 1024;

/// Where an expression sits in a message, which decides what it may give.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// In the address: a whole number of 0 or more, or a name that makes an address part.
    Address,
    /// A whole argument: one OSC type, fixed when it is parsed.
    Argument,
}

/// What an expression sends. In an address everything is text, so numbers and names mix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gives {
    Int,
    Float,
    String,
    /// `true` or `false`: a set of them (`pick(true, false)`).
    Bool,
    /// Address text: whole numbers and names.
    Text,
    /// What hangs on a Surface value (`surface.x`, `surface.x * 2`): its track decides
    /// ([`Expression::typed_on`]).
    Surface,
}

/// What a reference names (`surface.pos.y`): a parameter of its track's Surface by key, and, for a
/// parameter with several arguments, one of them by key. Which Surface is the track's business
/// (`Track::resolve_reference`), unless the reference names one.
#[derive(Clone, Debug)]
pub struct Reference {
    pub parameter: EntryKey,
    /// The argument; None names a parameter's only one.
    pub field: Option<FieldKey>,
    /// The scope word it was typed with, [`Reference::SCOPE`] or [`Reference::OLD_SCOPE`], or for
    /// a path variable [`Reference::VARIABLE`] or [`Reference::OLD_VARIABLE`], so what qtable says
    /// about it spells it as the message does. Spelling only: two references that name the same
    /// argument are equal whichever word each was typed with.
    pub scope: &'static str,
    /// The Surface it names, by its shown name (`surface("Layer B").opacity`); None takes the one
    /// that has the key. A path variable's never has one.
    pub surface: Option<String>,
}

/// What a rename makes of each read: the read by its new name, or None for one it leaves alone.
pub type RenamedRead<'a> = &'a dyn Fn(&Reference) -> Option<Reference>;

/// What a reference gives one send: the type of the Surface argument it names, and the value it
/// sends then, None where it sends nothing (an Enum past its options).
#[derive(Clone, Debug, PartialEq)]
pub struct ReadValue {
    pub ty: FieldType,
    pub value: Option<OscArgument>,
}

impl ReadValue {
    /// The value as an expression works with it: a colour as its hex text.
    fn worked(self) -> Self {
        if self.ty != FieldType::Colour {
            return self;
        }
        Self {
            ty: FieldType::String,
            value: self.value.map(|value| value.convert(FieldType::String)),
        }
    }
}

/// What a reference is on its track, whatever its value: what the expression round it is checked
/// with ([`Expression::typed_on`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadType {
    /// A parameter's argument, of its own type. Its range may be edited later, so nothing but the
    /// type bounds it.
    Argument(FieldType),
    /// A path variable whose values are all whole numbers, from the first to the second.
    Whole(u32, u32),
    /// A path variable whose values are all names.
    Names,
    /// A path variable with numbers and names among its values: text in an address, and refused
    /// in an argument, which has one type.
    Mixed,
}

impl ReadType {
    /// The type its value has: text for a mix, whose numbers go into an address as text.
    pub fn field_type(self) -> FieldType {
        match self {
            Self::Argument(ty) => ty,
            Self::Whole(..) => FieldType::Int,
            Self::Names | Self::Mixed => FieldType::String,
        }
    }

    /// Whether a read of it may be an address part as it stands. A parameter's hangs on more than
    /// its type, which the reader checks.
    fn is_address_part(self) -> bool {
        match self {
            Self::Argument(_) => false,
            Self::Whole(_, high) => i32::try_from(high).is_ok(),
            Self::Names | Self::Mixed => true,
        }
    }
}

impl From<FieldType> for ReadType {
    fn from(ty: FieldType) -> Self {
        Self::Argument(ty)
    }
}

/// Why an argument can't read a path variable that mixes numbers and names.
fn mixed_refusal(text: &str) -> String {
    format!("{text} has numbers and names among its values, so it reads only in an address")
}

impl PartialEq for Reference {
    fn eq(&self, other: &Self) -> bool {
        (
            self.is_variable(),
            &self.surface,
            &self.parameter,
            &self.field,
        ) == (
            other.is_variable(),
            &other.surface,
            &other.parameter,
            &other.field,
        )
    }
}

impl Eq for Reference {}

impl std::hash::Hash for Reference {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (
            self.is_variable(),
            &self.surface,
            &self.parameter,
            &self.field,
        )
            .hash(state);
    }
}

impl Reference {
    /// The first word of every reference: the scope, the track's Control Surfaces (decided
    /// 2026-12-21, when the device took that name).
    pub const SCOPE: &str = "surface";

    /// The scope word release 4.5.0 shipped, from when the device was called a Target. It stays
    /// accepted for good, and a reference keeps it as typed (decided 2026-12-21).
    pub const OLD_SCOPE: &str = "target";

    /// The scope word of a path variable, which `parameter` then names by its shown name (decided
    /// 2026-12-23). Were a variable outside the Surface to share the word, the track's own Surface
    /// would be asked first, so a name that reads today would keep its meaning.
    pub const VARIABLE: &str = "var";

    /// The scope word release 4.6.0 shipped for a path variable. It stays accepted for good, and a
    /// reference keeps it as typed (decided 2026-12-23).
    pub const OLD_VARIABLE: &str = "path";

    /// Every scope word a reference may open with.
    const SCOPES: [&str; 4] = [
        Self::SCOPE,
        Self::OLD_SCOPE,
        Self::VARIABLE,
        Self::OLD_VARIABLE,
    ];

    /// The scope `word` is, when a reference may open with it.
    fn scope_of(word: &str) -> Option<&'static str> {
        Self::SCOPES.into_iter().find(|scope| *scope == word)
    }

    /// Whether a read that opens with `scope` names a path variable.
    fn names_variable(scope: &str) -> bool {
        scope == Self::VARIABLE || scope == Self::OLD_VARIABLE
    }

    /// A reference to the path variable shown as `name`, as Copy Reference writes it.
    pub fn variable(name: &str) -> Self {
        Self {
            parameter: EntryKey(name.to_owned()),
            field: None,
            scope: Self::VARIABLE,
            surface: None,
        }
    }

    /// Whether it names a path variable, by its shown name, rather than a parameter by its key.
    pub fn is_variable(&self) -> bool {
        Self::names_variable(self.scope)
    }

    /// A reference to `parameter`, and to `field` of a parameter with several, in the current
    /// word, as Copy Reference writes it.
    pub fn new(parameter: EntryKey, field: Option<FieldKey>) -> Self {
        Self {
            parameter,
            field,
            scope: Self::SCOPE,
            surface: None,
        }
    }

    /// The same reference to the Surface shown as `name`: `surface("Layer B").opacity`.
    pub fn on_surface(&self, name: &str) -> Self {
        Self {
            surface: Some(name.to_owned()),
            ..self.clone()
        }
    }

    /// Whether a reference can name a Surface shown as `name`: any text a message line can hold
    /// between quotes.
    pub fn can_name(name: &str) -> bool {
        !name.is_empty() && !name.contains(char::is_control)
    }

    /// The same reference spelled with `self`'s scope word, and the Surface it names: how a
    /// suggestion for it reads.
    pub fn spelled_as(&self, parameter: EntryKey, field: Option<FieldKey>) -> Self {
        Self {
            parameter,
            field,
            scope: self.scope,
            surface: self.surface.clone(),
        }
    }

    /// The text after a scope and its dot, when `text` opens with one: `opacity` from
    /// `surface.opacity` or `target.opacity`, with the scope as typed.
    fn after_scope(text: &str) -> Option<(&'static str, &str)> {
        Self::SCOPES.into_iter().find_map(|scope| {
            text.strip_prefix(scope)
                .and_then(|rest| rest.strip_prefix('.'))
                .map(|rest| (scope, rest))
        })
    }

    /// The reference as it is spelled: `surface.opacity`, `surface.pos.y`, or with the scope word
    /// it was typed with (`target.opacity`).
    pub fn text(&self) -> String {
        let opening = self.opening();
        match &self.field {
            Some(field) => format!("{opening}.{}.{}", self.parameter.0, field.0),
            None => format!("{opening}.{}", self.parameter.0),
        }
    }

    /// What comes before the key's dot: the scope word, and the Surface where it names one.
    pub(crate) fn opening(&self) -> String {
        opening(self.scope, self.surface.as_deref())
    }

    /// Whether the text between a pair of braces is spelled as a reference: `surface`, `target`,
    /// `var` or `path` then a dot, as [`Expression::parse`] reads it, so a group that a fill would
    /// otherwise take as a name (`{surface.opacity}`) is left for the message parser to read or
    /// refuse.
    pub fn spelled(inner: &str) -> bool {
        Self::after_scope(inner.trim_start()).is_some()
    }

    /// Read a reference from `rest`, the text after `scope` (and the Surface it names, `surface`)
    /// and its dot; the refusals spell what comes before the dot as typed.
    fn parse(scope: &'static str, surface: Option<&str>, rest: &str) -> ModelResult<Self> {
        let variable = Self::names_variable(scope);
        let word = scope;
        let scope = opening(word, surface);
        let scope = scope.as_str();
        let usage = if variable {
            VARIABLE_USAGE.to_owned()
        } else {
            format!(
                "a reference names a parameter by its key: {{{scope}.opacity}}, or one of its \
                 arguments: {{{scope}.pos.y}}"
            )
        };
        let keys: Vec<&str> = rest.split('.').collect();
        if let Some(stray) =
            rest.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
        {
            let c = rest[stray..].chars().next().unwrap_or(' ');
            return Err(ModelError(match c {
                ';' => "a reference draws nothing, so it takes no name".to_owned(),
                ',' => grammar::bare(&format!("{scope}.{rest}")),
                '(' | ')' => format!(
                    "a reference takes no brackets: {{{scope}.{}}}",
                    &rest[..stray]
                ),
                '[' if variable => usage,
                '[' => format!(
                    "name an argument by its key: {scope}.{}.y",
                    rest[..stray].split('.').next().unwrap_or_default()
                ),
                c if c.is_whitespace() && spaced_inside(rest, stray) => {
                    return Err(spaces_in_a_read(scope, rest));
                }
                c if c.is_whitespace() => format!(
                    "nothing may follow {scope}.{} inside its braces",
                    rest[..stray].trim_end()
                ),
                c if variable => format!("a name can't hold '{c}': {scope}.{rest}"),
                c => format!("a key can't hold '{c}': {scope}.{rest}"),
            }));
        }
        if variable {
            require(keys.len() == 1 && !rest.is_empty(), &usage)?;
            if rest.bytes().any(|c| c.is_ascii_uppercase()) {
                return Err(ModelError(format!(
                    "a variable's name is lowercase: {scope}.{}",
                    rest.to_ascii_lowercase()
                )));
            }
            validate_variable_name(rest)?;
            return Ok(Self {
                scope: word,
                ..Self::variable(rest)
            });
        }
        require(
            keys.len() <= 2 && keys.iter().all(|key| !key.is_empty()),
            &usage,
        )?;
        let parameter = EntryKey(keys[0].to_owned());
        parameter.validate().map_err(|_| key_error(keys[0]))?;
        let field = match keys.get(1) {
            Some(key) => {
                let field = FieldKey((*key).to_owned());
                field.validate().map_err(|_| key_error(key))?;
                Some(field)
            }
            None => None,
        };
        Ok(Self {
            parameter,
            field,
            scope: word,
            surface: surface.map(str::to_owned),
        })
    }
}

/// How a path variable is read, for a refusal of any other spelling.
const VARIABLE_USAGE: &str = "a variable is read by its name: {var.box}";

/// A read as far as its key's dot: the scope word, and the Surface's name in quotes where it names
/// one, with the escapes a quoted name takes: `surface("Layer B")`.
fn opening(scope: &str, surface: Option<&str>) -> String {
    match surface {
        Some(name) => format!(
            "{scope}(\"{}\")",
            name.replace('\\', "\\\\").replace('"', "\\\"")
        ),
        None => scope.to_owned(),
    }
}

/// Whether the space at byte `at` of `rest` (the text after a scope and its dot) sits inside the
/// dotted name, beside a dot (`surface. opacity`, `surface.pos .y`), rather than after a whole
/// read (`surface.opacity + 1`).
fn spaced_inside(rest: &str, at: usize) -> bool {
    let before = rest[..at].trim_end();
    let after = rest[at..].trim_start();
    before.is_empty() || before.ends_with('.') || after.starts_with('.')
}

/// The refusal for a space inside a read, with the spelling that works: the same text with its
/// spaces closed up.
fn spaces_in_a_read(scope: &str, rest: &str) -> ModelError {
    let closed: String = rest.split_whitespace().collect();
    ModelError(format!("a read has no spaces in it: {scope}.{closed}"))
}

fn key_error(key: &str) -> ModelError {
    ModelError(if key == DEVICE_ON {
        "Device On can't be read in a message".to_owned()
    } else if key.bytes().any(|c| c.is_ascii_uppercase()) {
        format!("a key is lowercase: {}", key.to_ascii_lowercase())
    } else {
        format!("'{key}' isn't a key a parameter can have")
    })
}

/// What braces hold in a message, for a brace that holds nothing.
pub(super) fn brace_hint() -> String {
    grammar::bare("")
}

/// Whether a bare word is spelled as a read that braces round it would make one: a reference
/// (`surface.opacity`, `target.opacity`, `var.box`), the count of hits or a time read (`hit.n`,
/// `clip.phase`).
pub(crate) fn spelled_as_read(name: &str) -> bool {
    Reference::after_scope(name)
        .is_some_and(|(scope, rest)| Reference::parse(scope, None, rest).is_ok())
        || grammar::hit_read(name).is_some()
}

/// Whether a bare set item was a reference to the grammar formats 25 to 28 stored
/// (`target.opacity`), which refused it in a set, so no such set holds one. `target` was the only
/// scope then: `surface.wav` was a name like any other.
fn spelled_as_older_reference(name: &str) -> bool {
    Reference::after_scope(name).is_some_and(|(scope, rest)| {
        scope == Reference::OLD_SCOPE && Reference::parse(scope, None, rest).is_ok()
    })
}

/// One expression, as typed between its braces and as parsed. Only [`Expression::parse`]
/// makes one, so every expression held is valid for the place it was parsed for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Expression {
    text: String,
    root: Root,
    gives: Gives,
    /// Its own draw key: the whole call's for a call, else its spelling ([`expression_key`]).
    key: u64,
    /// Whether any call in it draws from the session's seed too.
    fresh: bool,
    /// Whether anything in it reads its lane's count of hits.
    counts: bool,
    /// Whether anything in it reads the clip that plays the hit.
    clip: bool,
    /// The Surface values it reads among other things, once each; empty for a read that stands
    /// alone, which its root holds.
    reads: Box<[Reference]>,
    /// What the row it was typed in says of its hits; None anywhere but in a script.
    row: Option<RowReads>,
}

#[derive(Clone, Debug, PartialEq)]
enum Root {
    /// One call, the commonest expression, kept out of a box so a send reaches its items at once.
    Call(Call),
    Node(Node),
    /// `surface.` (or `target.`) and a key, alone as a whole argument: kept apart so its send
    /// fills one argument and works nothing out.
    Reference(Reference),
}

/// What an expression that isn't one call can give, for a reader to put into words (Info View):
/// worked out from the expression itself when it is typed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reach {
    /// Whole numbers from `low` to `high`, both included.
    Int {
        low: i32,
        high: i32,
    },
    /// Floats from `low` to `high`.
    Float {
        low: f32,
        high: f32,
    },
    /// A Float nothing bounds (a division by something that may be near 0).
    AnyFloat,
    Bool,
    Text,
}

impl Expression {
    /// Parse the text between an expression's braces, for `place`.
    pub fn parse(text: &str, place: Place) -> ModelResult<Self> {
        Self::parse_for(text, place, None)
    }

    fn parse_for(text: &str, place: Place, row: Option<RowReads>) -> ModelResult<Self> {
        let inner = text.trim();
        if let Some(fixed) = nested_braces(inner) {
            return Err(ModelError(format!(
                "one pair of braces holds the whole expression: {{{fixed}}}"
            )));
        }
        if let Some(refusal) = setter::inside_braces(inner) {
            return Err(refusal);
        }
        let name_end = inner
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(inner.len());
        let name = &inner[..name_end];
        let after = inner[name_end..].trim_start();
        let scope = Reference::scope_of(name);
        if let Some(scope) = scope
            && let Some(rest) = inner[name_end..].strip_prefix('.')
        {
            // Read here first wherever it stands alone, so a misspelt key is told what is wrong.
            if !in_arithmetic(rest) {
                let reference = Reference::parse(scope, None, rest.trim_end())?;
                if place == Place::Argument {
                    return Ok(Self::lone(text, reference));
                }
            }
        }
        if scope.is_some()
            && let Some(rest) = after.strip_prefix('.')
            && inner[name_end..].starts_with(char::is_whitespace)
        {
            // `{surface .opacity}`: a space before the first dot.
            return Err(spaces_in_a_read(name, rest.trim_end()));
        }
        if let Some(scope) = Reference::SCOPES
            .into_iter()
            .find(|scope| name != *scope && name.eq_ignore_ascii_case(scope))
            && after.starts_with('.')
        {
            return Err(ModelError(format!(
                "the scope is lowercase: {scope}.{}",
                after[1..].trim()
            )));
        }
        if let Some(scope) = Reference::SCOPES
            .into_iter()
            .find(|scope| name != *scope && name.eq_ignore_ascii_case(scope))
            && after.starts_with("(\"")
        {
            return Err(ModelError(format!(
                "the scope is lowercase: {scope}{after}"
            )));
        }
        if let Some(scope) = scope
            && after.is_empty()
        {
            return Err(ModelError(if Reference::names_variable(scope) {
                format!("{scope} needs a variable's name: {{var.box}}")
            } else {
                format!("{scope} needs a parameter's key: {{{scope}.opacity}}")
            }));
        }
        if inner.is_empty()
            || (!inner.contains('(') && (inner.contains("..") || inner.contains(',')))
        {
            // A set with no function round it, as Fill spells one.
            return Err(ModelError(grammar::bare(inner)));
        }
        let (node, ty, reads) = Reader::new(inner, place).in_row(row).expression()?;
        if let (Node::Read { index, .. }, Place::Argument) = (&node, place) {
            // `{(surface.opacity)}`: a read alone, in brackets.
            return Ok(Self::lone(text, reads[*index].clone()));
        }
        let gives = match (place, ty) {
            (Place::Address, _) => Gives::Text,
            (Place::Argument, Type::Int) => Gives::Int,
            (Place::Argument, Type::Float) => Gives::Float,
            (Place::Argument, Type::Bool) => Gives::Bool,
            (Place::Argument, Type::String | Type::Text) => Gives::String,
            (Place::Argument, Type::Open) => Gives::Surface,
        };
        let needs = node.needs();
        let key = match &node {
            Node::Call(call) => call.key,
            _ => expression_key(inner),
        };
        Ok(Self {
            text: text.to_owned(),
            fresh: needs.fresh,
            counts: needs.count,
            clip: needs.clip,
            root: match node {
                Node::Call(call) => Root::Call(*call),
                node => Root::Node(node),
            },
            gives,
            key,
            reads: reads.into(),
            row,
        })
    }

    /// The scope, the Surface's name and what follows the dot, where `inner` opens with a read that
    /// names its Surface: what a better refusal is worked out from.
    pub(crate) fn named_scope(inner: &str) -> Option<(&'static str, String, &str)> {
        grammar::named_scope(inner)
    }

    /// A reference that is a whole argument.
    fn lone(text: &str, reference: Reference) -> Self {
        Self {
            text: text.to_owned(),
            fresh: false,
            counts: false,
            clip: false,
            key: expression_key(text.trim()),
            root: Root::Reference(reference),
            gives: Gives::Surface,
            reads: Box::default(),
            row: None,
        }
    }

    /// What it reads, when it is a reference and nothing more (`{surface.opacity}`).
    pub fn reference(&self) -> Option<&Reference> {
        match &self.root {
            Root::Reference(reference) => Some(reference),
            Root::Call(_) | Root::Node(_) => None,
        }
    }

    /// What it reads, when its braces hold a reference and nothing more, in an address too, where
    /// [`Expression::reference`] is None since the part is worked out as text.
    pub fn lone_read(&self) -> Option<&Reference> {
        match &self.root {
            Root::Reference(reference) => Some(reference),
            Root::Node(Node::Read { index, .. }) => self.reads.get(*index),
            Root::Call(_) | Root::Node(_) => None,
        }
    }

    /// The same expression with each read that `renamed` gives another for replaced, everything else
    /// as typed; None where it gives none: what a rename does to the messages that go by the name.
    /// Only whole reads change: a quoted `"var.box"` and `var.box-2` stay. Each keeps the scope
    /// word it was typed with, whichever `renamed` gives.
    pub fn renaming_reads(&self, renamed: RenamedRead) -> Option<ModelResult<Self>> {
        if !self.references().iter().any(|read| renamed(read).is_some()) {
            return None;
        }
        let rewritten = || {
            let inner = self.text.trim();
            let lead = self.text.len() - self.text.trim_start().len();
            let mut text = self.text.clone();
            let reader = Reader::new(inner, self.place()).in_row(self.row);
            for spot in reader.read_spots()?.iter().rev() {
                // Read on its own: `references` holds one spelling of each.
                let read = Self::parse(&inner[spot.clone()], Place::Argument)?;
                if let Some(held) = read.reference()
                    && let Some(new) = renamed(held)
                {
                    let new = Reference {
                        scope: held.scope,
                        ..new
                    };
                    text.replace_range(lead + spot.start..lead + spot.end, &new.text());
                }
            }
            Self::parse_for(&text, self.place(), self.row)
        };
        Some(rewritten())
    }

    /// Every Surface value it reads, once each in the order typed.
    pub fn references(&self) -> &[Reference] {
        match &self.root {
            Root::Reference(reference) => std::slice::from_ref(reference),
            Root::Call(_) | Root::Node(_) => &self.reads,
        }
    }

    /// Where it sits: an address's expression gives text.
    fn place(&self) -> Place {
        if self.gives == Gives::Text {
            Place::Address
        } else {
            Place::Argument
        }
    }

    /// The expression read again where `types` says what each of its [`references`] is, in their
    /// order: the check its track makes.
    ///
    /// [`references`]: Self::references
    fn read_on(&self, types: &[impl Copy + Into<ReadType>]) -> ModelResult<(Node, Type)> {
        let types = |reference: &Reference| {
            self.references()
                .iter()
                .position(|read| read == reference)
                .and_then(|index| types.get(index))
                .map(|ty| -> ReadType { (*ty).into() })
        };
        let (node, ty, _) = Reader::typed(self.text.trim(), self.place(), &types)
            .in_row(self.row)
            .expression()?;
        Ok((node, ty))
    }

    /// The type it sends where `types` says what each of its [`Expression::references`] is, in
    /// their order, or why it makes no sense there (text in arithmetic, an address part that could
    /// go below 0). An address's is a String.
    pub fn typed_on(&self, types: &[impl Copy + Into<ReadType>]) -> ModelResult<FieldType> {
        if let Some(ty) = self.field_type()
            && self.references().is_empty()
        {
            return Ok(ty);
        }
        if let (Root::Reference(reference), Some(ty)) = (&self.root, types.first()) {
            let ty: ReadType = (*ty).into();
            return match ty {
                ReadType::Mixed => Err(ModelError(mixed_refusal(&reference.text()))),
                ty => Ok(ty.field_type()),
            };
        }
        if self.place() == Place::Address {
            return self.read_on(types).map(|_| FieldType::String);
        }
        self.read_on(types).map(|(_, ty)| ty.field())
    }

    /// Whether it makes sense where `types` says what each of its [`Expression::references`] is:
    /// what a send asks. An argument's types are walked in the tree; an address is read again in
    /// full, since what it may take hangs on its range too.
    pub fn fits(&self, types: &[impl Copy + Into<ReadType>]) -> bool {
        let read_type = |index: usize| types.get(index).map(|ty| -> ReadType { (*ty).into() });
        let read =
            |index: usize| read_type(index).map_or(Type::Int, |ty| Type::of(ty.field_type()));
        let mixed = || (0..types.len()).any(|index| read_type(index) == Some(ReadType::Mixed));
        match &self.root {
            _ if self.place() == Place::Argument && mixed() => false,
            Root::Reference(_) => true,
            _ if self.reads.is_empty() => true,
            // `/{var.box}`, the commonest, needs no reading again.
            Root::Node(Node::Read { index, .. })
                if read_type(*index).is_some_and(ReadType::is_address_part) =>
            {
                true
            }
            _ if self.place() == Place::Address => self.read_on(types).is_ok(),
            Root::Call(call) => call.type_with(&read).is_some(),
            Root::Node(node) => node.type_with(&read).is_some(),
        }
    }

    /// What it can give where `types` says what each of its [`Expression::references`] is; None
    /// for a read that stands alone, which nothing bounds, and where it makes no sense.
    pub fn reach_on(&self, types: &[impl Copy + Into<ReadType>]) -> Option<Reach> {
        if matches!(self.root, Root::Reference(_)) {
            return None;
        }
        let (node, ty) = self.read_on(types).ok()?;
        let span = match &node {
            Node::Call(call) => call.body_span(),
            node => node.span(),
        };
        Some(reach(ty, span))
    }

    /// Whether the Surface values it reads settle what it sends, so there is one value to show now:
    /// nothing in it draws, counts hits or reads the time.
    pub fn only_reads(&self) -> bool {
        match &self.root {
            Root::Reference(_) => true,
            Root::Node(node) => !self.reads.is_empty() && node.reads_alone(),
            Root::Call(_) => false,
        }
    }

    /// The text between the braces, as typed.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// What its draws are keyed on: for one call, its text, spaces outside quotes aside, so two
    /// expressions spelled alike draw alike, in a script those of one row's hit, and any other spelling draws apart. Each call inside a
    /// larger expression draws on its own spelling in the same way.
    pub fn key(&self) -> u64 {
        self.key
    }

    /// The draw name an expression that is one call ends with (`pick(0..48; box)` gives `box`),
    /// which keys its draw in place of its spelling.
    pub fn draw_name(&self) -> Option<&str> {
        self.call()?;
        grammar::draw_name(&self.text)
    }

    /// What it sends.
    pub fn gives(&self) -> Gives {
        self.gives
    }

    /// Whether it draws from the session's seed too (any `true` form: `truepick`, `truechance`…).
    pub fn is_fresh(&self) -> bool {
        self.fresh
    }

    /// The call it is, when it is one.
    fn call(&self) -> Option<&Call> {
        match &self.root {
            Root::Call(call) => Some(call),
            _ => None,
        }
    }

    /// Whether it is `shuffle` or `trueshuffle`.
    pub fn is_shuffle(&self) -> bool {
        self.call()
            .is_some_and(|call| call.function == Function::Shuffle)
    }

    /// Whether it reads its lane's count of hits ([`Draw::count`]): any `shuffle`,
    /// `trueshuffle`, `step` or `hit.n` in it.
    pub fn counts_hits(&self) -> bool {
        self.counts
    }

    /// Whether it reads the clip that plays the hit: `clip.phase` or `clip.beat` in it, which have
    /// no value for a fired row with no clip playing on its track.
    pub fn reads_clip(&self) -> bool {
        self.clip
    }

    /// The type an argument expression sends: Text (an address's) reads as a String. None for a
    /// one that hangs on a Surface value, whose type its track decides ([`Self::typed_on`]).
    pub fn field_type(&self) -> Option<FieldType> {
        Some(match self.gives {
            Gives::Int => FieldType::Int,
            Gives::Float => FieldType::Float,
            Gives::Bool => FieldType::Bool,
            Gives::String | Gives::Text => FieldType::String,
            Gives::Surface => return None,
        })
    }

    /// How many values a set holds, when it is one; None for `rand` and anything else.
    pub fn count(&self) -> Option<u64> {
        match self.call()?.body {
            Body::Set { count, .. } => Some(count),
            _ => None,
        }
    }

    /// What an expression that isn't one call can give; None for a call and a reference, which
    /// [`Expression::summary`] describes.
    pub fn reach(&self) -> Option<Reach> {
        let Root::Node(node) = &self.root else {
            return None;
        };
        if matches!(node, Node::Call(_)) {
            return None;
        }
        Some(reach(node.ty(), node.span()))
    }

    /// The value one send draws, as an argument, for an expression that reads no Surface value.
    /// None where it has no value on this send (a division by 0, a Float that isn't finite), which
    /// sends nothing, and for one that reads the Surface ([`Expression::evaluate_with`]).
    pub fn evaluate(&self, draw: &Draw) -> Option<OscArgument> {
        self.argument(self.value(&Reading::drawing(draw))?)
    }

    /// The value one send draws, each Surface value it reads given by `read`. None where it has
    /// none on this send: a read that names nothing, a Surface value that is nothing where the
    /// draw reaches it, a division by 0.
    pub fn evaluate_with(&self, draw: &Draw, read: ReadReference) -> Option<OscArgument> {
        if let Root::Reference(reference) = &self.root {
            return read(reference)?.value;
        }
        if self.reads.is_empty() {
            return self.evaluate(draw);
        }
        let reads = self.read(read)?;
        self.argument(self.value(&Reading {
            draw,
            reads: &reads,
        })?)
    }

    /// What each of its reads gives one send; None where one names nothing.
    fn read(&self, read: ReadReference) -> Option<Vec<ReadValue>> {
        let worked = |reference| read(reference).map(ReadValue::worked);
        self.reads.iter().map(worked).collect()
    }

    fn argument(&self, value: Value) -> Option<OscArgument> {
        Some(match value {
            Value::Int(value) if self.gives == Gives::Float => OscArgument::Float(value as f32),
            Value::Int(value) => OscArgument::Int(value),
            Value::Float(value) => {
                let value = value as f32;
                if !value.is_finite() {
                    return None;
                }
                OscArgument::Float(value)
            }
            Value::Bool(value) => OscArgument::Bool(value),
            Value::Name(name) => OscArgument::String(name.to_owned()),
        })
    }

    /// The value one send works out; None for a reference alone, which its sender reads, and where
    /// it has no value.
    fn value<'a>(&'a self, at: &Reading<'a>) -> Option<Value<'a>> {
        match &self.root {
            Root::Call(call) => call.eval(at),
            Root::Node(node) => node.eval(at),
            Root::Reference(_) => None,
        }
    }

    /// Append the value one send takes to `address`, as address text. What draws alone always has
    /// one: what could have none is refused when typed. With a Surface value in it, None where the
    /// value can't stand in an address (below 0, a Float, text that is no address part), so no
    /// send goes to a bad one whatever became of the Surface since the message was typed.
    pub fn write_to(&self, address: &mut String, draw: &Draw, read: ReadReference) -> Option<()> {
        let reads = if self.reads.is_empty() {
            Vec::new()
        } else {
            self.read(read)?
        };
        let value = self.value(&Reading {
            draw,
            reads: &reads,
        });
        let _ = match value? {
            Value::Int(value) if value >= 0 => write!(address, "{value}"),
            Value::Bool(value) => write!(address, "{value}"),
            Value::Int(_) | Value::Float(_) => return None,
            Value::Name(name) => {
                if !reads.is_empty() && grammar::address_name(name).is_err() {
                    return None;
                }
                address.push_str(name);
                Ok(())
            }
        };
        Some(())
    }
}

impl TryFrom<String> for Expression {
    type Error = ModelError;
    fn try_from(text: String) -> ModelResult<Self> {
        Self::parse(&text, Place::Argument)
    }
}

impl From<Expression> for String {
    fn from(expression: Expression) -> Self {
        expression.text
    }
}

/// A Float end past this stands for none: a beat or a Surface value has no end worth saying, and
/// the largest Float stands for it, scaled or not.
pub const NO_END: f64 = 1.0e18;

/// What a node of type `ty` reaching `span` can give, for a reader.
fn reach(ty: Type, span: grammar::Span) -> Reach {
    match (ty, span) {
        // Its track says whether it is a Float ([`Expression::reach_on`]).
        (Type::Open, _) => Reach::AnyFloat,
        (Type::Bool, _) => Reach::Bool,
        (Type::String | Type::Text, _) => Reach::Text,
        (_, grammar::Span::Int(low, high)) => Reach::Int {
            low: low as i32,
            high: high as i32,
        },
        // Ends that only the largest Floats set (a Surface value's, and what is worked out from
        // it) are none worth saying.
        (_, grammar::Span::Float(low, high)) if low < -NO_END && high > NO_END => Reach::AnyFloat,
        // Narrowed first: a value past the largest f32 has none as it is sent.
        (_, grammar::Span::Float(low, high))
            if (low as f32).is_finite() && (high as f32).is_finite() =>
        {
            Reach::Float {
                low: low as f32,
                high: high as f32,
            }
        }
        _ => Reach::AnyFloat,
    }
}

/// The text with its inner braces taken out, where braces sit inside the expression's own
/// (`{surface.cutoff} * 0.5`): what to type instead. None where there are none outside quotes.
fn nested_braces(inner: &str) -> Option<String> {
    if !super::message::unquoted(inner).any(|(_, c)| matches!(c, '{' | '}')) {
        return None;
    }
    let braces: Vec<usize> = super::message::unquoted(inner)
        .filter(|&(_, c)| matches!(c, '{' | '}'))
        .map(|(index, _)| index)
        .collect();
    let mut fixed = String::with_capacity(inner.len());
    for (index, c) in inner.char_indices() {
        if !braces.contains(&index) {
            fixed.push(c);
        }
    }
    Some(fixed.trim().to_owned())
}

/// Whether `rest`, the text after a read's scope and its dot, goes on past the read's key into
/// arithmetic: an operator straight after the key, or a minus after a space (a hyphen straight
/// after a key belongs to it).
fn in_arithmetic(rest: &str) -> bool {
    let key = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
        .unwrap_or(rest.len());
    let after = &rest[key..];
    let next = after.trim_start();
    match next.chars().next() {
        Some('+' | '*' | '/' | '%') => true,
        Some('-') => next.len() < after.len(),
        _ => false,
    }
}

/// An expression typed under the one-call grammar that formats 25 to 28 stored, with each bare
/// set item the widened grammar would read otherwise quoted (`pick(1/4, 1/8)` becomes
/// `pick("1/4", "1/8")`), so a set opened from them sends what it sent. None where nothing
/// changes. Address text is read group by group: `/{pick(1-2, 5)}/x`.
pub(crate) fn quote_older(inner: &str) -> Option<String> {
    grammar::quote_older(inner)
}

/// [`quote_older`] over each brace group of an address's text.
pub(crate) fn quote_older_address(text: &str) -> Option<String> {
    if !text.contains('{') {
        return None;
    }
    let mut out = String::with_capacity(text.len() + 8);
    let mut changed = false;
    let mut at = 0;
    while let Some(open) = text[at..].find('{').map(|i| at + i) {
        let Some(close) = text[open..].find('}').map(|i| open + i) else {
            break;
        };
        out.push_str(&text[at..=open]);
        match grammar::quote_older(&text[open + 1..close]) {
            Some(quoted) => {
                out.push_str(&quoted);
                changed = true;
            }
            None => out.push_str(&text[open + 1..close]),
        }
        out.push('}');
        at = close + 1;
    }
    out.push_str(&text[at..]);
    changed.then_some(out)
}

/// Where one send falls in time, as the time reads give it (decided 2026-12-21, built
/// 2026-12-22): `set.beat`, `set.tempo`, and `clip.phase` and `clip.beat` from the clip that plays
/// the hit. A clip's hit works it out when the send is planned, from where the hit sits on the
/// timeline and the clock's tempo at its beat, so it is pure; a fired row reads the transport at
/// the press, and the clip playing on its track then.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SendTime {
    /// `set.beat`: the set's own beat at this send, in beats.
    pub set_beat: f64,
    /// `set.tempo`: the tempo at this send's beat, in beats per minute.
    pub tempo: f64,
    /// The clip that plays the hit; None for a fired row with no clip playing on its track, where
    /// `clip.phase` and `clip.beat` have no value.
    pub clip: Option<ClipTime>,
}

/// `clip.phase` and `clip.beat` at one send.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClipTime {
    /// How far through the clip's loop the content position sits, from 0 up to 1.
    pub phase: f64,
    /// Beats of the clip's own time since it was launched.
    pub beat: f64,
}

impl SendTime {
    /// At the set's beat `beat`, with the tempo `bpm`, played by `clip`.
    pub fn at(beat: BeatTime, bpm: f64, clip: Option<ClipTime>) -> Self {
        Self {
            set_beat: beats(beat.0),
            tempo: bpm,
            clip,
        }
    }
}

impl ClipTime {
    /// At the content position `position` of a clip with the region `region`, `elapsed` ticks of
    /// the clip's time after its launch. With Loop on, the phase counts over the loop brace and is
    /// the same on every pass: a position before the brace (an intro from Start) takes its place
    /// in the loop's cycle, so the wave runs on unbroken into the first loop. With Loop off it
    /// counts from Start to End.
    pub fn at(region: region::Region, position: BeatTime, elapsed: u64) -> Self {
        let (from, length) = if region.looping {
            (
                region.loop_start.0,
                region.loop_end.0.saturating_sub(region.loop_start.0),
            )
        } else {
            (region.start.0, region.end.0.saturating_sub(region.start.0))
        };
        let phase = if length == 0 {
            0.0
        } else {
            let offset = i128::from(position.0) - i128::from(from);
            offset.rem_euclid(i128::from(length)) as f64 / length as f64
        };
        Self {
            phase,
            beat: beats(elapsed),
        }
    }
}

/// One of the time reads (decided 2026-12-21, built 2026-12-22): each a Float, worked out at
/// each send from its [`SendTime`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeRead {
    /// `clip.phase`: how far through the clip's loop the hit sits, from 0 up to 1.
    ClipPhase,
    /// `clip.beat`: beats since the clip was launched, at the hit.
    ClipBeat,
    /// `set.beat`: the set's own beat at the hit.
    SetBeat,
    /// `set.tempo`: the tempo at the hit's beat, in beats per minute.
    SetTempo,
}

impl TimeRead {
    /// Every time read, in the order the reference lists them.
    pub const ALL: [Self; 4] = [
        Self::ClipPhase,
        Self::ClipBeat,
        Self::SetBeat,
        Self::SetTempo,
    ];

    /// How it is typed.
    pub const fn text(self) -> &'static str {
        match self {
            Self::ClipPhase => "clip.phase",
            Self::ClipBeat => "clip.beat",
            Self::SetBeat => "set.beat",
            Self::SetTempo => "set.tempo",
        }
    }

    /// Whether it reads the clip that plays the hit, so has no value where none plays.
    pub const fn reads_clip(self) -> bool {
        matches!(self, Self::ClipPhase | Self::ClipBeat)
    }

    /// Its value at `time`; None for a clip read where no clip plays.
    pub fn value(self, time: &SendTime) -> Option<f64> {
        match self {
            Self::ClipPhase => time.clip.map(|clip| clip.phase),
            Self::ClipBeat => time.clip.map(|clip| clip.beat),
            Self::SetBeat => Some(time.set_beat),
            Self::SetTempo => Some(time.tempo),
        }
    }
}

/// Ticks as beats.
fn beats(ticks: u64) -> f64 {
    ticks as f64 / TICKS_PER_BEAT as f64
}

/// The key of one send's draws: pure, so a packet built again (in look-ahead, or for another
/// output) draws the same values.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Draw {
    /// The set's seed (`Project::random_seed`): the same launches after loading draw the same.
    pub seed: u64,
    /// Taken from the system once each time the engine starts; only `true` functions mix it in.
    pub session: u64,
    /// The voice playing the hit: each launch draws afresh.
    pub voice: u64,
    /// The absolute beat this pass of the hit falls on: each pass draws afresh, and an edit to
    /// another hit moves no beat.
    pub beat: BeatTime,
    /// How many hits of the same lane sit on the same position before this one.
    pub tie: u64,
    /// The lane's own count of hits before this one (its k): those the voice's timeline puts
    /// before this hit's beat, then its tie rank. Only `shuffle` and `step` read it; it is
    /// worked out only for a lane that holds one ([`MessageLane::counts_hits`]), and is 0
    /// elsewhere.
    pub count: u64,
    /// Where the send falls in time, for the time reads; no part of any draw's key.
    pub time: SendTime,
    /// What a script's row says of the hit, for the reads only it has; no part of any draw's key.
    pub row: RowHit,
}

impl Draw {
    /// The draw of a Triggers row fired by hand, by a note or by a key (decided 2026-12-20): no
    /// voice plays it and it falls on no beat, so the row's own fire count stands in for both.
    /// `row` keys the row (its track, device and key, [`fire_key`]) in the voice's place, so
    /// each row draws its own run of values; `count` is how many times the row was fired before
    /// since the engine took the set (its k for `shuffle` and `step`), in the beat's place, so
    /// every fire draws afresh. The engine keeps the count, so a load starts it again.
    pub fn fired(seed: u64, session: u64, row: u64, count: u64) -> Self {
        Self {
            seed,
            session,
            voice: mix(row ^ FIRE_TAG),
            beat: BeatTime(count),
            tie: 0,
            count,
            time: SendTime::default(),
            row: RowHit::default(),
        }
    }

    /// This draw, falling at `time`.
    pub fn at(self, time: SendTime) -> Self {
        Self { time, ..self }
    }

    /// The raw draw of the expression keyed `expression` ([`Expression::key`]); `fresh` mixes
    /// in the session's seed.
    pub fn raw(&self, expression: u64, fresh: bool) -> u64 {
        fold(
            self.seed(fresh),
            [self.voice, self.beat.0, expression, self.tie],
        )
    }

    /// Whether a hit of `lane` with `chance` fires on this send (decided 2026-12-21: per-hit
    /// chance draws as a `pick` does). The draw is keyed on the set's seed, the voice, the beat
    /// and the tie rank, as a `pick` is, and on the hit's lane in the expression's place, so it
    /// is pure: a packet built again in look-ahead, or once per output, gets the same answer.
    /// Each pass and each launch draws afresh, two lanes hitting on one beat draw apart, as
    /// Live's notes do, and the session's seed stays out, so a set opened again fires the same
    /// hits on the same launches. 100 and 0 draw nothing.
    pub fn fires(&self, chance: Chance, lane: &HitRef) -> bool {
        match chance.percent() {
            100.. => true,
            0 => false,
            percent => scale(self.raw(chance_key(lane), false), 100) < u64::from(percent),
        }
    }

    fn seed(&self, fresh: bool) -> u64 {
        if fresh {
            mix(self.seed ^ mix(self.session ^ 0x7472_7565_7069_636b))
        } else {
            self.seed
        }
    }

    /// Where in a set of `count` values (at most [`SHUFFLE_MAX`]) the expression keyed
    /// `expression` lands when it shuffles: the lane's k-th hit ([`Draw::count`]) takes place
    /// `k mod count` of round `k / count`'s order. Each round's order is a permutation keyed on
    /// the voice, the expression and the round, never the beat or the lane, so every value comes
    /// once per round, and two lanes shuffling the same set that hit together stay in step. If a round would start with the value the round before ended on, its first two
    /// swap, so no value comes twice in a row across a reshuffle.
    pub fn shuffled(&self, expression: u64, fresh: bool, count: u64) -> u64 {
        let count = count.clamp(1, SHUFFLE_MAX);
        let order = |round: u64| {
            fold(
                self.seed(fresh),
                [SHUFFLE_TAG, self.voice, expression, round],
            )
        };
        let (round, place) = (self.count / count, self.count % count);
        if count <= 2 {
            // One value repeats whatever happens; of two, only the first round's order
            // repeated never sends one twice in a row.
            return permuted(order(0), count, place);
        }
        if round > 0 && place < 2 {
            let first = permuted(order(round), count, 0);
            let last = permuted(order(round - 1), count, count - 1);
            if first == last {
                return permuted(order(round), count, 1 - place);
            }
            if place == 0 {
                return first;
            }
        }
        permuted(order(round), count, place)
    }
}

/// An expression's draw key: FNV-1a over its text as typed, without the spaces outside quotes,
/// the same on every platform and every run. The spelling defines the draw (decided 2026-12-16):
/// `pick(0..48)` and `pick(0..47, 48)` draw apart, `pick(0..48)` and `pick( 0..48 )` alike.
fn expression_key(text: &str) -> u64 {
    let mut quoted = false;
    let mut escaped = false;
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for c in text.chars() {
        if quoted {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                quoted = false;
            }
        } else if c == '"' {
            quoted = true;
        } else if c.is_whitespace() {
            continue;
        }
        let mut utf8 = [0; 4];
        for byte in c.encode_utf8(&mut utf8).bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

/// The draw key of a call spelled `text` that reads the Surface at `reads`, in the order typed:
/// [`expression_key`] over its text with each read closed by a byte no message can hold. So
/// `rand(0, surface.gain - 2)` and `rand(0, surface.gain-2)`, which read apart, draw apart, while
/// spaces elsewhere still don't count; and with the scope written the one way, `target.` and
/// `surface.` draw alike, and so do `var.` and `path.`, on the key `path.` has had since release
/// 4.6.0, so a set that draws with one draws as it did when it is typed with the other.
fn reading_key(text: &str, reads: impl Iterator<Item = std::ops::Range<usize>>) -> u64 {
    let mut parts = String::with_capacity(text.len() + 8);
    let mut at = 0;
    for read in reads {
        parts.push_str(&text[at..read.start]);
        let spelled = &text[read.clone()];
        // `target` is `surface` by its old word, and `var` is `path` by its new one.
        let (scope, rest) = if let Some(rest) = spelled.strip_prefix(Reference::OLD_SCOPE) {
            (Reference::SCOPE, rest)
        } else if let Some(rest) = spelled.strip_prefix(Reference::VARIABLE) {
            (Reference::OLD_VARIABLE, rest)
        } else {
            ("", spelled)
        };
        let _ = write!(parts, "{scope}{rest}\0");
        at = read.end;
    }
    parts.push_str(&text[at..]);
    expression_key(&parts)
}

/// Keeps a hit's chance draw apart from every expression's.
const CHANCE_TAG: u64 = 0x6869_7420_6368_616e;

/// What a hit's chance draw is keyed on in an expression's place ([`Draw::fires`]): its lane's
/// [`lane_hash`], mixed with [`CHANCE_TAG`].
fn chance_key(lane: &HitRef) -> u64 {
    mix(lane_hash(lane) ^ CHANCE_TAG)
}

/// One number for a lane, or a device's event: FNV-1a over its key, a device's event by its
/// device and key, a message lane by its key.
pub(crate) fn lane_hash(lane: &HitRef) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut eat = |bytes: &[u8]| {
        for &byte in bytes {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    match lane {
        HitRef::Event(event) => {
            eat(b"e");
            eat(&event.device.0.to_le_bytes());
            eat(event.key.0.as_bytes());
        }
        HitRef::Message(key) => {
            eat(b"m");
            eat(key.0.as_bytes());
        }
    }
    hash
}

/// Keeps a fired row's draws apart from a clip voice's.
const FIRE_TAG: u64 = 0x6669_7265_6420_726f;

/// What a fired row's draws are keyed on in a voice's place ([`Draw::fired`]): FNV-1a over its
/// track, its device and its key.
pub fn fire_key(track: TrackId, event: &EventRef) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let bytes = track
        .0
        .to_le_bytes()
        .into_iter()
        .chain(event.device.0.to_le_bytes())
        .chain(event.key.0.bytes());
    for byte in bytes {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Keeps a shuffle's round keys apart from every other draw's.
const SHUFFLE_TAG: u64 = 0x7368_7566_666c_6521;

/// Fold key parts into a seed, one SplitMix64 finaliser per part.
fn fold<const N: usize>(seed: u64, parts: [u64; N]) -> u64 {
    parts.into_iter().fold(seed, |hash, part| {
        mix(hash.wrapping_add(0x9e37_79b9_7f4a_7c15) ^ part)
    })
}

/// The value at `place` of the permutation of `0..count` (at most [`SHUFFLE_MAX`]) that `key`
/// makes: a Fisher–Yates shuffle run only as far as `place`, with no table kept between
/// sends, so the draw stays pure.
fn permuted(key: u64, count: u64, place: u64) -> u64 {
    let count = count.clamp(1, SHUFFLE_MAX) as usize;
    let place = (place as usize).min(count - 1);
    let mut values = [0u16; SHUFFLE_MAX as usize];
    for (index, value) in values[..count].iter_mut().enumerate() {
        *value = index as u16;
    }
    for index in 0..=place {
        let step = mix(key.wrapping_add((index as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15)));
        let swap = index + scale(step, (count - index) as u64) as usize;
        values.swap(index, swap);
    }
    u64::from(values[place])
}

/// Where one send of a clip's hit falls, as the planner knows it: what a lane's draws are
/// keyed on.
#[derive(Clone, Copy, Debug, Default)]
pub struct SendAt<'a> {
    /// The set's seed (`Project::random_seed`).
    pub seed: u64,
    /// The engine's session seed ([`session_seed`]).
    pub session: u64,
    /// The voice playing the hit.
    pub voice: u64,
    /// The absolute beat of this pass of the hit.
    pub beat: BeatTime,
    /// The hit's index in its clip's `events`.
    pub hit: usize,
    /// The clip's event indices sorted by position, ties in index order (the voice's order).
    pub by_position: &'a [usize],
    /// How many of the lane's hits the voice's timeline puts before this hit's beat; worked out
    /// only for a lane that shuffles or steps ([`MessageLane::counts_hits`]), else 0.
    pub lane_before: u64,
    /// Where the send falls in time, for the time reads.
    pub time: SendTime,
}

impl SendAt<'_> {
    /// The draw of a hit of the lane `hit` names in `clip`: a message lane's, or a device
    /// event's, which only a Triggers row's expressions read (a row's hits draw as a message
    /// lane's do, decided 2026-12-20). Its tie rank counts the hits of the same lane on the same
    /// position before it, so two hits stacked on one beat draw apart.
    pub fn draw_for(&self, clip: &Clip, lane: &HitRef) -> Draw {
        let events = &clip.events;
        let tie = events.get(self.hit).map_or(0, |hit| {
            let start = self
                .by_position
                .partition_point(|&i| events.get(i).is_some_and(|e| e.position < hit.position));
            self.by_position[start..]
                .iter()
                .take_while(|&&i| {
                    i != self.hit && events.get(i).is_some_and(|e| e.position == hit.position)
                })
                .filter(|&&i| events[i].definition == *lane)
                .count() as u64
        });
        Draw {
            seed: self.seed,
            session: self.session,
            voice: self.voice,
            beat: self.beat,
            tie,
            count: self.lane_before.saturating_add(tie),
            time: self.time,
            row: RowHit::default(),
        }
    }
}

/// SplitMix64's finaliser.
fn mix(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

/// A seed for the session, from the system: the standard library's per-process random hash
/// keys (the operating system's entropy), the clock and a counter. Read once when an engine
/// starts.
pub fn session_seed() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static STARTS: AtomicU64 = AtomicU64::new(0);
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u64(STARTS.fetch_add(1, Ordering::Relaxed));
    if let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        hasher.write_u128(now.as_nanos());
    }
    hasher.write_u32(std::process::id());
    mix(hasher.finish())
}

#[cfg(test)]
mod read_tests;
#[cfg(test)]
mod tests;
