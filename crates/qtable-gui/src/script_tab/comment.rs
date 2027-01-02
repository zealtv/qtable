//! ⌘/: the caret's lines made comments, which plays them no more, or made rows again.
use crate::control::tall_text::TallText;

const MARK: &str = "-- ";

/// Comments the lines the caret or the selection stands in. Where every one that holds anything is a comment
/// already, it takes one mark off each. One step to undo.
pub(super) fn toggle(text: &TallText) {
    let caret = text.caret();
    let here = caret.position;
    let there = caret.selection.unwrap_or(here);
    let (first, last) = if (here.line, here.column) <= (there.line, there.column) {
        (here, there)
    } else {
        (there, here)
    };
    // A selection that stops before a line's first letter doesn't take that line in.
    let past = usize::from(last.column > 0 || last.line == first.line);
    let range = first.line..last.line + past;
    let lines: Vec<String> = range.clone().map(|line| text.line(line)).collect();
    let holds = |line: &&String| !line.trim().is_empty();
    let comments = lines.iter().filter(holds).all(|line| is_comment(line));
    if !lines.iter().any(|line| holds(&line)) {
        return;
    }
    let turned: Vec<String> = lines
        .iter()
        .map(|line| match comments {
            _ if line.trim().is_empty() => line.clone(),
            true => without(line),
            false => format!("{MARK}{line}"),
        })
        .collect();
    text.replace_lines(range, &turned.join("\n"));
}

fn is_comment(line: &str) -> bool {
    line.trim_start().starts_with(MARK.trim_end())
}

/// The line without its first mark, and the space after that if there is one. The space before it stays, which
/// says whether a message belongs to the row above.
fn without(line: &str) -> String {
    let indent = line.len() - line.trim_start().len();
    let rest = &line[indent + MARK.trim_end().len()..];
    format!(
        "{}{}",
        &line[..indent],
        rest.strip_prefix(' ').unwrap_or(rest)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turned(text: &str) -> String {
        let page = TallText::new(text);
        page.select_all();
        toggle(&page);
        page.text()
    }

    #[test]
    fn it_mutes_rows_and_brings_back_every_letter() {
        for text in [
            "x... /kick 1",
            "x... /kick 1\n  /tom 2\n\no... /hat",
            "-- a note\nx... /kick 1",
            "\tx... /kick",
        ] {
            let muted = turned(text);
            assert!(
                muted
                    .lines()
                    .all(|line| line.is_empty() || line.starts_with("--"))
            );
            assert_eq!(turned(&muted), text);
        }
        assert_eq!(turned("--x... /kick"), "x... /kick");
        assert_eq!(turned("\n  \n"), "\n  \n");
    }

    #[test]
    fn only_the_carets_line_turns_and_one_undo_takes_it_back() {
        let page = TallText::new("a\nb");
        toggle(&page);
        assert_eq!(page.text(), "-- a\nb");
        page.undo();
        assert_eq!(page.text(), "a\nb");
        assert!(!page.can_undo());
    }
}
