//! A setter: a line of a lane's or a Triggers row's block that writes a Control Surface value
//! where a read fetches one (`surface.gain += 0.1`).
//!
//! Its left side is a read, spelled and resolved as any read is, so what a read can name a setter
//! can write. Its right side is an expression with no braces round it, or a plain value: a bare word is
//! text, which is how an Enum takes an option (`surface.blend = screen`). A setter is a line and
//! never a value, so it can't stand inside a message's braces.
//!
//! What it writes is worked out in the control's own units ([`ResolvedSetter::value`]), as a hand
//! moves it: clamped quietly to the control's range; a Toggle counts as 0 and 1; an Enum takes one of
//! its options' values and steps through them in order, stopping at the ends. Writing it is the
//! scheduler's business: a write is something a clip plays and never an edit of the project.
use super::message::{quoted, unquoted};
use super::*;
use std::ops::Range;

/// How a setter changes its control: `=`, or `x op= e`, which works `op` on the control's own
/// value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assign {
    Set,
    Add,
    Subtract,
    Multiply,
    Divide,
}

impl Assign {
    pub fn text(self) -> &'static str {
        match self {
            Self::Set => "=",
            Self::Add => "+=",
            Self::Subtract => "-=",
            Self::Multiply => "*=",
            Self::Divide => "/=",
        }
    }

    /// The operator that ends in the `=` at the end of `text`.
    fn ending(text: &str) -> Self {
        let bytes = text.as_bytes();
        match bytes.len().checked_sub(2).map(|at| bytes[at]) {
            Some(b'+') => Self::Add,
            Some(b'-') => Self::Subtract,
            Some(b'*') => Self::Multiply,
            Some(b'/') => Self::Divide,
            _ => Self::Set,
        }
    }

    /// Whether it steps up or down, all that an Enum's options take beside `=`.
    fn steps(self) -> bool {
        matches!(self, Self::Add | Self::Subtract)
    }

    /// `by` worked on the control's own value. None where that gives no number.
    fn apply(self, own: f64, by: f64) -> Option<f64> {
        let value = match self {
            Self::Set => by,
            Self::Add => own + by,
            Self::Subtract => own - by,
            Self::Multiply => own * by,
            Self::Divide => own / by,
        };
        value.is_finite().then_some(value)
    }
}

/// One setter line, as typed and as parsed. It stores as its text, so only [`Setter::parse`] makes
/// one and every setter held is well formed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Setter {
    /// The read on the left, alone: what it writes.
    target: Expression,
    assign: Assign,
    value: MessageArgument,
}

impl TryFrom<String> for Setter {
    type Error = ModelError;
    fn try_from(text: String) -> ModelResult<Self> {
        Self::parse(&text)
    }
}

impl From<Setter> for String {
    fn from(setter: Setter) -> Self {
        setter.text()
    }
}

/// The scope words a line may open with to be read as a setter, whether or not they can be set:
/// `hit.n = 1` is told why it can't.
const SCOPES: [&str; 7] = ["surface", "target", "var", "path", "hit", "clip", "set"];

/// Whether `line` is typed as a setter, well formed or not, rather than as a message: it opens with
/// a read, or puts an `=` after one word that isn't an address.
pub(super) fn is_setter(line: &str) -> bool {
    let line = line.trim();
    if line.starts_with('/') || line.split_whitespace().next() == Some("abs") {
        return false;
    }
    let word = line
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(line.len());
    let scoped = SCOPES.iter().any(|s| line[..word].eq_ignore_ascii_case(s))
        && line[word..].trim_start().starts_with(['.', '(']);
    scoped
        || assignment(line).is_some_and(|(at, _)| {
            let left = line[..at.start].trim();
            !left.is_empty() && !left.contains(char::is_whitespace)
        })
}

/// Where the first `=` outside quotes and brackets stands, with the operator it ends.
pub(super) fn assignment(line: &str) -> Option<(Range<usize>, Assign)> {
    let mut depth = 0usize;
    for (at, c) in unquoted(line) {
        match c {
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => depth = depth.saturating_sub(1),
            '=' if depth == 0 => {
                let assign = Assign::ending(&line[..=at]);
                let start = at - usize::from(assign != Assign::Set);
                return Some((start..at + 1, assign));
            }
            _ => {}
        }
    }
    None
}

