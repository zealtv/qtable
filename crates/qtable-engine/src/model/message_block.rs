//! A message lane or row's ordered lines. The compact one-message file shape stays unchanged.
use super::*;
use serde::ser::SerializeStruct;

pub const MAX_MESSAGE_LINES: usize = 16;
/// The most characters a comment line holds, its `--` included.
pub const MAX_COMMENT: usize = 1024;

/// One complete, typed message in a block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub path: MessagePath,
    pub arguments: Vec<MessageArgument>,
}

impl Message {
    /// Its expressions, the address's first, then the arguments', each in the order typed.
    pub fn expressions(&self) -> impl Iterator<Item = &Expression> {
        self.path.expressions().chain(
            self.arguments
                .iter()
                .filter_map(MessageArgument::expression),
        )
    }

    /// The same message with each read that `renamed` gives another for replaced
    /// ([`Expression::renaming_reads`]), in its address and its arguments; None where it gives none.
    pub(crate) fn renaming_reads(&self, renamed: RenamedRead) -> ModelResult<Option<Self>> {
        let renamed = |expression: &Expression| expression.renaming_reads(renamed).transpose();
        let path = self.path.with_expressions(&renamed)?;
        let mut changed = path.is_some();
        let mut arguments = self.arguments.clone();
        for argument in &mut arguments {
            if let Some(expression) = argument.expression().map(&renamed).transpose()?.flatten() {
                *argument = MessageArgument::Expr(expression);
                changed = true;
            }
        }
        Ok(changed.then(|| Self {
            path: path.unwrap_or_else(|| self.path.clone()),
            arguments,
        }))
    }

    /// Every Surface value it reads, by expression in the order of [`Message::expressions`].
    pub fn references(&self) -> impl Iterator<Item = &Reference> {
        self.expressions().flat_map(Expression::references)
    }
}

/// A block's stored lines.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MessageLine {
    Message(Message),
    Comment(String),
    /// Boxed, since its two sides make it far larger than a message.
    Setter(Box<Setter>),
}

impl MessageLine {
    /// The line as it is typed, so that parsing it gives it back.
    pub fn text(&self) -> String {
        match self {
            Self::Message(m) => message_text(&m.path, &m.arguments),
            Self::Comment(text) => text.clone(),
            Self::Setter(setter) => setter.text(),
        }
    }
}

/// One hit runs these lines in order. Blank lines are dropped when parsed.
#[derive(Clone, Debug, PartialEq)]
pub struct MessageBlock {
    pub lines: Vec<MessageLine>,
}

static EMPTY_ADDRESS: OscAddress = OscAddress::Relative(String::new());

impl MessageBlock {
    pub fn single(path: MessagePath, arguments: Vec<MessageArgument>) -> Self {
        Self {
            lines: vec![MessageLine::Message(Message { path, arguments })],
        }
    }

    /// The block `text` writes: a message or a comment on each line, blank lines dropped. A
    /// refusal in text of several lines names its line, a blank one counted.
    pub fn parse(text: &str) -> ModelResult<Self> {
        Self::parse_refusing(text, |_| None)
    }

    /// `parse` for a Triggers row, which refuses a fill group in a block of several lines by
    /// naming the field where fills are typed. One line, whatever blank lines stand round it,
    /// gets the message parser's own refusal, as a clip's message lane does: a clip has no such
    /// field.
    pub(in crate::model) fn parse_row(text: &str) -> ModelResult<Self> {
        let several = source_lines(text).iter().filter(|l| !is_blank(l)).count() > 1;
        Self::parse_refusing(text, |line| {
            (several && super::device::has_fill_group(line))
                .then(|| ModelError("a fill makes rows; type it in the new-row field".into()))
        })
    }

