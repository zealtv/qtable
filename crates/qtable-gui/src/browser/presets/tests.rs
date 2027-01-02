//! The Browser's presets, over a library folder each test makes for itself.
use super::capture::preset;
use super::*;
use crate::browser::receivers::tests::{app_with, drive, track};
use crate::browser::tests::rendered_texts;
use crate::browser::{Action as BrowserAction, DropTarget, State as BrowserState};
use iced::keyboard::{Key, Modifiers, key::Named};
use qtable_engine::model::TrackId;
use std::fs;
use std::time::Duration;

/// A library folder that isn't there yet, removed when dropped.
struct Shelf(PathBuf);

impl Shelf {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("qtable-presets-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        Self(path)
    }

    fn path(&self, kind: NewDevice, below: &str) -> PathBuf {
        library::device_folder(&self.0, kind).join(below)
    }

    /// Write a preset of `holds` called `name` at `below` in the folder of `kind`.
    fn put_as(&self, kind: NewDevice, below: &str, holds: NewDevice) -> PathBuf {
        let path = self.path(kind, &format!("{below}.qpreset"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        library::write(&path, &preset(holds, &name)).unwrap();
        path
    }

    fn put(&self, kind: NewDevice, below: &str) -> PathBuf {
        self.put_as(kind, below, kind)
    }
}

impl Drop for Shelf {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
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

/// An app on `tracks` with its Browser open on the library at `shelf`.
fn open(shelf: &Shelf, tracks: &[&str]) -> App {
    let mut app = app_with(tracks);
    app.presets.use_folder(Some(shelf.0.clone()));
    send(
        &mut app,
        Message::ToggleRegion(crate::chrome::Region::Browser),
    );
    app.focus = crate::focus::Focus::Browser;
    app
}

fn place(kind: NewDevice, below: &str) -> Place {
    Place {
        kind,
        path: below.split('/').map(str::to_owned).collect(),
    }
}

fn surface(below: &str) -> Item {
    Item::Preset(place(NewDevice::Surface, below))
}

fn folder(below: &str) -> Item {
    Item::Folder(place(NewDevice::Surface, below))
}

const DEVICE: Item = Item::Device(NewDevice::Surface);

fn toggle(app: &mut App, item: Item) {
    send(app, Message::Presets(Action::Toggle(item)));
}

/// The rows from the Surface's to the next device's, as drawn, their glyphs included.
fn drawn(app: &App) -> Vec<String> {
    rendered_texts(crate::browser::content(app))
        .into_iter()
        .skip_while(|text| text != "Sources")
        .skip(1)
        .take_while(|text| !text.ends_with("Triggers"))
        .collect()
}

fn select_track(app: &mut App, name: &str) -> TrackId {
    let id = track(app, name);
    send(
        app,
        Message::Grid(crate::grid::Action::SelectTrack(id, false)),
    );
    app.focus = crate::focus::Focus::Browser;
    id
}

/// The names of the devices on a track.
fn devices(app: &App, name: &str) -> Vec<String> {
    let track = app.project().track(track(app, name)).unwrap();
    track.devices.iter().map(|d| d.name.clone()).collect()
}

/// Drag `item` from the Browser and let go over `target`.
fn drop_on(app: &mut App, item: Item, target: DropTarget) {
    app.cursor = iced::Point::ORIGIN;
    app.browser.last_press = None;
    browser(app, BrowserAction::Press(item));
    drag_over(app, target);
    browser(app, BrowserAction::Release);
}

/// Move the pointer over a zone that is `target`.
fn drag_over(app: &mut App, target: DropTarget) {
    app.browser.geometry.borrow_mut().insert(
        "test",
        vec![(
            iced::Rectangle::new(
                iced::Point::new(100.0, 100.0),
                iced::Size::new(100.0, 100.0),
            ),
            target,
        )],
    );
    send(app, Message::CursorMoved(iced::Point::new(120.0, 120.0)));
}

/// Let go of `item` over `target`, and hold back the task that reads its file.
fn drop_held(app: &mut App, item: Item, target: DropTarget) -> Task<Message> {
    app.cursor = iced::Point::ORIGIN;
    app.browser.last_press = None;
    browser(app, BrowserAction::Press(item));
    drag_over(app, target);
    crate::update::update(app, Message::Browser(BrowserAction::Release))
}

/// Rest the pointer on a row with the Info View open. The task is the one that reads its file.
fn point(app: &mut App, item: &Item) -> Task<Message> {
    app.chrome.info_open = true;
    let hover = crate::info::Hover::Enter(
        crate::control::help::Source::new(),
        Id::Preset,
        about_row(item),
    );
    crate::update::update(app, Message::Info(hover))
}

fn about_row(item: &Item) -> Option<Subject> {
    match item {
        Item::Preset(place) => Some(Subject::Preset(place.clone())),
        Item::Folder(place) => Some(Subject::PresetFolder(place.clone())),
        _ => None,
    }
}

/// What the Info View says of a row the pointer rests on, once its file has been read.
fn info(app: &mut App, item: &Item) -> Vec<String> {
    let task = point(app, item);
    drive(app, task, true);
    told(app, item)
}

fn told(app: &App, item: &Item) -> Vec<String> {
    info_lines(&app.presets, &about_row(item).unwrap())
        .into_iter()
        .map(|(line, _)| line)
        .collect()
}

#[test]
fn the_rows_are_what_the_disk_holds_folders_first() {
    let shelf = Shelf::new("rows");
    shelf.put(NewDevice::Surface, "Lighting desk");
    shelf.put(NewDevice::Surface, "bopOS/Seat");
    shelf.put(NewDevice::Surface, "bopOS/Group");
    fs::create_dir_all(shelf.path(NewDevice::Surface, "Resolume")).unwrap();
    fs::write(shelf.path(NewDevice::Surface, "Show.qtable"), "a set").unwrap();
    let mut app = open(&shelf, &["A"]);

    // Closed, a device shows a ▶; one with no presets shows none.
    assert_eq!(drawn(&app), ["▶", "▣ Control Surface"]);
    let all = rendered_texts(crate::browser::content(&app));
    let triggers = all.iter().position(|text| text == "▣ Triggers").unwrap();
    assert_ne!(all[triggers - 1], "▶", "{all:?}");

    toggle(&mut app, DEVICE);
    // An empty folder shows, so there is somewhere to put things; a set doesn't.
    let closed = [
        "▼",
        "▣ Control Surface",
        "▶",
        "AbletonOSC",
        "▶",
        "bopOS",
        "▶",
        "Resolume",
        "Lighting desk",
    ];
    assert_eq!(drawn(&app), closed);
    // A double-click opens and closes a folder, and so do the arrow keys.
    let clock = crate::gesture_clock::test::Clock::new();
    for shown in [true, false] {
        clock.advance(Duration::from_secs(1));
        browser(&mut app, BrowserAction::Press(folder("bopOS")));
        assert!(app.device_drag.is_none(), "a folder holds nothing to drop");
        browser(&mut app, BrowserAction::Release);
        browser(&mut app, BrowserAction::Press(folder("bopOS")));
        browser(&mut app, BrowserAction::Release);
        assert_eq!(drawn(&app).contains(&"Seat".to_owned()), shown);
    }
    key(&mut app, Named::ArrowRight);
    assert_eq!(
        drawn(&app),
        [
            "▼",
            "▣ Control Surface",
            "▶",
            "AbletonOSC",
            "▼",
            "bopOS",
            "Group",
            "Seat",
            "▶",
            "Resolume",
            "Lighting desk"
        ]
    );
    // The arrows step through every row shown.
    key(&mut app, Named::ArrowDown);
    assert_eq!(app.browser.selected, Some(surface("bopOS/Group")));
    // Closing over the chosen row chooses the row that closed.
    toggle(&mut app, DEVICE);
    assert_eq!(app.browser.selected, Some(DEVICE));
    assert_eq!(drawn(&app), ["▶", "▣ Control Surface"]);
}

#[test]
fn a_drag_a_double_click_and_return_each_load_a_preset_as_one_edit() {
    let shelf = Shelf::new("load");
    shelf.put(NewDevice::Surface, "bopOS/Seat");
    let mut app = open(&shelf, &["A", "B"]);
    toggle(&mut app, DEVICE);
    toggle(&mut app, folder("bopOS"));
    let seat = surface("bopOS/Seat");
    let clock = crate::gesture_clock::test::Clock::new();
    let a = track(&app, "A");
    let revision = app.project_revision();
    let outputs = app.project().outputs.len();
    clock.advance(Duration::from_secs(1));
    drop_on(&mut app, seat.clone(), DropTarget::Column(a));
    assert_eq!(app.project_revision(), revision + 1, "one edit");
    assert_eq!(devices(&app, "A"), ["Seat"]);
    assert_eq!(
        app.status.message(),
        Some("Loaded bopOS › Seat on A: 2 entries, sending to bopOS (127.0.0.1:9001)")
    );
    assert_eq!(app.project().outputs.len(), outputs + 1);
    let placed = app.project().track(a).unwrap().devices[0].id;
    assert_eq!(app.selection.devices, [placed], "the Detail View shows it");
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert!(devices(&app, "A").is_empty(), "one undo takes it back");
    assert_eq!(app.project().outputs.len(), outputs);

    // On the selected track, reusing the Output the first of them added.
    select_track(&mut app, "B");
    clock.advance(Duration::from_secs(1));
    for _ in 0..2 {
        browser(&mut app, BrowserAction::Press(seat.clone()));
        browser(&mut app, BrowserAction::Release);
    }
    app.focus = crate::focus::Focus::Browser;
    key(&mut app, Named::Enter);
    assert_eq!(devices(&app, "B"), ["Seat", "Seat"]);
    assert_eq!(app.project().outputs.len(), outputs + 1, "one Output");

    // Into a gap of the chain; and the device's own row is still a blank device.
    let b = track(&app, "B");
    let first = app.project().track(b).unwrap().devices[0].id;
    clock.advance(Duration::from_secs(1));
    let gap = DropTarget::Chain {
        track: b,
        before: Some(first),
    };
    shelf.put(NewDevice::Surface, "bopOS/Group");
    send(&mut app, Message::Presets(Action::Rescan));
    drop_on(&mut app, surface("bopOS/Group"), gap);
    clock.advance(Duration::from_secs(1));
    drop_on(&mut app, DEVICE, DropTarget::Column(a));
    assert_eq!(devices(&app, "B"), ["Group", "Seat", "Seat"]);
    assert_eq!(devices(&app, "A"), ["Control Surface"]);
}

#[test]
fn a_load_that_main_already_covers_adds_no_output_and_says_main() {
    let shelf = Shelf::new("main");
    let path = shelf.put(NewDevice::Surface, "Seat");
    let mut app = open(&shelf, &["A"]);
    // bopOS where a new set's Main sends.
    let mut seat = preset(NewDevice::Surface, "Seat");
    let to = &mut seat.outputs[0].output.destination;
    *to = app.project().main.destination().unwrap().clone();
    fs::remove_file(&path).unwrap();
    library::write(&path, &seat).unwrap();
    toggle(&mut app, DEVICE);
    let (a, outputs) = (track(&app, "A"), app.project().outputs.len());
    drop_on(&mut app, surface("Seat"), DropTarget::Column(a));
    assert_eq!(app.project().outputs.len(), outputs);
    assert_eq!(
        app.status.message(),
        Some("Loaded Seat on A: 2 entries, sending to Main (127.0.0.1:9000)")
    );
}

#[test]
fn a_misplaced_or_unreadable_file_reads_dim_says_why_and_loads_nothing() {
    let shelf = Shelf::new("dim");
    shelf.put_as(NewDevice::Surface, "Drift", NewDevice::Particles);
    shelf.put(NewDevice::Surface, "Seat");
    fs::write(
        shelf.path(NewDevice::Surface, "Torn.qpreset"),
        "(version: 33",
    )
    .unwrap();
    let mut app = open(&shelf, &["A"]);
    toggle(&mut app, DEVICE);
    let revision = app.project_revision();
    let clock = crate::gesture_clock::test::Clock::new();
    let a = select_track(&mut app, "A");
    for (name, why) in [
        (
            "Drift",
            "it holds a Particles device, so it belongs in the Particles folder",
        ),
        ("Torn", "invalid project RON"),
    ] {
        let at = place(NewDevice::Surface, name);
        assert!(app.presets.known(&at).is_none(), "listed, not read yet");
        clock.advance(Duration::from_secs(1));
        drop_on(&mut app, surface(name), DropTarget::Column(a));
        assert!(matches!(app.presets.known(&at), Some(Err(_))), "{name} dim");
        let said = app.status.message().unwrap();
        assert!(said.starts_with(&format!("Can't load {name}: ")), "{said}");
        assert!(said.contains(why), "{said}");
        assert_eq!(app.status.severity(), Severity::Error);
        let lines = info(&mut app, &surface(name));
        assert!(lines[0].contains(why), "{lines:?}");
        assert_eq!(
            lines[1],
            format!("In your library: Presets/Control Surface/{name}.qpreset")
        );
    }
    // Choosing a row reads it too, so a bad one is dim before anyone drags it.
    fs::write(shelf.path(NewDevice::Surface, "Torn too.qpreset"), "(").unwrap();
    send(&mut app, Message::Presets(Action::Rescan));
    clock.advance(Duration::from_secs(1));
    browser(&mut app, BrowserAction::Press(surface("Torn too")));
    let torn = place(NewDevice::Surface, "Torn too");
    assert!(matches!(app.presets.known(&torn), Some(Err(_))));
    browser(&mut app, BrowserAction::Release);
    assert_eq!(app.project_revision(), revision, "nothing loaded");
}

#[test]
fn the_tree_is_listed_again_when_the_browser_opens_and_when_the_window_comes_forward() {
    let shelf = Shelf::new("rescan");
    let seat = shelf.put(NewDevice::Surface, "Seat");
    let mut app = open(&shelf, &["A"]);
    toggle(&mut app, DEVICE);
    let names = |app: &App| {
        (app.presets.rows(NewDevice::Surface).iter())
            .map(|item| match item {
                Item::Folder(place) | Item::Preset(place) => place.label(),
                _ => unreachable!(),
            })
            // The folders that ship are always there.
            .filter(|label| !["AbletonOSC", "Resolume"].contains(&label.as_str()))
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&app), ["Seat"]);
    shelf.put(NewDevice::Surface, "Group");
    let forward = |app: &mut App| {
        let focused = iced::Event::Window(iced::window::Event::Focused);
        let message = crate::window_event(focused, iced::event::Status::Ignored);
        send(
            app,
            message.expect("the window coming forward asks for a scan"),
        );
    };
    forward(&mut app);
    assert_eq!(names(&app), ["Group", "Seat"]);

    // Closed, it lists nothing; opened again, it is current.
    let region = Message::ToggleRegion(crate::chrome::Region::Browser);
    send(&mut app, region.clone());
    fs::remove_file(shelf.path(NewDevice::Surface, "Group.qpreset")).unwrap();
    forward(&mut app);
    assert_eq!(names(&app), ["Group", "Seat"]);
    send(&mut app, region);
    assert_eq!(names(&app), ["Seat"]);

    // A file changed on disk is read again.
    let at = place(NewDevice::Surface, "Seat");
    browser(&mut app, BrowserAction::Press(surface("Seat")));
    browser(&mut app, BrowserAction::Cancel);
    assert!(app.presets.known(&at).unwrap().is_ok());
    fs::write(&seat, "torn").unwrap();
    forward(&mut app);
    assert!(app.presets.known(&at).unwrap().is_err());

    // A preset that goes leaves its device chosen, and an answer to an older scan is dropped.
    browser(&mut app, BrowserAction::Press(surface("Seat")));
    assert!(app.device_drag.is_some());
    let old = app.presets.library.clone();
    fs::remove_file(&seat).unwrap();
    forward(&mut app);
    assert_eq!(app.browser.selected, Some(DEVICE));
    assert!(app.device_drag.is_none(), "nothing left in the hand");
    let serial = app.presets.serial - 1;
    send(
        &mut app,
        Message::Presets(Action::Scanned(serial, old, Changed::default())),
    );
    assert!(names(&app).is_empty());
}

#[test]
fn a_load_places_what_the_file_holds_now() {
    let shelf = Shelf::new("fresh");
    let path = shelf.put(NewDevice::Surface, "Seat");
    let mut app = open(&shelf, &["A"]);
    toggle(&mut app, DEVICE);
    info(&mut app, &surface("Seat"));
    library::write(&path, &preset(NewDevice::Surface, "Newer seat")).unwrap();
    let a = track(&app, "A");
    drop_on(&mut app, surface("Seat"), DropTarget::Column(a));
    assert_eq!(devices(&app, "A"), ["Newer seat"]);
}

/// Every step's task is held back, as a slow disk would hold it: what the app knows then is what
/// it learnt without one.
#[test]
fn no_preset_file_is_read_until_a_task_reads_it() {
    let shelf = Shelf::new("slow");
    let torn = shelf.path(NewDevice::Surface, "Torn.qpreset");
    fs::create_dir_all(torn.parent().unwrap()).unwrap();
    fs::write(&torn, "(version: 33").unwrap();
    let mut app = open(&shelf, &["A"]);
    toggle(&mut app, DEVICE);
    let a = track(&app, "A");
    let (item, at) = (surface("Torn"), place(NewDevice::Surface, "Torn"));
    let mut waiting = vec![point(&mut app, &item)];
    let place_only = ["In your library: Presets/Control Surface/Torn.qpreset"];
    assert_eq!(told(&app, &item), place_only, "nothing wrong yet");
    let press = Message::Browser(BrowserAction::Press(item.clone()));
    waiting.push(crate::update::update(&mut app, press));
    drag_over(&mut app, DropTarget::Column(a));
    let refused = |app: &App| app.device_drag.as_ref().unwrap().refused.clone();
    assert_eq!(refused(&app), None);
    assert!(drawn(&app).contains(&"Torn".to_owned()));
    assert!(app.presets.known(&at).is_none());
    // The file comes while the drag is held still: it says why at once.
    for task in waiting {
        drive(&mut app, task, true);
    }
    assert!(matches!(app.presets.known(&at), Some(Err(_))));
    let said = refused(&app).unwrap();
    assert!(said.starts_with("Can't load Torn: "), "{said}");
    browser(&mut app, BrowserAction::Cancel);

    // Return reads it again, though it was refused when last read; and that too is a task.
    library::write(&torn, &preset(NewDevice::Surface, "Mended")).unwrap();
    select_track(&mut app, "A");
    app.browser.selected = Some(item.clone());
    let load = crate::update::update(&mut app, Message::Browser(BrowserAction::Load));
    assert!(devices(&app, "A").is_empty());
    assert!(matches!(app.presets.known(&at), Some(Err(_))));
    drive(&mut app, load, true);
    assert_eq!(devices(&app, "A"), ["Mended"]);

    // A scan's answer takes its word for which files changed, and asks for the chosen one again.
    fs::write(&torn, "torn").unwrap();
    let same = app.presets.library.clone();
    let serial = app.presets.serial;
    let answer = |presets| {
        let changed = Changed {
            presets,
            ..Changed::default()
        };
        Message::Presets(Action::Scanned(serial, same.clone(), changed))
    };
    let _ = crate::update::update(&mut app, answer(Vec::new()));
    assert!(matches!(app.presets.known(&at), Some(Ok(_))));
    let was = app.presets.files.read[0].1.stamp;
    let again = crate::update::update(&mut app, answer(vec![(at.clone(), was)]));
    assert!(app.presets.known(&at).is_none());
    drive(&mut app, again, true);
    assert!(matches!(app.presets.known(&at), Some(Err(_))));
}

/// It may have been read before the change the scan is for.
#[test]
fn a_file_still_being_read_when_the_window_comes_forward_is_read_again() {
    let shelf = Shelf::new("overtaken");
    shelf.put(NewDevice::Surface, "Seat");
    let mut app = open(&shelf, &["A"]);
    let at = place(NewDevice::Surface, "Seat");
    let early = point(&mut app, &surface("Seat"));
    let scan = crate::update::update(&mut app, Message::Presets(Action::Rescan));
    drive(&mut app, early, true);
    assert!(app.presets.known(&at).is_none());
    drive(&mut app, scan, true);
    assert!(app.presets.known(&at).is_some());
}

#[test]
fn a_load_lands_once_where_it_was_dropped_or_nowhere() {
    let shelf = Shelf::new("late");
    shelf.put(NewDevice::Surface, "Seat");
    let mut app = open(&shelf, &["A", "B"]);
    toggle(&mut app, DEVICE);
    let clock = crate::gesture_clock::test::Clock::new();
    let later = || clock.advance(Duration::from_secs(1));
    let (a, b) = (track(&app, "A"), track(&app, "B"));
    // On the track it was dropped on, whatever is chosen when it comes.
    let task = drop_held(&mut app, surface("Seat"), DropTarget::Column(a));
    assert!(devices(&app, "A").is_empty(), "its file isn't read yet");
    select_track(&mut app, "B");
    // An edit meanwhile stays a step of its own.
    let rename = ProjectEdit::RenameTrack {
        track: b,
        name: "Bass".into(),
    };
    assert!(crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(rename)
    ));
    drive(&mut app, task, true);
    assert_eq!(devices(&app, "A"), ["Seat"]);
    assert!(devices(&app, "Bass").is_empty());
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert!(devices(&app, "A").is_empty());
    assert!(app.project().tracks.iter().any(|t| t.name == "Bass"));

    // Before a device that has gone, or on a track that has: nowhere, and the status bar says so.
    later();
    drop_on(&mut app, DEVICE, DropTarget::Column(a));
    let blank = app.project().track(a).unwrap().devices[0].id;
    let gap = DropTarget::Chain {
        track: a,
        before: Some(blank),
    };
    let gone = "Can't load Seat: the place it was dropped on has gone";
    for (target, removal) in [
        (
            gap,
            ProjectEdit::RemoveDevices {
                devices: vec![blank],
            },
        ),
        (
            DropTarget::Column(a),
            ProjectEdit::RemoveTracks { tracks: vec![a] },
        ),
    ] {
        later();
        let task = drop_held(&mut app, surface("Seat"), target);
        assert!(crate::edit_actions::run_edit(
            &mut app,
            Command::Edit(removal)
        ));
        let revision = app.project_revision();
        drive(&mut app, task, true);
        assert_eq!(app.project_revision(), revision, "nothing loaded");
        assert_eq!(app.status.message(), Some(gone));
    }

    // Another set has nothing of the drop, though a track of its own has the same id.
    later();
    let task = drop_held(&mut app, surface("Seat"), DropTarget::Column(b));
    let same = app.project().clone();
    assert!(crate::edit_actions::run_edit(
        &mut app,
        Command::LoadProject(same)
    ));
    app.reset_for_project();
    let revision = app.project_revision();
    drive(&mut app, task, true);
    assert_eq!(app.project_revision(), revision);
    assert!(devices(&app, "Bass").is_empty());
}

/// In the empty space a preset gets a track of its own, called what its file is, whatever kind it holds
/// and whatever is chosen when it has been read; one undo takes back the track and the Output.
#[test]
fn a_preset_dropped_in_the_empty_space_gets_a_track_with_its_name() {
    let shelf = Shelf::new("empty-space");
    shelf.put(NewDevice::Surface, "Resolume/Clip");
    shelf.put(NewDevice::Remap, "Smooth");
    let clip = surface("Resolume/Clip");
    let smooth = Item::Preset(place(NewDevice::Remap, "Smooth"));
    let clock = crate::gesture_clock::test::Clock::new();
    for (item, name, said) in [
        (clip, "Clip", "Loaded Resolume › Clip on Clip: 2 entries"),
        (smooth, "Smooth", "Loaded Smooth on Smooth"),
    ] {
        clock.advance(Duration::from_secs(1));
        let mut app = open(&shelf, &["A"]);
        let before = app.project().clone();
        let task = drop_held(&mut app, item, DropTarget::Empty);
        assert_eq!(*app.project(), before, "its file isn't read yet");
        select_track(&mut app, "A");
        drive(&mut app, task, true);
        let [_, added] = &app.project().tracks[..] else {
            panic!("one track more");
        };
        assert_eq!(added.name, name);
        assert_eq!(devices(&app, name), [name]);
        assert_eq!(app.selection.tracks, [added.id]);
        assert_eq!(app.selection.devices, [added.devices[0].id]);
        let message = app.status.message().unwrap();
        assert!(message.starts_with(said), "{message}");
        assert_eq!(app.engine.undo_label(), Some("Load Preset"));
        let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
        assert_eq!(app.project().tracks, before.tracks);
        assert_eq!(app.project().outputs, before.outputs);
    }
}

/// The one item of a row's menu: whether it is on, and what the file manager then shows.
fn show(app: &mut App, item: Item) -> Option<(PathBuf, bool)> {
    send(app, Message::Presets(Action::Menu(item.clone())));
    let Some(crate::overlay::Overlay::Context(open)) = &app.overlay else {
        panic!("no menu");
    };
    assert_eq!(open.target, MenuTarget::Preset(item.clone()));
    assert_eq!(app.browser.selected, Some(item));
    let entries = crate::context_menu::current_entries(app, open.target.clone());
    let [
        Entry::Command {
            label,
            message,
            enabled,
            info,
            ..
        },
    ] = &entries[..]
    else {
        panic!("one item: {entries:?}");
    };
    assert_eq!(*label, SHOW);
    if !enabled {
        assert_eq!(*info, Id::ShowInFinderShipped);
        return None;
    }
    let message = message.clone();
    send(app, message);
    assert!(app.overlay.is_none());
    OPENED.with_borrow_mut(Vec::pop)
}

#[test]
fn show_in_finder_makes_a_folder_only_when_asked_for_one() {
    let shelf = Shelf::new("finder");
    let mut app = open(&shelf, &["A"]);
    send(&mut app, Message::Presets(Action::Rescan));
    assert!(!shelf.0.exists(), "looking makes nothing");
    let surfaces = shelf.path(NewDevice::Surface, "");
    let shown = show(&mut app, DEVICE).unwrap();
    assert!(shown.1 && shown.0.components().eq(surfaces.components()));
    assert!(surfaces.is_dir());
    let triggers = library::device_folder(&shelf.0, NewDevice::Triggers);
    assert!(!triggers.exists(), "only the one asked for");

    let seat = shelf.put(NewDevice::Surface, "bopOS/Seat");
    send(&mut app, Message::Presets(Action::Rescan));
    assert_eq!(show(&mut app, surface("bopOS/Seat")), Some((seat, false)));
    let bopos = shelf.path(NewDevice::Surface, "bopOS");
    assert_eq!(show(&mut app, folder("bopOS")), Some((bopos, false)));

    // The header's button opens the library itself.
    send(&mut app, Message::Presets(Action::ShowLibrary));
    let opened = OPENED.with_borrow_mut(Vec::pop);
    assert_eq!(opened, Some((shelf.0.clone(), true)));
}

#[test]
fn a_shipped_preset_loads_and_has_no_file_to_show() {
    let shelf = Shelf::new("shipped");
    let mut app = open(&shelf, &["A"]);
    toggle(&mut app, DEVICE);
    let (desk, song) = (folder("AbletonOSC"), surface("AbletonOSC/Song"));
    assert_eq!(show(&mut app, desk.clone()), None);
    assert_eq!(show(&mut app, song.clone()), None);
    assert_eq!(info(&mut app, &desk), ["0 folders, 3 presets", SHIPPED]);
    let lines = info(&mut app, &song);
    assert_eq!(lines[1], "15 entries: 11 events, 4 parameters");
    let whole = "Its entries hold whole addresses, so its Target Path doesn't move them.";
    assert!(lines.iter().any(|line| line == whole), "{lines:?}");
    assert_eq!(lines.last().unwrap(), SHIPPED);
    app.close_overlay();
    let a = track(&app, "A");
    drop_on(&mut app, song, DropTarget::Column(a));
    assert_eq!(devices(&app, "A"), ["Song"]);
    crate::capture::turn_from_receivers(&mut app);

    // A file of the user's at the same place stands in for it, in the same folder.
    let own = shelf.put(NewDevice::Surface, "AbletonOSC/Song");
    send(&mut app, Message::Presets(Action::Rescan));
    assert_eq!(info(&mut app, &desk)[0], "0 folders, 3 presets");
    assert_eq!(
        show(&mut app, surface("AbletonOSC/Song")),
        Some((own, false))
    );
}

#[test]
fn the_info_view_says_what_each_kind_holds_and_where_it_is() {
    let shelf = Shelf::new("info");
    let mut app = open(&shelf, &["A"]);
    for (kind, lines) in [
        (
            NewDevice::Surface,
            vec![
                "One seat of the room: its level and a cue.",
                "2 entries: 1 event, 1 parameter",
                "Target Path: /seat/3",
            ],
        ),
        (
            NewDevice::Particles,
            vec![
                "Per point, x 0 to 10, y 0 to 8 m",
                "Update: /pt",
                "Seed 1, id offset 0: two loads make the same points under the same ids, until you \
                 change one.",
            ],
        ),
        (NewDevice::Triggers, vec!["0 rows"]),
    ] {
        shelf.put(kind, "One");
        send(&mut app, Message::Presets(Action::Rescan));
        let mut wanted: Vec<String> = lines.into_iter().map(str::to_owned).collect();
        wanted.push("Sends to bopOS (127.0.0.1:9001)".into());
        wanted.push(format!(
            "In your library: Presets/{}/One.qpreset",
            kind.name()
        ));
        assert_eq!(info(&mut app, &Item::Preset(place(kind, "One"))), wanted);
    }
}

/// Nothing a test builds names a library, so none can reach the one in Documents.
#[test]
fn an_app_has_no_library_folder_until_main_names_one() {
    let mut app = app_with(&["A"]);
    assert_eq!(app.presets.root, None);
    send(
        &mut app,
        Message::ToggleRegion(crate::chrome::Region::Browser),
    );
    send(&mut app, Message::Presets(Action::Rescan));
    assert_eq!(app.presets.serial, 0, "no scan was asked for");
    send(&mut app, Message::Presets(Action::ShowLibrary));
    assert_eq!(app.status.message(), Some(NO_LIBRARY));
    assert!(OPENED.with_borrow(Vec::is_empty));
}

#[test]
fn another_set_keeps_the_library_and_what_is_open() {
    let shelf = Shelf::new("set");
    shelf.put(NewDevice::Surface, "Seat");
    let mut app = open(&shelf, &["A"]);
    toggle(&mut app, DEVICE);
    app.reset_for_project();
    assert_eq!(app.browser.selected, BrowserState::default().selected);
    assert!(drawn(&app).contains(&"Seat".to_owned()));
}

/// The message of a device's Save Preset, if its menu has one.
fn save_item(app: &App, device: DeviceId) -> Option<Message> {
    crate::device_chain::menu_entries(app, device)
        .into_iter()
        .find_map(|entry| match entry {
            Entry::Command {
                label: "Save Preset",
                message,
                enabled,
                ..
            } => {
                assert!(enabled);
                Some(message)
            }
            _ => None,
        })
}

#[test]
fn save_preset_writes_the_device_and_shows_it_in_the_browser() {
    let shelf = Shelf::new("save");
    let mut app = app_with(&["A"]);
    app.presets.use_folder(Some(shelf.0.clone()));
    let a = track(&app, "A");
    for kind in NewDevice::ALL.iter().copied() {
        let _ = crate::browser::load(&mut app, &Item::Device(kind), DropTarget::Column(a));
    }
    let chain: Vec<_> = (app.project().track(a).unwrap().devices.iter())
        .map(|device| {
            (
                device.id,
                device.kind.default_name(),
                device.kind.has_presets(),
            )
        })
        .collect();
    assert_eq!(chain.len(), NewDevice::ALL.len());
    assert!(!app.chrome.browser_open);
    let revision = app.project_revision();
    let mut saved = 0;
    for (device, name, presets) in chain {
        let Some(message) = save_item(&app, device) else {
            assert!(!presets, "{name}");
            continue;
        };
        assert!(presets, "{name}");
        app.focus = crate::focus::Focus::Detail;
        for (shown, turn) in [(name.to_owned(), 1), (format!("{name} 2"), 2)] {
            send(&mut app, message.clone());
            assert_eq!(
                app.status.message(),
                Some(&*format!("Saved {shown} as a {name} preset")),
                "{turn}"
            );
            assert_eq!(app.status.severity(), Severity::Notice);
            let Some(Item::Preset(at)) = app.browser.selected.clone() else {
                panic!("{:?}", app.browser.selected);
            };
            assert_eq!((at.kind.name(), at.path), (name, vec![shown]));
            let chosen = app.browser.selected.clone().unwrap();
            assert!(crate::browser::rows(&app).contains(&chosen), "in sight");
            assert!(app.chrome.browser_open);
            assert_eq!(app.focus, crate::focus::Focus::Detail, "the keys stay put");
            saved += 1;
        }
    }
    assert_eq!(saved, 8, "four kinds, twice each");
    assert_eq!(app.project_revision(), revision, "the set is as it was");
}

#[test]
fn a_save_takes_the_name_being_typed_and_a_failed_one_says_why() {
    let shelf = Shelf::new("rename");
    let mut app = open(&shelf, &["A"]);
    let a = track(&app, "A");
    let _ = crate::browser::load(&mut app, &DEVICE, DropTarget::Column(a));
    let device = app.selection.devices[0];
    let chain = |action| Message::Device(crate::device_chain::Action::MenuCommand(device, action));
    send(&mut app, chain(crate::clip_shortcuts::Shortcut::Rename));
    let draft = crate::device_chain::Action::Draft("bopOS seat".into());
    send(&mut app, Message::Device(draft));
    let save = save_item(&app, device).unwrap();
    send(&mut app, save.clone());
    assert_eq!(app.browser.selected, Some(surface("bopOS seat")));
    assert_eq!(
        app.status.message(),
        Some("Saved bopOS seat as a Control Surface preset")
    );

    // A file where the library should be.
    fs::remove_dir_all(&shelf.0).unwrap();
    fs::write(&shelf.0, "in the way").unwrap();
    send(&mut app, save.clone());
    let said = app.status.message().unwrap();
    assert!(said.starts_with("Can't save bopOS seat: "), "{said}");
    assert_eq!(app.status.severity(), Severity::Error);
    fs::remove_file(&shelf.0).unwrap();

    app.presets.use_folder(None);
    send(&mut app, save);
    assert_eq!(app.status.message(), Some(NO_LIBRARY));
}
