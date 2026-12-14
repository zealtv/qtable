//! A click on any part of a clip slot or scene, then an arrow key, through the whole window as
//! the runtime delivers them: each event goes through every widget, then the window's own
//! listener, so an arrow reaches the grid only when no widget took it; the tasks the updates
//! return run against the same widget tree, the way the runtime would run them.
use super::super::last_row_tests::{main_layout, project, renderer, tracks_layout};
use super::super::layout::{Column, ColumnKey, columns, x_positions};
use super::super::{CELL_H, GAP, HEADER_H};
use super::{CLIP_COLUMNS, FOOTER_COLUMNS, HEADER_COLUMNS};
use crate::app::App;
use crate::messages::Message;
use crate::selection::{ColumnCell, ColumnOwner};
use iced::advanced::widget::{Operation, Tree, operation};
use iced::advanced::{Layout, Shell, layout};
use iced::keyboard::{self, Key, Location, Modifiers, key::Named};
use iced::{Event, Point, Rectangle, Size, Task, Vector, mouse};
use qtable_engine::engine::Engine;
use qtable_engine::model::{Project, Region, TrackId};
use std::time::Duration;

/// Where a click lands: a slot's launch button or body, by column and row, or a scene's launch
/// button or name in Main.
#[derive(Debug, Clone, Copy)]
enum Target {
    ClipLaunch(usize, usize),
    ClipBody(usize, usize),
    SceneLaunch(usize),
    SceneName(usize),
}

struct Window {
    app: App,
    tree: Tree,
    size: Size,
    renderer: iced::Renderer,
    cursor: Point,
    clock: crate::gesture_clock::test::Clock,
}

impl Window {
    fn new(project: Project, size: Size) -> Self {
        let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
        app.dividers.resize_window(size);
        let _ = crate::update::update(&mut app, Message::WindowResized(size));
        let tree = Tree::new(crate::view::view(&app).as_widget());
        Self {
            app,
            tree,
            size,
            renderer: renderer(),
            cursor: Point::ORIGIN,
            clock: crate::gesture_clock::test::Clock::new(),
        }
    }

    fn columns(&self) -> Vec<Column> {
        columns(self.app.project(), Region::Tracks)
    }

    /// The window point of `target`, from the clip columns' and Main's laid-out origins and the
    /// grid's own geometry (a slot's launch button is its first `CELL_H` square; Main's too).
    fn point(&mut self, target: Target) -> Point {
        let columns = self.columns();
        let xs = x_positions(&columns);
        let mut element = crate::view::view(&self.app);
        self.tree.diff(&element);
        let node = element.as_widget_mut().layout(
            &mut self.tree,
            &self.renderer,
            &layout::Limits::new(Size::ZERO, self.size),
        );
        let tracks = tracks_layout(&node).bounds().position();
        let main = main_layout(&node).bounds().position();
        let row_y = |row: usize| HEADER_H + row as f32 * (CELL_H + GAP) + CELL_H / 2.0;
        match target {
            Target::ClipLaunch(column, row) => {
                tracks + Vector::new(xs[column] + CELL_H / 2.0, row_y(row))
            }
            Target::ClipBody(column, row) => {
                tracks + Vector::new(xs[column] + columns[column].width / 2.0, row_y(row))
            }
            Target::SceneLaunch(row) => main + Vector::new(CELL_H / 2.0, row_y(row)),
            Target::SceneName(row) => main + Vector::new(CELL_H * 3.0, row_y(row)),
        }
    }

