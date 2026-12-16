//! Clip commands on the selected slot: cut, copy, paste, duplicate, delete and rename, and the
//! message typed into an empty slot (`/`, design of 2026-12-13), which shares the cell's field.
//! The clipboard belongs to this GUI session, not the project or the OS.
use crate::app::App;
use crate::edit_actions::{execute_edit, execute_structural_edit, run_edit};
use crate::grid;
use crate::messages::{EditMessage, Message};
use iced::{Element, Length};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::Command;
use qtable_engine::model::{Clip, Track};
use std::rc::Rc;

/// What the grid's one clipboard holds, as Live's single clipboard does: a copy of tracks
/// replaces a copied clip and the reverse.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum GridClipboard {
    /// A copied or cut clip, kept whole so paste reproduces it, with the definitions it plays
    /// so a paste onto another track adopts them.
    Clip {
        clip: Clip,
        carried: Vec<qtable_engine::edit::Carried>,
    },
    /// Copied columns of one family, in project order: a group track precedes its members,
    /// with the definitions their Targets use, so each pasted Target gets its own copy.
    Tracks {
        generation: u64,
        tracks: Vec<Track>,
        definitions: qtable_engine::model::Definitions,
    },
    /// Copied devices of one chain, with the definitions their Targets use.
    Devices {
        devices: Vec<qtable_engine::model::Device>,
        definitions: qtable_engine::model::Definitions,
    },
}

/// What the cell's in-place field is typing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CellField {
    /// A clip's name (⌘R).
    #[default]
    Name,
    /// A message for an empty slot (`/`): Return makes a clip that sends it.
    Message,
}

/// GUI state for clip commands.
#[derive(Default)]
pub(crate) struct ClipActions {
    pub clipboard: Option<GridClipboard>,
    /// The slot whose cell field is open, if any: a clip being renamed, or an empty slot being
    /// typed into.
    pub renaming: Option<grid::Selection>,
    /// The text in the cell field while `renaming` is set.
    pub draft: String,
    /// What the cell field types.
    pub field: CellField,
    /// The engine refused the typed message: the field keeps it and shows the invalid outline,
    /// and the status bar alone says why.
    pub refused: bool,
}

fn selected_clip(app: &App) -> Option<(grid::Selection, GridClipboard)> {
    let sel = app.selection.clip?;
    let track = app.project().track(sel.track)?;
    let clip = track.clip(sel.slot)?.clone();
    let carried = qtable_engine::edit::Carried::from_clip(&app.project().definitions, track, &clip);
    Some((sel, GridClipboard::Clip { clip, carried }))
}

/// Gives the selected clip a colour; with several clips selected, all of them, as one edit
/// (Live 12.1, checked 2026-12-11). Empty slots in the selection are skipped.
pub(crate) fn recolour_selected(app: &mut App, colour: qtable_engine::model::Colour) {
    if let Some(sel) = app.selection.clip {
        recolour_clip(app, sel, colour);
    }
}

/// A colour pick on clip `at`: the whole selection when `at` belongs to a multi-clip selection,
/// otherwise `at` alone.
pub(crate) fn recolour_clip(
    app: &mut App,
    at: grid::Selection,
    colour: qtable_engine::model::Colour,
) {
    let selected = app.selection.selected_clips();
    let wanted = if selected.contains(&at) {
        selected
    } else {
        vec![at]
    };
    let clips: Vec<_> = wanted
        .into_iter()
        .filter(|c| app.project().clip(c.track, c.slot).is_some())
        .map(|c| (c.track, c.slot))
        .collect();
    let edit = match clips.as_slice() {
        [] => return,
        &[(track, slot)] => ProjectEdit::RecolourClip {
            track,
            slot,
            colour,
        },
        _ => ProjectEdit::RecolourClips { clips, colour },
    };
    execute_edit(app, Command::Edit(edit));
}

/// The Clip Activator, from the Clip View's switch or `0` in the grid: turns the clip at `at`
/// off or on, and with it every selected clip when `at` is one of them, as Recolour does. All
/// of them take the opposite of `at`'s state, as one undo step.
pub(crate) fn toggle_active(app: &mut App, at: grid::Selection) {
    let Some(active) = app
        .project()
        .clip(at.track, at.slot)
        .map(|clip| !clip.active)
    else {
        return;
    };
    let selected = app.selection.selected_clips();
    let wanted = if selected.contains(&at) {
        selected
    } else {
        vec![at]
    };
    let clips: Vec<_> = wanted
        .into_iter()
        .filter(|c| app.project().clip(c.track, c.slot).is_some())
        .map(|c| (c.track, c.slot))
        .collect();
    execute_edit(
        app,
        Command::Edit(ProjectEdit::SetClipsActive { clips, active }),
    );
}