/// The refusal of a setter typed between a message's braces, where only a value can stand. None
/// where `inner` isn't one: a comparison (`surface.gain == 1`), a left side that can't be set.
pub(super) fn inside_braces(inner: &str) -> Option<ModelError> {
    let (at, assign) = assignment(inner)?;
    let (left, right) = (inner[..at.start].trim(), inner[at.end..].trim());
    if right.starts_with('=') || parse_target(left).is_err() {
        return None;
    }
    let setter = format!("{left} {} {right}", assign.text());
    Some(ModelError(format!(
        "a setter needs a line of its own: {}",
        setter.trim_end()
    )))
}

/// The two sides of a line typed as a setter, for a reason the parser can't give.
pub(super) fn sides(line: &str) -> Option<[&str; 2]> {
    let (at, _) = assignment(line)?;
    Some([line[..at.start].trim(), line[at.end..].trim()])
}

/// How an expression's parser refuses a plain value, which stands without braces in a message.
const PLAIN: &str = "a plain value needs no braces";

/// A refusal of an expression in words that fit a setter, which has no braces.
fn without_braces(error: ModelError) -> ModelError {
    let text = error
        .0
        .replace(
            "braces in a message hold an expression: ",
            "a set needs a function round it: ",
        )
        .replace(" inside its braces", "")
        .replace(['{', '}'], "");
    let text = match text.find("; to send it as text") {
        Some(end) => text[..end].to_owned(),
        None => text,
    };
    ModelError(text)
}

/// The right side: a plain value as a message's argument is written, else an expression.
fn parse_value(text: &str, row: Option<RowReads>) -> ModelResult<MessageArgument> {
    let quoted = text.starts_with('"') && unquoted(text).next().is_none();
    let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
    let name =
        text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && text.chars().all(word);
    let number = text
        .strip_prefix(['+', '-'])
        .unwrap_or(text)
        .starts_with(|c: char| c.is_ascii_digit() || c == '.');
    if quoted || name || (number && !text.contains(char::is_whitespace)) {
        // The message's own reading of one argument, so both sides write a value alike.
        let (_, mut arguments) = parse_message(&format!("/v {text}"))?;
        if arguments.len() == 1 && (!number || !matches!(arguments[0], MessageArgument::String(_)))
        {
            return Ok(typed(arguments.remove(0), text));
        }
    }
    match super::message::parse_expression(text, Place::Argument, row) {
        Ok(expression) => Ok(MessageArgument::Expr(expression)),
        // A plain value the tests above don't know by its looks (`2x`).
        Err(error) if error.0.starts_with(PLAIN) => {
            require(
                !text.contains(['(', ')']),
                "a plain value needs no brackets",
            )?;
            let (_, mut arguments) = parse_message(&format!("/v {text}"))?;
            require(arguments.len() == 1, "quote text of several words")?;
            Ok(typed(arguments.remove(0), text))
        }
        Err(error) => Err(without_braces(error)),
    }
}

fn takes_a_colour(target: &str) -> String {
    format!("{target} takes a colour, as in {target} = #FF8800")
}

/// A colour on a setter's right side is its text as typed: what it sets says whether that is a colour or
/// a name, and a name keeps its letters.
fn typed(argument: MessageArgument, text: &str) -> MessageArgument {
    match argument {
        MessageArgument::Colour(_) => MessageArgument::String(text.to_owned()),
        other => other,
    }
}

/// `value` as a setter's right side writes it ([`Setter::value_text`]).
pub(super) fn value_text(value: &MessageArgument) -> String {
    match value {
        MessageArgument::String(name) if Rgba::parse(name).is_some() => name.clone(),
        MessageArgument::Expr(expression) => expression.text().trim().to_owned(),
        MessageArgument::String(name) => {
            let text = value.text();
            let reads_back = assignment(&text).is_none()
                && matches!(parse_value(&text, None), Ok(MessageArgument::String(read)) if read == *name);
            if reads_back { text } else { quoted(name) }
        }
        value => value.text(),
    }
}

impl Setter {
    pub fn parse(line: &str) -> ModelResult<Self> {
        Self::parse_for(line, None)
    }

