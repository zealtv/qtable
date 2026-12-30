//! Clip View and Device View on their own toggles, stacked Clip above Device, as Live 12 does
//! (manual 3.12; the accepted layout design of 2026-12-16). Every step goes through the app's own
//! messages, and the layout tests lay out the real window regions.
use super::*;
use crate::chrome::Region;
use crate::grid;
use iced::advanced::{Layout, Shell, layout, widget::Tree};
use iced::{Event, Size, mouse};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::{BeatTime, NewDevice, TrackId};

/// Tall enough for the grid's minimum and both views.
const TALL: Size = Size::new(1200.0, 1000.0);
/// Too short for both views above the grid's minimum, tall enough for one.
const SHORT: Size = Size::new(1200.0, 640.0);

/// Two tracks, each with a clip in slot 0 and a Surface, in a tall window, the first clip selected.
fn app() -> App {
    let mut app = App::new(
        Engine::new(crate::files::new_project()).unwrap(),
        "120".into(),
        None,
    );
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::AddTrack {
            name: "Second".into(),
        }),
    );
    for track in [track(&app, 0), track(&app, 1)] {
        crate::edit_actions::run_edit(
            &mut app,
            Command::Edit(ProjectEdit::CreateClip {
                track,
                slot: 0,
                length: BeatTime(960 * 4),
            }),
        );
        crate::edit_actions::run_edit(
            &mut app,
            Command::Edit(ProjectEdit::AddDevice {
                track,
                kind: NewDevice::Surface,
                at: None,
            }),
        );
    }
    send(&mut app, Message::WindowResized(TALL));
    let first = track(&app, 0);
    grid_action(&mut app, grid::Action::Select(first, 0));
    app
}

fn track(app: &App, index: usize) -> TrackId {
    app.project().tracks[index].id
}

fn send(app: &mut App, message: Message) {
    let _ = crate::update::update(app, message);
}

fn grid_action(app: &mut App, action: grid::Action) {
    send(app, Message::Grid(action));
}

fn toggle_view(app: &mut App, view: View) {
    send(app, Message::ToggleRegion(Region::View(view)));
}

fn showing(app: &App) -> (bool, bool) {
    (shows(app, View::Clip), shows(app, View::Devices))
}

fn selection_of(app: &App) -> impl PartialEq + std::fmt::Debug + use<> {
    let s = &app.selection;
    (s.clip, s.scene, s.owner, s.tracks.clone(), s.anchor)
}

fn both() -> App {
    let mut app = app();
    toggle_view(&mut app, View::Devices);
    assert_eq!(showing(&app), (true, true));
    app
}

#[test]
fn each_toggle_shows_or_hides_its_own_view_and_both_on_stack() {
    let mut app = app();
    assert_eq!(
        showing(&app),
        (true, false),
        "a selected clip opens Clip View"
    );
    let before = selection_of(&app);
    toggle_view(&mut app, View::Devices);
    assert_eq!(showing(&app), (true, true), "Device View joins Clip View");
    let lights = slots(&app);
    assert_eq!(
        (lights.clip_toggle, lights.devices_toggle),
        (Lit::On, Lit::On)
    );
    toggle_view(&mut app, View::Clip);
    assert_eq!(
        showing(&app),
        (false, true),
        "Clip's toggle hides Clip View only"
    );
    toggle_view(&mut app, View::Clip);
    assert_eq!(showing(&app), (true, true));
    toggle_view(&mut app, View::Devices);
    assert_eq!(
        showing(&app),
        (true, false),
        "Device's toggle hides Device View only"
    );
    toggle_view(&mut app, View::Clip);
    assert_eq!(
        showing(&app),
        (false, false),
        "both off closes the Detail View"
    );
    assert!(!app.chrome.detail_open);
    let lights = slots(&app);
    assert_eq!(
        (lights.clip_toggle, lights.devices_toggle),
        (Lit::Off, Lit::Off)
    );
    toggle_view(&mut app, View::Devices);
    assert_eq!(
        showing(&app),
        (false, true),
        "from closed, a toggle opens its view alone"
    );
    assert_eq!(
        selection_of(&app),
        before,
        "no toggle touches the selection"
    );
}