    /// `parse`, refusing a message line first where `refused` gives a reason.
    fn parse_refusing(
        text: &str,
        refused: impl Fn(&str) -> Option<ModelError>,
    ) -> ModelResult<Self> {
        let source = source_lines(text);
        let multiline = source.len() > 1;
        let mut lines = Vec::new();
        for (index, line) in source.into_iter().enumerate() {
            if is_blank(line) {
                continue;
            }
            require(
                lines.len() < MAX_MESSAGE_LINES,
                "a block takes at most 16 lines",
            )?;
            let parsed = if is_comment(line) {
                check_comment(line).map(|()| MessageLine::Comment(line.to_owned()))
            } else {
                refused(line).map_or_else(|| parse_line(line, None), Err)
            };
            lines.push(parsed.map_err(|e| line_error(index, multiline, e))?);
        }
        require(
            !lines.is_empty(),
            "A message starts with its address: /path",
        )?;
        Ok(Self { lines })
    }

    /// The text of a block typed a line at a time, one line in each of `lines`, blank ones
    /// included. In a block's text a newline inside quotes belongs to the String, so a line that
    /// leaves a quote open would take the next line into its String. Such a line is refused here
    /// by its number, and the text of the rest reads back as the same lines.
    pub fn typed_text<S: AsRef<str>>(lines: &[S]) -> ModelResult<String> {
        for (index, line) in lines.iter().map(AsRef::as_ref).enumerate() {
            if !is_comment(line) && leaves_quote_open(line) {
                let error = parse_line(line, None)
                    .err()
                    .unwrap_or_else(|| ModelError("a quote is never closed".into()));
                return Err(line_error(index, lines.len() > 1, error));
            }
        }
        Ok(lines
            .iter()
            .map(AsRef::as_ref)
            .collect::<Vec<_>>()
            .join("\n"))
    }

    pub fn messages(&self) -> impl Iterator<Item = (usize, &Message)> {
        self.lines
            .iter()
            .enumerate()
            .filter_map(|(i, line)| match line {
                MessageLine::Message(message) => Some((i, message)),
                _ => None,
            })
    }

    /// The message at line `line`, counted from 0; None for a comment.
    pub fn message(&self, line: usize) -> Option<&Message> {
        match self.lines.get(line)? {
            MessageLine::Message(message) => Some(message),
            _ => None,
        }
    }

    /// Its setter lines, each with its place in the block.
    pub fn setters(&self) -> impl Iterator<Item = (usize, &Setter)> {
        self.lines
            .iter()
            .enumerate()
            .filter_map(|(i, line)| match line {
                MessageLine::Setter(setter) => Some((i, setter.as_ref())),
                _ => None,
            })
    }

    /// The setter at line `line`, counted from 0; None for a message or a comment.
    pub fn setter(&self, line: usize) -> Option<&Setter> {
        match self.lines.get(line)? {
            MessageLine::Setter(setter) => Some(setter),
            _ => None,
        }
    }

    /// Whether `expression`, one of line `line`'s, is a setter's left side, which is written and not
    /// read.
    pub(crate) fn is_written(&self, line: usize, expression: &Expression) -> bool {
        self.setter(line)
            .is_some_and(|setter| setter.writes_to(expression))
    }

    /// Whether a hit on it writes anything.
    pub fn writes(&self) -> bool {
        self.setters().next().is_some()
    }

    /// Every expression of its messages and setters, each with its line's place in the block.
    pub fn expressions(&self) -> impl Iterator<Item = (usize, &Expression)> {
        self.lines.iter().enumerate().flat_map(|(i, line)| {
            let (message, setter) = match line {
                MessageLine::Message(message) => (Some(message), None),
                MessageLine::Setter(setter) => (None, Some(setter.as_ref())),
                MessageLine::Comment(_) => (None, None),
            };
            let messages = message.into_iter().flat_map(Message::expressions);
            let setters = setter.into_iter().flat_map(Setter::expressions);
            messages
                .chain(setters)
                .map(move |expression| (i, expression))
        })
    }

    pub fn first_message(&self) -> Option<&Message> {
        self.messages().next().map(|(_, m)| m)
    }

    pub fn first_message_mut(&mut self) -> Option<&mut Message> {
        self.lines.iter_mut().find_map(|line| match line {
            MessageLine::Message(m) => Some(m),
            _ => None,
        })
    }