    /// [`Setter::parse`], for a line of a script's row where `row` says it is one's.
    pub(super) fn parse_for(line: &str, row: Option<RowReads>) -> ModelResult<Self> {
        let line = line.trim();
        let Some((at, assign)) = assignment(line) else {
            return Err(ModelError(format!(
                "a setter needs an = and a value: {} = 0.5",
                line.trim_end_matches(['+', '-', '*', '/', ' '])
            )));
        };
        let (left, right) = (line[..at.start].trim(), line[at.end..].trim());
        if right.starts_with('=') {
            return Err(ModelError(format!("one = sets a value: {left} = …")));
        }
        // Inside quotes a brace is part of a Surface's name.
        let braced = unquoted(left).any(|(_, c)| matches!(c, '{' | '}'));
        if braced || right.starts_with('{') {
            return Err(ModelError(format!(
                "a setter takes no braces: {} {} {}",
                left.replace(['{', '}'], ""),
                assign.text(),
                right.replace(['{', '}'], "")
            )));
        }
        require(
            !right.is_empty(),
            &format!("{left} {} needs a value after it", assign.text()),
        )?;
        if assignment(right).is_some() {
            return Err(ModelError(
                "a line sets one value; type each setter on its own line".into(),
            ));
        }
        let target = parse_target(left)?;
        let value = parse_value(right, row)?;
        Ok(Self {
            target,
            assign,
            value,
        })
    }

    /// Its right side is held to what a message's argument is; the rest holds as it was parsed.
    pub(crate) fn validate(&self) -> ModelResult {
        match &self.value {
            MessageArgument::String(text) => {
                require(!text.contains('\0'), "OSC string must not contain NUL")
            }
            MessageArgument::Float(value) => {
                require(value.is_finite(), "a setter's Float must be finite")
            }
            _ => Ok(()),
        }
    }

    /// The line as it is typed, so that parsing it gives it back.
    pub fn text(&self) -> String {
        format!(
            "{} {} {}",
            self.target.text().trim(),
            self.assign.text(),
            self.value_text()
        )
    }

    /// Its right side as it is typed, so that parsing it gives it back. A String goes bare only
    /// where a setter reads that text as the same String: `1/4`, `hit.n` and `a=b` are text in a
    /// message, and arithmetic, a read and a second setter here.
    pub fn value_text(&self) -> String {
        value_text(&self.value)
    }

    /// What it writes.
    pub fn target(&self) -> &Reference {
        self.target
            .reference()
            .expect("a setter's left side is a read alone")
    }

    pub fn assign(&self) -> Assign {
        self.assign
    }

    /// The right side.
    pub fn value(&self) -> &MessageArgument {
        &self.value
    }

    /// Whether `expression`, one of its own, is the read on the left: what it writes, not a value it
    /// takes.
    pub(crate) fn writes_to(&self, expression: &Expression) -> bool {
        std::ptr::eq(&self.target, expression)
    }

    /// Its expressions: the read on the left, then the right side where that is one.
    pub fn expressions(&self) -> impl Iterator<Item = &Expression> {
        std::iter::once(&self.target).chain(self.value.expression())
    }

    /// Every Surface value it names: the one it writes, then those it reads.
    pub fn references(&self) -> impl Iterator<Item = &Reference> {
        self.expressions().flat_map(Expression::references)
    }

    /// The same setter with each read that `renamed` gives another for replaced, on either side
    /// ([`Expression::renaming_reads`]); None where it gives none.
    pub(crate) fn renaming_reads(&self, renamed: RenamedRead) -> ModelResult<Option<Self>> {
        let renamed = |expression: &Expression| expression.renaming_reads(renamed).transpose();
        let target = renamed(&self.target)?;
        let value = self.value.expression().map(renamed).transpose()?.flatten();
        Ok((target.is_some() || value.is_some()).then(|| Self {
            target: target.unwrap_or_else(|| self.target.clone()),
            assign: self.assign,
            value: value.map_or_else(|| self.value.clone(), MessageArgument::Expr),
        }))
    }
}

/// The left side: a read, alone, of something a hand can move.
fn parse_target(left: &str) -> ModelResult<Expression> {
    if !left.contains(['.', '(']) && !SCOPES.contains(&left) {
        return Err(ModelError(format!(
            "a setter starts with what it sets: surface.{left} = …"
        )));
    }
    let target = Expression::parse(left, Place::Argument).map_err(|error| {
        if error.0.starts_with(PLAIN) {
            return ModelError(format!(
                "a setter starts with a Surface value, as in surface.gain = 0.5: {left}"
            ));
        }
        without_braces(error)
    })?;
    if target.reference().is_some() {
        return Ok(target);
    }
    Err(ModelError(if target.references().is_empty() {
        format!("{left} can't be set")
    } else {
        format!("a setter sets one value, and {left} works one out")
    }))
}

