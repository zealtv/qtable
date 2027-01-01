use super::*;
use crate::browser::Item;
use crate::dividers::Divider;
use crate::messages::FileMessage;
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::{Point, Size};
use qtable_engine::engine::Engine;
use qtable_engine::model::NewDevice;

fn app() -> App {
    let project = crate::files::new_project();
    App::new(Engine::new(project).unwrap(), "120".into(), None)
}

fn send(app: &mut App, message: Message) {
    let _ = crate::update::update(app, message);
}

fn key(app: &mut App, key: Named) {
    let message = Message::KeyPressed {
        key: Key::Named(key),
        modifiers: Modifiers::NONE,
        repeat: false,
        ignored: true,
    };
    send(app, message);
}

/// ⌘⌥B, by the message it sends.
fn toggle(app: &mut App) {
    send(app, Message::ToggleRegion(crate::chrome::Region::Browser));
}

fn texts(element: Element<'_, Message>, width: f32) -> Vec<String> {
    crate::browser::tests::rendered_texts_at(element, Size::new(width, 600.0))
}

#[test]
fn keys_reach_the_browsers_list_only_while_it_shows() {
    let mut app = app();
    let track = app.project().tracks[0].id;
    send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(track, false)),
    );
    send(
        &mut app,
        Message::Sidebar(Action::Show(ColumnView::Monitor)),
    );
    assert_eq!(app.focus, Focus::Browser, "the column has the keys");
    let (selected, revision) = (app.browser.selected.clone(), app.project_revision());
    for name in [Named::ArrowDown, Named::Enter] {
        key(&mut app, name);
    }
    assert_eq!(app.browser.selected, selected);
    assert_eq!(app.project_revision(), revision, "no device added");

    send(
        &mut app,
        Message::Sidebar(Action::Show(ColumnView::Browser)),
    );
    key(&mut app, Named::ArrowDown);
    assert_ne!(app.browser.selected, selected);
    app.browser.selected = Some(Item::Device(NewDevice::Surface));
    key(&mut app, Named::Enter);
    assert_eq!(app.project_revision(), revision + 1);
}

#[test]
fn the_column_opens_on_the_view_it_showed_last() {
    let mut app = app();
    assert!(!shows(&app, ColumnView::Browser), "closed at first");
    show(&mut app, ColumnView::Monitor);
    assert!(shows(&app, ColumnView::Monitor));
    toggle(&mut app);
    assert!(!shows(&app, ColumnView::Monitor));
    toggle(&mut app);
    assert!(shows(&app, ColumnView::Monitor), "by the shortcut");
    toggle(&mut app);
    send(&mut app, Message::SetFocus(Focus::Browser));
    assert!(shows(&app, ColumnView::Monitor), "by Option-5");
    send(&mut app, Message::Files(FileMessage::New));
    assert_eq!(app.project_generation, 1);
    assert!(shows(&app, ColumnView::Monitor), "in another set");
    assert!(!app.is_dirty());
}

#[test]
fn each_view_keeps_the_width_it_was_dragged_to() {
    let mut app = app();
    let drag = |app: &mut App, to: f32| {
        let view = app.sidebar.view;
        let from = app.dividers.column_width(view);
        send(app, Message::CursorMoved(Point::new(from, 300.0)));
        send(app, Message::BeginDrag(Divider::Column(view)));
        send(app, Message::CursorMoved(Point::new(to, 300.0)));
        send(app, Message::Browser(crate::browser::Action::Release));
    };
    show(&mut app, ColumnView::Monitor);
    drag(&mut app, 480.0);
    show(&mut app, ColumnView::Browser);
    assert_eq!(app.dividers.column_width(ColumnView::Browser), 220.0);
    drag(&mut app, 180.0);
    let widths = |app: &App| {
        [ColumnView::Browser, ColumnView::Monitor].map(|view| app.dividers.column_width(view))
    };
    assert_eq!(widths(&app), [180.0, 480.0]);
    // The column is laid out at its own view's width.
    for (shown, width) in [(ColumnView::Browser, 180.0), (ColumnView::Monitor, 480.0)] {
        show(&mut app, shown);
        assert_eq!(laid_out_width(&app), width);
    }
}

fn laid_out_width(app: &App) -> f32 {
    use iced::advanced::{layout, widget::Tree};
    let mut element = view(app);
    let mut tree = Tree::new(&element);
    let limits = layout::Limits::new(Size::ZERO, Size::new(1000.0, 600.0));
    element
        .as_widget_mut()
        .layout(&mut tree, &crate::grid::test_renderer(), &limits)
        .size()
        .width
}

#[test]
fn map_mode_takes_the_column_and_gives_it_back() {
    let mut app = app();
    show(&mut app, ColumnView::Monitor);
    app.map_mode.on = true;
    assert!(!shows(&app, ColumnView::Monitor) && !shows(&app, ColumnView::Browser));
    app.map_mode.on = false;
    assert!(shows(&app, ColumnView::Monitor));
}

#[test]
fn the_header_offers_every_view_as_a_tab_at_the_least_width() {
    let mut app = app();
    for shown in TABS {
        app.sidebar.view = shown;
        assert_eq!(texts(header(&app), 120.0), ["Browser", "Monitor", "Mod"]);
    }
}

/// The Browser's folder button beside the tabs: it keeps its size, and gives way whole where there's no room.
#[test]
fn the_browsers_tool_stands_beside_the_tabs_or_not_at_all() {
    let mut app = app();
    let mut sizes = |width: f32| {
        app.dividers.set_column_widths([width; ColumnView::COUNT]);
        let size = Size::new(width, detail::COLUMN_HEADER_HEIGHT);
        let mut element = header(&app);
        let found = crate::control_focus::test_registry::rectangles_in::<_, crate::drafts::DraftKey>(
            &mut element,
            size,
        );
        for (_, bounds) in &found {
            assert!(bounds.x + bounds.width <= width, "{bounds:?} at {width}");
        }
        found
            .into_iter()
            .map(|(_, bounds)| bounds.size())
            .collect::<Vec<_>>()
    };
    assert_eq!(sizes(120.0).len(), 3, "the tabs alone");
    let first = sizes(detail::DEFAULT_BROWSER_WIDTH);
    assert_eq!(first.len(), 4, "three tabs and a tool");
    assert_eq!(first, sizes(400.0));
}

/// The three tabs and the folder's button share the least width the column has. The button goes before a tab does,
/// and no tab moves as the view changes at the first width.
#[test]
fn the_tabs_fit_the_column_at_every_width() {
    let face = crate::control::measure::Face::canvas(detail::COMPACT_TEXT_SIZE as f32);
    let folder = detail::COLUMN_TAB_HEIGHT + TOOL_MARGIN;
    for width in 120..400 {
        for tool in [0.0, folder] {
            let (widths, has_room) = tabs(width as f32, tool);
            let lines = (ColumnView::COUNT + 1) as f32;
            let beside = if has_room { tool } else { 0.0 };
            let taken: f32 = widths.iter().sum::<f32>() + lines + 2.0 + beside;
            assert!(taken <= width as f32, "{taken} of {width}");
            for (view, tab) in TABS.into_iter().zip(widths) {
                let label = crate::control::measure::width_kept(view.label(), face);
                assert!(label <= tab, "{} is {label} in {tab}", view.label());
            }
        }
    }
    assert_eq!(tabs(220.0, folder), ([48.0; 3], true));
    assert_eq!(tabs(220.0, 0.0), ([48.0; 3], true));
    assert!(!tabs(120.0, folder).1);
}
