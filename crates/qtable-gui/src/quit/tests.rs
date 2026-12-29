//! What a quit from macOS becomes. The menu, the Dock and the dialogs need a real window; these
//! cover the answer AppKit gets and what the app then does.
use super::Gate;
use crate::app::App;
use crate::files::{Intent, SaveStamp, quit_would_lose};
use crate::messages::{FileMessage, Message};
use crate::update::update;
use iced::futures::{StreamExt, executor::block_on};
use iced_runtime::window::Action as Window;
use iced_runtime::{Action, task::into_stream};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::Project;
use rfd::MessageDialogResult;
use std::sync::atomic::Ordering;

fn clean() -> App {
    let engine = Engine::new(Project::default()).expect("engine starts");
    App::new(engine, "120".into(), Some("set.qtable".into()))
}

fn changed() -> App {
    let mut app = clean();
    edit(&mut app, 100.0);
    app
}

fn edit(app: &mut App, tempo: f64) {
    app.engine.execute(Command::SetTempo(tempo)).expect("tempo");
}

#[derive(Debug, PartialEq)]
enum Seen {
    Shown,
    Asked,
    Closed,
}

/// Send `message` and answer what it asks of the window, up to the question or the end.
fn seen(app: &mut App, message: FileMessage) -> Vec<Seen> {
    let window = iced::window::Id::unique();
    let mut seen = Vec::new();
    let mut pending = vec![update(app, Message::Files(message))];
    while let Some(task) = pending.pop() {
        let Some(mut stream) = into_stream(task) else {
            continue;
        };
        while let Some(action) = block_on(stream.next()) {
            match action {
                Action::Output(message) => pending.push(update(app, message)),
                Action::Window(Window::GetLatest(reply)) => reply.send(Some(window)).unwrap(),
                Action::Window(Window::Minimize(id, false)) if id == window => {
                    seen.push(Seen::Shown);
                }
                Action::Window(Window::Close(id)) if id == window => seen.push(Seen::Closed),
                // The dialog is being built on its window; nobody is here to answer it.
                Action::Window(Window::Run(id, _)) if id == window => {
                    seen.push(Seen::Asked);
                    break;
                }
                other => panic!("unexpected action: {other:?}"),
            }
        }
    }
    seen
}

fn quit(app: &mut App) -> Vec<Seen> {
    seen(app, FileMessage::QuitRequested)
}

fn saved(app: &App, result: Result<(), &str>) -> FileMessage {
    let result = result
        .map(|()| "set.qtable".into())
        .map_err(|error| error.to_string());
    FileMessage::ProjectSaved(result, SaveStamp::capture(app), None)
}

#[test]
fn appkit_may_quit_at_once_only_while_nothing_would_be_lost() {
    let gate = Gate::new();
    let mut heard = Box::pin(gate.listen());
    assert!(gate.answer());
    gate.held.store(true, Ordering::Relaxed);
    assert!(!gate.answer());
    assert!(matches!(
        block_on(heard.next()),
        Some(Message::Files(FileMessage::QuitRequested))
    ));
    gate.held.store(false, Ordering::Relaxed);
    assert!(gate.answer());
    // The two quits that went ahead sent nothing.
    drop(gate);
    assert!(block_on(heard.next()).is_none());
}

#[test]
fn a_quit_nobody_hears_goes_ahead() {
    let gate = Gate::new();
    gate.held.store(true, Ordering::Relaxed);
    assert!(gate.answer());
    drop(gate.listen());
    assert!(gate.answer());
}

#[test]
fn changes_typing_a_question_and_a_running_save_each_hold_a_quit() {
    assert!(!quit_would_lose(&clean()));
    assert!(quit_would_lose(&changed()));

    let mut app = clean();
    let _ = update(&mut app, Message::TempoChanged("93".into()));
    assert!(!app.is_dirty());
    assert!(quit_would_lose(&app));

    let mut app = clean();
    app.file_intent_pending = true;
    assert!(quit_would_lose(&app));

    // A clean set can be written too, under another name.
    let mut app = clean();
    let _ = update(
        &mut app,
        Message::Files(FileMessage::SavePicked(Some("copy.qtable".into()), None)),
    );
    assert!(quit_would_lose(&app));
    let end = saved(&app, Ok(()));
    let _ = update(&mut app, Message::Files(end));
    assert!(!quit_would_lose(&app));
}

