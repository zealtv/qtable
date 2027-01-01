use super::*;
use crate::browser::DropTarget;
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::typing_tests::{ANY_SCALE, Window};
use crate::drafts::ControlId;
use crate::number_box_tests::load;
use crate::overlay::Overlay;
use crate::sidebar::ColumnView;
use iced::advanced::widget::{self, Operation};
use iced::{Event, Point, Rectangle, mouse, window};

/// A desktop window, in points of the screen: a little over the least size at 150 %.
const SMALL: Size = Size::new(760.0, 840.0);
const LARGE: Size = Size::new(1700.0, 980.0);

/// The app in a window of the screen, whose sizes and pointer are the screen's: what iced turns into
/// qtable's points by the zoom before the app hears of it.
struct Screen {
    window: Window,
    size: Size,
    file: std::path::PathBuf,
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.file.parent().unwrap());
    }
}

/// A settings file of the test's own.
fn settings_file(name: &str) -> std::path::PathBuf {
    let id = (std::process::id(), std::thread::current().id());
    let folder = std::env::temp_dir().join(format!("qtable-zoom-{name}-{}-{:?}", id.0, id.1));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder.join("config.ron")
}

impl Screen {
    /// With a set of groups, a dozen tracks and two outputs.
    fn new(name: &str, size: Size) -> Self {
        Self::with(load("../../examples/grid-demo.qtable"), name, size)
    }

    fn with(mut app: App, name: &str, size: Size) -> Self {
        let file = settings_file(name);
        app.remote.use_settings_file(file.clone()).unwrap();
        let mut screen = Self {
            window: Window::new(app).sized(size),
            size,
            file,
        };
        let opened = window::Event::Opened {
            position: None,
            size,
        };
        screen.window.event(Event::Window(opened));
        screen
    }

    fn app(&self) -> &App {
        &self.window.app
    }

    fn factor(&self) -> f32 {
        self.app().remote.zoom().factor()
    }

    /// The pointer, at a point of the screen.
    fn pointer(&mut self, at: Point, event: Option<mouse::Event>) {
        let factor = self.factor();
        let position = Point::new(at.x / factor, at.y / factor);
        self.window.cursor = position;
        let event = event.unwrap_or(mouse::Event::CursorMoved { position });
        self.window.event(Event::Mouse(event));
        // iced lays the window out for its new zoom, and says nothing of it.
        self.window.resize(self.size * (1.0 / self.factor()));
    }

    fn press(&mut self, at: Point) {
        self.pointer(at, None);
        let down = mouse::Event::ButtonPressed(mouse::Button::Left);
        self.pointer(at, Some(down));
    }

    fn release(&mut self, at: Point) {
        self.pointer(at, None);
        let up = mouse::Event::ButtonReleased(mouse::Button::Left);
        self.pointer(at, Some(up));
    }

    fn click(&mut self, at: Point) {
        self.window.rest();
        self.press(at);
        self.release(at);
    }

    fn drag(&mut self, from: Point, to: Point) {
        self.window.rest();
        self.press(from);
        self.pointer(from + (to - from) * 0.5, None);
        self.release(to);
    }

    /// Where something the app lays out is on the screen.
    fn on_screen(&self, bounds: Rectangle) -> Rectangle {
        bounds * self.factor()
    }

    fn control(&self, control: ControlId) -> Rectangle {
        self.on_screen(self.window.bounds(control))
    }

