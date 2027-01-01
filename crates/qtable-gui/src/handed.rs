//! Files macOS hands qtable: double-clicked in Finder, dropped on the Dock icon, or opened with
//! `open`.
//!
//! macOS sends them to the application delegate's `application:openURLs:`, not as arguments. winit
//! 0.30's delegate has no such method and iced passes nothing on, so [`install`] adds one to its
//! class, as `quit` does. It must be there before the event loop runs: a double-click that starts
//! qtable is delivered before the launch finishes, and is lost if nothing answers it then (seen
//! 2026-12-30). Don't add the older `application:openFiles:` too: AppKit calls that one for the
//! process's own file argument, which `main` has opened already.
//!
//! The method only puts the paths in [`INBOX`], which keeps them until the app listens. The app
//! then holds them in a [`Queue`] until its window is open and no question, file dialog or other
//! open is under way ([`next`]), and takes one hand-over at a time, in order:
//!
//! - The first set opens as one picked in the Open dialog does, after the same question about
//!   unsaved changes. One set is open at a time, so the status bar names any others.
//!   The set that is open already stays as it is, playing and with its changes: a double-click on it
//!   is how people come back to qtable.
//! - Then each preset goes on a track of its own in the set now open, each as one undo step: an
//!   untouched new set's empty track, else a new track at the end. If the set handed over with them
//!   didn't open, they don't load either.
//!
//! On other platforms a file comes as an argument, and nothing calls [`Inbox::hand`].
use crate::app::App;
use crate::browser::{landing::Onto, presets};
use crate::files::{Intent, NewSet, read_set, request_intent};
use crate::messages::{FileMessage, Message};
use crate::status::Severity;
use iced::Task;
use iced::futures::Stream;
use iced::futures::channel::mpsc;
use qtable_engine::edit::Preset;
use qtable_engine::library;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

static INBOX: LazyLock<Inbox> = LazyLock::new(Inbox::new);

/// What the delegate's method fills without reaching the app.
struct Inbox {
    arrived: mpsc::UnboundedSender<Message>,
    /// Taken by the app when it listens.
    waiting: Mutex<Option<mpsc::UnboundedReceiver<Message>>>,
}

impl Inbox {
    fn new() -> Self {
        let (arrived, waiting) = mpsc::unbounded();
        Self {
            arrived,
            waiting: Mutex::new(Some(waiting)),
        }
    }

    #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
    fn hand(&self, files: Vec<PathBuf>) {
        if !files.is_empty() {
            // It fails only once the app has gone, and the files with it.
            let _ = (self.arrived).unbounded_send(Message::Files(FileMessage::Handed(files)));
        }
    }

    /// What has arrived and what will. The app listens once; a second listener hears nothing.
    fn listen(&self) -> impl Stream<Item = Message> + use<> {
        let waiting = self.waiting.lock().ok().and_then(|mut held| held.take());
        waiting.unwrap_or_else(|| mpsc::unbounded().1)
    }
}

/// Files handed over, as messages.
pub(crate) fn requests() -> iced::Subscription<Message> {
    iced::Subscription::run(|| INBOX.listen())
}

/// Have macOS hand its files over. Call it once winit has made its event loop and before that runs:
/// iced's boot closure is the place.
pub(crate) fn install() {
    #[cfg(target_os = "macos")]
    appkit::install();
}

/// One hand-over, sorted.
#[derive(Debug, Default, PartialEq, Eq)]
struct Batch {
    set: Option<PathBuf>,
    /// The first set where it is the one open already, which stays as it is.
    already: Option<PathBuf>,
    /// The sets after the first, which don't open.
    left: Vec<PathBuf>,
    presets: Vec<PathBuf>,
}

/// Anything that isn't a preset counts as a set; reading it says if it is none.
fn sort(files: Vec<PathBuf>) -> Batch {
    let mut batch = Batch::default();
    for file in files {
        let preset = (file.extension())
            .is_some_and(|extension| extension.eq_ignore_ascii_case(library::EXTENSION));
        if preset {
            batch.presets.push(file);
        } else if batch.set.is_none() {
            batch.set = Some(file);
        } else {
            batch.left.push(file);
        }
    }
    batch
}

