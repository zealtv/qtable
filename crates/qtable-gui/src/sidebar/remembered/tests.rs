use super::*;
use crate::chrome::Region;
use crate::dividers::Divider;
use crate::sidebar::Action;
use iced::{Point, Size};
use qtable_engine::engine::Engine;

/// A fresh folder, removed on drop. The layout's own folder in it is not made yet.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "qtable-layout-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn file(&self) -> PathBuf {
        self.0.join("qtable/layout.ron")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The app as it boots with its layout at `path`.
fn launch(path: &Path) -> App {
    let project = crate::files::new_project();
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    let _ = start(&mut app, Some(path.into()));
    send(&mut app, Message::WindowResized(Size::new(1400.0, 900.0)));
    app
}

fn send(app: &mut App, message: Message) {
    let _ = crate::update::update(app, message);
}

fn drag(app: &mut App, view: ColumnView, by: f32) {
    send(app, Message::CursorMoved(Point::new(300.0, 300.0)));
    send(app, Message::BeginDrag(Divider::Column(view)));
    send(app, Message::CursorMoved(Point::new(300.0 + by, 300.0)));
}

#[test]
fn the_column_comes_back_as_it_was_left() {
    let folder = Folder::new("round-trip");
    let file = folder.file();
    let mut app = launch(&file);
    assert_eq!(Column::of(&app), Column::default());
    assert!(!file.exists(), "nothing to keep yet");

    send(&mut app, Message::ToggleRegion(Region::Browser));
    drag(&mut app, ColumnView::Browser, 40.0);
    let during = fs::read_to_string(&file).unwrap();
    send(&mut app, Message::CursorMoved(Point::new(350.0, 300.0)));
    assert_eq!(fs::read_to_string(&file).unwrap(), during, "mid-drag");
    send(&mut app, Message::CheckFieldFocus);
    send(
        &mut app,
        Message::Sidebar(Action::Show(ColumnView::Monitor)),
    );
    drag(&mut app, ColumnView::Monitor, 120.0);
    send(&mut app, Message::CheckFieldFocus);
    for view in [ColumnView::Modulation, ColumnView::Monitor] {
        send(&mut app, Message::Sidebar(Action::Show(view)));
        if view == ColumnView::Modulation {
            drag(&mut app, view, 80.0);
            send(&mut app, Message::CheckFieldFocus);
        }
    }
    let left = Column::of(&app);
    assert_eq!(
        left,
        Column {
            open: true,
            view: ColumnView::Monitor,
            browser_width: DEFAULT_BROWSER_WIDTH + 50.0,
            monitor_width: DEFAULT_BROWSER_WIDTH + 120.0,
            modulation_width: DEFAULT_BROWSER_WIDTH + 80.0,
        }
    );
    drop(app);

    let mut app = launch(&file);
    assert_eq!(Column::of(&app), left);
    assert!(crate::sidebar::shows(&app, ColumnView::Monitor));
    assert_eq!(app.project_revision(), launch(&file).project_revision());

    // Shut is kept too, with the view and widths it had.
    send(&mut app, Message::ToggleRegion(Region::Browser));
    drop(app);
    assert_eq!(
        Column::of(&launch(&file)),
        Column {
            open: false,
            ..left
        }
    );
}

#[test]
fn a_missing_or_damaged_file_means_the_defaults_and_is_replaced() {
    let folder = Folder::new("damaged");
    let file = folder.file();
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    for damaged in [
        &b""[..],
        b"(open: tr",
        b"\xff\xfe\x00",
        b"(open: true, view: Elsewhere)",
        b"(open: true, browser_width: NaN)",
        b"(open: true, monitor_width: inf)",
    ] {
        fs::write(&file, damaged).unwrap();
        let mut app = launch(&file);
        assert_eq!(Column::of(&app), Column::default(), "{damaged:?}");
        assert_eq!(app.status.message(), None);
        send(&mut app, Message::ToggleRegion(Region::Browser));
        assert!(Column::read(&file).open, "{damaged:?}");
    }
    // A folder where the file should be can be neither read nor replaced; the app goes on.
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    let mut app = launch(&file);
    send(&mut app, Message::ToggleRegion(Region::Browser));
    assert!(app.chrome.browser_open);
    assert_eq!(app.status.message(), None);
}

#[test]
fn a_file_from_another_build_keeps_what_both_know() {
    let folder = Folder::new("other-build");
    let file = folder.file();
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "(open: true, browser_width: 300.0, height: 12)").unwrap();
    assert_eq!(
        Column::read(&file),
        Column {
            open: true,
            browser_width: 300.0,
            ..Column::default()
        }
    );
}

#[test]
fn a_width_kept_from_a_wide_window_fits_a_narrow_one_and_is_not_lost() {
    let folder = Folder::new("narrow");
    let file = folder.file();
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "(open: true, browser_width: 900.0)").unwrap();
    let mut app = launch(&file);
    send(&mut app, Message::WindowResized(Size::new(800.0, 700.0)));
    assert!(app.dividers.browser_width() < 800.0);
    send(
        &mut app,
        Message::Sidebar(Action::Show(ColumnView::Monitor)),
    );
    assert_eq!(Column::read(&file).browser_width, 900.0);
}

#[test]
fn a_browser_open_at_launch_lists_its_presets() {
    let folder = Folder::new("presets");
    let file = folder.file();
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    for (text, scans) in [
        ("(open: true)", 1),
        ("(open: true, view: Monitor)", 0),
        ("()", 0),
    ] {
        fs::write(&file, text).unwrap();
        let project = crate::files::new_project();
        let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
        app.presets.use_folder(Some(folder.0.join("library")));
        assert_eq!(start(&mut app, Some(file.clone())).units(), scans, "{text}");
    }
}