#[test]
fn with_one_view_a_click_chooses_the_side_and_with_both_it_changes_only_what_they_show() {
    let mut app = app();
    let (first, second) = (track(&app, 0), track(&app, 1));
    grid_action(&mut app, grid::Action::SelectTrack(second, false));
    assert_eq!(
        showing(&app),
        (false, true),
        "one view: a header click switches sides"
    );
    grid_action(&mut app, grid::Action::Select(first, 0));
    assert_eq!(
        showing(&app),
        (true, false),
        "and a clip click switches back"
    );

    toggle_view(&mut app, View::Devices);
    grid_action(&mut app, grid::Action::Select(second, 0));
    assert_eq!(showing(&app), (true, true), "both: a clip click keeps both");
    assert_eq!(crate::device_chain::shown_track(&app), Some(second));
    grid_action(&mut app, grid::Action::SelectTrack(first, false));
    assert_eq!(
        showing(&app),
        (true, true),
        "both: a header click keeps both"
    );
    assert_eq!(crate::device_chain::shown_track(&app), Some(first));
    assert_eq!(
        shown_clip(&app),
        Some(grid::Selection {
            track: second,
            slot: 0
        }),
        "Clip View keeps the last clip"
    );
    assert_eq!(clip_tab(&app), Tab::Clip);
    let scene = app.project().scenes[0].id;
    grid_action(&mut app, grid::Action::SelectScene(scene));
    assert_eq!(showing(&app), (true, true));
    assert_eq!((clip_tab(&app), device_tab(&app)), (Tab::Scene, Tab::Main));
    assert_eq!(
        crate::device_chain::shown_track(&app),
        Some(app.project().main.id)
    );
}

#[test]
fn a_double_click_with_one_view_open_switches_to_its_view_without_stacking() {
    let mut app = app();
    let first = track(&app, 0);
    toggle_view(&mut app, View::Devices);
    toggle_view(&mut app, View::Clip);
    assert_eq!(showing(&app), (false, true));
    grid_action(&mut app, grid::Action::OpenClip(first, 0));
    assert_eq!(showing(&app), (true, false));
    assert!(!app.chrome.both_views);
}

#[test]
fn a_selector_shows_a_hidden_view_alone_and_gives_a_showing_one_the_keys() {
    let mut app = both();
    send(&mut app, Message::ShowDetailView(View::Devices));
    assert_eq!(
        showing(&app),
        (true, true),
        "a showing view's selector keeps both"
    );
    assert_eq!(focused(&app), View::Devices);
    assert_eq!(app.focus, crate::focus::Focus::Detail);
    assert!(crate::device_chain::shown(&app), "the chain takes the keys");
    send(&mut app, Message::ShowDetailView(View::Clip));
    assert_eq!(focused(&app), View::Clip);
    assert!(!crate::device_chain::shown(&app));
    assert!(clip_editor_shown(&app));

    toggle_view(&mut app, View::Clip);
    assert_eq!(showing(&app), (false, true));
    send(&mut app, Message::ShowDetailView(View::Clip));
    assert_eq!(
        showing(&app),
        (true, false),
        "a hidden view's selector shows it alone"
    );
}

#[test]
fn a_press_in_a_view_gives_it_the_keys_while_both_show() {
    let mut app = both();
    send(&mut app, Message::FocusDetailView(View::Devices));
    assert_eq!(
        (app.focus, focused(&app)),
        (crate::focus::Focus::Detail, View::Devices)
    );
    send(&mut app, Message::FocusDetailView(View::Clip));
    assert_eq!(focused(&app), View::Clip);
}

#[test]
fn device_view_waits_in_a_window_too_short_for_both_and_comes_back_with_room() {
    let mut app = both();
    send(&mut app, Message::WindowResized(SHORT));
    assert_eq!(
        showing(&app),
        (true, false),
        "Device View waits, hidden whole"
    );
    assert!(open(&app, View::Devices), "but stays on");
    let lights = slots(&app);
    assert_eq!(
        (lights.clip_toggle, lights.devices_toggle),
        (Lit::On, Lit::Partial),
        "its toggle keeps an orange outline"
    );
    assert_eq!(focused(&app), View::Clip, "the keys stay with what shows");
    send(&mut app, Message::WindowResized(TALL));
    assert_eq!(
        showing(&app),
        (true, true),
        "and returns when there is room"
    );
    toggle_view(&mut app, View::Clip);
    send(&mut app, Message::WindowResized(SHORT));
    assert_eq!(
        showing(&app),
        (false, true),
        "alone, Device View never waits"
    );
}

#[test]
fn the_last_clip_leaves_clip_view_once_it_is_gone() {
    let mut app = both();
    let first = track(&app, 0);
    grid_action(&mut app, grid::Action::SelectTrack(first, false));
    assert!(shown_clip(&app).is_some());
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::DeleteClip {
            track: first,
            slot: 0,
        }),
    );
    assert_eq!(shown_clip(&app), None);
    assert_eq!(slots(&app).clip, ClipFace::Well);
}

