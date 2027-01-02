//! What keeps a text from playing: found when it is applied, or when the set brings it, and never as it is typed.
use super::Page;
use super::changed::{self, kept};
use crate::control::Theme;
use crate::control::tall_text::Mark;
use qtable_engine::clip_script::unplayable;
use qtable_engine::script::{self, Mistake, Spot};
use std::ops::Range;

/// A text that was refused, and why. It is kept word for word, so that a line says it is mistaken for as long as it
/// reads as it did then, wherever it goes.
#[derive(Clone)]
pub(super) struct Refused {
    text: String,
    mistakes: Vec<Mistake>,
}

impl Refused {
    /// What is wrong with `text`. None for one that plays, for no text, and for Lua, which the set takes.
    pub(super) fn read(text: &str) -> Option<Self> {
        if is_lua(text) {
            return None;
        }
        // The reason the other clients give comes first.
        let first = unplayable(text)?;
        let mut mistakes = script::read(text).err().unwrap_or_default();
        match mistakes.first_mut() {
            Some(read) => *read = first,
            None => mistakes.push(first),
        }
        Some(Self {
            text: text.to_owned(),
            mistakes,
        })
    }

    /// Whether it is `text` that was refused.
    pub(super) fn is_of(&self, text: &str) -> bool {
        self.text == text
    }

    /// As the status bar says it.
    pub(super) fn said(&self) -> String {
        let first = &self.mistakes[0];
        let more = match self.mistakes.len() - 1 {
            0 => String::new(),
            more => format!(" (and {more} more)"),
        };
        format!("Script: {}{more}", placed(first))
    }

    /// The first mistaken line, counted from 0, and the bytes of it that are wrong.
    pub(super) fn first(&self) -> (usize, Range<usize>) {
        self.place(self.mistakes[0].at)
    }

    fn place(&self, at: Spot) -> (usize, Range<usize>) {
        let line = usize::from(at.line).saturating_sub(1);
        let text = self.text.split('\n').nth(line).unwrap_or("");
        (line, bytes(text, at))
    }
}

/// A mistake, after the number of its line.
pub(super) fn placed(mistake: &Mistake) -> String {
    format!("Line {}: {}", mistake.at.line, mistake.said)
}

/// The bytes of `line` between two columns, which count letters from 1, both ends included.
pub(super) fn bytes(line: &str, at: Spot) -> Range<usize> {
    let byte = |column: usize| {
        let mut letters = line.char_indices().map(|(byte, _)| byte);
        letters.nth(column).unwrap_or(line.len())
    };
    let start = byte((at.from as usize).saturating_sub(1));
    start..byte(at.to as usize).max(start)
}

/// Whether a text is Lua by its first line that holds anything: `lua` alone, or `-- lua`. qtable keeps it and
/// doesn't play it yet.
pub(super) fn is_lua(text: &str) -> bool {
    lua_line(text).is_some()
}

/// That line, counted from 0.
fn lua_line(text: &str) -> Option<usize> {
    let mut lines = text.lines().map(str::trim).enumerate();
    let (at, line) = lines.find(|(_, line)| !line.is_empty())?;
    let word = line.strip_prefix("--").map_or(line, str::trim_start);
    word.eq_ignore_ascii_case("lua").then_some(at)
}

/// What stands by the page's lines: a bar at each that differs from the text that sounds, a frame round each
/// mistaken one and a line under the word, and a frame round the one that says the text is Lua.
pub(super) fn marks(theme: &Theme, page: &Page, changed: &changed::Changed) -> Vec<Mark> {
    let bars = changed.lines.iter().map(|line| Mark {
        line: *line,
        bar: Some(theme.edit_ink),
        ..Mark::default()
    });
    let wrong = page.refusal().into_iter().flat_map(|refused| {
        let kept = kept(&refused.text, &changed.text);
        let places = refused.mistakes.iter().map(|mistake| mistake.at);
        places.filter_map(move |at| {
            let (was, word) = refused.place(at);
            let line = kept.iter().position(|line| *line == Some(was))?;
            Some(Mark {
                line,
                outline: Some(theme.alert_ink),
                under: Some((word, theme.alert_ink)),
                ..Mark::default()
            })
        })
    });
    let lua = lua_line(&changed.text).map(|line| Mark {
        line,
        outline: Some(theme.notice_ink),
        ..Mark::default()
    });
    bars.chain(wrong).chain(lua).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engine_and_the_tab_call_the_same_texts_lua() {
        for text in [
            "lua",
            "-- lua",
            "--LUA\nx",
            "\n\n lua \nx",
            "x... /a\nlua",
            "lua /a",
            "luau",
            "",
            "-- lua 5",
        ] {
            let says = unplayable(text).is_some_and(|mistake| mistake.said.contains("Lua"));
            assert_eq!(is_lua(text), says, "{text:?}");
        }
    }

    #[test]
    fn columns_become_bytes() {
        let at = |from, to| Spot { line: 1, from, to };
        assert_eq!(bytes("é\tab", at(1, 1)), 0..2);
        assert_eq!(bytes("é\tab", at(3, 4)), 3..5);
        assert_eq!(bytes("ab", at(3, 9)), 2..2);
    }

    #[test]
    fn a_text_says_its_first_mistake_and_counts_the_rest() {
        assert!(Refused::read("x... /kick 1").is_none());
        assert!(Refused::read(" \n").is_none());
        let one = Refused::read("x... /kick 1\nx... what\n").unwrap().said();
        assert!(one.starts_with("Script: Line 2: "), "{one}");
        assert!(!one.contains("more)"), "{one}");
        let three = Refused::read("x... what\nx... /a\nx... why\nx... who").unwrap();
        assert!(three.said().ends_with("(and 2 more)"), "{}", three.said());
        let other = Refused::read("python\nprint(1)").unwrap().said();
        assert!(other.contains("\"python\" isn't a language"), "{other}");
    }
}
