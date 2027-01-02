//! Which lines of a page differ from the text that sounds.
use super::Page;
use crate::control::tall_text::plain_ends;
use qtable_engine::script::{ControlLine, reference::edge};
use std::cell::RefCell;
use std::rc::Rc;

/// The most pairs of lines compared one by one. Past it, every line between the first that differs and the last
/// counts as changed.
const MOST: usize = 1 << 20;

/// What a page's text is beside the set's.
pub(super) struct Changed {
    pub(super) text: String,
    pub(super) edited: bool,
    /// The lines that differ, counted from 0.
    pub(super) lines: Vec<usize>,
    /// What its `control` lines declare.
    pub(super) controls: Vec<ControlLine>,
    /// How many bytes of white space each of its rows opens with.
    pub(super) edge: usize,
}

/// The answer for the page's text as it was at a revision: the view asks at every frame.
#[derive(Default)]
pub(super) struct Memo(RefCell<Option<(u64, Rc<Changed>)>>);

impl Memo {
    pub(super) fn of(&self, page: &Page) -> Rc<Changed> {
        let revision = page.text.revision();
        let mut held = self.0.borrow_mut();
        if let Some((at, changed)) = held.as_ref()
            && *at == revision
        {
            return changed.clone();
        }
        let text = page.text.text();
        let changed = Rc::new(Changed {
            edited: text != page.plain,
            lines: match &page.sounding {
                Some(sounding) => lines(&plain_ends(sounding), &text),
                None => lines(&page.plain, &text),
            },
            controls: super::controls::declared(&text),
            edge: edge(&text).len(),
            text,
        });
        *held = Some((revision, changed.clone()));
        changed
    }
}

/// The lines of `new` that aren't in `old`.
fn lines(old: &str, new: &str) -> Vec<usize> {
    let kept = kept(old, new);
    let count = new.split('\n').count();
    (0..count).filter(|line| kept[*line].is_none()).collect()
}

/// For each line of `new`, the line of `old` it is, where it is one: the longest run of lines in order that the
/// two share.
pub(super) fn kept(old: &str, new: &str) -> Vec<Option<usize>> {
    let old: Vec<&str> = old.split('\n').collect();
    let new: Vec<&str> = new.split('\n').collect();
    let mut kept = vec![None; new.len()];
    let least = old.len().min(new.len());
    let start = (0..least).take_while(|at| old[*at] == new[*at]).count();
    let end = (1..=least - start)
        .take_while(|back| old[old.len() - back] == new[new.len() - back])
        .count();
    for (line, same) in kept.iter_mut().enumerate().take(start) {
        *same = Some(line);
    }
    for back in 1..=end {
        kept[new.len() - back] = Some(old.len() - back);
    }
    let (a, b) = (&old[start..old.len() - end], &new[start..new.len() - end]);
    if a.is_empty() || b.is_empty() || a.len().saturating_mul(b.len()) > MOST {
        return kept;
    }
    // How many lines the two share from each pair on.
    let width = b.len() + 1;
    let mut shared = vec![0u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            shared[i * width + j] = if a[i] == b[j] {
                shared[(i + 1) * width + j + 1] + 1
            } else {
                shared[(i + 1) * width + j].max(shared[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            kept[start + j] = Some(start + i);
            (i, j) = (i + 1, j + 1);
        } else if shared[(i + 1) * width + j] >= shared[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_lines_that_differ_count() {
        for (old, new, changed) in [
            ("a\nb\nc", "a\nb\nc", vec![]),
            ("a\nb\nc", "a\nB\nc", vec![1]),
            ("a\nb\nc", "a\nnew\nb\nc", vec![1]),
            ("a\nb\nc", "a\nc", vec![]),
            ("", "a", vec![0]),
            ("a", "", vec![0]),
            ("a\nb\nc\nd", "b\nx\nd\ny", vec![1, 3]),
            ("a\na\na", "a\na\na\na", vec![3]),
        ] {
            assert_eq!(lines(old, new), changed, "{old:?} to {new:?}");
        }
    }

    #[test]
    fn a_line_kept_says_where_it_was() {
        assert_eq!(kept("a\nb\nc", "new\nb\nc"), [None, Some(1), Some(2)]);
        assert_eq!(kept("a\nb", "b\na\nb"), [None, Some(0), Some(1)]);
    }

    #[test]
    fn two_long_texts_with_nothing_in_common_are_changed_throughout() {
        let text = |letter: &str| vec![letter; 2000].join("\n");
        assert_eq!(lines(&text("a"), &text("b")).len(), 2000);
    }
}