#[test]
fn shift_tab_switches_a_lone_view_and_moves_the_keys_between_two() {
    let mut app = app();
    send(&mut app, Message::SwitchDetailView);
    assert_eq!(showing(&app), (false, true));
    send(&mut app, Message::SwitchDetailView);
    assert_eq!(showing(&app), (true, false));
    toggle_view(&mut app, View::Devices);
    assert_eq!(focused(&app), View::Devices);
    send(&mut app, Message::SwitchDetailView);
    assert_eq!((showing(&app), focused(&app)), ((true, true), View::Clip));
}

/// The window's regions laid out at `size`: the grid, the divider above the Detail View, and the
/// Detail View's band.
fn regions(app: &mut App, size: Size) -> (iced::Element<'_, Message>, Tree, layout::Node) {
    send(app, Message::WindowResized(size));
    let renderer = crate::grid::test_renderer();
    let mut widget = crate::chrome::view(
        app,
        iced::widget::Space::new().height(iced::Length::Fill).into(),
        crate::view::Detail {
            clip: shows(app, View::Clip).then(|| crate::view::clip_view(app)),
            devices: shows(app, View::Devices).then(|| crate::view::device_view(app)),
        },
    );
    let mut tree = Tree::new(widget.as_widget());
    let node =
        widget
            .as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, size));
    (widget, tree, node)
}

/// The main column (grid, divider, band) inside the window's layout.
fn main_column(node: &layout::Node) -> Layout<'_> {
    Layout::new(node)
        .children()
        .next()
        .unwrap()
        .children()
        .next()
        .unwrap()
        .children()
        .nth(1)
        .unwrap()
        .children()
        // After the Browser's column and its handle, which keep their places while it is closed.
        .nth(2)
        .unwrap()
}

#[test]
fn both_views_stack_clip_above_device_at_its_one_height_with_info_beside_device() {
    let mut app = both();
    app.chrome.info_open = true;
    let (widget, tree, node) = regions(&mut app, TALL);
    let main = main_column(&node);
    let grid = main.children().next().unwrap().bounds();
    let band = main.children().nth(2).unwrap();
    let parts: Vec<_> = band.children().collect();
    assert_eq!(
        parts.len(),
        3,
        "Clip View, the line between, the row under it"
    );
    let (clip, line, lower) = (parts[0].bounds(), parts[1].bounds(), parts[2]);
    let lower: Vec<_> = lower.children().map(|part| part.bounds()).collect();
    let (info, devices) = (lower[0], lower[1]);
    assert!(grid.height >= crate::grid::band::least_height());
    assert!(clip.y + clip.height <= line.y && line.y + line.height <= devices.y);
    assert_eq!(devices.height, crate::style::detail::DEVICE_DETAIL_HEIGHT);
    assert!(clip.height >= crate::style::detail::DEVICE_DETAIL_HEIGHT);
    assert!(
        info.x + info.width <= devices.x,
        "Info View sits beside Device View"
    );
    assert!(
        clip.x <= info.x && clip.width > devices.width,
        "Clip View spans above both"
    );
    // Only Clip View's top edge drags; the line between the views doesn't.
    let renderer = crate::grid::test_renderer();
    let mut widget = widget;
    let mut tree = tree;
    for (y, drags) in [
        (main.children().nth(1).unwrap().bounds().center_y(), true),
        (line.center_y(), false),
    ] {
        let cursor = mouse::Cursor::Available(iced::Point::new(600.0, y));
        let mut messages = vec![];
        widget.as_widget_mut().update(
            &mut tree,
            &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            Layout::new(&node),
            cursor,
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut Shell::new(&mut messages),
            &iced::Rectangle::with_size(TALL),
        );
        assert_eq!(
            messages
                .iter()
                .any(|m| matches!(m, Message::BeginDrag(crate::dividers::Divider::Detail))),
            drags,
            "at y {y}"
        );
    }
}

#[test]
fn the_first_drag_of_the_divider_follows_the_pointer() {
    // With Clip View alone and with both views, at window sizes where the default share shows.
    for (devices, width, height) in [
        (false, 1700.0, 980.0),
        (false, 1200.0, 768.0),
        (false, 1200.0, 675.0),
        (true, 1200.0, 1000.0),
    ] {
        let size = Size::new(width, height);
        let mut app = app();
        if devices {
            toggle_view(&mut app, View::Devices);
        }
        let divider = |app: &mut App| {
            let (_, _, node) = regions(app, size);
            main_column(&node).children().nth(1).unwrap().bounds().y
        };
        let before = divider(&mut app);
        let at = |y| Message::CursorMoved(iced::Point::new(600.0, y));
        send(&mut app, at(before));
        send(
            &mut app,
            Message::BeginDrag(crate::dividers::Divider::Detail),
        );
        send(&mut app, at(before - 30.0));
        let moved = before - divider(&mut app);
        assert!(
            (moved - 30.0).abs() < 0.01,
            "{moved} pt at {size:?}, devices {devices}"
        );
    }
}