    /// The same block with each read that `renamed` gives another for replaced; None where it gives
    /// none.
    pub(crate) fn renaming_reads(&self, renamed: RenamedRead) -> ModelResult<Option<Self>> {
        let mut lines = self.lines.clone();
        let mut changed = false;
        for line in &mut lines {
            let replaced = match line {
                MessageLine::Message(message) => {
                    message.renaming_reads(renamed)?.map(MessageLine::Message)
                }
                MessageLine::Setter(setter) => setter
                    .renaming_reads(renamed)?
                    .map(|setter| MessageLine::Setter(Box::new(setter))),
                MessageLine::Comment(_) => None,
            };
            if let Some(replaced) = replaced {
                *line = replaced;
                changed = true;
            }
        }
        Ok(changed.then_some(Self { lines }))
    }

    /// The representative path for a label; a comments-only block sends nothing.
    pub fn address(&self) -> &OscAddress {
        self.first_message()
            .map_or(&EMPTY_ADDRESS, |m| m.path.address())
    }

    pub fn arguments(&self) -> &[MessageArgument] {
        self.first_message().map_or(&[], |m| m.arguments.as_slice())
    }

    /// Every Surface value its lines name: those they read, and those its setters write.
    pub fn references(&self) -> impl Iterator<Item = &Reference> {
        self.expressions()
            .flat_map(|(_, expression)| expression.references())
    }

    pub fn counts_hits(&self) -> bool {
        self.expressions()
            .any(|(_, expression)| expression.counts_hits())
    }

    /// The first expression of line `line` that reads the clip playing the hit, if it has one.
    pub fn clip_read(&self, line: usize) -> Option<&Expression> {
        self.expressions()
            .find(|(at, expression)| *at == line && expression.reads_clip())
            .map(|(_, expression)| expression)
    }

    pub fn has_expressions(&self) -> bool {
        self.messages().any(|(_, m)| {
            !m.path.is_constant()
                || m.arguments
                    .iter()
                    .any(|a| matches!(a, MessageArgument::Expr(_)))
        })
    }

    pub fn validate(&self) -> ModelResult {
        require(!self.lines.is_empty(), "a block holds at least one line")?;
        require(
            self.lines.len() <= MAX_MESSAGE_LINES,
            "a block takes at most 16 lines",
        )?;
        for (index, line) in self.lines.iter().enumerate() {
            let result = match line {
                MessageLine::Message(m) => super::message::validate_message(&m.path, &m.arguments),
                MessageLine::Comment(text) => check_comment(text),
                MessageLine::Setter(setter) => setter.validate(),
            };
            result.map_err(|e| line_error(index, self.lines.len() > 1, e))?;
        }
        Ok(())
    }

    /// The place of the line that stands for the block where one line has room (decided
    /// 2026-12-22): its first that isn't a comment, or in a block of comments alone its first.
    pub fn shown_at(&self) -> usize {
        self.lines
            .iter()
            .position(|line| !matches!(line, MessageLine::Comment(_)))
            .unwrap_or(0)
    }

    /// The line that stands for the block where one line has room (`shown_at`), as typed.
    pub fn shown_line(&self) -> String {
        self.lines
            .get(self.shown_at())
            .map_or_else(String::new, MessageLine::text)
    }