    /// The first text that reads `words`.
    fn text(&mut self, words: &str) -> Option<Rectangle> {
        struct Find<'a>(&'a str, Option<Rectangle>);
        impl Operation for Find<'_> {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }
            fn text(&mut self, _: Option<&widget::Id>, bounds: Rectangle, text: &str) {
                if text == self.0 {
                    self.1.get_or_insert(bounds);
                }
            }
        }
        let mut find = Find(words, None);
        self.window.operate(&mut find);
        find.1.map(|bounds| self.on_screen(bounds))
    }

    /// The part of the Session View where a drop lands on `target`, as last drawn.
    fn drop_zone(&mut self, part: &str, target: DropTarget) -> Rectangle {
        self.window.picture(ANY_SCALE);
        let zones = self.app().browser.geometry.borrow();
        let zone = zones[part].iter().find(|(_, over)| *over == target);
        self.on_screen(zone.unwrap().0)
    }

    /// Chooses `zoom` with the pointer, in the Display tab of the pane Command-comma opens.
    fn choose(&mut self, zoom: Zoom) {
        if !matches!(self.app().overlay, Some(Overlay::Settings(_))) {
            // A narrow window's Control Bar has no room for the button.
            let comma = iced::keyboard::Key::Character(",".into());
            self.window.chord(comma, iced::keyboard::Modifiers::COMMAND);
        }
        self.click(
            self.control(action(View::Settings, "settings-tab-display"))
                .center(),
        );
        let face = self.control(action(View::Settings, "settings-zoom"));
        self.click(face.center());
        assert!(self.window.covered(), "the list is open");
        let row = (crate::style::detail::TEXT_SIZE as f32 * 1.3 + 4.0) * self.factor();
        let at = OFFERED.iter().position(|offered| *offered == zoom).unwrap();
        let below = face.y + face.height + row * (at as f32 + 0.5);
        self.click(Point::new(face.center_x(), below));
        assert_eq!(self.app().remote.zoom(), zoom, "by the pointer");
        assert!(!self.window.covered(), "the list closed");
    }

    /// At `zoom`, with the Settings pane shut.
    fn at(name: &str, size: Size, zoom: Zoom) -> Self {
        Self::new(&format!("{name}-{}", zoom.percent()), size).zoomed(zoom)
    }

    fn zoomed(mut self, zoom: Zoom) -> Self {
        self.choose(zoom);
        self.click(Point::new(3.0, 3.0));
        assert!(self.app().overlay.is_none());
        self
    }
}

const EMPTY: &str = "tests/fixtures/hit-arguments.ron";