#[test]
fn dragging_clip_views_top_edge_sizes_clip_view_and_device_view_keeps_its_height() {
    let mut app = both();
    let before = app.dividers.clip_height();
    send(
        &mut app,
        Message::CursorMoved(iced::Point::new(600.0, 500.0)),
    );
    send(
        &mut app,
        Message::BeginDrag(crate::dividers::Divider::Detail),
    );
    send(
        &mut app,
        Message::CursorMoved(iced::Point::new(600.0, 400.0)),
    );
    send(&mut app, Message::CheckFieldFocus);
    let after = app.dividers.clip_height();
    assert!(after > before, "{before} -> {after}");
    let (_, _, node) = regions(&mut app, TALL);
    let band = main_column(&node).children().nth(2).unwrap();
    let parts: Vec<_> = band.children().collect();
    assert_eq!(parts[0].bounds().height, after);
    let devices = parts[2].children().next().unwrap().bounds();
    assert_eq!(devices.height, crate::style::detail::DEVICE_DETAIL_HEIGHT);
    // The grid keeps its minimum however far the drag goes.
    send(
        &mut app,
        Message::BeginDrag(crate::dividers::Divider::Detail),
    );
    send(
        &mut app,
        Message::CursorMoved(iced::Point::new(600.0, -2000.0)),
    );
    send(&mut app, Message::CheckFieldFocus);
    let (_, _, node) = regions(&mut app, TALL);
    let grid = main_column(&node).children().next().unwrap().bounds();
    assert!(grid.height >= crate::grid::band::least_height(), "{grid:?}");
}

#[test]
fn a_short_window_lays_out_clip_view_alone_while_device_view_waits() {
    let mut app = both();
    let (_, _, node) = regions(&mut app, SHORT);
    let main = main_column(&node);
    let grid = main.children().next().unwrap().bounds();
    let band = main.children().nth(2).unwrap();
    assert_eq!(
        band.children().count(),
        1,
        "Clip View alone, no Device View"
    );
    assert!(grid.height >= crate::grid::band::least_height());
}

#[test]
fn the_status_bar_puts_each_triangle_toggle_just_left_of_its_selector() {
    let app = both();
    let renderer = crate::grid::test_renderer();
    let size = Size::new(1200.0, 24.0);
    let switch = slots(&app);
    let mut widget = crate::status::view(
        &app.status,
        app.chrome,
        app.project(),
        app.controls(),
        app.theme,
        &switch,
    );
    let mut tree = Tree::new(widget.as_widget());
    let node =
        widget
            .as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, size));
    let strip = Layout::new(&node).children().next().unwrap();
    let items: Vec<_> = strip.children().map(|part| part.bounds()).collect();
    // The info toggle, the message with its space, the views' switch, the mixer icon: no Detail
    // View toggle of its own any more.
    let [_, _, clip_toggle, clip, device_toggle, name, devices, _] = items[..] else {
        panic!("info, message, toggle, selector, toggle, name, selector, mixer: {items:?}")
    };
    let side = crate::style::detail::VIEW_TOGGLE_SIZE;
    assert_eq!((clip_toggle.width, clip_toggle.height), (side, side));
    assert_eq!(
        clip_toggle.x + side,
        clip.x,
        "Clip's toggle joins its selector"
    );
    assert_eq!(
        device_toggle.x - (clip.x + clip.width),
        crate::style::detail::VIEW_PAIR_GAP
    );
    assert_eq!(
        device_toggle.x + side,
        name.x,
        "Device's toggle, then the track's name"
    );
    assert_eq!(name.x + name.width, devices.x);
    for (bounds, view) in [(clip_toggle, View::Clip), (device_toggle, View::Devices)] {
        let mut messages = vec![];
        let cursor = mouse::Cursor::Available(bounds.center());
        for event in [
            mouse::Event::CursorMoved {
                position: bounds.center(),
            },
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            widget.as_widget_mut().update(
                &mut tree,
                &Event::Mouse(event),
                Layout::new(&node),
                cursor,
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut Shell::new(&mut messages),
                &iced::Rectangle::with_size(size),
            );
        }
        assert!(
            messages
                .iter()
                .any(|m| matches!(m, Message::ToggleRegion(Region::View(v)) if *v == view)),
            "{view:?}: {messages:?}"
        );
    }
}
