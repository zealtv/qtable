//! Return-style slots and the space between tracks and outputs share scene selection.
use super::{Action, CELL_H, GAP, Selection};
use super::{
    Layout, cache, header,
    layout::{Column, column_at},
};
use crate::control::pixels::{Canvas, Frame};
use crate::info::{Id, region_declaring};
use crate::selection::SelectionView;
use iced::widget::canvas;
use iced::widget::canvas::{Geometry, Program};
use iced::{Element, Length, Point, Rectangle, Size, Theme, mouse};
use qtable_engine::model::{Scene, SceneId, Track};
use std::rc::Rc;

pub(super) fn row_at(y: f32, count: usize, header_h: f32) -> Option<usize> {
    let y = y - header_h;
    if y < 0.0 {
        return None;
    }
    let row = (y / (CELL_H + GAP)).floor() as usize;
    (row < count && y % (CELL_H + GAP) < CELL_H).then_some(row)
}

pub(crate) fn selected_row(
    clip: Option<Selection>,
    scene: Option<SceneId>,
    cell: Option<crate::selection::ColumnCell>,
    scenes: &[Scene],
) -> Option<usize> {
    clip.map(|s| s.slot)
        .or_else(|| scene.and_then(|id| scenes.iter().position(|s| s.id == id)))
        .or_else(|| cell.filter(|cell| cell.active).map(|cell| cell.row))
        .filter(|&row| row < scenes.len())
}

#[derive(Clone)]
pub(super) struct OutputArea<'a> {
    pub theme: crate::control::Theme,
    pub scenes: &'a [Scene],
    pub selected_row: Option<usize>,
    pub outputs: &'a [Track],
    pub selected_tracks: &'a [qtable_engine::model::TrackId],
    pub owner: Option<crate::selection::ColumnOwner>,
    pub cell: Option<crate::selection::ColumnCell>,
    pub layout: Rc<Layout>,
    pub visible: bool,
    pub moved: header::Moved,
    pub revision: u64,
    pub drag: header::Gesture,
    pub pointer: crate::control::pointer::Pointer,
    pub drag_viewport: crate::control::viewport::Viewport,
    pub drag_h: f32,
    pub shift_down: bool,
}

#[derive(Default)]
pub(super) struct HeaderState {
    clicks: cache::Clicks,
    names: cache::Names,
    modifiers: iced::keyboard::Modifiers,
    /// An output's title-bar edge held down.
    resize: Option<super::resize::Drag>,
}

impl<'a> OutputArea<'a> {
    pub(super) fn selection(&self) -> SelectionView<'a> {
        SelectionView {
            models: self.outputs,
            tracks: self.selected_tracks,
            owner: self.owner,
            cell: self.cell,
            clip: None,
            scene: None,
        }
    }
    pub fn with_help(mut self, width: f32, height: f32) -> Element<'a, Action> {
        self.drag_viewport = Default::default();
        let visible = self.drag_viewport.clone();
        let info = self.clone();
        let declared = self.clone();
        crate::control::viewport::report(
            region_declaring(
                Canvas::new(self.theme.pixels, self)
                    .width(Length::Fixed(width))
                    .height(Length::Fixed(height)),
                move |p, _| {
                    if p.y < info.layout.header_h && info.column_at(p).is_some() {
                        Some(Id::OutputTitle)
                    } else {
                        row_at(p.y, info.scenes.len(), info.layout.header_h)
                            .map(|_| Id::SceneSelect)
                    }
                },
                move || {
                    declared
                        .layout
                        .columns
                        .iter()
                        .enumerate()
                        .filter_map(|(ci, col)| {
                            let super::layout::ColumnKey::Track(id) = col.key;
                            declared.visible.then_some((
                                declared.theme.pixels.cell(
                                    col.name(declared.layout.xs[ci]),
                                    super::draw::COLUMN_GAP,
                                ),
                                qtable_engine::model::ControlRef::TrackSelect(id),
                            ))
                        })
                        .collect()
                },
                Action::Info,
            ),
            visible,
        )
    }
    /// A press on the edge of column `ci`: the resize it starts, over every output with `every`
    /// (Option held).
    fn press_edge(
        &self,
        ci: usize,
        every: bool,
        cursor: mouse::Cursor,
    ) -> Option<super::resize::Drag> {
        let col = &self.layout.columns[ci];
        let super::layout::ColumnKey::Track(pressed) = col.key;
        let selection = self.selection();
        let selected = self
            .layout
            .columns
            .iter()
            .filter(|c| selection.column_selected(c))
            .map(|c| {
                let super::layout::ColumnKey::Track(id) = c.key;
                id
            });
        let tracks =
            super::resize::targets(pressed, selected, self.outputs.iter().map(|t| t.id), every);
        let kind = self.outputs.get(col.index?)?.kind;
        Some(super::resize::Drag::new(
            col,
            kind,
            tracks,
            col.width,
            self.pointer.at(cursor)?.x,
        ))
    }

    fn column_at(&self, p: Point) -> Option<(usize, &Column)> {
        self.visible
            .then(|| column_at(&self.layout.columns, &self.layout.xs, p.x))
            .flatten()
    }
}

