//! What becomes of files macOS hands over. The double-click itself needs an app bundle that macOS
//! knows; these cover everything from the delegate's method on.
use super::*;
use crate::browser::presets::capture::preset;
use crate::files::{Intent, new_project};
use crate::update::update;
use iced::futures::{FutureExt, StreamExt, executor::block_on};
use iced_runtime::window::Action as Window;
use iced_runtime::{Action, task::into_stream};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::{NewDevice, Project};
use rfd::MessageDialogResult;

/// A folder of files to hand over, removed when dropped.
struct Desk(PathBuf);

impl Desk {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("qtable-handed-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    /// A set told from others by its tempo.
    fn set(&self, name: &str, tempo: f64) -> PathBuf {
        let mut engine = Engine::new(Project::default()).unwrap();
        engine.execute(Command::SetTempo(tempo)).unwrap();
        let path = self.0.join(name);
        qtable_engine::file::save(&path, engine.project()).unwrap();
        path
    }

    fn preset(&self, name: &str) -> PathBuf {
        let path = self.0.join(format!("{name}.qpreset"));
        library::write(&path, &preset(NewDevice::Surface, name)).unwrap();
        path
    }

    fn broken(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, "not a set").unwrap();
        path
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A new set, as qtable starts with, before its window is open.
fn starting() -> App {
    App::new(Engine::new(new_project()).unwrap(), "120".into(), None)
}

fn running() -> App {
    let mut app = starting();
    window_opened(&mut app);
    app
}

/// Send `message` and run what it asks for, to the end or up to a question. How many it asked.
fn send(app: &mut App, message: Message) -> usize {
    let window = iced::window::Id::unique();
    let mut asked = 0;
    let mut pending = vec![update(app, message)];
    while let Some(task) = pending.pop() {
        let Some(mut stream) = into_stream(task) else {
            continue;
        };
        while let Some(action) = block_on(stream.next()) {
            match action {
                Action::Output(message) => pending.push(update(app, message)),
                Action::Window(Window::GetLatest(reply)) => reply.send(Some(window)).unwrap(),
                Action::Window(Window::Run(..)) => {
                    // The dialog is being built on its window; nobody is here to answer it.
                    asked += 1;
                    break;
                }
                _ => {}
            }
        }
    }
    asked
}

fn hand(app: &mut App, files: &[&PathBuf]) -> usize {
    let files = files.iter().map(|file| (*file).clone()).collect();
    send(app, Message::Files(FileMessage::Handed(files)))
}

fn answer(app: &mut App, answer: MessageDialogResult) -> usize {
    let choice = FileMessage::DiscardChoice(Intent::Handed, answer);
    send(app, Message::Files(choice))
}

fn change(app: &mut App) {
    app.engine.execute(Command::SetTempo(77.0)).unwrap();
    assert!(app.is_dirty());
}

fn tempo(app: &App) -> f64 {
    app.project().tempo.bpm()
}

/// Each track's name and those of its devices.
fn tracks(app: &App) -> Vec<(String, Vec<String>)> {
    let tracks = app.project().tracks.iter();
    tracks
        .map(|track| {
            let devices = track.devices.iter().map(|device| device.name.clone());
            (track.name.clone(), devices.collect())
        })
        .collect()
}

fn on(track: &str, devices: &[&str]) -> (String, Vec<String>) {
    let devices = devices.iter().map(|name| (*name).to_owned());
    (track.to_owned(), devices.collect())
}

fn undo(app: &mut App) {
    let _ = crate::undo::update(app, crate::undo::Step::Undo);
}

#[test]
fn a_hand_over_is_one_set_and_any_presets() {
    let files = ["a.qpreset", "b.ron", "c.qtable", "d.QPRESET", "e"];
    assert_eq!(
        sort(files.map(PathBuf::from).into()),
        Batch {
            set: Some("b.ron".into()),
            already: None,
            left: vec!["c.qtable".into(), "e".into()],
            presets: vec!["a.qpreset".into(), "d.QPRESET".into()],
        }
    );
}

#[test]
fn what_arrives_before_the_app_listens_is_heard_once_and_in_order() {
    let inbox = Inbox::new();
    inbox.hand(vec!["a".into(), "b".into()]);
    inbox.hand(Vec::new());
    inbox.hand(vec!["c".into()]);
    let mut heard = Box::pin(inbox.listen());
    inbox.hand(vec!["d".into()]);
    let mut next = || match heard.next().now_or_never() {
        Some(Some(Message::Files(FileMessage::Handed(files)))) => Some(files),
        _ => None,
    };
    assert_eq!(next(), Some(vec!["a".into(), "b".into()]));
    assert_eq!(next(), Some(vec!["c".into()]));
    assert_eq!(next(), Some(vec!["d".into()]));
    assert_eq!(next(), None);
    assert!(block_on(inbox.listen().next()).is_none());
}

#[test]
fn files_wait_for_the_window() {
    let desk = Desk::new("window");
    let (first, second) = (desk.set("A.qtable", 91.0), desk.preset("Seat"));
    let mut app = starting();
    hand(&mut app, &[&first]);
    hand(&mut app, &[&second]);
    assert_eq!(app.path, None);
    assert_eq!(app.project(), &new_project());
    send(
        &mut app,
        Message::WindowOpened(iced::Size::new(1200.0, 800.0)),
    );
    assert_eq!(app.path, Some(first));
    assert_eq!(tracks(&app), [on("Track 1", &["Seat"])]);
}

#[test]
fn a_set_opens_as_from_the_dialog() {
    let desk = Desk::new("set");
    for name in ["Show.qtable", "Old.ron"] {
        let path = desk.set(name, 91.0);
        let mut app = running();
        assert_eq!(hand(&mut app, &[&path]), 0);
        assert_eq!(tempo(&app), 91.0);
        assert_eq!(app.title(), format!("qtable — {name}"));
        assert_eq!(app.status.message(), None);
        assert!(!app.file_work.loading);

        // One that can't be read says why, and changes nothing.
        assert_eq!(hand(&mut app, &[&desk.broken("Broken.qtable")]), 0);
        assert!(app.status.message().is_some());
        assert_eq!(app.path.as_ref(), Some(&path));
        assert_eq!(tempo(&app), 91.0);
        assert!(!app.file_work.loading);
    }
}

#[test]
fn unsaved_changes_are_asked_about_first() {
    let desk = Desk::new("unsaved");
    let (show, seat) = (desk.set("Show.qtable", 91.0), desk.preset("Seat"));

    // Cancel drops the whole hand-over, its presets too.
    let mut app = running();
    change(&mut app);
    let set = app.project().clone();
    assert_eq!(hand(&mut app, &[&seat, &show]), 1);
    assert_eq!(app.project(), &set);
    assert_eq!(answer(&mut app, MessageDialogResult::Cancel), 0);
    assert_eq!(app.project(), &set);
    assert!(app.is_dirty());

    assert_eq!(hand(&mut app, &[&seat, &show]), 1);
    answer(&mut app, MessageDialogResult::No);
    assert_eq!(app.path.as_ref(), Some(&show));
    assert_eq!(tracks(&app), [on("Track 1", &["Seat"])]);

    // Save writes the old set, then opens the new one.
    let old = desk.set("Old.qtable", 60.0);
    let mut app = running();
    hand(&mut app, &[&old]);
    change(&mut app);
    assert_eq!(hand(&mut app, &[&show]), 1);
    answer(&mut app, MessageDialogResult::Yes);
    assert_eq!(app.path, Some(show));
    let saved = qtable_engine::file::load(&old).unwrap();
    assert_eq!(saved.tempo.bpm(), 77.0);
}

#[test]
fn what_is_typed_in_a_field_counts_as_a_change() {
    let desk = Desk::new("typed");
    let mut app = running();
    let _ = update(&mut app, Message::TempoChanged("93".into()));
    assert!(!app.is_dirty());
    assert_eq!(hand(&mut app, &[&desk.set("Show.qtable", 91.0)]), 1);
    assert_eq!(tempo(&app), 93.0);
}

#[test]
fn a_preset_takes_the_empty_track_of_an_untouched_new_set() {
    let desk = Desk::new("untouched");
    let mut app = running();
    assert_eq!(hand(&mut app, &[&desk.preset("Seat")]), 0);
    assert_eq!(tracks(&app), [on("Track", &["Seat"])]);
    assert_eq!(app.path, None);
    assert_eq!(
        app.status.message(),
        Some("Loaded Seat on Track: 2 entries, sending to bopOS (127.0.0.1:9001)")
    );
    undo(&mut app);
    assert_eq!(app.project(), &new_project());
    assert!(!app.is_dirty());
}

#[test]
fn a_preset_gets_a_track_of_its_own_beside_work_with_no_question() {
    let desk = Desk::new("beside");
    let mut app = running();
    change(&mut app);
    let set = app.project().clone();
    assert_eq!(hand(&mut app, &[&desk.preset("Seat")]), 0);
    assert_eq!(tracks(&app), [on("Track", &[]), on("Track 2", &["Seat"])]);
    let added = &app.project().tracks[1];
    assert_eq!(app.selection.tracks, [added.id]);
    assert_eq!(app.selection.devices, [added.devices[0].id]);
    // One undo takes back the track, the device and the Output it added.
    undo(&mut app);
    assert_eq!(app.project(), &set);
}

/// The preset's values stay where they are, as on a load from the Browser: the track, its undo and its redo send
/// nothing, stopped or playing.
#[test]
fn a_preset_on_a_track_of_its_own_sends_nothing_nor_its_undo_and_redo() {
    use std::time::Duration;
    for playing in [false, true] {
        // Every message of this test goes to a socket of its own, Main's too.
        let to = qtable_test_support::TestReceiver::bind().unwrap();
        let mut set = new_project();
        set.main.output.as_mut().unwrap().destination.port = to.addr().port();
        let mut app = App::new(Engine::new(set).unwrap(), "120".into(), None);
        window_opened(&mut app);
        change(&mut app);
        if playing {
            app.engine.execute(Command::Play).unwrap();
        }
        let mut seat = preset(NewDevice::Surface, "Seat");
        seat.outputs[0].output.destination.port = to.addr().port();
        let desk = Desk::new(if playing {
            "silent-play"
        } else {
            "silent-stop"
        });
        let path = desk.0.join("Seat.qpreset");
        library::write(&path, &seat).unwrap();
        let silent = |after: &str| {
            let heard = to.wait_for_messages(1, Duration::from_millis(250));
            assert!(heard.is_err(), "{after}, playing {playing}: {heard:?}");
        };
        hand(&mut app, &[&path]);
        assert_eq!(tracks(&app)[1], on("Track 2", &["Seat"]));
        silent("the load");
        undo(&mut app);
        let undone = app.status.message().map(str::to_owned);
        assert_eq!(tracks(&app), [on("Track", &[])]);
        silent("the undo");
        let _ = crate::undo::update(&mut app, crate::undo::Step::Redo);
        assert_eq!(tracks(&app)[1], on("Track 2", &["Seat"]));
        silent("the redo");
        assert_eq!(undone.as_deref(), Some("Undo: Load Preset"));
    }
}

#[test]
fn several_presets_get_a_track_each_and_a_bad_one_changes_nothing() {
    let desk = Desk::new("several");
    let mut app = running();
    let (seat, desk_lamp) = (desk.preset("Seat"), desk.preset("Lamp"));
    hand(&mut app, &[&seat, &desk.broken("Bad.qpreset"), &desk_lamp]);
    let both = [on("Track", &["Seat"]), on("Track 2", &["Lamp"])];
    assert_eq!(tracks(&app), both);
    let said = app.status.message().unwrap().to_owned();
    assert!(said.starts_with("Can't load Bad: "), "{said}");
    assert!(
        said.ends_with("; Loaded Seat, Lamp, each on a track of its own"),
        "{said}"
    );
    undo(&mut app);
    assert_eq!(tracks(&app), both[..1]);

    // Alone, it leaves the set as it was.
    let set = app.project().clone();
    hand(&mut app, &[&desk.0.join("Bad.qpreset")]);
    assert_eq!(app.project(), &set);
    assert!(
        app.status
            .message()
            .unwrap()
            .starts_with("Can't load Bad: ")
    );
}

/// A refused device leaves no empty track, and no step.
#[test]
fn a_preset_the_set_refuses_adds_no_track() {
    let mut app = running();
    let mut bad = preset(NewDevice::Surface, "Seat");
    bad.outputs[0].output.destination.host.clear();
    let set = app.project().clone();
    let refused = presets::put(&mut app, "Seat", &bad, Onto::NewTrack);
    assert!(refused.unwrap_err().starts_with("Can't load Seat: "));
    assert_eq!(app.project(), &set);
    assert!(!app.engine.can_undo());
}

#[test]
fn of_several_sets_the_first_opens_and_the_rest_are_named() {
    let desk = Desk::new("sets");
    let files = [
        desk.set("A.qtable", 91.0),
        desk.set("B.qtable", 92.0),
        desk.set("C.ron", 93.0),
    ];
    let mut app = running();
    hand(&mut app, &files.each_ref());
    assert_eq!(app.path.as_ref(), Some(&files[0]));
    assert_eq!(
        app.status.message(),
        Some("Opened A, and not B, C: one set is open at a time")
    );

    // A set that can't be read takes the rest of its hand-over with it.
    let (bad, seat) = (desk.broken("Bad.qtable"), desk.preset("Seat"));
    hand(&mut app, &[&bad, &seat]);
    assert_eq!(app.path.as_ref(), Some(&files[0]));
    assert!(tracks(&app).is_empty());
    let said = app.status.message().unwrap();
    assert!(said.ends_with("; nothing else was opened"), "{said}");
}

/// A double-click on the open set is how people come back to it: it stays as it is, playing, with its undo
/// history and its unsaved changes, and nothing is asked. What came with it is still dealt with.
#[test]
fn the_set_that_is_open_stays_as_it_is() {
    let desk = Desk::new("open-already");
    let (show, other) = (
        desk.set("Show.qtable", 91.0),
        desk.set("Other.qtable", 92.0),
    );
    let mut app = running();
    hand(&mut app, &[&show]);
    let generation = app.project_generation;
    app.engine.execute(Command::Play).unwrap();
    // The same file by another path: through a link to its folder.
    let link = desk.0.join("link");
    std::os::unix::fs::symlink(&desk.0, &link).unwrap();
    for (path, unsaved) in [(&show, false), (&link.join("Show.qtable"), true)] {
        if unsaved {
            change(&mut app);
        }
        let set = app.project().clone();
        assert_eq!(hand(&mut app, &[path]), 0, "no question");
        assert_eq!(app.project(), &set);
        assert_eq!(app.project_generation, generation, "not loaded again");
        assert_eq!(app.is_dirty(), unsaved);
        assert_eq!(app.engine.can_undo(), unsaved);
        assert_eq!(app.path.as_ref(), Some(&show));
        assert_eq!(app.status.message(), Some("Show is already open"));
    }

    hand(&mut app, &[&show, &other, &desk.preset("Seat")]);
    assert_eq!(tempo(&app), 77.0);
    assert_eq!(tracks(&app).last(), Some(&on("Track 1", &["Seat"])));
    assert_eq!(
        app.status.message(),
        Some(
            "Show is already open, and not Other: one set is open at a time; \
             Loaded Seat on Track 1: 2 entries, sending to bopOS (127.0.0.1:9001)"
        )
    );
    // Another set, or a copy of this one, opens as ever.
    let copy = desk.0.join("Copy.qtable");
    std::fs::copy(&show, &copy).unwrap();
    assert_eq!(
        hand(&mut app, &[&copy]),
        1,
        "unsaved changes are asked about"
    );
    answer(&mut app, MessageDialogResult::No);
    assert_eq!(app.path.as_ref(), Some(&copy));
}

#[test]
fn files_wait_for_a_question_a_dialog_and_an_open_under_way() {
    let desk = Desk::new("waits");
    let (a, b) = (desk.set("A.qtable", 91.0), desk.set("B.qtable", 92.0));
    let mut app = running();
    change(&mut app);
    assert_eq!(hand(&mut app, &[&a]), 1);
    let set = app.project().clone();
    assert_eq!(hand(&mut app, &[&desk.preset("Seat")]), 0);
    assert_eq!(app.project(), &set, "the preset waits for the answer");
    answer(&mut app, MessageDialogResult::No);
    assert_eq!(app.path.as_ref(), Some(&a));
    assert_eq!(
        tracks(&app),
        [on("Track 1", &["Seat"])],
        "A, then its preset"
    );

    let mut app = running();
    hand(&mut app, &[&b]);
    app.file_work.panel = true;
    hand(&mut app, &[&a]);
    assert_eq!(app.path.as_ref(), Some(&b));
    send(&mut app, Message::Files(FileMessage::OpenPicked(None)));
    assert_eq!(app.path.as_ref(), Some(&a));

    let opening = update(
        &mut app,
        Message::Files(FileMessage::OpenPicked(Some(a.clone()))),
    );
    hand(&mut app, &[&b]);
    assert_eq!(app.path.as_ref(), Some(&a), "B waits for the dialog's set");
    let set = read_set(a);
    drop(opening);
    send(&mut app, Message::Files(FileMessage::ProjectLoaded(set)));
    assert_eq!(app.path, Some(b));
}

/// The method reaches a delegate class as AppKit would call it. A debug build checks the
/// signature given to the runtime against the call.
#[cfg(target_os = "macos")]
#[test]
fn a_delegate_class_gains_the_method_and_it_fills_the_inbox() {
    use objc2::rc::Retained;
    use objc2::runtime::{ClassBuilder, NSObject};
    use objc2::{ClassType, msg_send, msg_send_id, sel};
    use objc2_foundation::{NSArray, NSString, NSURL};

    let class = ClassBuilder::new("QtableHandedTestDelegate", NSObject::class())
        .expect("a new class")
        .register();
    assert!(class.instance_method(sel!(application:openURLs:)).is_none());
    assert!(super::appkit::add_to(class));
    assert!(!super::appkit::add_to(class));
    // SAFETY: plain constructors, given valid strings.
    let urls = unsafe {
        NSArray::from_vec(vec![
            NSURL::fileURLWithPath(&NSString::from_str("/tmp/Show 1 – 日本.qtable")),
            NSURL::URLWithString(&NSString::from_str("https://example.com/a.qtable")).unwrap(),
            NSURL::fileURLWithPath(&NSString::from_str("/tmp/Seat.qpreset")),
        ])
    };
    // SAFETY: a plain NSObject subclass, made with `new`; the method takes two objects.
    unsafe {
        let delegate: Retained<NSObject> = msg_send_id![class, new];
        let _: () = msg_send![&*delegate, application: &*delegate, openURLs: &*urls];
    }
    let Some(Message::Files(FileMessage::Handed(files))) = block_on(INBOX.listen().next()) else {
        panic!("nothing arrived");
    };
    assert_eq!(
        files,
        [
            PathBuf::from("/tmp/Show 1 – 日本.qtable"),
            "/tmp/Seat.qpreset".into()
        ]
    );
}
