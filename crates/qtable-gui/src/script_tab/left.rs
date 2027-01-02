//! Typing whose clip has gone, or whose clip was given another script over it: an edit, or the steps its text can redo.
//! Each waits for what was there to come back, which only undo and redo bring about.
//!
//! An id alone doesn't say that a clip is the same one: the next clip made takes the lowest free id above the rest,
//! which may be that of a clip just deleted. But undo and redo go back through the very content the clip was last in, and
//! the engine gives each content a number that no other has.
use super::{Page, State, clip_of, heard};
use qtable_engine::engine::Engine;
use qtable_engine::model::ClipId;

#[derive(Default)]
pub(super) struct Left(Vec<Waiting>);

impl Left {
    /// Keeps the page of `clip` for when the set is back at `content`.
    pub(super) fn put_by(&mut self, clip: ClipId, content: u64, page: Page) {
        self.0.push(Waiting {
            clip,
            content,
            page,
        });
    }
}

struct Waiting {
    clip: ClipId,
    /// The last content of the set that had the clip, with the script it was typed over.
    content: u64,
    page: Page,
}

/// Holds every page against the set, whose content was `was` and is `content` now. What to say of edits that went.
pub(super) fn follow(
    state: &mut State,
    engine: &Engine,
    was: Option<u64>,
    content: u64,
) -> Option<String> {
    let project = engine.project();
    let mut went = vec![];
    let clips: Vec<ClipId> = state.pages.keys().copied().collect();
    for clip in clips {
        if let Some((_, _, held)) = clip_of(project, clip) {
            if let Some(page) = state.pages.get_mut(&clip) {
                page.follow(&held.script, || heard::waits(engine, clip));
            }
            continue;
        }
        let page = state.pages.remove(&clip).filter(Page::holds_typing);
        if let Some((page, content)) = page.zip(was) {
            if page.edited() {
                went.push(clip);
            }
            state.left.put_by(clip, content, page);
        }
    }
    let back = state.left.0.extract_if(.., |waiting| {
        waiting.content == content && clip_of(project, waiting.clip).is_some()
    });
    for mut waiting in back.collect::<Vec<_>>() {
        if let Some((_, _, held)) = clip_of(project, waiting.clip) {
            waiting.page.follow(&held.script, || false);
        }
        // What sounds is as the page it takes the place of has it, which has followed the set already.
        let sounding = state.pages.get(&waiting.clip).and_then(Page::sounding);
        waiting.page.sounding = sounding.map(str::to_owned);
        waiting.page.changed = Default::default();
        let other = state.pages.insert(waiting.clip, waiting.page);
        // The page it takes the place of waits in turn: an undo or redo the other way brings that one back.
        if let Some((other, content)) = other.zip(was) {
            state.left.put_by(waiting.clip, content, other);
        }
    }
    match went.len() {
        0 => None,
        1 => Some(
            "The clip had a script edit that isn't applied: it comes back if the clip does".into(),
        ),
        count => Some(format!(
            "{count} of the clips had script edits that aren't applied: they come back if the clips do"
        )),
    }
}
