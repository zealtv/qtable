//! The Scripts section, over a library folder each test makes for itself.
use super::*;
use crate::browser::receivers::tests::{app_with, drive, track};
use crate::browser::tests::{placed_texts, rendered_texts};
use crate::browser::{Action as BrowserAction, Drag};
use crate::inspector::lane_view::EditorTab;
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::{Point, Rectangle, Size};
use std::fs;
use std::time::Duration;

mod library;
mod load;
pub(crate) mod pictures;
mod playing;
mod save;
mod window;

const BEAT: &str = "x... x... /kick 1";
/// It reads two controls that a new track hasn't got.
const WANTS: &str = "control busy 70 0..100\ncontrol tone 0.5\nx... /kick {surface.busy}";

/// A library folder that isn't there yet, removed when dropped.
pub(crate) struct Shelf(pub(crate) PathBuf);

impl Shelf {
    pub(crate) fn new(name: &str) -> Self {
        // Pictures are drawn on several threads, each with a library called the same.
        static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = format!("qtable-scripts-{name}-{}-{made}", std::process::id());
        let path = std::env::temp_dir().join(path);
        let _ = fs::remove_dir_all(&path);
        Self(path)
    }

    /// Writes `held` to the script at `below`, `Drums/Kick`.
    pub(crate) fn put(&self, below: &str, held: impl AsRef<[u8]>) -> PathBuf {
        let path = qtable_engine::library::scripts::folder(&self.0);
        let path = path.join(format!("{below}.qscript"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, held).unwrap();
        path
    }
}

impl Drop for Shelf {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn place(below: &str) -> Place {
    Place(below.split('/').map(str::to_owned).collect())
}

pub(crate) fn script(below: &str) -> Item {
    Item::Script(place(below))
}

fn folder(below: &str) -> Item {
    Item::ScriptFolder(place(below))
}

fn send(app: &mut App, message: Message) {
    let task = crate::update::update(app, message);
    drive(app, task, true);
}

fn browser(app: &mut App, action: BrowserAction) {
    send(app, Message::Browser(action));
}

fn key(app: &mut App, named: Named) {
    send(
        app,
        Message::KeyPressed {
            key: Key::Named(named),
            modifiers: Modifiers::NONE,
            repeat: false,
            ignored: true,
        },
    );
}

fn edit(app: &mut App, edit: ProjectEdit) {
    crate::gesture_steps::boundary(app);
    assert!(crate::edit_actions::run_edit(app, Command::Edit(edit)));
    send(app, Message::Tick);
}

/// An app on `tracks`, each of three slots, with its Browser open on the library at `shelf`.
fn open(shelf: &Shelf, tracks: &[&str]) -> App {
    let mut app = app_with(tracks);
    for at in app.project().scenes.len()..3 {
        let name = String::new();
        edit(&mut app, ProjectEdit::AddScene { at, name });
    }
    app.presets.use_folder(Some(shelf.0.clone()));
    send(
        &mut app,
        Message::ToggleRegion(crate::chrome::Region::Browser),
    );
    app.focus = crate::focus::Focus::Browser;
    app
}

/// A clip called `name` in a slot, holding `script`.
fn clip(app: &mut App, (track, slot): (TrackId, usize), name: &str, script: &str) -> ClipId {
    edit(
        app,
        ProjectEdit::CreateScriptClip {
            track,
            slot,
            name: name.into(),
            script: script.into(),
        },
    );
    app.project().clip(track, slot).unwrap().id
}

/// Shows a clip's Script tab and types `text` over what is there.
fn type_over(app: &mut App, clip: ClipId, text: &str) {
    use crate::script_tab::Action;
    let (track, slot, _) = script_tab::clip_of(app.project(), clip).unwrap();
    script_tab::show(app, track, slot);
    send(app, Message::Tick);
    for action in [Action::SelectAll, Action::Pasted(Some(text.into()))] {
        let message = crate::inspector::Message::Script(clip, action);
        send(app, Message::Inspector(message));
    }
    assert!(script_tab::holds_edit(app, clip));
}

fn typed(app: &App, clip: ClipId) -> String {
    app.scripts.page(clip).expect("a page").text.text()
}

fn held(app: &App, (track, slot): (TrackId, usize)) -> Option<(&str, &str)> {
    let clip = app.project().clip(track, slot)?;
    Some((&clip.name, &clip.script))
}

fn undo(app: &mut App, step: crate::undo::Step) {
    let _ = crate::undo::update(app, step);
    send(app, Message::Tick);
}

fn slot((track, slot): (TrackId, usize)) -> DropTarget {
    DropTarget::Slot { track, slot }
}

/// Holds `item` over a zone that is `target`, as the drag then stands.
fn drag_over(app: &mut App, item: Item, target: DropTarget) -> &Drag {
    app.cursor = Point::ORIGIN;
    app.browser.last_press = None;
    browser(app, BrowserAction::Press(item));
    let zone = Rectangle::new(Point::new(400.0, 100.0), Size::new(100.0, 100.0));
    let mut geometry = app.browser.geometry.borrow_mut();
    geometry.clear();
    geometry.insert("test", vec![(zone, target)]);
    drop(geometry);
    send(app, Message::CursorMoved(zone.center()));
    app.device_drag.as_ref().expect("it is held")
}

fn drop_on(app: &mut App, item: Item, target: DropTarget) {
    drag_over(app, item, target);
    browser(app, BrowserAction::Release);
}

/// Lets go of `item` over `target`, and holds back the task that reads its file.
fn drop_held(app: &mut App, item: Item, target: DropTarget) -> Task<Message> {
    drag_over(app, item, target);
    crate::update::update(app, Message::Browser(BrowserAction::Release))
}

fn status(app: &App) -> &str {
    app.status.message().unwrap_or_default()
}