#[test]
fn a_quit_shows_the_window_and_asks_and_cancel_keeps_everything() {
    let mut app = changed();
    let set = app.project().clone();
    assert_eq!(quit(&mut app), [Seen::Shown, Seen::Asked]);
    assert!(app.file_intent_pending);
    // A second quit shows the question that is up, and asks no other.
    assert_eq!(quit(&mut app), [Seen::Shown]);

    let id = iced::window::Id::unique();
    let cancel = FileMessage::DiscardChoice(Intent::Close(id), MessageDialogResult::Cancel);
    assert_eq!(seen(&mut app, cancel), []);
    assert_eq!(app.project(), &set);
    assert!(app.is_dirty());
    assert_eq!(quit(&mut app), [Seen::Shown, Seen::Asked]);
}

#[test]
fn a_quit_with_nothing_left_to_save_closes_the_window() {
    assert_eq!(quit(&mut clean()), [Seen::Shown, Seen::Closed]);
}

#[test]
fn a_quit_commits_what_is_typed_in_a_field_and_asks() {
    let mut app = clean();
    let _ = update(&mut app, Message::TempoChanged("93".into()));
    assert_eq!(quit(&mut app), [Seen::Shown, Seen::Asked]);
    assert_eq!(app.project().tempo.bpm(), 93.0);
}

#[test]
fn a_quit_during_a_save_follows_it() {
    let mut app = changed();
    let _ = update(&mut app, Message::Files(FileMessage::Save));
    assert_eq!(quit(&mut app), [Seen::Shown]);
    let end = saved(&app, Ok(()));
    assert_eq!(seen(&mut app, end), [Seen::Shown, Seen::Closed]);

    // An edit made while it was written is asked about.
    let mut app = changed();
    let _ = update(&mut app, Message::Files(FileMessage::Save));
    let end = saved(&app, Ok(()));
    edit(&mut app, 90.0);
    assert_eq!(quit(&mut app), [Seen::Shown]);
    assert_eq!(seen(&mut app, end), [Seen::Shown, Seen::Asked]);

    // A save that failed keeps the app open with its error, and later saves don't quit.
    let mut app = changed();
    let _ = update(&mut app, Message::Files(FileMessage::Save));
    assert_eq!(quit(&mut app), [Seen::Shown]);
    let end = saved(&app, Err("disk full"));
    assert_eq!(seen(&mut app, end), []);
    assert_eq!(app.status.message(), Some("disk full"));
    let _ = update(&mut app, Message::Files(FileMessage::Save));
    let end = saved(&app, Ok(()));
    assert_eq!(seen(&mut app, end), []);
}

#[test]
fn a_quit_leaves_an_open_file_dialog_to_be_answered() {
    let mut app = changed();
    let _ = update(&mut app, Message::Files(FileMessage::SaveAs));
    assert_eq!(quit(&mut app), [Seen::Shown]);
    let _ = update(
        &mut app,
        Message::Files(FileMessage::SavePicked(None, None)),
    );
    assert_eq!(quit(&mut app), [Seen::Shown, Seen::Asked]);

    let mut app = changed();
    let discard = FileMessage::DiscardChoice(Intent::Open, MessageDialogResult::No);
    let _ = update(&mut app, Message::Files(discard));
    assert_eq!(quit(&mut app), [Seen::Shown]);
    let _ = update(&mut app, Message::Files(FileMessage::OpenPicked(None)));
    assert_eq!(quit(&mut app), [Seen::Shown, Seen::Asked]);
}

/// The method reaches a delegate class as AppKit would call it. A debug build checks the
/// signature given to the runtime against the call.
#[cfg(target_os = "macos")]
#[test]
fn a_delegate_class_gains_the_method_once() {
    use objc2::rc::Retained;
    use objc2::runtime::{ClassBuilder, NSObject};
    use objc2::{ClassType, msg_send, msg_send_id, sel};
    use objc2_app_kit::NSApplicationTerminateReply as Reply;

    let class = ClassBuilder::new("QtableQuitTestDelegate", NSObject::class())
        .expect("a new class")
        .register();
    let method = sel!(applicationShouldTerminate:);
    assert!(class.instance_method(method).is_none());
    assert!(super::appkit::add_to(class));
    assert!(!super::appkit::add_to(class));
    // SAFETY: a plain NSObject subclass, made with `new`; the method takes one object.
    let reply: Reply = unsafe {
        let delegate: Retained<NSObject> = msg_send_id![class, new];
        msg_send![&*delegate, applicationShouldTerminate: &*delegate]
    };
    // No app listens in a test, so the quit goes ahead.
    assert_eq!(reply, Reply::NSTerminateNow);
}