/// The files waiting for the app.
#[derive(Debug, Default)]
pub(crate) struct Queue {
    /// The window is open, so a question has somewhere to show.
    ready: bool,
    waiting: VecDeque<Batch>,
    /// `TakeHanded` is on its way.
    taking: bool,
    /// The hand-over being taken, while its question is up.
    current: Batch,
}

/// What a hand-over's files held.
#[derive(Debug, Clone)]
pub(crate) struct Read {
    pub(crate) set: Option<NewSet>,
    already: Option<PathBuf>,
    left: Vec<PathBuf>,
    /// Each with the name it goes by.
    presets: Vec<(String, Result<Arc<Preset>, String>)>,
}

/// The window is open: what came before it can be taken.
pub(crate) fn window_opened(app: &mut App) {
    app.handed.ready = true;
}

/// Queue what arrived, and show the window if it is minimised: macOS brings the app forward, but
/// leaves its window in the Dock.
pub(crate) fn arrived(app: &mut App, files: Vec<PathBuf>) -> Task<Message> {
    app.handed.waiting.push_back(sort(files));
    iced::window::latest().and_then(|id| iced::window::minimize(id, false))
}

fn can_take(app: &App) -> bool {
    app.handed.ready
        && !app.handed.waiting.is_empty()
        && !app.file_intent_pending
        && !app.file_work.panel
        && !app.file_work.loading
}

/// After every message: ask for the next hand-over once it can be taken. It comes as a message of
/// its own, so that what is typed in a field is committed first, as for the Open button.
pub(crate) fn next(app: &mut App) -> Option<Task<Message>> {
    if app.handed.taking || !can_take(app) {
        return None;
    }
    app.handed.taking = true;
    Some(Task::done(Message::Files(FileMessage::TakeHanded)))
}

pub(crate) fn take(app: &mut App) -> Task<Message> {
    app.handed.taking = false;
    // A question may have come up meanwhile; `next` asks again after it.
    if !can_take(app) {
        return Task::none();
    }
    let Some(mut batch) = app.handed.waiting.pop_front() else {
        return Task::none();
    };
    batch.already = batch.set.take_if(|set| is_open(app, set));
    let replaces = batch.set.is_some();
    app.handed.current = batch;
    if replaces {
        request_intent(app, Intent::Handed)
    } else {
        read(app)
    }
}

/// Whether `set` is the file of the set now open, by this path or another.
fn is_open(app: &App, set: &Path) -> bool {
    let Some(open) = &app.path else {
        return false;
    };
    let real = |path: &Path| path.canonicalize().ok();
    open == set || real(open).is_some_and(|open| Some(open) == real(set))
}

/// Read the files of the hand-over being taken, on a thread of its own.
pub(crate) fn read(app: &mut App) -> Task<Message> {
    let Batch {
        set,
        already,
        left,
        presets,
    } = std::mem::take(&mut app.handed.current);
    app.file_work.loading = true;
    Task::perform(
        async move {
            Read {
                set: set.map(read_set),
                already,
                left,
                presets: presets
                    .iter()
                    .map(|path| {
                        let held = library::read(path).map(Arc::new);
                        (name(path), held.map_err(|error| error.to_string()))
                    })
                    .collect(),
            }
        },
        |read| Message::Files(FileMessage::HandedRead(read)),
    )
}

/// What a file is called without its extension.
fn name(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or(path.as_os_str());
    stem.to_string_lossy().into_owned()
}

/// What the status bar adds for the sets that don't open, if any.
fn and_not(left: &[PathBuf]) -> String {
    if left.is_empty() {
        return String::new();
    }
    let left: Vec<_> = left.iter().map(|path| name(path)).collect();
    format!(", and not {}: one set is open at a time", left.join(", "))
}

