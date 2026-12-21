//! Clip dragging: one clip, or every selected clip together, across tracks and scenes. A
//! selection moves by whole visible clip-track columns sideways (group columns stepped over) and
//! whole scenes up or down, clamped so every clip stays on the grid; only its clips travel, so its
//! empty slots clear nothing (decided 2026-12-16; Live's drag couldn't be observed then or on
//! 2026-12-20, so this follows the manual and qtable's own drag in one track). Where Live's drop
//! rules are unknown, qtable's own choices apply (decided 2026-10-12).
use super::{Action, CELL_H, Grid, Hit, Selection, cache::GridState, draw, hit_test_layout};
use iced::widget::canvas::{self, Frame};
use iced::{Point, Rectangle, Size, keyboard, mouse};
use qtable_engine::model::ClipId;

#[derive(Clone, Debug)]
pub(super) struct ClipDrag {
    /// The clip the pointer holds; a multi-clip drop moves it to the hovered slot.
    pub from: Selection,
    /// Every dragged clip's slot, in track then slot order, with the clip seen there at the
    /// press, so a clip replaced during the gesture cancels the drop.
    carried: Vec<(Selection, ClipId)>,
    /// The press in window coordinates. Only pointer motion away from it starts the drag:
    /// scrolling under a still pointer moves `cursor` through the content, never the gesture.
    origin: Point,
    pub cursor: Point,
    started: bool,
    /// A plain press on a member of a multi-clip selection selects just it on release, unless
    /// it became a drag.
    pub deferred: bool,
    double_click: bool,
}

impl ClipDrag {
    pub fn new(from: Selection, id: ClipId, origin: Point) -> Self {
        Self {
            from,
            carried: vec![(from, id)],
            origin,
            cursor: origin,
            started: false,
            deferred: false,
            double_click: false,
        }
    }

    /// The pointer moved to `window`, over content point `at`.
    fn move_to(&mut self, at: Point, window: Point) {
        self.cursor = at;
        self.started |= self.origin.distance(window) >= 4.0;
    }

    fn slots(&self) -> Vec<usize> {
        self.carried.iter().map(|(at, _)| at.slot).collect()
    }

    /// Every dragged clip stands in the held clip's track.
    fn in_one_track(&self) -> bool {
        self.carried
            .iter()
            .all(|(at, _)| at.track == self.from.track)
    }
}

pub(super) fn copy_modifier(modifiers: keyboard::Modifiers) -> bool {
    if cfg!(target_os = "windows") {
        modifiers.control()
    } else {
        modifiers.alt()
    }
}

