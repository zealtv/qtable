//! Why a clip's script doesn't play. The set keeps any text (`Clip::script`), so the reason is worked out
//! from the text, here and nowhere else, and every client says it in these words.
//!
//! Nothing stores which language a script is in: the text says it (decided 2027-01-01). A text whose
//! first line is `lua` is Lua, which no build plays yet; one that names no language is rows, qtable's
//! own notation. A word alone on the first line that isn't rows may be a language a later build plays,
//! so that text is kept as it is too.
use crate::script::{self, Mistake};

/// Why `text` doesn't play, and the place in it that says so: its first mistake. None for a text that
/// can be read, and for an empty one, which is no script.
pub fn unplayable(text: &str) -> Option<Mistake> {
    if text.trim().is_empty() {
        return None;
    }
    let mut first = script::read(text).err()?.into_iter().next()?;
    if let Some((line, word)) = named(text)
        && usize::from(first.at.line) == line
        && !word.eq_ignore_ascii_case("lua")
    {
        first.said = format!("\"{word}\" isn't a language qtable plays, or a row");
    }
    Some(first)
}

/// Whether `text` has nothing in it to play: no text, comments, or lines that send and set nothing. One that can't be
/// read, Lua included, is a script all the same.
pub fn plays_nothing(text: &str) -> bool {
    let Ok(read) = script::read(text) else {
        return false;
    };
    let lines = 1..=text.lines().count().min(script::MAX_LINES) as u16;
    lines.into_iter().all(|line| read.line(line).is_none())
}

/// The word that stands alone on the first line that holds anything, and that line's number, where it
/// could name a language: a row's marks with their message still to come (`xxxx`) don't.
fn named(text: &str) -> Option<(usize, &str)> {
    let mut lines = text.lines().map(str::trim).enumerate();
    let (at, line) = lines.find(|(_, line)| !line.is_empty())?;
    let letters = line.len() > 1 && line.chars().all(|c| c.is_ascii_alphabetic());
    let marks = || script::read(&format!("{line} /a")).is_ok();
    (letters && !marks()).then_some((at + 1, line))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> Option<String> {
        unplayable(text).map(|mistake| mistake.said)
    }

    #[test]
    fn rows_and_no_text_play_or_have_nothing_to_say() {
        for text in [
            "",
            " \n\t\n",
            "-- a note\n",
            "x.x. /kick 1",
            "-- hats\n\nxxxx /hat",
        ] {
            assert_eq!(unplayable(text), None, "{text:?}");
        }
    }

    #[test]
    fn only_rows_with_a_message_play_and_what_cant_be_read_counts_as_a_script() {
        for text in [
            "",
            " \n",
            "-- a note\n\n-- another",
            "control busy 70 0..100\nkey d minor",
            "beat = x...",
        ] {
            assert!(plays_nothing(text), "{text:?}");
        }
        for text in [
            "x /a",
            "-- a note\nx\n  /a",
            "control busy 70 0..100\nx surface.busy = 1",
            "lua",
            "-- lua\nplay()",
            "x... what",
        ] {
            assert!(!plays_nothing(text), "{text:?}");
        }
    }

    #[test]
    fn a_first_line_of_lua_says_that_qtable_does_not_play_it_yet() {
        for text in [
            "lua\nfunction f() end",
            "\n  LUA\r\nx = 1",
            "-- lua\nplay()",
        ] {
            let said = said(text).unwrap();
            assert!(
                said.contains("Lua") && said.contains("yet"),
                "{text:?}: {said}"
            );
        }
        // Anywhere else it is a word like another.
        assert!(!said("x.x. /kick 1\nlua").unwrap().contains("yet"));
    }

    #[test]
    fn a_first_line_that_names_another_language_says_which() {
        let mistake = unplayable("\npython\nprint(1)").unwrap();
        assert_eq!(mistake.at.line, 2);
        assert_eq!(
            mistake.said,
            "\"python\" isn't a language qtable plays, or a row"
        );
    }

    #[test]
    fn a_mistake_in_rows_keeps_its_own_words_and_place() {
        let text = "x.x. /kick 1\nx... qq /snare";
        let first = script::read(text).err().unwrap().remove(0);
        assert_eq!(first.at.line, 2);
        assert_eq!(unplayable(text), Some(first));
        // A row still being typed isn't a language.
        let unfinished = script::read("xxxx").err().unwrap().remove(0);
        assert_eq!(unplayable("xxxx"), Some(unfinished));
    }
}