fn action(view: View, name: &'static str) -> ControlId {
    ControlId::action(view, name, ControlOwner::Song)
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn a_chosen_zoom_is_heard_everywhere_though_no_resize_comes() {
    for size in [SMALL, LARGE] {
        let mut screen = Screen::new("heard", size);
        for &zoom in OFFERED.iter().chain(OFFERED.iter().rev()) {
            screen.choose(zoom);
            let told = screen.app().dividers.window();
            let laid_out = screen.window.size();
            assert!(near(told.width, laid_out.width), "{zoom}: {told:?}");
            assert!(near(told.height, laid_out.height), "{zoom}: {told:?}");
            // The pane stays, in the middle of the window.
            let title = screen.text("Settings").expect("the title or the button");
            assert!(title.x + title.width < size.width);
            let zoom_box = screen.control(action(View::Settings, "settings-zoom"));
            let right = zoom_box.x + zoom_box.width - size.width / 2.0;
            let half = crate::style::detail::SETTINGS_PANE_WIDTH / 2.0;
            let inset = f32::from(crate::style::detail::PANEL_INSET);
            assert!(
                near(right, (half - inset) * zoom.factor()),
                "{zoom}: {zoom_box:?}"
            );
        }
        assert!(!screen.app().is_dirty(), "it is no part of the set");
    }
}

#[test]
fn the_display_options_stand_one_to_a_row_and_whole_in_the_least_window_at_every_zoom() {
    use crate::style::detail;
    let inset = f32::from(detail::PANEL_INSET);
    for &zoom in OFFERED {
        let least = zoom.least_on_screen();
        let mut screen = Screen::new("one-column", least);
        screen.choose(zoom);
        // In qtable's points, the window's middle being the pane's.
        let points = |bounds: Rectangle| bounds * (1.0 / zoom.factor());
        let middle = least.width / zoom.factor() / 2.0;
        // The tabs stand one under another in their own column at the left, whole.
        let tabs = ["settings-tab-midi", "settings-tab-display"]
            .map(|name| points(screen.control(action(View::Settings, name))));
        let pane = middle - detail::SETTINGS_PANE_WIDTH / 2.0;
        assert_eq!((tabs[0].x, tabs[0].width), (tabs[1].x, tabs[1].width));
        assert!(tabs[1].y >= tabs[0].y + tabs[0].height, "{tabs:?}");
        assert!(tabs[0].x >= pane + inset, "{tabs:?}");
        let end = tabs[0].x + tabs[0].width + (tabs[0].x - pane - inset);
        // Beside them, the labels and the controls share what is left.
        let left = end + inset;
        let column =
            (pane + detail::SETTINGS_PANE_WIDTH - inset - left - detail::CONTROL_GAP) / 2.0;
        let mut above = 0.0;
        for (words, name) in [
            ("Zoom", "settings-zoom"),
            ("Theme", "settings-theme"),
            ("Meter", "settings-meter"),
        ] {
            let label = points(screen.text(words).expect("the label"));
            let control = points(screen.control(action(View::Settings, name)));
            let about = format!("{words} at {zoom}: {label:?}, {control:?}");
            assert!(near(label.x, left), "one column of labels: {about}");
            let first = left + column + detail::CONTROL_GAP;
            assert!(near(control.x, first), "one of controls: {about}");
            assert!(near(control.width, column), "of one width: {about}");
            assert!(near(control.height, detail::CONTROL_HEIGHT), "{about}");
            assert!(label.x + label.width < control.x, "beside it: {about}");
            assert!(
                (label.center_y() - control.center_y()).abs() <= 1.0,
                "{about}"
            );
            assert!(control.y > above, "on a row of its own: {about}");
            above = control.y + control.height;
        }
    }
}

#[test]
fn the_pointer_keeps_its_place_on_the_screen_when_the_zoom_changes() {
    let mut app = load(EMPTY);
    app.cursor = Point::new(600.0, 300.0);
    for (zoom, at) in [
        (150, (400.0, 200.0)),
        (75, (800.0, 400.0)),
        (100, (600.0, 300.0)),
    ] {
        // A menu opened by a key before the pointer next moves opens where it is.
        let _ = choose(&mut app, Zoom(zoom));
        assert!(
            near(app.cursor.x, at.0) && near(app.cursor.y, at.1),
            "{zoom}: {:?}",
            app.cursor
        );
    }
}

#[test]
fn the_windows_least_size_follows_a_zoom_change() {
    let mut app = load(EMPTY);
    let file = settings_file("least");
    app.remote.use_settings_file(file.clone()).unwrap();
    for &zoom in OFFERED {
        let task = choose(&mut app, zoom);
        let asked = crate::device_chain::typing_tests::window_actions(task);
        assert_eq!(asked, [Some(Size::new(480.0, 538.0))], "in qtable's points");
    }
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

#[test]
fn the_window_opens_at_one_size_on_the_screen_and_never_under_its_least() {
    let default = crate::dividers::DEFAULT_WINDOW;
    let on_screen = |zoom: Zoom| zoom.opening(default) * zoom.factor();
    let sizes: Vec<_> = OFFERED.iter().map(|zoom| on_screen(*zoom)).collect();
    for (size, height) in sizes.iter().zip([768.0, 768.0, 768.0, 807.0]) {
        assert!(
            near(size.width, 1024.0) && near(size.height, height),
            "{size:?}"
        );
    }
    let least: Vec<_> = OFFERED.iter().map(|zoom| zoom.least_on_screen()).collect();
    let expected = [
        (360.0, 403.5),
        (480.0, 538.0),
        (600.0, 672.5),
        (720.0, 807.0),
    ];
    assert_eq!(least, expected.map(|(w, h)| Size::new(w, h)));
}

#[test]
fn a_zoom_survives_a_restart_and_one_not_offered_opens_at_100_and_says_so() {
    let file = settings_file("stored");
    let mut app = load(EMPTY);
    app.remote.use_settings_file(file.clone()).unwrap();
    assert_eq!(app.remote.zoom(), Zoom(100), "no file yet");
    let _ = choose(&mut app, Zoom(125));

    let mut app = load(EMPTY);
    app.remote.use_settings_file(file.clone()).unwrap();
    start(&mut app);
    assert_eq!(app.remote.zoom(), Zoom(125));
    assert_eq!(app.status.message(), None);

    std::fs::write(&file, "(version: 4, display: (zoom: 110))").unwrap();
    app.remote.use_settings_file(file.clone()).unwrap();
    start(&mut app);
    assert_eq!(app.remote.zoom(), Zoom(100));
    let said = "Zoom 110 % in the settings file isn't offered; using 100 %.";
    assert_eq!(app.status.message(), Some(said));
    // Saving another setting leaves the number for whoever wrote it.
    app.remote.set_show_other_envelopes(false).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("zoom: 110"), "{text}");
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

#[test]
fn a_screen_too_small_for_the_zoom_is_said_and_the_zoom_stays() {
    let file = settings_file("screen");
    let mut app = load(EMPTY);
    app.remote.use_settings_file(file.clone()).unwrap();
    let _ = choose(&mut app, Zoom(150));
    let mut measured = |width: f32, height: f32| {
        app.status.clear();
        // As iced gives it, in qtable's points.
        let screen = Size::new(width / 1.5, height / 1.5);
        let _ = crate::update::update(&mut app, Message::ScreenMeasured(screen));
        app.status.message().map(str::to_owned)
    };
    assert_eq!(measured(1710.0, 1107.0), None);
    let said = "Zoom 150 % needs 720 x 807 pt; this screen has less. Command-comma opens Settings.";
    assert_eq!(measured(1280.0, 720.0).as_deref(), Some(said));
    assert_eq!(app.remote.zoom(), Zoom(150));
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

#[test]
fn panels_fit_the_window_again_when_the_zoom_changes() {
    let mut screen = Screen::new("fit", Size::new(1200.0, 840.0));
    screen.window.app.chrome.browser_open = true;
    screen
        .window
        .app
        .dividers
        .set_column_widths([700.0; ColumnView::COUNT]);
    let width = |screen: &Screen| screen.app().dividers.column_width(ColumnView::Browser);
    assert_eq!(width(&screen), 700.0);
    screen.choose(Zoom(150));
    // 800 of qtable's points across, 360 of them the Session View's.
    assert!(near(width(&screen), 440.0), "{}", width(&screen));
    screen.choose(Zoom(100));
    assert_eq!(width(&screen), 700.0, "the width it was given is kept");
}

#[test]
fn both_dividers_follow_the_pointer_on_the_screen() {
    for &zoom in OFFERED {
        let factor = zoom.factor();
        let mut screen = Screen::at("dividers", LARGE, zoom);
        let app = &mut screen.window.app;
        app.chrome.browser_open = true;
        crate::detail_switch::focus(app, crate::detail_switch::View::Clip);
        let browser = |screen: &Screen| screen.app().dividers.column_width(ColumnView::Browser);
        let before = browser(&screen);
        let edge = screen.divider(true);
        let by = |x, y| edge + iced::Vector::new(x, y);
        screen.drag(edge, by(90.0, 0.0));
        assert!(near(browser(&screen), before + 90.0 / factor), "{zoom}");
        let moved = screen.divider(true);
        assert!(
            (moved.x - edge.x - 90.0).abs() <= 1.0,
            "{zoom}: under the pointer"
        );

        let edge = screen.divider(false);
        screen.drag(edge, Point::new(edge.x, edge.y - 60.0));
        eprintln!(
            "{zoom} first drag: {} of 60",
            edge.y - screen.divider(false).y
        );
        let edge = screen.divider(false);
        screen.drag(edge, Point::new(edge.x, edge.y - 60.0));
        let moved = screen.divider(false);
        assert!(
            (edge.y - moved.y - 60.0).abs() <= 1.0,
            "{zoom}: {edge:?} {moved:?}"
        );
    }
}

impl Screen {
    /// A point on the Browser's divider, or on the Detail View's.
    fn divider(&self, column: bool) -> Point {
        let size = self.window.size();
        let mut root = crate::view::view(self.app());
        let mut tree = widget::Tree::new(&root);
        let limits = iced::advanced::layout::Limits::new(Size::ZERO, size);
        let renderer = crate::grid::test_renderer();
        let node = root.as_widget_mut().layout(&mut tree, &renderer, &limits);
        fn strips(node: &iced::advanced::layout::Node, at: Point, out: &mut Vec<Rectangle>) {
            let bounds = node.bounds() + iced::Vector::new(at.x, at.y);
            out.push(bounds);
            for child in node.children() {
                strips(child, bounds.position(), out);
            }
        }
        let mut found = vec![];
        strips(&node, Point::ORIGIN, &mut found);
        let thick = crate::dividers::THICKNESS;
        let strip = found.iter().find(|strip| match column {
            true => strip.width == thick && strip.height > 200.0,
            false => strip.height == thick && strip.width > 200.0,
        });
        self.on_screen(*strip.unwrap()).center()
    }
}

#[test]
fn a_device_dragged_from_the_browser_lands_on_the_track_under_the_pointer() {
    for size in [SMALL, LARGE] {
        for &zoom in OFFERED {
            let engine = qtable_engine::engine::Engine::new(crate::files::new_project()).unwrap();
            let app = App::new(engine, "120.00".into(), None);
            let name = format!("browser-{}", zoom.percent());
            let mut screen = Screen::with(app, &name, size).zoomed(zoom);
            screen.window.app.chrome.browser_open = true;
            screen.window.app.sidebar.view = ColumnView::Browser;
            let track = screen.app().project().tracks[0].id;
            let devices =
                |screen: &Screen| screen.app().project().track(track).unwrap().devices.len();
            let before = devices(&screen);
            let row = screen.text("▣ Control Surface").unwrap().center();
            let over = screen
                .drop_zone("tracks", DropTarget::Column(track))
                .center();
            screen.drag(row, over);
            assert_eq!(devices(&screen), before + 1, "{zoom} in {size:?}");
        }
    }
}

#[test]
fn a_menu_opens_at_the_pointer_inside_the_window_and_its_rows_take_the_press() {
    for size in [SMALL, LARGE] {
        for &zoom in OFFERED {
            let mut screen = Screen::at("menu", size, zoom);
            // A header as far right as the window shows, where a menu has the least room.
            let tracks: Vec<_> = screen.app().project().tracks.iter().map(|t| t.id).collect();
            screen.window.picture(ANY_SCALE);
            let zones = screen.app().browser.geometry.borrow()["tracks-header"].clone();
            let (bounds, over) = *zones
                .iter()
                .rev()
                .find(|(bounds, over)| over.track().is_some() && bounds.width > 20.0)
                .unwrap();
            let at = screen.on_screen(bounds).center();
            screen.pointer(at, None);
            let right = mouse::Button::Right;
            screen.pointer(at, Some(mouse::Event::ButtonPressed(right)));
            screen.pointer(at, Some(mouse::Event::ButtonReleased(right)));
            let open = screen.app().context_menu().expect("a menu");
            assert!(near(open.at.x * zoom.factor(), at.x), "{zoom} in {size:?}");
            let row = screen.text("Duplicate").expect("a row");
            let inside = Rectangle::with_size(size);
            assert!(row.is_within(&inside), "{zoom} in {size:?}: {row:?}");
            screen.click(row.center());
            let after = &screen.app().project().tracks;
            let copied = after.iter().find(|t| !tracks.contains(&t.id));
            let copied = copied.unwrap_or_else(|| panic!("{zoom} in {size:?}: a copy"));
            let of = screen.app().project().track(over.track().unwrap()).unwrap();
            assert_eq!(copied.name, of.name, "{zoom} in {size:?}");
        }
    }
}

#[test]
fn a_value_drags_and_types_at_every_zoom() {
    use crate::drafts::DraftKey;
    let mut moved = vec![];
    for &zoom in OFFERED {
        let mut screen = Screen::at("value", LARGE, zoom);
        let tempo = |screen: &Screen| screen.app().project().tempo.bpm();
        let field = ControlId::field(View::ControlBar, DraftKey::Tempo);
        let at = screen.control(field).center();
        let before = tempo(&screen);
        // The same number of qtable's points at each zoom.
        let up = 12.0 * zoom.factor();
        screen.drag(at, Point::new(at.x, at.y - up));
        moved.push(tempo(&screen) - before);
        screen.click(screen.control(field).center());
        screen.window.type_text("93");
        let enter = iced::keyboard::key::Named::Enter;
        screen.window.key(iced::keyboard::Key::Named(enter));
        assert_eq!(tempo(&screen), 93.0, "{zoom}");
    }
    assert!(moved[0] > 0.0, "{moved:?}");
    assert!(
        moved.iter().all(|by| (by - moved[0]).abs() < 0.001),
        "{moved:?}"
    );
}

#[test]
fn lines_are_fitted_to_the_zoom_the_screen_and_the_theme_of_the_moment() {
    let mut screen = Screen::new("fitted", LARGE);
    let fitted = |screen: &mut Screen, scale: f32, zoom: Zoom| {
        let expected = Pixels::of(scale, zoom.factor());
        assert_eq!(screen.app().theme.pixels, expected, "{zoom} at {scale}");
    };
    fit(&mut screen.window.app);
    fitted(&mut screen, SCREEN_SCALE, OFFERED[1]);
    for &zoom in OFFERED {
        screen.choose(zoom);
        fitted(&mut screen, SCREEN_SCALE, zoom);
        for scale in [1.0, SCREEN_SCALE] {
            let _ = crate::update::update(&mut screen.window.app, Message::ScreenScale(scale));
            fitted(&mut screen, scale, zoom);
            for theme in ["Light", "Dark"] {
                let theme = crate::theme_setting::ThemeChoice::of_name(theme).unwrap();
                crate::theme_setting::choose(&mut screen.window.app, theme);
                fitted(&mut screen, scale, zoom);
            }
        }
    }
    assert!(!screen.app().is_dirty(), "it is no part of the set");
}
