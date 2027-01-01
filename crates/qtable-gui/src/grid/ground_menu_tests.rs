//! The menu on the grid's empty ground: where a right-click opens it, and that each row does what its shortcut does.
use super::*;
use crate::app::App;
use crate::device_chain::typing_tests::Window;
use crate::messages::Message;
use crate::number_box_tests::{load, send};
use crate::selection::ColumnOwner;
use iced::Size;
use iced::keyboard::{Key, Modifiers};
use qtable_engine::model::Region;

fn window() -> Window {
    Window::new(load("../../examples/modulators.qtable"))
}

/// Where the rows' pinned titles and Main start, as the window lays them out.
struct Places {
    /// The top left of the grid, its titles included.
    grid: Point,
    titles: f32,
    main: f32,
    bottom: f32,
}

fn places(window: &mut Window) -> Places {
    let mut widget = crate::view::view(&window.app);
    let mut tree = iced::advanced::widget::Tree::new(widget.as_widget());
    let limits = iced::advanced::layout::Limits::new(Size::ZERO, window.size());
    let node = (widget.as_widget_mut()).layout(&mut tree, &window.renderer, &limits);
    let rows = last_row_tests::rows_layout(&node).bounds();
    let main = last_row_tests::main_layout(&node).bounds();
    let columns = layout::columns(window.app.project(), Region::Tracks);
    Places {
        grid: last_row_tests::tracks_layout(&node).bounds().position(),
        titles: layout::header_height(&columns),
        main: main.x,
        bottom: rows.y + rows.height,
    }
}

/// What a right-click at `at` opens.
fn opened(window: &mut Window, at: Point) -> Option<crate::context_menu::MenuTarget> {
    window.app.close_overlay();
    window.rest();
    window.click_with(at, mouse::Button::Right);
    window.app.menu_target()
}

#[test]
fn a_right_click_under_the_clips_or_right_of_the_tracks_opens_it_and_selects_nothing() {
    use crate::context_menu::MenuTarget;
    let mut window = window().sized(Size::new(1800.0, 1000.0));
    let track = window.app.project().tracks[0].id;
    send(
        &mut window.app,
        Message::Grid(Action::SelectTrack(track, false)),
    );
    let titles_selected = window.app.selection.tracks.clone();
    assert_eq!(titles_selected, [track]);
    let Places {
        grid,
        titles,
        main,
        bottom,
    } = places(&mut window);
    let columns = layout::columns(window.app.project(), Region::Tracks);
    let tracks_end = grid.x + layout::x_positions(&columns).last().unwrap() + TRACK_W;
    let row = grid.y + titles + CELL_H / 2.0;
    let under = grid.y + titles + CELL_H + GAP + 40.0;
    assert!(under < bottom);
    for (place, x, y) in [
        ("under a track's clips", grid.x + 40.0, under),
        ("at the foot of a track", grid.x + 40.0, bottom - 2.0),
        (
            "between two tracks, under them",
            grid.x + GAP + TRACK_W + GAP / 2.0,
            under,
        ),
        ("right of the titles", tracks_end + 30.0, grid.y + 10.0),
        ("right of the scene's row", tracks_end + 30.0, row),
        ("right of the tracks, under them", tracks_end + 30.0, under),
        ("under Main's scene", main + 40.0, under),
    ] {
        let target = opened(&mut window, Point::new(x, y));
        assert_eq!(target, Some(MenuTarget::Ground), "{place}");
        assert_eq!(window.app.selection.tracks, titles_selected, "{place}");
        assert!(window.app.selection.scene.is_none(), "{place}");
    }
    // What is no empty ground has its own, as before.
    assert_eq!(
        opened(&mut window, Point::new(grid.x + 40.0, grid.y + 10.0)),
        Some(MenuTarget::Header(track))
    );
    let slot = opened(&mut window, Point::new(grid.x + 60.0, row));
    assert_eq!(slot, Some(MenuTarget::Slot));
}

#[test]
fn a_set_with_no_tracks_has_it_too() {
    let project = qtable_engine::model::Project::default();
    let engine = qtable_engine::engine::Engine::new(project).unwrap();
    let mut window = Window::new(App::new(engine, "120".into(), None));
    assert!(window.app.project().tracks.is_empty());
    let Places { grid, .. } = places(&mut window);
    let target = opened(&mut window, Point::new(grid.x + 30.0, grid.y + 10.0));
    assert_eq!(target, Some(crate::context_menu::MenuTarget::Ground));
}

/// The names of the tracks, outputs and scenes, in order, and the row selected.
fn shape(app: &App) -> (Vec<String>, Option<usize>) {
    let project = app.project();
    let tracks = project.tracks.iter().map(|t| t.name.clone());
    let outputs = project.outputs.iter().map(|t| t.name.clone());
    let scenes = project.scenes.iter().map(|s| s.name.clone());
    let selection = &app.selection;
    let row = scene_area::selected_row(
        selection.clip,
        selection.scene,
        selection.cell,
        &project.scenes,
    );
    (tracks.chain(outputs).chain(scenes).collect(), row)
}

#[test]
fn each_row_does_what_its_shortcut_does_whatever_is_selected() {
    let option = Modifiers::COMMAND | Modifiers::ALT;
    let set = window();
    let track = set.app.project().tracks[1].id;
    let main = ColumnOwner::Track(set.app.project().main.id);
    let scene = set.app.project().scenes[0].id;
    for select in [
        None,
        Some(Action::SelectColumn(main, None)),
        Some(Action::SelectTrack(track, false)),
        Some(Action::Select(track, 0)),
        Some(Action::SelectScene(scene)),
    ] {
        for (row, letter, held) in [
            (1, "t", Modifiers::COMMAND),
            (2, "t", option),
            (3, "i", Modifiers::COMMAND),
        ] {
            let [mut by_menu, mut by_key] = [window(), window()];
            for window in [&mut by_menu, &mut by_key] {
                if let Some(select) = &select {
                    send(&mut window.app, Message::Grid(select.clone()));
                }
            }
            let before = shape(&by_key.app).0.len();
            send(&mut by_menu.app, Message::Grid(Action::GroundMenu));
            for _ in 0..row {
                by_menu.key(Key::Named(iced::keyboard::key::Named::ArrowDown));
            }
            by_menu.key(Key::Named(iced::keyboard::key::Named::Enter));
            by_key.chord(Key::Character(letter.into()), held);
            let state = format!("{select:?}, row {row}");
            assert!(by_menu.app.overlay.is_none(), "{state}: the menu closes");
            assert_eq!(shape(&by_menu.app), shape(&by_key.app), "{state}");
            assert_eq!(shape(&by_key.app).0.len(), before + 1, "{state}");
        }
    }
}
