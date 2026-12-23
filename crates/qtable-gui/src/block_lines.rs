//! A block typed as a stack of line fields (the expression language review of 2026-12-21,
//! E.5): a message lane's lines in the Message field, a Triggers row's in its field. The draft
//! of a block is its whole text, one line per `\n`, so typing in a line rewrites the one draft
//! and Return commits the whole block as one edit, which is one undo step. Shift-Return adds a
//! line under the caret's, Up and Down move between lines, and Backspace in an empty line
//! removes it (`control::text_field::LineKeys`). A paste of several lines goes in as lines at the
//! caret (`pasted`), and waits for Return as typed ones do.
//!
//! Each line shows as `lane_model::shown` writes text for one line, so a String with a literal
//! newline (a hand-edited set) reads `␊` and never splits a line. A line left as it was commits
//! as it is stored, that newline included (`typed`). The compact views read a block's first line
//! that isn't a comment (`MessageBlock::shown_at`) and a count of the others: `/cue/go {surface.i}  +2`. A setter (`surface.gain += 0.1`) and a comment
//! are lines like a message's, and a block may hold no message at all.
use crate::app::App;
use crate::drafts::{ClipField, DraftKey, TriggersField};
use crate::messages::Message;
use qtable_engine::model::{MAX_MESSAGE_LINES, MessageBlock, MessageLine, ModelError};

/// One line's text as its field shows it.
pub(crate) fn line_text(line: &MessageLine) -> String {
    crate::inspector::lane_model::shown(&line.text()).into_owned()
}