/// `0` on the grid: the Clip Activator of the selected clip and the rest of the selection.
/// With an empty slot selected it does nothing.
pub(crate) fn toggle_selected_active(app: &mut App) {
    if let Some(at) = app.selection.clip {
        toggle_active(app, at);
    }
}

/// True when the clipboard holds a clip a slot can take.
pub(crate) fn has_clip_to_paste(app: &App) -> bool {
    matches!(app.clip_actions.clipboard, Some(GridClipboard::Clip { .. }))
}

/// One availability rule for the grid shortcut and slot menu.
pub(crate) fn can_paste(app: &App) -> bool {
    crate::device_chain::can_paste_grid(app)
        || crate::track_clipboard::holds_tracks(app)
        || (has_clip_to_paste(app) && app.selection.clip.is_some())
}

/// A selected slot wins over its track: ⌘C copies the clip there, else the selected columns.
pub(crate) fn copy(app: &mut App) {
    if app.selection.clip.is_some() {
        if let Some((_, clip)) = selected_clip(app) {
            app.clip_actions.clipboard = Some(clip);
        }
    } else {
        crate::track_clipboard::copy(app);
    }
}

/// Cut keeps the clipboard only if the slot really clears.
pub(crate) fn cut(app: &mut App) {
    if let Some((sel, clip)) = selected_clip(app)
        && delete_slot(app, sel)
    {
        app.clip_actions.clipboard = Some(clip);
    }
}

pub(crate) fn paste(app: &mut App) {
    if !can_paste(app) {
        return;
    }
    match app.clip_actions.clipboard.clone() {
        Some(GridClipboard::Clip { clip, carried }) => {
            if let Some(sel) = app.selection.clip {
                execute_structural_edit(
                    app,
                    Command::Edit(ProjectEdit::PasteClip {
                        track: sel.track,
                        slot: sel.slot,
                        clip: Box::new(clip),
                        carried,
                    }),
                );
            }
        }
        Some(GridClipboard::Tracks {
            generation,
            tracks,
            definitions,
        }) if generation == app.project_generation => {
            crate::track_clipboard::paste(app, tracks, definitions)
        }
        Some(GridClipboard::Devices { .. }) => {
            crate::device_chain::paste(app, false);
        }
        Some(GridClipboard::Tracks { .. }) => {}
        None => {}
    }
}

pub(crate) fn duplicate(app: &mut App) {
    if app.selection.clip.is_none() {
        crate::track_clipboard::duplicate(app);
    } else if let Some((sel, _)) = selected_clip(app) {
        // The engine owns both the copy and any required scene insertion, so
        // the GUI submits one atomic edit and refreshes the whole grid.
        execute_structural_edit(
            app,
            Command::Edit(ProjectEdit::DuplicateClip {
                track: sel.track,
                slot: sel.slot,
            }),
        );
    }
}

pub(crate) fn delete(app: &mut App) {
    if let Some((sel, _)) = selected_clip(app) {
        delete_slot(app, sel);
    }
}

fn delete_slot(app: &mut App, sel: grid::Selection) -> bool {
    // A refused message left open elsewhere closes too, so the next field opens as a name.
    cancel_rename(app);
    execute_structural_edit(
        app,
        Command::Edit(ProjectEdit::DeleteClip {
            track: sel.track,
            slot: sel.slot,
        }),
    )
}

/// Starts in-place renaming of the selected clip, with its current name as the draft. Any cell
/// field still open (a refused message left after a click elsewhere) closes first, so the name
/// field opens as a name, with no outline.
pub(crate) fn begin_rename(app: &mut App) {
    cancel_rename(app);
    crate::header_actions::cancel_rename(app);
    let selected = selected_clip(app);
    app.clip_actions.draft = selected
        .as_ref()
        .and_then(|(_, held)| match held {
            GridClipboard::Clip { clip, .. } => Some(clip.name.clone()),
            GridClipboard::Tracks { .. } | GridClipboard::Devices { .. } => None,
        })
        .unwrap_or_default();
    app.clip_actions.renaming = selected.map(|(sel, _)| sel);
}

