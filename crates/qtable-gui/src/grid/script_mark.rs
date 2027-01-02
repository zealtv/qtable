//! The mark of a clip that holds a script: three short lines of text at the right of its slot, and the same on a
//! square of the alert colour where the script doesn't play (decided 2027-01-01). An edit that isn't applied has
//! none: the mark tells of what the set holds.
use super::draw;
use crate::control::Theme;
use crate::control::pixels::Frame;
use iced::{Color, Point, Rectangle, Size};
use qtable_engine::model::{Clip, ClipId, Project};
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    Plays,
    /// Its text can't be read, or is in Lua, which doesn't play yet.
    Silent,
}

/// The side of the three lines, the last of them shorter.
const LINES: f32 = 9.0;
const LAST: f32 = 6.0;
/// The side of the square they stand on where the script doesn't play.
const SQUARE: f32 = 13.0;
const BEFORE: f32 = 3.0;

impl Mark {
    /// Its side, and the space after it.
    fn size(self) -> (f32, f32) {
        match self {
            Self::Plays => (LINES, 4.0),
            Self::Silent => (SQUARE, 3.0),
        }
    }

    /// What it takes of the slot's right end, the spaces about it included.
    pub(super) fn width(self) -> f32 {
        let (side, after) = self.size();
        BEFORE + side + after
    }
}

/// Draws `mark` at the right end of `slot`, in `ink` where it has no square of its own.
pub(super) fn draw(frame: &mut Frame, theme: &Theme, slot: Rectangle, mark: Mark, ink: Color) {
    let (side, after) = mark.size();
    let corner = Point::new(
        slot.x + slot.width - after - side,
        slot.y + ((slot.height - side) / 2.0).floor(),
    );
    let line = frame.pixels().line(1.0);
    let (lines, ink) = match mark {
        Mark::Plays => (corner, ink),
        Mark::Silent => {
            let square = Rectangle::new(corner, Size::new(side, side));
            draw::rect(frame, square, theme.alert);
            // The frame holds the square on a clip of the same red.
            draw::outline(frame, square, theme.clip_text, line);
            (corner + iced::Vector::new(2.0, 2.0), theme.clip_text)
        }
    };
    for (row, width) in [(1.0, LINES), (4.0, LINES), (7.0, LAST)] {
        let at = Point::new(lines.x, lines.y + row);
        let size = Size::new(width, line);
        draw::rect(frame, Rectangle::new(at, size), ink);
    }
}

/// The marks, each found once for a text: the grid asks at every frame, and a script is read whole to tell.
#[derive(Default)]
pub(super) struct Marks(RefCell<HashMap<ClipId, (String, Mark)>>);

impl Marks {
    pub(super) fn of(&self, clip: &Clip) -> Option<Mark> {
        if clip.script.is_empty() {
            return None;
        }
        let mut held = self.0.borrow_mut();
        if let Some((text, mark)) = held.get(&clip.id)
            && *text == clip.script
        {
            return Some(*mark);
        }
        let mark = match qtable_engine::clip_script::unplayable(&clip.script) {
            Some(_) => Mark::Silent,
            None => Mark::Plays,
        };
        held.insert(clip.id, (clip.script.clone(), mark));
        Some(mark)
    }

    /// Forgets the clips that `project` has no longer.
    pub(super) fn keep(&self, project: &Project) {
        let mut held = self.0.borrow_mut();
        if held.is_empty() {
            return;
        }
        let slots = project.tracks.iter().flat_map(|track| &track.slots);
        let clips = slots.filter_map(|slot| Some(slot.clip.as_ref()?.id));
        let there: std::collections::HashSet<_> = clips.collect();
        held.retain(|clip, _| there.contains(clip));
    }
}

#[cfg(test)]
mod tests;
