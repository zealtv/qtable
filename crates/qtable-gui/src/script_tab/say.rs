//! Clips named in a sentence.
use qtable_engine::model::{Clip, Project};

/// The clip's name, or words for one that has none.
pub(super) fn name(clip: &Clip) -> &str {
    match clip.name.trim() {
        "" => "a clip with no name",
        name => name,
    }
}

/// `names` as a sentence has them: all of up to three, and of more the first two and how many are left.
pub(super) fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).into(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b} and {c}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
    }
}

/// `sentence` with its first letter a capital.
pub(crate) fn opened(sentence: &str) -> String {
    let mut letters = sentence.chars();
    let Some(first) = letters.next() else {
        return String::new();
    };
    first.to_uppercase().chain(letters).collect()
}

pub(super) fn clips(project: &Project) -> impl Iterator<Item = &Clip> {
    let slots = project.tracks.iter().flat_map(|track| &track.slots);
    slots.filter_map(|slot| slot.clip.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_listed_up_to_three() {
        assert_eq!(listed(&["A"]), "A");
        assert_eq!(listed(&["A", "B"]), "A and B");
        assert_eq!(listed(&["A", "B", "C"]), "A, B and C");
        assert_eq!(listed(&["A", "B", "C", "D"]), "A, B and 2 more");
        assert_eq!(opened("éa b"), "Éa b");
        assert_eq!(opened(""), "");
    }
}
