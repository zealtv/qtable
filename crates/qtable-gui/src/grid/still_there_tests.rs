//! In a whole window: a double-click keeps to its slot though the first press moves the grid, and a clip whose
//! track's title was pressed keeps its launch icon.
use super::last_row_tests::{rows_layout, tracks_layout};
use super::*;
use crate::app::App;
use crate::control::{LIVE_DARK, LIVE_LIGHT};
use crate::device_chain::typing_tests::Window;
use crate::messages::Message;
use iced::advanced::{layout, widget::Operation, widget::Tree};
use iced::{Event, Size, Vector};
use qtable_engine::engine::Engine;
use qtable_engine::model::{Project, Scene};

const ROWS: usize = 16;
const SIZE: Size = Size::new(1280.0, 800.0);

fn app() -> App {
    let project = Project {
        scenes: (1..=ROWS as u64)
            .map(|id| Scene::new(SceneId(id), format!("Scene {id}")))
            .collect(),
        tracks: vec![Track::new(TrackId(1), "Track", ROWS)],
        ..Project::default()
    };
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    app.chrome.detail_open = true;
    app
}

fn send(window: &mut Window, action: Action) {
    let task = crate::update::update(&mut window.app, Message::Grid(action));
    window.task(task);
}

/// The scene rows' part of the window, and where the track's canvas begins with nothing scrolled.
fn grid_area(window: &Window) -> (Rectangle, Point) {
    let mut widget = crate::view::view(&window.app);
    let mut tree = Tree::new(widget.as_widget());
    let limits = layout::Limits::new(Size::ZERO, window.size());
    let node = widget
        .as_widget_mut()
        .layout(&mut tree, &window.renderer, &limits);
    let rows = rows_layout(&node).bounds();
    (rows, tracks_layout(&node).bounds().position())
}

/// How far the scene rows are scrolled.
fn scrolled(window: &mut Window) -> f32 {
    struct Find(Rectangle, f32);
    impl Operation for Find {
        fn traverse(&mut self, next: &mut dyn FnMut(&mut dyn Operation)) {
            next(self);
        }
        fn scrollable(
            &mut self,
            _: Option<&iced::advanced::widget::Id>,
            bounds: Rectangle,
            _: Rectangle,
            translation: Vector,
            _: &mut dyn iced::advanced::widget::operation::Scrollable,
        ) {
            if bounds.y == self.0.y && (bounds.height - self.0.height).abs() < 1.0 {
                self.1 = self.1.max(translation.y);
            }
        }
    }
    let mut find = Find(grid_area(window).0, 0.0);
    window.operate(&mut find);
    find.1
}

fn slot_at(window: &mut Window, slot: usize) -> Point {
    let (_, corner) = grid_area(window);
    let y = HEADER_H + slot as f32 * (CELL_H + GAP) + CELL_H / 2.0;
    Point::new(corner.x + 60.0, corner.y + y - scrolled(window))
}

#[test]
fn a_double_click_keeps_to_its_clip_though_the_first_press_scrolls_the_grid() {
    let track = TrackId(1);
    let slot = 11;
    let mut window = Window::new(app()).sized(SIZE);
    crate::edit_actions::create_clip(&mut window.app, track, slot);
    send(&mut window, Action::Select(track, slot));
    window.rest();
    let (rows, _) = grid_area(&window);
    window.cursor = Point::new(rows.x + 60.0, rows.y + rows.height / 2.0);
    let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: -2000.0 };
    window.event(Event::Mouse(mouse::Event::WheelScrolled { delta }));
    let title = Point::new(rows.x + 60.0, rows.y + TRACK_H / 2.0);
    window.click(title);
    window.rest();
    let clip = slot_at(&mut window, slot);
    let clock = crate::gesture_clock::test::Clock::new();
    window.click(clip);
    assert_eq!(window.app.selection.clip, Some(Selection { track, slot }));
    let moved = slot_at(&mut window, slot);
    assert!((moved.y - clip.y).abs() > CELL_H, "the grid has moved");
    // Still on the scene rows, over another slot.
    assert!(grid_area(&window).0.contains(clip));
    clock.advance(std::time::Duration::from_millis(100));
    window.click(clip);
    assert_eq!(window.app.selection.clip, Some(Selection { track, slot }));
    let clips = window.app.project().tracks[0].slots.iter();
    assert_eq!(clips.filter(|slot| slot.clip.is_some()).count(), 1);
}

/// The pixels of a slot's launch square, two to the point.
fn launch_pixels(window: &mut Window, slot: usize) -> Vec<[u8; 4]> {
    let (_, corner) = grid_area(window);
    let at = Point::new(
        corner.x + GAP,
        corner.y + HEADER_H + slot as f32 * (CELL_H + GAP) - scrolled(window),
    );
    let across = SIZE.width as usize * 2;
    let picture = window.picture(2.0);
    let pixels = picture.as_chunks::<4>().0;
    // Clear of the slot's own outline.
    let (left, top) = (at.x as usize * 2 + 6, at.y as usize * 2 + 6);
    let side = CELL_H as usize * 2 - 12;
    (top..top + side)
        .flat_map(|y| pixels[y * across + left..][..side].to_vec())
        .collect()
}