impl Grid<'_> {
    /// A plain press on clip `(t, s)` at content point `at` and window point `window`: a drag
    /// of the whole selection when the clip is one of several selected, otherwise of the clip
    /// alone.
    pub(super) fn press_clip(
        &self,
        t: usize,
        s: usize,
        (at, window): (Point, Point),
        double_click: bool,
    ) -> Option<ClipDrag> {
        let track = self.tracks.get(t)?;
        let from = Selection {
            track: track.id,
            slot: s,
        };
        let mut drag = ClipDrag::new(from, track.clip(s)?.id, at);
        drag.origin = window;
        drag.double_click = double_click;
        if self.selected_clips.len() > 1 && self.selected_clips.contains(&from) {
            drag.carried = self
                .selected_clips
                .iter()
                .filter_map(|c| {
                    let held = self.tracks.iter().find(|t| t.id == c.track)?;
                    Some((*c, held.clip(c.slot)?.id))
                })
                .collect();
            drag.deferred = true;
        }
        Some(drag)
    }

    /// The visible clip tracks, left to right: the columns a dragged selection steps by.
    fn clip_columns(&self) -> Vec<qtable_engine::model::TrackId> {
        self.layout
            .columns
            .iter()
            .filter_map(|c| Some(self.tracks.get(c.track()?)?.id))
            .collect()
    }

    /// Where the held clip would land, or None when the release would change nothing. Several
    /// clips move together by whole visible clip-track columns and whole scenes, clamped so all
    /// stay on the grid.
    pub(super) fn clip_drop(&self, drag: &ClipDrag, at: Point) -> Option<Selection> {
        if !drag.started || self.status_row {
            return None;
        }
        // A source removed/replaced during the gesture must not move a different clip.
        for &(from, id) in &drag.carried {
            let source = self.tracks.iter().find(|t| t.id == from.track)?;
            if source.clip(from.slot)?.id != id {
                return None;
            }
        }
        let (t, slot) = match hit_test_layout(at, &self.layout.columns, self.scenes.len())? {
            Hit::ClipName(t, s) | Hit::ClipLaunch(t, s) => (t, s),
            _ => return None,
        };
        let track = self.tracks.get(t)?;
        track.slots.get(slot)?;
        if drag.carried.len() < 2 {
            let to = Selection {
                track: track.id,
                slot,
            };
            return (to != drag.from).then_some(to);
        }
        let columns = self.clip_columns();
        let column = |id| columns.iter().position(|c| *c == id).map(|c| c as isize);
        let placed = drag
            .carried
            .iter()
            .map(|(at, _)| Some((column(at.track)?, at.slot as isize)))
            .collect::<Option<Vec<_>>>()?;
        let left = placed.iter().map(|(c, _)| *c).min()?;
        let right = placed.iter().map(|(c, _)| *c).max()?;
        let top = placed.iter().map(|(_, r)| *r).min()?;
        let bottom = placed.iter().map(|(_, r)| *r).max()?;
        let held = column(drag.from.track)?;
        let sideways = (column(track.id)? - held).clamp(-left, columns.len() as isize - 1 - right);
        let down = (slot as isize - drag.from.slot as isize)
            .clamp(-top, self.scenes.len() as isize - 1 - bottom);
        let to = Selection {
            track: *columns.get(usize::try_from(held + sideways).ok()?)?,
            slot: drag.from.slot.checked_add_signed(down)?,
        };
        (to != drag.from).then_some(to)
    }

    /// The slot each dragged clip lands on when the held clip lands on `to`, in `carried`'s
    /// order: the same offset in visible clip-track columns and scenes. Also the preview.
    pub(super) fn drop_targets(&self, drag: &ClipDrag, to: Selection) -> Vec<Selection> {
        let columns = self.clip_columns();
        let column = |id| columns.iter().position(|c| *c == id);
        let (Some(held), Some(landed)) = (column(drag.from.track), column(to.track)) else {
            return Vec::new();
        };
        let sideways = landed as isize - held as isize;
        let down = to.slot as isize - drag.from.slot as isize;
        drag.carried
            .iter()
            .filter_map(|&(at, _)| {
                let shifted = column(at.track)?.checked_add_signed(sideways)?;
                Some(Selection {
                    track: *columns.get(shifted)?,
                    slot: at.slot.checked_add_signed(down)?,
                })
            })
            .collect()
    }

    pub(super) fn clip_drag_update(
        &self,
        state: &mut GridState,
        event: &canvas::Event,
        cursor: mouse::Cursor,
        bounds: Rectangle,
    ) -> Option<canvas::Action<Action>> {
        if let canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) = event {
            state.modifiers = *modifiers;
            state.clear_feedback();
            return state
                .clip_drag
                .as_ref()
                .map(|_| canvas::Action::request_redraw());
        }
        state.clip_drag.as_ref()?;
        match event {
            canvas::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let at = cursor.position()?;
                // The event keeps window coordinates, whatever the scroll.
                state
                    .clip_drag
                    .as_mut()?
                    .move_to(Point::new(at.x - bounds.x, at.y - bounds.y), *position);
                state.clear_feedback();
                Some(canvas::Action::request_redraw())
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let mut drag = state.clip_drag.take()?;
                state.clear_feedback();
                // Resolve using the release position, never the last valid hovered slot.
                let to = cursor.position_in(bounds).and_then(|at| {
                    drag.move_to(at, self.pointer.at(cursor)?);
                    self.clip_drop(&drag, at)
                });
                if drag.started {
                    state.reset_click();
                }
                let copy = copy_modifier(state.modifiers);
                Some(match to {
                    // Inside one track, a selection drags as it always has.
                    Some(to)
                        if drag.carried.len() > 1
                            && drag.in_one_track()
                            && to.track == drag.from.track =>
                    {
                        canvas::Action::publish(Action::DropClips {
                            from: drag.from,
                            slots: drag.slots(),
                            offset: to.slot as isize - drag.from.slot as isize,
                            copy,
                        })
                    }
                    Some(to) if drag.carried.len() > 1 => {
                        let targets = self.drop_targets(&drag, to);
                        if targets.len() != drag.carried.len() {
                            return Some(canvas::Action::request_redraw());
                        }
                        canvas::Action::publish(Action::DropBlock {
                            from: drag.from,
                            moves: drag
                                .carried
                                .iter()
                                .map(|(at, _)| *at)
                                .zip(targets)
                                .collect(),
                            copy,
                        })
                    }
                    Some(to) => canvas::Action::publish(Action::DropClip {
                        from: drag.from,
                        to,
                        copy,
                    }),
                    None if drag.deferred && !drag.started => {
                        canvas::Action::publish(super::detail_open::click(
                            Action::Select(drag.from.track, drag.from.slot),
                            crate::inspector_panel::Tab::Clip,
                            drag.double_click,
                        ))
                    }
                    None => canvas::Action::request_redraw(),
                })
            }
            canvas::Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            })
            | canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                state.clip_drag = None;
                state.reset_click();
                state.clear_feedback();
                Some(canvas::Action::request_redraw())
            }
            _ => None,
        }
    }
}

pub(super) fn draw(frame: &mut Frame, grid: &Grid<'_>, drag: &ClipDrag, to: Selection, copy: bool) {
    for target in grid.drop_targets(drag, to) {
        outline(frame, grid, target, copy);
    }
}

fn outline(frame: &mut Frame, grid: &Grid<'_>, to: Selection, copy: bool) {
    let Some((ci, col)) = grid
        .layout
        .columns
        .iter()
        .enumerate()
        .find(|(_, c)| c.track().is_some_and(|t| grid.tracks[t].id == to.track))
    else {
        return;
    };
    let area = Rectangle::new(
        Point::new(
            grid.layout.xs[ci] + 1.0,
            grid.layout.header_h + to.slot as f32 * (super::CELL_H + super::GAP) + 1.0,
        ),
        Size::new(col.width - 2.0, CELL_H - 2.0),
    );
    draw::outline(
        frame,
        area,
        crate::control::LIVE_DARK.selection_background,
        2.0,
    );
    if copy {
        draw::label(
            frame,
            "+".into(),
            area.x + area.width - 8.0,
            area.y + area.height / 2.0,
            crate::control::LIVE_DARK.selection_background,
            true,
        );
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod multi_tests;
