//! Files messages, routed as a complete typed domain.
use crate::app::App;
use crate::files::{
    DiscardAction, Intent, continue_intent, discard_action, finish_save, open_set, quit_requested,
    read_set, request_intent, save_to, start_save,
};
use crate::messages::{FileMessage, Message};
use iced::Task;

pub(super) fn update(app: &mut App, message: FileMessage) -> Task<Message> {
    match message {
        FileMessage::New => return request_intent(app, Intent::New),
        FileMessage::Open => return request_intent(app, Intent::Open),
        FileMessage::CloseRequested(id) => return request_intent(app, Intent::Close(id)),
        FileMessage::QuitRequested => return quit_requested(app),
        FileMessage::Save => return start_save(app, None, false),
        FileMessage::SaveAs => return start_save(app, None, true),
        FileMessage::DiscardChoice(intent, answer) => {
            app.file_intent_pending = false;
            match discard_action(answer) {
                DiscardAction::Save => {
                    app.file_intent_pending = true;
                    return start_save(app, Some(intent), false);
                }
                DiscardAction::Discard => return continue_intent(app, intent),
                DiscardAction::Cancel => {}
            }
        }
        FileMessage::OpenPicked(Some(path)) => {
            app.file_work.panel = false;
            app.file_work.loading = true;
            return Task::perform(async move { read_set(path) }, |set| {
                Message::Files(FileMessage::ProjectLoaded(set))
            });
        }
        FileMessage::OpenPicked(None) => app.file_work.panel = false,
        FileMessage::SavePicked(path, after) => {
            app.file_work.panel = false;
            if let Some(path) = path {
                return save_to(app, path, after);
            }
            if after.is_some() {
                app.file_intent_pending = false;
            }
        }
        FileMessage::ProjectLoaded(set) => {
            app.file_work.loading = false;
            open_set(app, set);
        }
        FileMessage::Handed(files) => return crate::handed::arrived(app, files),
        FileMessage::TakeHanded => return crate::handed::take(app),
        FileMessage::HandedRead(read) => crate::handed::place(app, read),
        FileMessage::ProjectSaved(result, stamp, after) => {
            return finish_save(app, result, stamp, after);
        }
    }
    Task::none()
}