/// A block's text as its stack shows it: each line as `line_text`, one per `\n`.
pub(crate) fn text(block: &MessageBlock) -> String {
    block
        .lines
        .iter()
        .map(line_text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether the inherited Paths stand before `line` as it is typed: a message's address follows them,
/// and an empty line may become one. A comment or a setter goes to no address.
pub(crate) fn takes_paths(line: &str) -> bool {
    let line = line.trim_start();
    line.is_empty() || line.starts_with('/') || line.split_whitespace().next() == Some("abs")
}

/// The lines of a stack's text, blank ones included; at least one.
pub(crate) fn lines(text: &str) -> Vec<&str> {
    text.split('\n').collect()
}

/// The text a stack's `draft` commits, retyping `stored` when it shows one. A line that still
/// reads as a stored line shows is that line, so it goes back as stored, a control character
/// shown as its picture included; every other line goes as typed. A line that leaves a quote open
/// is refused by its number (`MessageBlock::typed_text`), so the engine reads the lines the stack
/// shows.
pub(crate) fn typed(draft: &str, stored: Option<&MessageBlock>) -> Result<String, ModelError> {
    let mut untouched: Vec<(String, String)> = stored
        .into_iter()
        .flat_map(|block| &block.lines)
        .map(|line| (line_text(line), line.text()))
        .collect();
    let lines: Vec<String> = lines(draft)
        .into_iter()
        .map(
            |line| match untouched.iter().position(|(shown, _)| shown == line) {
                Some(at) => untouched.remove(at).1,
                None => line.to_owned(),
            },
        )
        .collect();
    MessageBlock::typed_text(&lines)
}

/// A message refused before any edit: the status bar says why, after "Message:", and the field
/// typed into `draft` keeps its text, outlined.
pub(crate) fn refuse(app: &mut App, draft: Option<DraftKey>, error: impl std::fmt::Display) {
    let said = format!("Message: {error}");
    app.status.show_error(said.clone());
    if let Some(draft) = draft {
        app.drafts.errors.insert(draft, said);
    }
}

/// Whether `key` is a field typed as a block: the Message field, or a Triggers message field.
pub(crate) fn is_block(key: DraftKey) -> bool {
    matches!(
        key,
        DraftKey::Clip {
            field: ClipField::Message,
            ..
        } | DraftKey::Triggers(_, TriggersField::Message)
    )
}

/// The input of line `line` of the stack typed into `key`. The first line keeps the field's
/// own id, so a focus asked for the field lands in its first line.
pub(crate) fn input_id(key: DraftKey, line: usize) -> iced::widget::Id {
    if line == 0 {
        key.input_id()
    } else {
        iced::widget::Id::from(format!("field:{key:?}:line{line}"))
    }
}

/// Every input a field typed into `key` may show: its lines', for a block.
pub(crate) fn input_ids(key: DraftKey) -> Vec<iced::widget::Id> {
    let count = if is_block(key) { MAX_MESSAGE_LINES } else { 1 };
    (0..count).map(|line| input_id(key, line)).collect()
}

/// The line a refusal names ("Message: Line 2: …", counted from 1), from 0; None when it names
/// none, which marks every line. Only the refusal's own opening counts: text it quotes may read
/// "Line 3:" too.
pub(crate) fn refused_line(error: &str) -> Option<usize> {
    let error = error.strip_prefix("Message: ").unwrap_or(error);
    let after = error.strip_prefix("Line ")?;
    let (number, _) = after.split_once(':')?;
    number.parse::<usize>().ok()?.checked_sub(1)
}

/// Whether line `line` of a stack shows `error`'s outline.
pub(crate) fn refuses(error: Option<&str>, line: usize) -> bool {
    error.is_some_and(|error| refused_line(error).is_none_or(|at| at == line))
}

/// `text` as the engine keeps it: its blank lines dropped, as `MessageBlock::parse` drops them.
/// A stack's text that reads the same as its block's is no change.
pub(crate) fn without_blanks(text: &str) -> String {
    lines(text)
        .into_iter()
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// `text` with line `at` replaced by `line`.
pub(crate) fn replaced(text: &str, at: usize, line: &str) -> String {
    let mut lines = lines(text);
    if let Some(slot) = lines.get_mut(at) {
        *slot = line;
    }
    lines.join("\n")
}

/// `text` with an empty line after line `after` (Shift-Return): the new text and its place.
/// A block holds at most `MAX_MESSAGE_LINES`: past it, nothing is added (None).
pub(crate) fn added(text: &str, after: usize) -> Option<(String, usize)> {
    let mut lines = lines(text);
    if lines.len() >= MAX_MESSAGE_LINES {
        return None;
    }
    let at = (after + 1).min(lines.len());
    lines.insert(at, "");
    Some((lines.join("\n"), at))
}

/// `text` without line `at` (Backspace in it, empty), and the line the caret goes to: the one
/// above. The only line is never removed (None).
pub(crate) fn removed(text: &str, at: usize) -> Option<(String, usize)> {
    let mut lines = lines(text);
    if lines.len() < 2 || at >= lines.len() {
        return None;
    }
    lines.remove(at);
    Some((lines.join("\n"), at.saturating_sub(1)))
}

/// `text` with `clip`, a paste of several lines, in line `at`, whose own text is `before` the caret
/// and `after` it (what was selected is replaced): the new text, and the line the paste ends in.
/// The first pasted line joins `before` and the last joins `after`, as in any editor of lines;
/// blank pasted lines are dropped, as a block drops them, and so are the spaces round each. None
/// for a paste of one line, which is the field's own. The result may hold more than a block takes:
/// `update` refuses it.
pub(crate) fn pasted(
    text: &str,
    at: usize,
    (before, clip, after): (&str, &str, &str),
) -> Option<(String, usize)> {
    let clip = clip.replace("\r\n", "\n").replace('\r', "\n");
    let pieces: Vec<String> = clip
        .split('\n')
        .map(|line| line.chars().filter(|c| !c.is_control()).collect())
        .collect();
    if pieces.iter().filter(|line| !line.trim().is_empty()).count() < 2 {
        return None;
    }
    let last = pieces.len() - 1;
    let mut new: Vec<String> = Vec::new();
    let mut end = 0;
    for (place, piece) in pieces.iter().enumerate() {
        // The spaces beside what the field already held stay: they part one value from the next.
        let mut line = piece.as_str();
        if place > 0 || before.trim().is_empty() {
            line = line.trim_start();
        }
        if place < last || after.trim().is_empty() {
            line = line.trim_end();
        }
        let whole = format!(
            "{}{line}{}",
            if place == 0 { before } else { "" },
            if place == last { after } else { "" },
        );
        if whole.trim().is_empty() {
            continue;
        }
        if !line.trim().is_empty() {
            end = new.len();
        }
        new.push(whole);
    }
    let mut lines = lines(text);
    if at >= lines.len() {
        return None;
    }
    lines.splice(at..=at, new.iter().map(String::as_str));
    Some((lines.join("\n"), at + end))
}

/// What a compact view reads: the first line that isn't a comment (a block of comments alone
/// reads its first), and how many others the block holds.
pub(crate) fn compact(block: &MessageBlock) -> (String, usize) {
    let shown = block.lines.get(block.shown_at());
    (
        shown.map(line_text).unwrap_or_default(),
        block.lines.len().saturating_sub(1),
    )
}

/// The count after a compact view's line: `+2`, or nothing for one line.
pub(crate) fn more(count: usize) -> String {
    if count == 0 {
        String::new()
    } else {
        format!("+{count}")
    }
}

/// The count in words, for a view with room for them: `+2 lines`, or nothing for one line.
pub(crate) fn more_lines(count: usize) -> String {
    match count {
        0 => String::new(),
        1 => "+1 line".to_owned(),
        n => format!("+{n} lines"),
    }
}

/// A compact view's whole text: its line, then two spaces and the count.
pub(crate) fn compact_text(block: &MessageBlock) -> String {
    match compact(block) {
        (shown, 0) => shown,
        (shown, count) => format!("{shown}  {}", more(count)),
    }
}

/// What the Info View says of a block of more than one line: how many, of what kinds, and how
/// a hit runs them. None for one line.
pub(crate) fn summary(block: &MessageBlock) -> Option<String> {
    if block.lines.len() < 2 {
        return None;
    }
    let count = |kind: fn(&MessageLine) -> bool, one: &str, many: &str| match block
        .lines
        .iter()
        .filter(|l| kind(l))
        .count()
    {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {many}")),
    };
    let kinds: Vec<String> = [
        count(
            |l| matches!(l, MessageLine::Message(_)),
            "message",
            "messages",
        ),
        count(|l| matches!(l, MessageLine::Setter(_)), "setter", "setters"),
        count(
            |l| matches!(l, MessageLine::Comment(_)),
            "comment",
            "comments",
        ),
    ]
    .into_iter()
    .flatten()
    .collect();
    Some(format!(
        "{} lines: {}. Each hit runs them top to bottom.",
        block.lines.len(),
        kinds.join(", ")
    ))
}

/// The Info View's line for one line of a block: `Line 2 of 3: /b {step(1..3)}`; for a block
/// of one line, its text.
pub(crate) fn line_info(block: &MessageBlock, line: usize) -> Option<String> {
    let text = line_text(block.lines.get(line)?);
    Some(if block.lines.len() < 2 {
        text
    } else {
        format!("Line {} of {}: {text}", line + 1, block.lines.len())
    })
}

/// The keys of line `line` of a stack whose whole text is `text`, for its field: each
/// publishes `lines` with the stack's new text and the line the caret goes to.
pub(crate) fn keys<M>(
    text: &str,
    line: usize,
    lines: impl Fn(String, usize) -> M + 'static,
) -> crate::control::text_field::LineKeys<M> {
    let count = self::lines(text).len();
    let whole = text.to_owned();
    crate::control::text_field::LineKeys {
        add: added(text, line).map(|(text, at)| lines(text, at)),
        up: (line > 0).then(|| lines(text.to_owned(), line - 1)),
        down: (line + 1 < count).then(|| lines(text.to_owned(), line + 1)),
        remove: removed(text, line).map(|(text, at)| lines(text, at)),
        paste: Some(std::rc::Rc::new(move |before, clip, after| {
            pasted(&whole, line, (before, clip, after)).map(|(text, at)| lines(text, at))
        })),
    }
}

/// A line key or a paste in a stack: the draft becomes `text`, and the keyboard goes to line
/// `line`, its caret at the end. More lines than a block takes, which only a paste can bring,
/// change nothing, and the status bar says so. The draft is the field's pending one, so a later click away commits
/// it as Return would.
pub(crate) fn update(
    app: &mut App,
    key: DraftKey,
    text: String,
    line: usize,
) -> iced::Task<Message> {
    let count = lines(&text).len();
    if count > MAX_MESSAGE_LINES {
        refuse(
            app,
            None,
            format!("a block takes at most {MAX_MESSAGE_LINES} lines; this paste makes {count}"),
        );
        return iced::Task::none();
    }
    app.drafts.values.insert(key, text);
    app.drafts.errors.remove(&key);
    app.pending_field = Some(key);
    let id = input_id(key, line);
    iced::widget::operation::focus(id.clone())
        .chain(iced::widget::operation::move_cursor_to_end(id))
}

#[cfg(test)]
mod tests;