/// `/` on a selected empty slot of a clip track opens the cell's field holding the slash, with
/// the cursor after it (design of 2026-12-13, section 6). Live has no such key; its
/// double-click, which makes an empty clip, is unchanged. Elsewhere `/` does nothing.
pub(crate) fn begin_message(app: &mut App) -> iced::Task<crate::messages::Message> {
    let Some(sel) = app.selection.clip else {
        return iced::Task::none();
    };
    let empty = app
        .project()
        .track(sel.track)
        .filter(|track| !track.is_group())
        .and_then(|track| track.clip_slot(sel.slot))
        .is_some_and(|slot| slot.clip.is_none());
    if !empty {
        return iced::Task::none();
    }
    crate::header_actions::cancel_rename(app);
    app.clip_actions.renaming = Some(sel);
    app.clip_actions.field = CellField::Message;
    app.clip_actions.draft = "/".into();
    app.clip_actions.refused = false;
    // Focusing a text field puts its cursor at the end, after the slash.
    iced::widget::operation::focus(rename_editor_id())
}

/// Id of the grid's rename text field.
pub(crate) fn rename_editor_id() -> iced::widget::Id {
    iced::widget::Id::new("clip-rename")
}

/// Puts the cursor in the rename editor with the whole name selected, as Live does.
pub(crate) fn focus_rename_editor() -> iced::Task<crate::messages::Message> {
    iced::Task::batch([
        iced::widget::operation::focus(rename_editor_id()),
        iced::widget::operation::select_all(rename_editor_id()),
    ])
}

/// Keeps the typed name when something else in the grid is clicked mid-rename. A refused
/// message stays open with its text and outline, so the click-away loses nothing; the status bar
/// already says why.
pub(crate) fn commit_draft(app: &mut App) {
    if app.clip_actions.renaming.is_some() {
        let name = app.clip_actions.draft.clone();
        commit_rename(app, name);
        if app.clip_actions.refused {
            return;
        }
        // A name the engine rejects must not leave the editor stuck open.
        cancel_rename(app);
    }
}

/// Closes the cell field, whichever kind it was, so the next one starts as a name field with no
/// refusal showing.
pub(crate) fn cancel_rename(app: &mut App) {
    app.clip_actions.renaming = None;
    app.clip_actions.field = CellField::Name;
    app.clip_actions.refused = false;
}

/// Commits the name, or the message; the edit mode ends only once the engine accepts it.
pub(crate) fn commit_rename(app: &mut App, name: String) {
    if app.clip_actions.field == CellField::Message {
        commit_message(app, name);
        return;
    }
    if let Some(sel) = app.clip_actions.renaming
        && run_edit(
            app,
            Command::Edit(ProjectEdit::RenameClip {
                track: sel.track,
                slot: sel.slot,
                name,
            }),
        )
    {
        app.clip_actions.renaming = None;
    }
}

/// Makes the typed message a clip in the empty slot, in one undo step. Nothing typed past the
/// slash leaves the slot empty, as Escape does. A refused message keeps its text, outlined.
fn commit_message(app: &mut App, text: String) {
    let Some(sel) = app.clip_actions.renaming else {
        return;
    };
    if matches!(text.trim(), "" | "/") {
        cancel_rename(app);
        return;
    }
    let accepted = crate::edit_actions::run_edit_said(
        app,
        Command::Edit(ProjectEdit::CreateMessageClip {
            track: sel.track,
            slot: sel.slot,
            text,
        }),
        "Message",
    );
    if accepted {
        cancel_rename(app);
    } else {
        app.clip_actions.refused = true;
    }
}

/// The grid's in-place field for the slot being renamed, or the empty slot being typed into:
/// Enter keeps the text, Escape (the app-wide cancel) drops it. A clip with no name shows its
/// message as the placeholder, as its cell does.
pub(crate) fn rename_editor<'a>(app: &'a App) -> Option<grid::RenameEditor<'a, Message>> {
    let sel = app.clip_actions.renaming?;
    let draft = app.clip_actions.draft.clone();
    let invalid = app.clip_actions.refused;
    let placeholder = app
        .project()
        .clip(sel.track, sel.slot)
        .map(|clip| clip.label().into_owned())
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| "Name".into());
    let editor = move |width: f32| -> Element<'a, Message> {
        crate::style::input(&placeholder, &draft)
            .style(crate::style::field_style(invalid))
            .id(rename_editor_id())
            .on_input(|name| Message::Edit(EditMessage::RenameDraftChanged(name)))
            .on_submit(Message::Edit(EditMessage::CommitRenameClip(draft.clone())))
            .width(Length::Fixed(width))
            .into()
    };
    Some((sel, Rc::new(editor)))
}