#[test]
fn pressing_a_tracks_title_leaves_the_launch_icon_of_its_clip() {
    let track = TrackId(1);
    for theme in [LIVE_DARK, LIVE_LIGHT] {
        for (kind, clip, active) in [
            ("a clip", true, true),
            ("a clip switched off", true, false),
            ("an empty slot", false, true),
        ] {
            let mut window = Window::new(app()).sized(SIZE);
            window.app.theme = theme;
            if clip {
                crate::edit_actions::create_clip(&mut window.app, track, 0);
            }
            if !active {
                let edit = qtable_engine::edit::ProjectEdit::SetClipsActive {
                    clips: vec![(track, 0)],
                    active,
                };
                let command = qtable_engine::engine::Command::Edit(edit);
                window.app.engine.execute(command).unwrap();
            }
            send(&mut window, Action::Select(track, 0));
            let ink = theme.clip_text.into_rgba8();
            let inked = |window: &mut Window| {
                let pixels = launch_pixels(window, 0);
                pixels.iter().filter(|p| **p == ink).count()
            };
            let selected = inked(&mut window);
            assert!(selected > 20, "{kind}: {selected} pixels while selected");
            send(&mut window, Action::SelectTrack(track, false));
            assert!(window.app.selection.ghost_clip.is_some());
            assert_eq!(inked(&mut window), selected, "{kind}: the same icon");
            let ground = theme.selection_inactive.into_rgba8();
            let grounded = launch_pixels(&mut window, 0).contains(&ground);
            assert!(grounded, "{kind}: on the marked slot's colour");
        }
    }
}

/// A window `height` high whose Clip View was dragged `taller`, with a clip in `slot` of its last rows, after a
/// press on the track's title, which gave the grid the room of Clip View. And the point `across` that clip.
fn last_rows(height: f32, taller: f32, slot: usize, across: f32) -> (Window, Point) {
    let track = TrackId(1);
    let mut window = Window::new(app()).sized(Size::new(1280.0, height));
    window.app.dividers.resize_window(window.size());
    if taller > 0.0 {
        let from = Point::new(0.0, height / 2.0);
        let dividers = &mut window.app.dividers;
        dividers.begin(crate::dividers::Divider::Detail, from);
        dividers.drag_to(from - Vector::new(0.0, taller));
        dividers.end();
    }
    crate::edit_actions::create_clip(&mut window.app, track, slot);
    send(&mut window, Action::Select(track, slot));
    window.rest();
    let (rows, _) = grid_area(&window);
    window.cursor = Point::new(rows.x + 60.0, rows.y + rows.height / 2.0);
    let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: -2000.0 };
    window.event(Event::Mouse(mouse::Event::WheelScrolled { delta }));
    window.click(Point::new(rows.x + 60.0, rows.y + TRACK_H / 2.0));
    window.rest();
    let clip = slot_at(&mut window, slot);
    (window, Point::new(clip.x - 60.0 + across, clip.y))
}

/// What a press on a control below the scene rows changes.
fn touched(window: &Window) -> impl PartialEq + std::fmt::Debug + use<> {
    let app = &window.app;
    let mixer = &app.project().tracks[0].mixer;
    (
        app.control_focus.current(),
        app.overlay.is_some(),
        app.dividers.dragging(),
        (mixer.solo, mixer.active),
        app.selection.clip,
    )
}

/// Seen 2026-12-29: the first press shows the clip, the grid gives its room up to Clip View, and the second lands
/// on what is there now. On a launch square that was the track's Stop.
#[test]
fn a_double_click_does_nothing_to_a_control_that_its_first_press_brought_under_the_pointer() {
    let press = || Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    let release = || Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));
    for (what, height, taller, slot, across) in [
        ("the stop square", 800.0, 0.0, 13, 10.0),
        ("the strip's route", 800.0, 0.0, 15, 60.0),
        ("the strip's activator", 1000.0, 191.2, 14, 10.0),
        ("the strip's solo", 1000.0, 191.2, 14, 60.0),
        ("the divider", 1000.0, 211.2, 15, 60.0),
    ] {
        for paused in [false, true] {
            let (mut window, clip) = last_rows(height, taller, slot, across);
            window.click(clip);
            let track = TrackId(1);
            assert_eq!(window.app.selection.clip, Some(Selection { track, slot }));
            assert!(!grid_area(&window).0.contains(clip), "{what} is there now");
            let before = touched(&window);
            if paused {
                window.rest();
            }
            window.event(press());
            let pressed = touched(&window);
            window.event(release());
            let after = touched(&window);
            if paused {
                assert!(pressed != before || after != before, "{what} takes a press");
            } else {
                assert_eq!((&pressed, &after), (&before, &before), "{what}");
            }
        }
    }
}

#[test]
fn a_quick_press_on_a_control_after_one_on_a_clip_is_the_controls() {
    // Aimed at: the grid has shrunk, but the pointer has gone on to the stop square.
    let (mut window, clip) = last_rows(800.0, 0.0, 13, 60.0);
    window.click(clip);
    let before = touched(&window);
    let rows = grid_area(&window).0;
    let stop = Point::new(clip.x - 50.0, rows.y + rows.height + FOOTER_H / 2.0);
    window.click(stop);
    assert_ne!(touched(&window), before);
}
