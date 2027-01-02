//! Dialogs and file operations: unsaved-changes prompt, open and save.
use crate::app::App;
use crate::browser::presets::Action::Rescan;
use crate::messages::{FileMessage, Message};
use iced::Task;
use qtable_engine::engine::Command;
use qtable_engine::model::{Project, Scene, SceneId, Track, TrackId};
use rfd::{AsyncFileDialog, AsyncMessageDialog, MessageButtons, MessageDialogResult};
use std::path::PathBuf;

/// Live 12's new-set shape, observed on 2026-10-11.
pub(crate) fn new_project() -> Project {
    let mut project = Project {
        scenes: (1..=8)
            .map(|id| Scene {
                id: SceneId(id),
                name: format!("Scene {id}"),
                follow_actions: Default::default(),
                tempo: None,
                time_signature: None,
            })
            .collect(),
        ..Project::default()
    };
    let colour = project.take_next_colour();
    let mut track = Track::new(TrackId(1), "Track", 8);
    track.route = qtable_engine::model::Route::single(project.main.id);
    track.colour = colour;
    project.tracks.push(track);
    project
}

/// What a set's file name ends in. The first is what a new set takes; sets saved before
/// 2026-12-22 end in `ron`, and open and save under their own names. The save dialog offers both
/// too: with `qtable` alone it would not let a set be saved over a `.ron` file.
pub(crate) const SET_EXTENSIONS: [&str; 2] = ["qtable", "ron"];

/// What a device preset's file name ends in. One opens as the set it is inside, and saves back to
/// its own file.
const PRESET_EXTENSION: &str = qtable_engine::library::EXTENSION;

/// The name the save dialog proposes.
pub(crate) const NEW_SET_NAME: &str = "Untitled.qtable";

#[derive(Clone, Copy)]
enum Pick {
    Open,
    Save,
}