/// The control a setter writes, on its track.
pub struct ResolvedSetter<'a> {
    /// The control, as the value seam names it.
    pub field: FieldRef,
    /// Its stored value, in control units.
    pub stored: f64,
    kind: Kind<'a>,
}

/// One value of a control that chooses.
pub(super) struct Choice {
    /// As a setter's right side writes it.
    pub(super) text: String,
    /// As its control shows it.
    pub(super) label: String,
    /// The control's number that holds it.
    pub(super) number: f64,
}

/// What a control takes.
enum Kind<'a> {
    Number {
        min: f64,
        max: f64,
    },
    Toggle,
    Options(&'a FieldDef),
    /// A whole colour, as one number.
    Colour,
    Variable(&'a PathVariable),
}

/// `argument` as a number; None for text and for what holds no value.
fn number(argument: &OscArgument) -> Option<f64> {
    match argument {
        OscArgument::Int(value) => Some(f64::from(*value)),
        OscArgument::Float(value) => Some(f64::from(*value)),
        _ => None,
    }
}

/// Whether an option worth `option` is the one `given` names: numbers by what they count,
/// everything else as it stands.
fn same_value(option: &OscArgument, given: &OscArgument) -> bool {
    match (number(option), number(given)) {
        (Some(option), Some(given)) => option == given,
        _ => option == given,
    }
}

fn is_number(ty: FieldType) -> bool {
    matches!(ty, FieldType::Int | FieldType::Float)
}

/// The step `by` takes a choice from `own`, stopping at the ends.
fn stepped(assign: Assign, own: f64, by: f64, (low, high): (f64, f64)) -> Option<f64> {
    if !assign.steps() || high < low {
        return None;
    }
    Some(assign.apply(own.round(), by.round())?.clamp(low, high))
}

impl ResolvedSetter<'_> {
    /// The control value that `assign` and the right side's value `given` make of the control's
    /// own value `own`. None where they make none: a value no option holds, a division by 0.
    pub fn value(&self, assign: Assign, own: f64, given: &OscArgument) -> Option<f64> {
        match &self.kind {
            Kind::Number { min, max } => Some(assign.apply(own, number(given)?)?.clamp(*min, *max)),
            Kind::Toggle => {
                let by = match given {
                    OscArgument::Bool(on) if assign == Assign::Set => f64::from(u8::from(*on)),
                    given => number(given)?,
                };
                let value = assign.apply(own, by)?;
                // Set, any number but 0 is on; stepped, it counts as 0 and 1.
                let on = match assign {
                    Assign::Set => value != 0.0,
                    _ => value > 0.0,
                };
                Some(f64::from(u8::from(on)))
            }
            Kind::Colour => match given {
                _ if assign != Assign::Set => None,
                OscArgument::Colour(colour) => Some(colour.number()),
                OscArgument::String(text) => Rgba::parse(text).map(Rgba::number),
                _ => None,
            },
            Kind::Options(field) if assign == Assign::Set => field
                .options
                .iter()
                .position(|option| same_value(&option.value, given))
                .map(|index| index as f64),
            Kind::Options(field) => {
                let last = field.options.len() as f64 - 1.0;
                stepped(assign, own, number(given)?, (0.0, last))
            }
            // One range is a number box. It works on the value and not on the control's number,
            // which counts from the range's first end (`48..0`).
            Kind::Variable(PathVariable { values, .. }) if !values.is_listed() => {
                let PathValue::Int(own) = values.quantise(own) else {
                    return None;
                };
                let (low, high) = values.bounds();
                let value = assign.apply(f64::from(own), number(given)?)?;
                values.number(&PathValue::Int(value.round().clamp(low, high) as u32))
            }
            Kind::Variable(PathVariable { values, .. }) if assign == Assign::Set => {
                let text = match given {
                    OscArgument::String(name) => name.clone(),
                    given => number(given)?.to_string(),
                };
                values.number(&values.value_of(&text)?)
            }
            Kind::Variable(PathVariable { values, .. }) => {
                stepped(assign, own, number(given)?, values.bounds())
            }
        }
    }

    /// Whether it takes one of a list of values, by which `=` chooses.
    pub fn is_choice(&self) -> bool {
        match &self.kind {
            Kind::Number { .. } | Kind::Toggle | Kind::Colour => false,
            Kind::Options(_) => true,
            Kind::Variable(variable) => variable.values.is_listed(),
        }
    }

    /// The values `=` chooses from, in the order its control lists them; none where it is no
    /// choice.
    pub(super) fn choices(&self) -> Vec<Choice> {
        match &self.kind {
            Kind::Number { .. } | Kind::Toggle | Kind::Colour => Vec::new(),
            Kind::Options(field) => {
                let choice = |(index, option): (usize, &EnumOption)| Choice {
                    text: value_text(&option.value.clone().into()),
                    label: option.label.clone(),
                    number: index as f64,
                };
                field.options.iter().enumerate().map(choice).collect()
            }
            Kind::Variable(PathVariable { values, .. }) if values.is_listed() => values
                .iter()
                .filter_map(|value| {
                    let text = match &value {
                        PathValue::Int(number) => number.to_string(),
                        PathValue::String(name) => {
                            value_text(&OscArgument::String(name.clone()).into())
                        }
                    };
                    let number = values.number(&value)?;
                    let label = value.text().into_owned();
                    Some(Choice {
                        text,
                        label,
                        number,
                    })
                })
                .collect(),
            Kind::Variable(_) => Vec::new(),
        }
    }

    /// That it has no option worth `given`, which `=` gives it, with the options it has. None where
    /// it has one, and where it is neither a choice nor a colour. `target` is the left side as typed.
    pub fn no_option(&self, target: &str, given: &OscArgument) -> Option<ReferenceError> {
        let colour = matches!(self.kind, Kind::Colour);
        if !(colour || self.is_choice()) || self.value(Assign::Set, self.stored, given).is_some() {
            return None;
        }
        if colour {
            let reason = takes_a_colour(target);
            return Some(ReferenceError::Untyped { reason });
        }
        let written = |value: &OscArgument| value_text(&MessageArgument::from(value.clone()));
        let options = match &self.kind {
            Kind::Options(field) => {
                let options: Vec<_> = field.options.iter().map(|o| written(&o.value)).collect();
                options.join(", ")
            }
            Kind::Variable(variable) => variable.values.text(),
            Kind::Number { .. } | Kind::Toggle | Kind::Colour => return None,
        };
        Some(ReferenceError::NoOption {
            control: target.to_owned(),
            value: written(given),
            options,
        })
    }

    /// Why a right side of the type `given` can't be written to it by `assign`; None where it can.
    /// `target` is the left side as typed.
    fn refuses(&self, target: &str, assign: Assign, given: FieldType) -> Option<String> {
        let options = |ty: FieldType| {
            if !assign.steps() && assign != Assign::Set {
                return Some(format!(
                    "{target} is a choice: = takes one of its values, and += and -= step through them"
                ));
            }
            if assign == Assign::Set && !(ty == given || (is_number(ty) && is_number(given))) {
                return Some(match ty {
                    FieldType::String => format!("{target} takes one of its names"),
                    FieldType::Bool => format!("{target} takes true or false"),
                    FieldType::Colour => format!("{target} takes a colour"),
                    FieldType::Int | FieldType::Float => {
                        format!("{target} takes one of its numbers")
                    }
                });
            }
            (assign != Assign::Set && !is_number(given))
                .then(|| format!("{} takes a number of steps", assign.text()))
        };
        match &self.kind {
            Kind::Number { .. } => (!is_number(given)).then(|| format!("{target} takes a number")),
            Kind::Toggle if assign == Assign::Set => (given == FieldType::String)
                .then(|| format!("{target} takes true or false, or a number (0 is off)")),
            Kind::Toggle => (!is_number(given)).then(|| {
                format!(
                    "{} takes a number; {target} counts as 0 and 1",
                    assign.text()
                )
            }),
            Kind::Colour if assign != Assign::Set => Some(format!(
                "{target} is a colour: it takes = and a colour, as in {target} = #FF8800"
            )),
            Kind::Colour => (!matches!(given, FieldType::Colour | FieldType::String))
                .then(|| takes_a_colour(target)),
            Kind::Options(field) => options(field.value_type),
            Kind::Variable(variable) => match variable.values.read_type() {
                // Numbers and names among its values: it takes either.
                ReadType::Mixed if assign == Assign::Set => {
                    (given == FieldType::Bool).then(|| format!("{target} takes one of its values"))
                }
                ReadType::Whole(..) if !variable.values.is_listed() => {
                    (!is_number(given)).then(|| format!("{target} takes a number"))
                }
                ty => options(ty.field_type()),
            },
        }
    }
}