    pub fn text(&self) -> String {
        self.lines
            .iter()
            .map(MessageLine::text)
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn same_message(&self, other: &Self) -> bool {
        self.lines.len() == other.lines.len()
            && self
                .lines
                .iter()
                .zip(&other.lines)
                .all(|(a, b)| match (a, b) {
                    (MessageLine::Message(a), MessageLine::Message(b)) => {
                        a.path == b.path
                            && a.arguments.len() == b.arguments.len()
                            && a.arguments
                                .iter()
                                .zip(&b.arguments)
                                .all(|(a, b)| match (a, b) {
                                    (MessageArgument::Float(a), MessageArgument::Float(b)) => {
                                        a.to_bits() == b.to_bits()
                                    }
                                    _ => a == b,
                                })
                    }
                    _ => a == b,
                })
    }
}

/// The arguments of `text`'s message lines that are spelled like a read outside braces
/// (`/a surface.opacity`), as typed: they send as text, which the typing says. Comments and
/// quoted text are left out.
pub(crate) fn bare_reads(text: &str) -> Vec<String> {
    source_lines(text)
        .into_iter()
        .filter(|line| !is_blank(line) && !is_comment(line) && !super::setter::is_setter(line))
        .flat_map(super::message::bare_reads_in_line)
        .collect()
}

/// `refusal`, a typed block's refusal, with the reason `explain` gives for the expression it
/// came from, when it came from one on a message line (see
/// `message::explain_refusal`); `refusal` itself otherwise.
pub(crate) fn explain_block_refusal(
    text: &str,
    refusal: ModelError,
    explain: &dyn Fn(Place, &str) -> Option<String>,
) -> ModelError {
    let source = source_lines(text);
    let multiline = source.len() > 1;
    for (index, line) in source.into_iter().enumerate() {
        if is_blank(line) || is_comment(line) {
            continue;
        }
        let Err(error) = parse_line(line, None) else {
            continue;
        };
        if super::setter::is_setter(line) {
            // Both sides stand without braces, and so does what they are told to be.
            let own = line_error(index, multiline, error);
            let better = super::setter::sides(line).and_then(|sides| {
                sides
                    .into_iter()
                    .find_map(|side| explain(Place::Argument, side))
            });
            return match better {
                Some(better) if own == refusal => {
                    line_error(index, multiline, ModelError(better.replace(['{', '}'], "")))
                }
                _ => refusal,
            };
        }
        // The refusal is the first line's that fails (a line count or fill refusal came first
        // and names no argument).
        let own = line_error(index, multiline, error.clone());
        return match super::message::explain_refusal(line, &error, explain) {
            Some(better) if own == refusal => line_error(index, multiline, better),
            _ => refusal,
        };
    }
    refusal
}

/// Attach the line as typed to a refusal of the block's line `index`, which counts no blank line.
pub(crate) fn block_source_error(text: &str, index: usize, error: ModelError) -> ModelError {
    let source = source_lines(text);
    let typed = source
        .iter()
        .enumerate()
        .filter(|(_, line)| !is_blank(line))
        .nth(index)
        .map_or(index, |(typed, _)| typed);
    line_error(typed, source.len() > 1, error)
}

/// One line that isn't a comment: a setter where it opens as one, else a message. `row` says what a
/// script's row lends it, for a line of one.
pub(super) fn parse_line(line: &str, row: Option<RowReads>) -> ModelResult<MessageLine> {
    if super::setter::is_setter(line) {
        return Setter::parse_for(line, row).map(|setter| MessageLine::Setter(Box::new(setter)));
    }
    super::message::parse_message_for(line, row)
        .map(|(path, arguments)| MessageLine::Message(Message { path, arguments }))
}

fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

fn is_comment(line: &str) -> bool {
    line.trim_start().starts_with("--")
}

fn check_comment(text: &str) -> ModelResult {
    require(
        is_comment(text) && !text.contains(['\n', '\r']),
        "a comment is one line starting with --",
    )?;
    require(
        text.chars().count() <= MAX_COMMENT,
        &format!("a comment takes at most {MAX_COMMENT} characters"),
    )
}

/// Where a message line's quotes stand as its characters are read: inside quotes a backslash
/// escapes the next character.
#[derive(Default)]
struct Quotes {
    open: bool,
    escaped: bool,
}

impl Quotes {
    fn read(&mut self, c: char) {
        if self.escaped {
            self.escaped = false;
        } else if c == '\\' && self.open {
            self.escaped = true;
        } else if c == '"' {
            self.open = !self.open;
        }
    }
}

fn leaves_quote_open(line: &str) -> bool {
    let mut quotes = Quotes::default();
    line.chars().for_each(|c| quotes.read(c));
    quotes.open
}

// The lines of a block's text, blank ones included. A quoted String may already contain a literal
// newline: it belongs to its line, so the existing spelling keeps round-tripping. A quote in a
// comment has no effect on where the next line begins.
fn source_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut quotes = Quotes::default();
    let mut comment = is_comment(text);
    for (index, c) in text.char_indices() {
        if c == '\n' && (!quotes.open || comment) {
            lines.push(text[start..index].trim_end_matches('\r'));
            start = index + 1;
            comment = is_comment(&text[start..]);
            quotes = Quotes::default();
        } else if !comment {
            quotes.read(c);
        }
    }
    if start < text.len() {
        lines.push(text[start..].trim_end_matches('\r'));
    }
    lines
}