    /// One event through the widgets, then the window listener; every message goes to `update`.
    fn send(&mut self, event: Event) {
        let mut messages = Vec::new();
        let captured = {
            let mut element = crate::view::view(&self.app);
            self.tree.diff(&element);
            let node = element.as_widget_mut().layout(
                &mut self.tree,
                &self.renderer,
                &layout::Limits::new(Size::ZERO, self.size),
            );
            let mut shell = Shell::new(&mut messages);
            element.as_widget_mut().update(
                &mut self.tree,
                &event,
                Layout::new(&node),
                mouse::Cursor::Available(self.cursor),
                &self.renderer,
                &mut iced::advanced::clipboard::Null,
                &mut shell,
                &Rectangle::with_size(self.size),
            );
            shell.is_event_captured()
        };
        let status = if captured {
            iced::event::Status::Captured
        } else {
            iced::event::Status::Ignored
        };
        messages.extend(crate::window_event(event, status));
        for message in messages {
            let task = crate::update::update(&mut self.app, message);
            self.run(task);
        }
    }

    fn operate(&mut self, operation: &mut dyn Operation) {
        let mut element = crate::view::view(&self.app);
        self.tree.diff(&element);
        let node = element.as_widget_mut().layout(
            &mut self.tree,
            &self.renderer,
            &layout::Limits::new(Size::ZERO, self.size),
        );
        element.as_widget_mut().operate(
            &mut self.tree,
            Layout::new(&node),
            &self.renderer,
            operation,
        );
    }

    /// Runs a task's widget operations on this tree and feeds its messages back to `update`.
    /// Anything that would wait on the outside world is left unrun.
    fn run(&mut self, task: Task<Message>) {
        use iced::futures::{FutureExt, StreamExt};
        let mut pending = vec![task];
        while let Some(task) = pending.pop() {
            let Some(mut stream) = iced_runtime::task::into_stream(task) else {
                continue;
            };
            while let Some(Some(action)) = stream.next().now_or_never() {
                match action {
                    iced_runtime::Action::Widget(mut operation) => loop {
                        self.operate(operation.as_mut());
                        match operation.finish() {
                            operation::Outcome::Chain(next) => operation = next,
                            _ => break,
                        }
                    },
                    iced_runtime::Action::Output(message) => {
                        pending.push(crate::update::update(&mut self.app, message));
                    }
                    _ => {}
                }
            }
        }
    }

    /// A left click, a second after the last, so it never counts as a double-click.
    fn click(&mut self, target: Target) {
        self.clock.advance(Duration::from_secs(1));
        self.cursor = self.point(target);
        self.send(Event::Mouse(mouse::Event::CursorMoved {
            position: self.cursor,
        }));
        self.send(Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        )));
        self.send(Event::Mouse(mouse::Event::ButtonReleased(
            mouse::Button::Left,
        )));
    }

    fn press(&mut self, named: Named) {
        let key = Key::Named(named);
        self.send(Event::Keyboard(keyboard::Event::KeyPressed {
            modified_key: key.clone(),
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            key,
            location: Location::Standard,
            modifiers: Modifiers::NONE,
            text: None,
            repeat: false,
        }));
    }

    fn track(&self, column: usize) -> TrackId {
        let ColumnKey::Track(id) = self.columns()[column].key;
        id
    }

    fn clip(&self) -> Option<(TrackId, usize)> {
        self.app.selection.clip.map(|c| (c.track, c.slot))
    }

    fn scene_row(&self) -> Option<usize> {
        let scene = self.app.selection.scene?;
        self.app.project().scenes.iter().position(|s| s.id == scene)
    }

    /// The horizontal offset and visible width of a scrollable, as its widget state holds them.
    fn scrolled(&mut self, id: &'static str) -> (f32, f32) {
        struct Query(&'static str, Option<(f32, f32)>);
        impl Operation for Query {
            fn traverse(&mut self, children: &mut dyn FnMut(&mut dyn Operation)) {
                children(self);
            }
            fn scrollable(
                &mut self,
                id: Option<&iced::widget::Id>,
                bounds: Rectangle,
                _: Rectangle,
                translation: Vector,
                _: &mut dyn operation::Scrollable,
            ) {
                if id == Some(&iced::widget::Id::new(self.0)) {
                    self.1 = Some((translation.x, bounds.width));
                }
            }
        }
        let mut query = Query(id, None);
        self.operate(&mut query);
        query.1.expect("the scrollable is laid out")
    }
}

