//! Tab inside a hit's boxes: the Variables fields, then the arguments, then its Chance, in
//! the order they are drawn. Tab commits the box (the caller does that first) and moves to the next one,
//! Shift+Tab to the previous, and each wraps from the last box to the first and back, so the
//! keys cycle among the hit's boxes and the hit stays selected. A box iced cannot focus (a
//! Bool toggle, a listed variable's dropdown) is not in the cycle. From anywhere else,
//! Tab keeps moving through the window's fields as before. Shift+Tab with no field focused is
//! Live's Toggle Clip/Device View (`detail_switch::switch`), not a step to the last field. In a clip's
//! name field in the grid, Tab names clip after clip along the scene, and never comes here
//! (`grid_keys::rename_next`).
use crate::app::App;
use crate::drafts::{ClipField, DraftKey};
use crate::messages::Message;
use iced::Rectangle;
use iced::Task;
use iced::advanced::widget::{
    Id, Operation,
    operation::{Focusable, Outcome, focusable},
};
use std::collections::HashSet;

/// The keys of the boxes the strip under the timeline can draw for what is selected: its Path
/// fields, and, for a single hit, its arguments and its Chance. Whether they are drawn (and so focusable) is
/// the widget tree's to say.
fn strip_keys(app: &App) -> Vec<DraftKey> {
    let Some(selection) = crate::detail_switch::shown_clip(app) else {
        return Vec::new();
    };
    let (track, slot) = (selection.track, selection.slot);
    let Some(clip) = app.project().clip(track, slot) else {
        return Vec::new();
    };
    let hits = super::hit_path::selected_hits(app, track, slot);
    let mut keys: Vec<DraftKey> = super::hit_path::fields(app.project(), track, clip, &hits)
        .iter()
        .enumerate()
        .map(|(place, field)| super::hit_path::draft_key(track, slot, field, place))
        .collect();
    if let [event] = hits[..]
        && let Some(hit) = clip.events.get(event)
    {
        keys.extend((0..hit.arguments.len()).map(|argument| {
            super::field_key(track, slot, ClipField::EventArgument { event, argument })
        }));
        keys.push(super::field_key(
            track,
            slot,
            ClipField::HitChance { event },
        ));
    }
    keys
}

/// Move focus to the next (or previous) box of the hit's strip, wrapping at the ends; else to
/// the window's next (or previous) field.
pub(crate) fn tab(app: &App, backwards: bool) -> Task<Message> {
    iced::advanced::widget::operate(Cycle {
        strip: strip_keys(app)
            .into_iter()
            .map(DraftKey::input_id)
            .collect(),
        backwards,
        boxes: Vec::new(),
        any_focused: false,
    })
}

/// Finds the strip's focusable boxes in tree order and which one holds focus, then chains to
/// the operation that moves focus.
struct Cycle {
    strip: HashSet<Id>,
    backwards: bool,
    boxes: Vec<(Id, bool)>,
    /// Whether any field in the window holds focus, in the strip or not.
    any_focused: bool,
}

impl Operation<Message> for Cycle {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Message>)) {
        operate(self);
    }

    fn focusable(&mut self, id: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        self.any_focused |= state.is_focused();
        if let Some(id) = id.filter(|id| self.strip.contains(*id)) {
            self.boxes.push((id.clone(), state.is_focused()));
        }
    }

    fn finish(&self) -> Outcome<Message> {
        if self.backwards && !self.any_focused {
            return Outcome::Some(Message::SwitchDetailView);
        }
        let count = self.boxes.len();
        // One box has nowhere to cycle to: Tab leaves it, as it leaves any lone field.
        let target = self
            .boxes
            .iter()
            .position(|(_, focused)| *focused)
            .filter(|_| count > 1)
            .map(|at| {
                let to = if self.backwards {
                    (at + count - 1) % count
                } else {
                    (at + 1) % count
                };
                self.boxes[to].0.clone()
            });
        Outcome::Chain(match target {
            Some(id) => Box::new(focusable::focus(id)),
            None if self.backwards => Box::new(focusable::focus_previous()),
            None => Box::new(focusable::focus_next()),
        })
    }
}

#[cfg(test)]
mod tests;