fn line_error(index: usize, multiline: bool, error: ModelError) -> ModelError {
    if multiline {
        ModelError(format!("Line {}: {error}", index + 1))
    } else {
        error
    }
}

// Read a present field as its value, without making RON require Some(...). Absence still defaults.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(rename = "MessageLane", deny_unknown_fields)]
struct StoredLane {
    key: MessageKey,
    #[serde(default, deserialize_with = "present")]
    path: Option<MessagePath>,
    #[serde(default, deserialize_with = "present")]
    arguments: Option<Vec<MessageArgument>>,
    #[serde(default, deserialize_with = "present")]
    lines: Option<Vec<MessageLine>>,
}

#[derive(Deserialize)]
#[serde(rename = "TriggerRow", deny_unknown_fields)]
struct StoredRow {
    key: EntryKey,
    #[serde(default)]
    name: String,
    #[serde(default, deserialize_with = "present")]
    path: Option<MessagePath>,
    #[serde(default, deserialize_with = "present")]
    arguments: Option<Vec<MessageArgument>>,
    #[serde(default, deserialize_with = "present")]
    lines: Option<Vec<MessageLine>>,
    #[serde(default)]
    on_stop: bool,
}

fn stored_block(
    path: Option<MessagePath>,
    arguments: Option<Vec<MessageArgument>>,
    lines: Option<Vec<MessageLine>>,
) -> ModelResult<MessageBlock> {
    match (path, arguments, lines) {
        (Some(path), arguments, None) => {
            Ok(MessageBlock::single(path, arguments.unwrap_or_default()))
        }
        (None, None, Some(lines)) => Ok(MessageBlock { lines }),
        _ => Err(ModelError(
            "store either path and arguments or lines, never both".into(),
        )),
    }
}

impl<'de> Deserialize<'de> for MessageLane {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let held = StoredLane::deserialize(d)?;
        if held.path.is_some() && held.arguments.is_none() {
            return Err(D::Error::missing_field("arguments"));
        }
        Ok(Self {
            key: held.key,
            block: stored_block(held.path, held.arguments, held.lines).map_err(D::Error::custom)?,
        })
    }
}

impl Serialize for MessageLane {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut s = s.serialize_struct(
            "MessageLane",
            if matches!(self.block.lines.as_slice(), [MessageLine::Message(_)]) {
                3
            } else {
                2
            },
        )?;
        s.serialize_field("key", &self.key)?;
        if let [MessageLine::Message(m)] = self.block.lines.as_slice() {
            s.serialize_field("path", &m.path)?;
            s.serialize_field("arguments", &m.arguments)?;
        } else {
            s.serialize_field("lines", &self.block.lines)?;
        }
        s.end()
    }
}

impl<'de> Deserialize<'de> for TriggerRow {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let held = StoredRow::deserialize(d)?;
        Ok(Self {
            key: held.key,
            name: held.name,
            block: stored_block(held.path, held.arguments, held.lines).map_err(D::Error::custom)?,
            on_stop: held.on_stop,
        })
    }
}

impl Serialize for TriggerRow {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let single = match self.block.lines.as_slice() {
            [MessageLine::Message(m)] => Some(m),
            _ => None,
        };
        let fields = 1
            + usize::from(!self.name.is_empty())
            + usize::from(self.on_stop)
            + single.map_or(1, |m| 1 + usize::from(!m.arguments.is_empty()));
        let mut s = s.serialize_struct("TriggerRow", fields)?;
        s.serialize_field("key", &self.key)?;
        if !self.name.is_empty() {
            s.serialize_field("name", &self.name)?;
        }
        if self.on_stop {
            s.serialize_field("on_stop", &true)?;
        }
        if let Some(m) = single {
            s.serialize_field("path", &m.path)?;
            if !m.arguments.is_empty() {
                s.serialize_field("arguments", &m.arguments)?;
            }
        } else {
            s.serialize_field("lines", &self.block.lines)?;
        }
        s.end()
    }
}