impl Program<Action> for OutputArea<'_> {
    type State = HeaderState;
    fn update(
        &self,
        state: &mut HeaderState,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Action>> {
        if let canvas::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(modifiers)) = event {
            state.modifiers = *modifiers;
        }
        if let Some(action) = super::resize::update(&mut state.resize, event) {
            return Some(action);
        }
        if self.visible
            && let Some(action) = header::shared_drag_update(
                (self.outputs, self.revision),
                &self.layout.columns,
                &self.layout.xs,
                &self.drag,
                event,
                cursor,
                header::Surface {
                    bounds: Rectangle {
                        height: self.drag_h.max(bounds.height),
                        ..bounds
                    },
                    visible: self.drag_viewport.get(),
                    pinned: bounds.height <= self.layout.header_h,
                    window: self.pointer.at(cursor),
                },
            )
        {
            return Some(action);
        }
        let p = cursor.position_in(bounds)?;
        if let canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) = event {
            return Some(canvas::Action::publish(
                self.column_at(p)
                    .map_or(Action::GroundMenu, |(_, col)| header::menu(col)),
            ));
        }
        if !matches!(
            event,
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
        ) {
            return None;
        }
        if self.visible
            && let Some(ci) = super::resize::edge_at(&self.layout.columns, &self.layout.xs, p)
        {
            state.resize = Some(self.press_edge(ci, state.modifiers.alt(), cursor)?);
            return Some(canvas::Action::request_redraw().and_capture());
        }
        let window = self.pointer.at(cursor)?;
        let (double_click, p) = state
            .clicks
            .register(window, p, crate::gesture_clock::now());
        if let Some((ci, col)) = self.column_at(p) {
            if p.y < self.layout.header_h {
                let (action, mut drag) =
                    header::press(col, p, self.layout.xs[ci], self.shift_down, self.revision);
                if let Some(drag) = drag.as_mut() {
                    drag.origin = self.pointer.at(cursor)?;
                }
                self.drag.set(drag);
                return Some(canvas::Action::publish(super::detail_open::click(
                    Action::PressHeader(Box::new(action)),
                    crate::inspector_panel::Tab::Output,
                    double_click,
                )));
            }
            let action = row_at(p.y, self.scenes.len(), self.layout.header_h)
                .map_or(Action::SelectBlankColumn(col.owner()), |row| {
                    Action::SelectColumn(col.owner(), Some(row))
                });
            return Some(canvas::Action::publish(action));
        }
        row_at(p.y, self.scenes.len(), self.layout.header_h).map(|row| {
            canvas::Action::publish(super::detail_open::click(
                Action::SelectScene(self.scenes[row].id),
                crate::inspector_panel::Tab::Scene,
                double_click,
            ))
        })
    }
    fn mouse_interaction(
        &self,
        state: &HeaderState,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        let edge = cursor.position_in(bounds).is_some_and(|p| {
            self.visible
                && super::resize::edge_at(&self.layout.columns, &self.layout.xs, p).is_some()
        });
        if state.resize.is_some() || edge {
            super::resize::INTERACTION
        } else if self.drag.get().is_some_and(|drag| drag.dragging()) {
            mouse::Interaction::Grabbing
        } else if cursor
            .position_in(bounds)
            .is_some_and(|p| p.y < self.layout.header_h && self.column_at(p).is_some())
        {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
    }
    fn draw(
        &self,
        state: &HeaderState,
        renderer: &iced::Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, self.theme.pixels, bounds.size());
        state.names.begin_frame();
        if self.visible {
            super::draw::rect(
                &mut frame,
                Rectangle::new(Point::ORIGIN, bounds.size()),
                self.theme.desktop,
            );
            for (ci, col) in self.layout.columns.iter().enumerate() {
                let Some(output) = col.index.and_then(|index| self.outputs.get(index)) else {
                    continue;
                };
                let x = self.layout.xs[ci];
                let body_h = (bounds.height - self.layout.header_h).max(0.0);
                let body = Rectangle::new(
                    Point::new(x, self.layout.header_h),
                    Size::new(col.width, body_h),
                );
                let body = frame.pixels().cell(body, super::draw::COLUMN_GAP);
                super::draw::rect(&mut frame, body, self.theme.surface_area);
                let look = header::look(
                    &self.theme,
                    col,
                    &header::HeaderFacts::track(output),
                    &self.selection(),
                );
                header::draw(&mut frame, &self.theme, col, x, &look, &state.names);
                header::sine(&mut frame, &self.theme, col, x, &self.moved);
                for row in 0..self.scenes.len() {
                    let y = self.layout.header_h + row as f32 * (CELL_H + GAP);
                    let area = super::draw::slot(&frame, Point::new(x, y), col.width);
                    let fill = self
                        .cell
                        .filter(|cell| cell.owner == col.owner() && cell.row == row)
                        .map_or(self.theme.slot_background, |cell| {
                            if cell.active {
                                self.theme.selection_background
                            } else {
                                self.theme.selection_inactive
                            }
                        });
                    super::draw::rect(&mut frame, area, fill);
                }
            }
        }
        if self.visible && self.outputs.is_empty() {
            super::draw::label(
                &mut frame,
                "Right-click or ⌘⌥T".into(),
                GAP + 4.0,
                self.layout.header_h + 12.0,
                self.theme.surface_hint,
                false,
            );
            super::draw::label(
                &mut frame,
                "to insert an output".into(),
                GAP + 4.0,
                self.layout.header_h + 28.0,
                self.theme.surface_hint,
                false,
            );
        }
        if let Some(row) = self.selected_row {
            super::draw::rect(
                &mut frame,
                Rectangle::new(
                    Point::new(0.0, self.layout.header_h + row as f32 * (CELL_H + GAP)),
                    Size::new(bounds.width, CELL_H),
                ),
                self.theme.row_tint(),
            );
        }
        if self.visible {
            for (ci, col) in self.layout.columns.iter().enumerate() {
                let Some(output) = col.index.and_then(|index| self.outputs.get(index)) else {
                    continue;
                };
                let look = header::look(
                    &self.theme,
                    col,
                    &header::HeaderFacts::track(output),
                    &self.selection(),
                );
                header::tint(
                    &self.theme,
                    &mut frame,
                    col,
                    self.layout.xs[ci],
                    (bounds.height - self.layout.header_h).max(0.0),
                    &look,
                );
            }
        }
        if self.visible
            && let Some(drag) = self
                .drag
                .get()
                .filter(|drag| drag.revision == self.revision && drag.inside && drag.dragging())
            && let Some(drop) = header::drop_selected_at(
                self.outputs,
                &self.layout.columns,
                &self.layout.xs,
                &drag.selected,
                drag.key,
                drag.cursor,
            )
        {
            header::draw_drop(
                &self.theme,
                &mut frame,
                &self.layout.columns,
                &self.layout.xs,
                &drop,
            );
        }
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests;
