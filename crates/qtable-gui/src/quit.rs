//! Quitting on macOS by ⌘Q, the app menu's Quit or the Dock icon's Quit asks about unsaved
//! changes, as the window's red button does.
//!
//! Those three, and macOS itself at log out, restart and shut down, tell the application to
//! `terminate:`. AppKit then asks the application delegate's `applicationShouldTerminate:`, and
//! ends the process at once if the delegate has no such method. winit 0.30's delegate has none, and
//! winit must keep its own delegate, so [`install_once`] adds the method to that delegate's class.
//!
//! The method answers from [`GATE`], which `update` keeps current through [`publish`]:
//!
//! - Nothing would be lost: quit now. A log out or shut down goes on.
//! - Something would be lost: don't quit, and send the app `FileMessage::QuitRequested`, which goes
//!   on to the red button's own question. macOS takes that answer at log out or shut down too: it
//!   calls the log out off and says that qtable interrupted it, so nothing waits on qtable. After
//!   answering, the user logs out again. AppKit's other answer, "later", would hold the log out
//!   open until every path through the question and the save had replied, and one missed reply
//!   would hang it.
//!
//! Other platforms close the app by its window alone; there nobody calls [`Gate::answer`].
use crate::app::App;
use crate::messages::{FileMessage, Message};
use iced::Subscription;
use iced::futures::Stream;
use iced::futures::channel::mpsc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static GATE: Gate = Gate::new();

/// What the delegate's method needs to answer without reaching the app.
struct Gate {
    /// Quitting now would lose something.
    held: AtomicBool,
    /// Where a refused quit goes. Empty until the app listens.
    refused: OnceLock<mpsc::UnboundedSender<Message>>,
}

impl Gate {
    const fn new() -> Self {
        Self {
            held: AtomicBool::new(false),
            refused: OnceLock::new(),
        }
    }

    /// Whether to quit now. If not, the app has been told. With nobody listening it says yes:
    /// refusing would leave an app that can't be quit.
    #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
    fn answer(&self) -> bool {
        let told = || {
            self.refused.get().is_some_and(|app| {
                app.unbounded_send(Message::Files(FileMessage::QuitRequested))
                    .is_ok()
            })
        };
        !(self.held.load(Ordering::Relaxed) && told())
    }

    fn listen(&self) -> impl Stream<Item = Message> + use<> {
        let (sender, receiver) = mpsc::unbounded();
        // The app subscribes once; a second listener would hear nothing.
        let _ = self.refused.set(sender);
        receiver
    }
}

/// Keep the answer current. `update` calls it after every message, so an edit counts before the
/// next key press can quit.
pub(crate) fn publish(app: &App) {
    GATE.held
        .store(crate::files::quit_would_lose(app), Ordering::Relaxed);
}

/// Quits that were refused, as messages.
pub(crate) fn requests() -> Subscription<Message> {
    Subscription::run(|| GATE.listen())
}

/// Have AppKit ask before it quits. Like the Dock icon, it waits for the first timer tick: by then
/// winit's delegate is in place.
pub(crate) fn install_once() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(appkit::install);
}

/// Show the app, hidden or behind others, so its question is seen: the Dock can quit an app that
/// isn't in front.
pub(crate) fn bring_forward() {
    appkit::bring_forward();
}

#[cfg(not(target_os = "macos"))]
mod appkit {
    pub(super) fn install() {}
    pub(super) fn bring_forward() {}
}

#[cfg(target_os = "macos")]
mod appkit {
    use objc2::encode::Encode;
    use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
    use objc2::{ffi, msg_send, sel};
    use objc2_app_kit::{NSApplication, NSApplicationTerminateReply as Reply};
    use objc2_foundation::MainThreadMarker;
    use std::ffi::CString;

    type ShouldTerminate = extern "C" fn(&AnyObject, Sel, &AnyObject) -> Reply;

    /// The delegate's `applicationShouldTerminate:`. AppKit calls it, so no panic may leave it: one
    /// is caught, and counts as "quit", which is what happened without this method.
    extern "C" fn should_terminate(_delegate: &AnyObject, _: Sel, _app: &AnyObject) -> Reply {
        if std::panic::catch_unwind(|| super::GATE.answer()).unwrap_or(true) {
            Reply::NSTerminateNow
        } else {
            Reply::NSTerminateCancel
        }
    }

    pub(super) fn install() {
        let Some(main_thread) = MainThreadMarker::new() else {
            return;
        };
        let app = NSApplication::sharedApplication(main_thread);
        // SAFETY: this is the main thread, and `delegate` only reads the property. winit keeps its
        // delegate alive for as long as the app runs.
        let Some(delegate) = (unsafe { app.delegate() }) else {
            return;
        };
        // SAFETY: every object answers `class`, with a class that is never freed while it has
        // instances.
        let class: &AnyClass = unsafe { msg_send![&*delegate, class] };
        add_to(class);
    }

    /// Add the method to `class`. A class that has its own keeps it, and this returns false.
    pub(super) fn add_to(class: &AnyClass) -> bool {
        let Ok(types) = CString::new(format!("{}@:@", Reply::ENCODING)) else {
            return false;
        };
        // SAFETY: only the type changes, from one function pointer to another. The runtime calls it
        // back with the signature that `types` gives, which is `ShouldTerminate`'s.
        let method = unsafe { std::mem::transmute::<ShouldTerminate, Imp>(should_terminate) };
        let class: *const AnyClass = class;
        // SAFETY: `class` is a registered class, and the runtime takes a lock of its own to add a
        // method to one. `method` matches `types`, uses neither argument and lives as long as the
        // process. The runtime copies `types`. Adding never replaces a method.
        let added = unsafe {
            ffi::class_addMethod(
                class.cast_mut().cast(),
                sel!(applicationShouldTerminate:).as_ptr(),
                Some(method),
                types.as_ptr(),
            )
        };
        // The raw type differs between Intel and Apple silicon.
        Bool::from_raw(added).as_bool()
    }

    pub(super) fn bring_forward() {
        let Some(main_thread) = MainThreadMarker::new() else {
            return;
        };
        let app = NSApplication::sharedApplication(main_thread);
        // SAFETY: this is the main thread, and `unhide:` takes any sender, nil included.
        unsafe { app.unhide(None) };
        // The call winit makes for the same purpose; its successor needs macOS 14.
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

#[cfg(test)]
mod tests;