/// Open the set, then load each preset. The last word in the status bar covers them all.
pub(crate) fn place(app: &mut App, read: Read) {
    app.file_work.loading = false;
    let Read {
        set,
        already,
        left,
        presets,
    } = read;
    let several = presets.len() > 1;
    let mut refused = Vec::new();
    let mut done = Vec::new();
    if let Some(set) = set {
        let opened = set.as_ref().map(|(path, _)| name(path)).unwrap_or_default();
        if !crate::files::open_set(app, set) {
            let why = app.status.message().unwrap_or_default().to_owned();
            if !left.is_empty() || !presets.is_empty() {
                (app.status).show_error(format!("{why}; nothing else was opened"));
            }
            return;
        }
        if !left.is_empty() {
            done.push(format!("Opened {opened}{}", and_not(&left)));
        }
    }
    if let Some(path) = already {
        done.push(format!("{} is already open{}", name(&path), and_not(&left)));
    }
    let mut loaded = Vec::new();
    for (label, held) in presets {
        let placed = match held {
            Ok(preset) => {
                let onto = match untouched(app) {
                    Some(track) => Onto::Track { track, at: None },
                    None => Onto::NewTrack,
                };
                presets::put(app, &label, &label, &preset, onto)
            }
            Err(why) => Err(format!("Can't load {label}: {why}")),
        };
        match placed {
            Ok(_) if several => loaded.push(label),
            Ok(said) => done.push(said),
            Err(why) => refused.push(why),
        }
    }
    if !loaded.is_empty() {
        done.push(format!(
            "Loaded {}, each on a track of its own",
            loaded.join(", ")
        ));
    }
    let severity = if refused.is_empty() {
        Severity::Notice
    } else {
        Severity::Error
    };
    refused.append(&mut done);
    if !refused.is_empty() {
        app.status.show(refused.join("; "), severity);
    }
}

/// The empty track of a new set nobody has changed.
fn untouched(app: &App) -> Option<qtable_engine::model::TrackId> {
    let new = app.path.is_none() && *app.project() == crate::files::new_project();
    new.then(|| app.project().tracks.first().map(|track| track.id))?
}

#[cfg(target_os = "macos")]
mod appkit {
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use objc2::sel;
    use objc2_foundation::{NSArray, NSURL};
    use std::path::PathBuf;

    type OpenUrls = extern "C" fn(&AnyObject, Sel, &AnyObject, &NSArray<NSURL>);

    /// The delegate's `application:openURLs:`. AppKit calls it, so no panic may leave it.
    extern "C" fn open_urls(
        _delegate: &AnyObject,
        _: Sel,
        _app: &AnyObject,
        urls: &NSArray<NSURL>,
    ) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            super::INBOX.hand(files(urls));
        }));
    }

    /// The paths of those that are files.
    pub(super) fn files(urls: &NSArray<NSURL>) -> Vec<PathBuf> {
        urls.iter()
            // SAFETY: both only read a URL, which never changes.
            .filter(|url| unsafe { url.isFileURL() })
            .filter_map(|url| unsafe { url.path() })
            .map(|path| PathBuf::from(path.to_string()))
            .collect()
    }

    pub(super) fn install() {
        if let Some(class) = crate::app_delegate::class() {
            add_to(class);
        }
    }

    /// Add the method to `class`. A class that has its own keeps it, and this returns false.
    pub(super) fn add_to(class: &AnyClass) -> bool {
        // SAFETY: only the type changes, from one function pointer to another. The runtime calls it
        // back with the signature given below, which is `OpenUrls`'s.
        let method = unsafe { std::mem::transmute::<OpenUrls, Imp>(open_urls) };
        // SAFETY: `v@:@@` is a method that takes two objects and returns nothing. AppKit passes an
        // array of URLs as the second.
        unsafe { crate::app_delegate::add(class, sel!(application:openURLs:), method, c"v@:@@") }
    }
}

#[cfg(test)]
mod tests;