type Filter = (&'static str, &'static [&'static str]);

/// The kinds of file a dialog takes, each with its extensions, and the name it proposes. The
/// first extension is the one macOS adds to a name typed without any.
fn dialog_takes(pick: Pick) -> (Vec<Filter>, Option<&'static str>) {
    let sets: Filter = ("qtable project", &SET_EXTENSIONS);
    match pick {
        Pick::Open => (vec![sets, ("qtable preset", &[PRESET_EXTENSION])], None),
        Pick::Save => (vec![sets], Some(NEW_SET_NAME)),
    }
}

fn file_dialog(pick: Pick) -> AsyncFileDialog {
    let (filters, name) = dialog_takes(pick);
    let dialog = AsyncFileDialog::new();
    let dialog = match name {
        Some(name) => dialog.set_file_name(name),
        None => dialog,
    };
    filters
        .into_iter()
        .fold(dialog, |dialog, (kind, extensions)| {
            dialog.add_filter(kind, extensions)
        })
}

pub(crate) fn title_text(path: Option<&std::path::Path>, dirty: bool) -> String {
    let name = path
        .and_then(std::path::Path::file_name)
        .and_then(|name| name.to_str())
        .unwrap_or("Untitled");
    format!("qtable — {name}{}", if dirty { " •" } else { "" })
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiscardAction {
    Save,
    Discard,
    Cancel,
}

pub(crate) const SAVE_LABEL: &str = "Save";
pub(crate) const DISCARD_LABEL: &str = "Don't Save";
pub(crate) const CANCEL_LABEL: &str = "Cancel";
/// Goes on from a question about script edits alone, which saving wouldn't keep.
pub(crate) const QUIT_LABEL: &str = "Quit Anyway";
pub(crate) const GO_ON_LABEL: &str = "Go On";

pub(crate) fn discard_action(answer: MessageDialogResult) -> DiscardAction {
    match answer {
        MessageDialogResult::Yes => DiscardAction::Save,
        MessageDialogResult::No => DiscardAction::Discard,
        MessageDialogResult::Custom(label) if label == SAVE_LABEL => DiscardAction::Save,
        MessageDialogResult::Custom(label) if label == DISCARD_LABEL => DiscardAction::Discard,
        MessageDialogResult::Custom(label) if [QUIT_LABEL, GO_ON_LABEL].contains(&&*label) => {
            DiscardAction::Discard
        }
        MessageDialogResult::Custom(label) if label == CANCEL_LABEL => DiscardAction::Cancel,
        _ => DiscardAction::Cancel,
    }
}

/// The file work under way that `App::file_intent_pending` doesn't cover. A quit looks at it, since
/// macOS can ask for one at any moment, where the window's close button is out of reach under a
/// dialog.
#[derive(Debug, Default)]
pub(crate) struct Work {
    /// The open or save dialog is up.
    pub(crate) panel: bool,
    /// A set or a preset that is to be opened is being read.
    pub(crate) loading: bool,
    /// Saves being written that nothing follows.
    saves: usize,
    /// Quit when they are written.
    quit: bool,
}

impl Work {
    /// A save that nothing follows ended. True if a quit waited for it and no other is being written.
    fn save_ended(&mut self) -> bool {
        self.saves = self.saves.saturating_sub(1);
        self.saves == 0 && std::mem::take(&mut self.quit)
    }
}

/// Whether ending the process now would lose something: unsaved changes, text typed in a field and
/// not yet committed, a script edit that isn't applied, or a save still being written.
pub(crate) fn quit_would_lose(app: &App) -> bool {
    app.is_dirty()
        || app.file_intent_pending
        || app.file_work.saves > 0
        || crate::typing::unsaved(app)
        || crate::script_tab::unapplied(app).is_some()
}

/// A quit that would lose something. It shows the window, minimised or not, and closes it as its
/// close button does, question included. With a question or a file dialog already up, that one waits
/// for its answer and the quit is dropped. With a save being written, the quit follows the save.
pub(crate) fn quit_requested(app: &mut App) -> Task<Message> {
    crate::quit::bring_forward();
    let asking = app.file_intent_pending || app.file_work.panel;
    let saving = app.file_work.saves > 0;
    if saving && !asking {
        app.file_work.quit = true;
    }
    iced::window::latest().and_then(move |id| {
        let show = iced::window::minimize(id, false);
        if asking || saving {
            show
        } else {
            show.chain(Task::done(Message::Files(FileMessage::CloseRequested(id))))
        }
    })
}

pub(crate) fn request_intent(app: &mut App, intent: Intent) -> Task<Message> {
    if app.file_intent_pending {
        return Task::none();
    }
    match question(app, intent) {
        Some(question) => {
            app.file_intent_pending = true;
            ask(intent, question)
        }
        None => continue_intent(app, intent),
    }
}

/// What is asked before a set is left behind.
pub(crate) struct Question {
    pub(crate) title: &'static str,
    pub(crate) text: String,
    pub(crate) buttons: MessageButtons,
}

/// What to ask before `intent`. None if it would lose nothing. A script edit that isn't applied is no part of
/// the set, so saving keeps none: with both, this asks of the set and names the clips, and asks of the edits once
/// the set is saved.
pub(crate) fn question(app: &App, intent: Intent) -> Option<Question> {
    let edits = crate::script_tab::unapplied(app);
    if app.is_dirty() {
        let text = "Save changes before continuing?";
        let text = match edits {
            Some(edits) => format!(
                "{text} {} Saving doesn't keep {}.",
                edits.said(),
                edits.them()
            ),
            None => text.into(),
        };
        return Some(Question {
            title: "Unsaved changes",
            text,
            buttons: MessageButtons::YesNoCancelCustom(
                SAVE_LABEL.into(),
                DISCARD_LABEL.into(),
                CANCEL_LABEL.into(),
            ),
        });
    }
    let edits = edits?;
    let (loses, go_on) = match intent {
        Intent::Close(_) => ("Quitting", QUIT_LABEL),
        Intent::New => ("A new set", GO_ON_LABEL),
        Intent::Open | Intent::Handed => ("Opening another set", GO_ON_LABEL),
    };
    Some(Question {
        title: "Script edits not applied",
        text: format!("{} {loses} loses {}.", edits.said(), edits.them()),
        buttons: MessageButtons::OkCancelCustom(go_on.into(), CANCEL_LABEL.into()),
    })
}

fn ask(intent: Intent, question: Question) -> Task<Message> {
    let parent = match intent {
        Intent::Close(id) => Task::done(Some(id)),
        _ => iced::window::latest(),
    };
    parent.then(move |id| {
        let dialog = AsyncMessageDialog::new()
            .set_title(question.title)
            .set_description(&question.text)
            .set_buttons(question.buttons.clone());
        let build = if let Some(id) = id {
            iced::window::run(id, move |window| dialog.set_parent(window))
        } else {
            Task::done(dialog)
        };
        build.then(move |dialog| {
            Task::perform(dialog.show(), move |answer| {
                Message::Files(FileMessage::DiscardChoice(intent, answer))
            })
        })
    })
}

pub(crate) fn continue_intent(app: &mut App, intent: Intent) -> Task<Message> {
    match intent {
        Intent::New => {
            if crate::edit_actions::run_edit_report(app, Command::LoadProject(new_project()), None)
                .is_some()
            {
                app.reset_for_project();
                app.path = None;
            }
            Task::none()
        }
        Intent::Open => {
            app.file_work.panel = true;
            Task::perform(
                async {
                    file_dialog(Pick::Open)
                        .pick_file()
                        .await
                        .map(|file| file.path().to_path_buf())
                },
                |value| Message::Files(FileMessage::OpenPicked(value)),
            )
        }
        Intent::Handed => crate::handed::read(app),
        Intent::Close(id) => iced::window::close(id),
    }
}

/// A set read from its file, or why it couldn't be.
pub(crate) type NewSet = Result<(PathBuf, Box<Project>), String>;

/// It asks the disk, so only a task may call it.
pub(crate) fn read_set(path: PathBuf) -> NewSet {
    match qtable_engine::file::load(&path) {
        Ok(project) => Ok((path, Box::new(project))),
        Err(error) => Err(error.to_string()),
    }
}

/// Put a set just read in place of the one that is open. False if it can't be: the status bar
/// says why, and nothing changes.
pub(crate) fn open_set(app: &mut App, set: NewSet) -> bool {
    let opened = set.and_then(|(path, project)| {
        (app.engine.execute(Command::LoadProject(*project)))
            .map(|_| path)
            .map_err(|error| error.to_string())
    });
    match opened {
        Ok(path) => {
            app.reset_for_project();
            app.path = Some(path);
            true
        }
        Err(error) => {
            app.status.show_error(error);
            false
        }
    }
}

#[cfg(test)]
mod tests;

pub(crate) fn start_save(
    app: &mut App,
    after: Option<Intent>,
    force_picker: bool,
) -> Task<Message> {
    if !force_picker && let Some(path) = app.path.clone() {
        save_to(app, path, after)
    } else {
        app.file_work.panel = true;
        Task::perform(
            async {
                file_dialog(Pick::Save)
                    .save_file()
                    .await
                    .map(|file| file.path().to_path_buf())
            },
            move |path| Message::Files(FileMessage::SavePicked(path, after)),
        )
    }
}

pub(crate) fn save_to(app: &mut App, path: PathBuf, after: Option<Intent>) -> Task<Message> {
    if after.is_none() {
        app.file_work.saves += 1;
    }
    let project = app.engine.project().clone();
    let stamp = SaveStamp::capture(app);
    Task::perform(
        async move {
            qtable_engine::file::save(&path, &project)
                .map(|()| path)
                .map_err(|e| e.to_string())
        },
        move |result| Message::Files(FileMessage::ProjectSaved(result, stamp, after)),
    )
}

/// Identifies the project and content captured by an asynchronous save.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SaveStamp {
    generation: u64,
    content: u64,
}

impl SaveStamp {
    pub(crate) fn capture(app: &App) -> Self {
        Self {
            generation: app.project_generation,
            content: app.engine.content_id(),
        }
    }
}

pub(crate) fn finish_save(
    app: &mut App,
    result: Result<PathBuf, String>,
    stamp: SaveStamp,
    after: Option<Intent>,
) -> Task<Message> {
    let quit = after.is_none() && app.file_work.save_ended();
    // A save from a replaced project must not alter the new project's path or UI.
    if stamp.generation != app.project_generation {
        return if quit {
            quit_requested(app)
        } else {
            Task::none()
        };
    }
    app.file_intent_pending = false;
    match result {
        Ok(path) => {
            app.path = Some(path);
            app.saved_content = stamp.content;
            app.status.clear_transient();
            // It may be a preset the Browser lists.
            let listed = crate::browser::presets::update(app, Rescan);
            if let Some(intent) = after {
                // Re-prompt if edits landed while saving, before discarding or closing.
                return Task::batch([listed, request_intent(app, intent)]);
            }
            if quit {
                return Task::batch([listed, quit_requested(app)]);
            }
            if let Some(edits) = crate::script_tab::unapplied(app) {
                let said = format!("Saved. {}", edits.not_saved());
                app.status.show(said, crate::status::Severity::Notice);
            }
            return listed;
        }
        // A quit that waited for this save is dropped: the set isn't saved.
        Err(error) => app.status.show_error(error),
    }
    Task::none()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Intent {
    New,
    Open,
    /// Open the files macOS handed over (`handed`).
    Handed,
    Close(iced::window::Id),
}