impl Track {
    /// The control `target`, a setter's left side, names on this track, or why it names none.
    pub fn resolve_setter<'a>(
        &'a self,
        definitions: &'a Definitions,
        target: &Reference,
    ) -> Result<ResolvedSetter<'a>, ReferenceError> {
        Ok(match self.resolve_read(definitions, target)? {
            ResolvedRead::Parameter(resolved) => ResolvedSetter {
                field: FieldRef {
                    parameter: resolved.parameter_ref(self.id),
                    field: resolved.field.key.clone(),
                },
                stored: resolved.stored(),
                kind: match resolved.field.control {
                    Control::Toggle => Kind::Toggle,
                    Control::Enum => Kind::Options(resolved.field),
                    Control::Colour => Kind::Colour,
                    _ => {
                        let spec = resolved.field.spec();
                        Kind::Number {
                            min: spec.min,
                            max: spec.max,
                        }
                    }
                },
            },
            ResolvedRead::Variable(resolved) => ResolvedSetter {
                field: FieldRef {
                    parameter: resolved.parameter_ref(self.id),
                    field: resolved.variable.field_key(),
                },
                stored: resolved.variable.control_number(),
                kind: Kind::Variable(resolved.variable),
            },
        })
    }

    /// Why `setter` writes nothing on this track whatever its Surface holds, and the part of it to
    /// name: a read that names nothing here, or the whole line where its right side is of a type its control
    /// can't take. None where it can write. The one test of it, for the typed check, the lane's flag and
    /// playback.
    pub fn setter_strands(
        &self,
        definitions: &Definitions,
        setter: &Setter,
    ) -> Option<(String, ReferenceError)> {
        if let Err(why) = self.resolve_read(definitions, setter.target()) {
            return Some((setter.target().text(), why));
        }
        if let Some(stranded) = setter
            .value
            .expression()
            .and_then(|expression| self.expression_strands(definitions, expression))
        {
            return Some(stranded);
        }
        let mismatch = self.setter_mismatch(definitions, setter)?;
        Some((setter.text(), mismatch))
    }

    /// Why the control `setter` writes can't take what its right side gives, where both name
    /// something here. None where it can, and where either names nothing.
    pub(crate) fn setter_mismatch(
        &self,
        definitions: &Definitions,
        setter: &Setter,
    ) -> Option<ReferenceError> {
        let target = self.resolve_setter(definitions, setter.target()).ok()?;
        let given = match &setter.value {
            MessageArgument::Expr(expression) => self.expression_type(definitions, expression)?,
            value => value.field_type()?,
        };
        target
            .refuses(&setter.target().text(), setter.assign, given)
            .map(|reason| ReferenceError::Untyped { reason })
    }

    /// That the plain value `setter` chooses by is no option of its control (`surface.blend =
    /// scren`). None where it is one, and for a right side that is worked out: only a hit can tell.
    ///
    /// The typed check alone asks this. A line that holds one already (a set as saved, an option
    /// renamed since) stays, and says so when it runs.
    pub(crate) fn setter_lacks_option(
        &self,
        definitions: &Definitions,
        setter: &Setter,
    ) -> Option<ReferenceError> {
        let given = setter.value.value()?;
        let target = self.resolve_setter(definitions, setter.target()).ok()?;
        (setter.assign == Assign::Set)
            .then(|| target.no_option(&setter.target().text(), &given))
            .flatten()
    }
}

impl Project {
    /// Every control a setter line of the set writes, once each, in the order they are found: what
    /// the scheduler keeps ready to be written.
    pub fn setter_targets(&self) -> Vec<FieldRef> {
        let mut seen = HashSet::new();
        let mut targets = Vec::new();
        for track in &self.tracks {
            for (_, setter) in track.blocks().flat_map(MessageBlock::setters) {
                if let Ok(target) = track.resolve_setter(&self.definitions, setter.target())
                    && seen.insert(target.field.clone())
                {
                    targets.push(target.field);
                }
            }
        }
        targets
    }
}

impl Track {
    /// Every block on the track: its clips' message lanes', then its Triggers rows'.
    fn blocks(&self) -> impl Iterator<Item = &MessageBlock> {
        let lanes = self
            .slots
            .iter()
            .filter_map(|slot| slot.clip.as_ref())
            .flat_map(|clip| clip.lanes.iter().filter_map(Lane::message))
            .map(|lane| &lane.block);
        let rows = self
            .devices
            .iter()
            .filter_map(Device::triggers)
            .flat_map(|list| list.entries.iter().map(|row| &row.block));
        lanes.chain(rows)
    }
}

#[cfg(test)]
mod tests;