/// Three tracks, every slot holding a clip, four scenes.
fn small() -> Window {
    let mut window = Window::new(project(4, false, 3), Size::new(1440.0, 900.0));
    // Somewhere else first, so a click that selected nothing would show.
    window.click(Target::ClipBody(2, 3));
    assert_eq!(window.clip(), Some((window.track(2), 3)));
    window
}

#[test]
fn a_click_on_a_clip_slot_or_its_launch_button_then_down_moves_on_from_that_slot() {
    for target in [Target::ClipBody(0, 1), Target::ClipLaunch(1, 1)] {
        let mut window = small();
        window.click(target);
        let (Target::ClipBody(column, row) | Target::ClipLaunch(column, row)) = target else {
            unreachable!()
        };
        let track = window.track(column);
        assert_eq!(window.clip(), Some((track, row)), "{target:?} selects");
        window.press(Named::ArrowDown);
        assert_eq!(
            window.clip(),
            Some((track, row + 1)),
            "{target:?}, then Down"
        );
        window.press(Named::ArrowRight);
        assert_eq!(
            window.clip(),
            Some((window.track(column + 1), row + 1)),
            "{target:?}, then Down and Right"
        );
    }
}

#[test]
fn a_click_on_a_scene_or_its_launch_button_then_down_moves_on_from_that_scene() {
    for target in [Target::SceneName(1), Target::SceneLaunch(1)] {
        let mut window = small();
        window.click(target);
        assert_eq!(window.scene_row(), Some(1), "{target:?} selects");
        assert_eq!(window.clip(), None);
        window.press(Named::ArrowDown);
        assert_eq!(window.scene_row(), Some(2), "{target:?}, then Down");
        window.press(Named::ArrowLeft);
        assert_eq!(
            window.clip(),
            Some((window.track(2), 2)),
            "{target:?}, then Down and Left"
        );
    }
}

#[test]
fn a_click_on_a_group_slot_launch_button_selects_its_row_for_the_arrows() {
    let mut window = Window::new(project(4, true, 3), Size::new(1440.0, 900.0));
    let group = window.track(0);
    assert!(
        window.columns()[0].caps.foldable,
        "the group's column is first"
    );
    window.click(Target::ClipBody(3, 3));
    window.click(Target::ClipLaunch(0, 1));
    let cell = |row| {
        Some(ColumnCell {
            owner: ColumnOwner::Group(group),
            row,
            active: true,
        })
    };
    assert_eq!(window.app.selection.cell, cell(1));
    window.press(Named::ArrowDown);
    assert_eq!(window.app.selection.cell, cell(2));
}

#[test]
fn arrows_scroll_the_track_columns_to_keep_the_selected_column_in_view() {
    let mut window = Window::new(project(2, false, 16), Size::new(800.0, 600.0));
    window.click(Target::ClipBody(0, 0));
    let columns = window.columns();
    let xs = x_positions(&columns);
    let shown = |window: &mut Window, column: usize| {
        let (offset, width) = window.scrolled(CLIP_COLUMNS);
        assert!(
            xs[column] >= offset && xs[column] + columns[column].width <= offset + width,
            "column {column} at {} sits outside {offset}..{}",
            xs[column],
            offset + width
        );
        // The pinned header row and the footer move with the slot rows.
        for id in [HEADER_COLUMNS, FOOTER_COLUMNS] {
            assert_eq!(window.scrolled(id).0, offset, "{id} follows");
        }
        offset
    };
    let mut furthest = 0.0f32;
    for column in 1..columns.len() {
        window.press(Named::ArrowRight);
        assert_eq!(window.clip(), Some((window.track(column), 0)));
        furthest = furthest.max(shown(&mut window, column));
    }
    assert!(furthest > 0.0, "sixteen tracks overflow an 800 px window");
    for column in (0..columns.len() - 1).rev() {
        window.press(Named::ArrowLeft);
        shown(&mut window, column);
    }
    assert_eq!(window.scrolled(CLIP_COLUMNS).0, 0.0);
}
