//! The Browser's Scripts section: the library's folders and `.qscript` files, each dragged onto a clip or an empty
//! slot, double-clicked or loaded with Return onto the selected slot.
//!
//! The tree is listed by the scan that lists the devices' presets, and its rows, menu and errors are theirs
//! (`presets.rs`); a file is read by the same rules, on a thread of its own when its row is first chosen or told of,
//! and again at each load. What a script's preset means is here: a file is only a text. On a clip it replaces the
//! clip's script and nothing else, and in an empty slot it makes a clip named after the file, in one undo step that
//! sends nothing. A text that can't play loads all the same, since the clip shows its mark.
//!
//! Save as Preset, in the menu of a script's text, writes that text to a new file and shows it here.
use super::files::{self, Files, Stamp};
use super::landing::Landing;
use super::{DropTarget, Item, presets};
use crate::app::App;
use crate::context_menu::{Entry, command};
use crate::info::{Id, Subject};
use crate::messages::Message;
use crate::script_tab;
use crate::status::Severity;
use iced::widget::column;
use iced::{Element, Task};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::Command;
use qtable_engine::library::{self, Library, PresetFile, PresetFolder};
use qtable_engine::model::{Clip, ClipId, Project, TrackId};
use std::path::PathBuf;
use std::sync::Arc;

#[cfg(test)]
pub(crate) mod tests;

/// A folder or a script: the folders it is in, then its own name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Place(pub(super) Vec<String>);

impl Place {
    pub(super) fn name(&self) -> &str {
        self.0.last().map_or("", String::as_str)
    }

    /// What the drag and the status bar call it: `Drums › Euclid`.
    pub(super) fn label(&self) -> String {
        self.0.join(" › ")
    }

    pub(super) fn folder<'a>(&self, library: &'a Library) -> Option<&'a PresetFolder> {
        files::folder(&library.scripts, &self.0)
    }

    pub(super) fn file<'a>(&self, library: &'a Library) -> Option<&'a PresetFile> {
        files::file(&library.scripts, &self.0)
    }

    fn is_under(&self, above: &Place) -> bool {
        self.0.len() > above.0.len() && self.0.starts_with(&above.0)
    }
}

type Read = files::Read<Arc<str>>;

#[derive(Default)]
pub(super) struct State {
    /// The folders that are open.
    open: Vec<Place>,
    pub(super) files: Files<Place, Arc<str>>,
    /// A script just saved, to show once a scan has found it.
    saved: Option<Place>,
}

#[derive(Debug, Clone)]
pub(crate) enum Action {
    /// What a file held, for the row that asked.
    Read(Place, u64, Read),
    /// What a load's file held.
    Loaded(Load, Read),
    /// Save the clip's script as a new preset: an item of its text's menu.
    Save(ClipId),
    Saved(Written),
}

/// A save's answer.
#[derive(Debug, Clone)]
pub(crate) struct Written {
    /// What the clip is called in a sentence.
    clip: String,
    path: Result<PathBuf, String>,
}

pub(super) fn update(app: &mut App, action: Action) -> Task<Message> {
    match action {
        Action::Read(place, serial, held) => read(app, place, serial, held),
        Action::Loaded(load, read) => loaded(app, load, read),
        Action::Save(clip) => return save(app, clip),
        Action::Saved(written) => return saved(app, written),
    }
    Task::none()
}

fn said(action: Action) -> Message {
    Message::Presets(presets::Action::Script(action))
}

impl State {
    pub(super) fn is_open(&self, place: &Place) -> bool {
        self.open.contains(place)
    }

    /// Holds what is known against a scan's answer.
    pub(super) fn follow(&mut self, library: &Library, changed: &[(Place, Stamp)]) {
        self.files.forget(changed, |place| place.file(library));
        self.open.retain(|place| place.folder(library).is_some());
    }

    /// What the Info View says of the script at `place`, as far as its file has been read.
    pub(super) fn about(&self, place: &Place) -> Vec<(String, bool)> {
        let said = match self.files.known(place) {
            None => return Vec::new(),
            Some(Err(why)) => vec![format!("Can't load it: {why}")],
            Some(Ok(script)) => script_tab::about(script),
        };
        said.into_iter().map(|line| (line, false)).collect()
    }
}

/// The rows shown, top to bottom: folders first, then scripts.
pub(super) fn rows(app: &App) -> Vec<Item> {
    let state = &app.presets.scripts;
    let open = |path: &[String]| path.is_empty() || state.open.iter().any(|place| place.0 == path);
    let mut rows = Vec::new();
    files::walk(
        &app.presets.library.scripts,
        &[],
        &open,
        &mut |path, folder| {
            rows.push(match folder {
                true => Item::ScriptFolder(Place(path)),
                false => Item::Script(Place(path)),
            });
        },
    );
    rows
}

pub(super) fn view(app: &App) -> Element<'_, Message> {
    let rows = rows(app).into_iter().map(|item| {
        let (Item::ScriptFolder(place) | Item::Script(place)) = &item else {
            unreachable!("only folders and scripts are listed here");
        };
        let depth = place.0.len() - 1;
        presets::row(app, item, depth)
    });
    column(rows).into()
}

/// Opens or closes a folder (`open` None: whichever it isn't). Closing one over the chosen row chooses the folder.
pub(super) fn expand(app: &mut App, place: &Place, open: Option<bool>) {
    let state = &mut app.presets.scripts;
    let was = state.is_open(place);
    let open = open.unwrap_or(!was);
    if open && !was {
        state.open.push(place.clone());
    } else if !open {
        state.open.retain(|known| known != place);
        if let Some(Item::ScriptFolder(chosen) | Item::Script(chosen)) = &app.browser.selected
            && chosen.is_under(place)
        {
            app.browser.selected = Some(Item::ScriptFolder(place.clone()));
        }
    }
}

// ---- Reading ----------------------------------------------------------------------------------

/// Reads `file`. It asks the disk, so only a task may call it.
fn read_file(file: PresetFile) -> Read {
    Read::of(file, |file| library::scripts::read(file).map(Arc::from))
}

/// The tasks that read the chosen script's file and the one the Info View tells of, where that isn't known.
pub(super) fn read_wanted(app: &mut App) -> Vec<Task<Message>> {
    let chosen = match &app.browser.selected {
        Some(Item::Script(place)) => Some(place),
        _ => None,
    };
    let told = match app.info.subject() {
        Some(Subject::Script(place)) if app.chrome.info_open => Some(place),
        _ => None,
    };
    let rows: Vec<Place> = chosen.into_iter().chain(told).cloned().collect();
    let serial = app.presets.serial;
    let mut reads = Vec::new();
    for place in rows {
        let Some(file) = place.file(&app.presets.library).cloned() else {
            continue;
        };
        if app.presets.scripts.files.wants(&place) {
            reads.push(Task::perform(async move { read_file(file) }, move |read| {
                said(Action::Read(place.clone(), serial, read))
            }));
        }
    }
    reads
}

fn read(app: &mut App, place: Place, serial: u64, read: Read) {
    if serial == app.presets.serial {
        app.presets.scripts.files.answered(&place);
    }
    let held = (app.device_drag.as_ref())
        .is_some_and(|drag| matches!(&drag.item, Item::Script(dragged) if *dragged == place));
    keep(app, place, serial, read);
    if held {
        // The drag says at once why it would be refused, without waiting for the pointer to move.
        super::cursor(app, app.cursor);
    }
}

/// Keeps what a file held, asked for when the latest scan was `serial`, unless the tree has been listed since.
fn keep(app: &mut App, place: Place, serial: u64, read: Read) {
    let state = &mut app.presets;
    if serial == state.serial {
        let listed = place.file(&state.library);
        state.scripts.files.keep(place, read, listed);
    }
}

/// Why the script at `place` can't load, as far as is known.
pub(super) fn refusal(app: &App, place: &Place) -> Option<String> {
    match app.presets.scripts.files.known(place) {
        Some(Ok(_)) => None,
        Some(Err(why)) => Some(cannot_load(place, why)),
        None => (place.file(&app.presets.library).is_none())
            .then(|| cannot_load(place, presets::UNLISTED)),
    }
}

fn cannot_load(place: &Place, why: &str) -> String {
    format!("Can't load {}: {why}", place.label())
}

// ---- Where a script goes ----------------------------------------------------------------------

/// What a drag past every place that takes a drop says.
pub(super) const NOWHERE: &str = "Drop on a clip or an empty slot";
const IN_A_GROUP: &str = "A group holds no clips: drop on a clip or an empty slot";
const NO_CLIPS: &str = "No clips here: drop on a clip or an empty slot";

/// What `target` means for a script, or why it takes none.
pub(super) fn landing(project: &Project, target: DropTarget) -> Result<Landing, String> {
    if let DropTarget::Slot { track, slot } = target
        && has_slot(project, track, slot)
    {
        return Ok(Landing::Script { track, slot });
    }
    let on = (target.track()).and_then(|track| project.track_capabilities(track));
    let why = match on {
        Some(on) if on.foldable => IN_A_GROUP,
        Some(on) if !on.holds_clips => NO_CLIPS,
        None if target == DropTarget::Outputs => NO_CLIPS,
        _ => NOWHERE,
    };
    Err(why.to_owned())
}

fn has_slot(project: &Project, track: TrackId, slot: usize) -> bool {
    let track = project.track(track);
    track.is_some_and(|track| track.capabilities().holds_clips && slot < track.slots.len())
}

/// What the words beside the pointer promise over a slot.
pub(super) fn words(clip: Option<&Clip>, name: &str) -> String {
    let Some(clip) = clip else {
        return format!("New clip: {name}");
    };
    let called = script_tab::called(clip);
    match clip.script.trim() {
        "" => format!("Script for {called}: {name}"),
        _ => format!("Replace the script of {called}: {name}"),
    }
}

/// Where Return and a double-click put a script: the selected slot, empty or not. With none, the status bar asks for
/// one.
pub(super) fn selected_slot(app: &mut App) -> Option<DropTarget> {
    let Some(at) = app.selection.clip else {
        let said = "Select a clip or an empty slot to load a script";
        app.status.show(said, Severity::Notice);
        return None;
    };
    let (track, slot) = (at.track, at.slot);
    Some(DropTarget::Slot { track, slot })
}

// ---- Loading ----------------------------------------------------------------------------------

/// A load whose file is being read: what was dropped, where, and on which set.
#[derive(Clone, Debug)]
pub(crate) struct Load {
    place: Place,
    track: TrackId,
    slot: usize,
    /// The clip that was there at the drop; None for an empty slot.
    clip: Option<ClipId>,
    /// `App::project_generation` at the drop.
    set: u64,
    /// The latest scan asked for at the drop.
    serial: u64,
}

impl Load {
    fn new(app: &App, place: &Place, track: TrackId, slot: usize) -> Self {
        Self {
            place: place.clone(),
            track,
            slot,
            clip: app.project().clip(track, slot).map(|clip| clip.id),
            set: app.project_generation,
            serial: app.presets.serial,
        }
    }

    /// Where it goes now: to its clip wherever that has moved, or to its slot while that is still empty.
    fn lands(&self, project: &Project) -> Option<(TrackId, usize)> {
        let Some(clip) = self.clip else {
            let (track, slot) = (self.track, self.slot);
            let free = has_slot(project, track, slot) && project.clip(track, slot).is_none();
            return free.then_some((track, slot));
        };
        script_tab::clip_of(project, clip).map(|(track, slot, _)| (track, slot))
    }
}

/// Puts the script at `place` in a slot: reads what its file holds now, on a thread of its own, and places that when it
/// comes (`loaded`).
pub(super) fn load(app: &mut App, place: &Place, track: TrackId, slot: usize) -> Task<Message> {
    let Some(file) = place.file(&app.presets.library).cloned() else {
        let why = cannot_load(place, presets::UNLISTED);
        app.status.show_error(why);
        return Task::none();
    };
    let load = Load::new(app, place, track, slot);
    Task::perform(async move { read_file(file) }, move |read| {
        said(Action::Loaded(load.clone(), read))
    })
}

fn loaded(app: &mut App, load: Load, read: Read) {
    let held = read.held.clone();
    let place = &load.place;
    keep(app, place.clone(), load.serial, read);
    if load.set != app.project_generation {
        return;
    }
    let found = held.and_then(|script| {
        let lands = load.lands(app.project());
        Ok((script, lands.ok_or(presets::GONE)?))
    });
    let (script, (track, slot)) = match found {
        Ok(found) => found,
        Err(why) => {
            app.status.show_error(cannot_load(place, &why));
            return;
        }
    };
    let name = place.name().to_owned();
    let mut parts = match load.clip {
        Some(clip) => {
            let Some(parts) = replace(app, clip, &name, &script) else {
                return;
            };
            parts
        }
        None => {
            let edit = ProjectEdit::CreateScriptClip {
                track,
                slot,
                name: name.clone(),
                script: script.to_string(),
            };
            if !step(app, edit) {
                return;
            }
            let on = app.project().track(track);
            let on = on.map_or("", |track| track.name.as_str());
            vec![format!("Loaded {name} in a new clip on {on}")]
        }
    };
    parts.extend(script_tab::said_of(app.project(), track, &script));
    script_tab::show(app, track, slot);
    app.status.show(parts.join("; "), Severity::Notice);
}

/// Gives `clip` the script, and says so; None if the set refused it, which the status bar then says.
fn replace(app: &mut App, clip: ClipId, name: &str, script: &str) -> Option<Vec<String>> {
    let (_, _, held) = script_tab::clip_of(app.project(), clip)?;
    let called = script_tab::called(held).to_owned();
    if held.script == script {
        // No edit, so no undo would bring back what may be typed over it.
        return Some(vec![format!(
            "{} has that script already",
            script_tab::opened(&called)
        )]);
    }
    let replaced = script_tab::replace(app, clip, script)?;
    let mut parts = vec![format!("Loaded {name} in {called}")];
    if replaced.edit_waits {
        parts.push("Undo brings back its unapplied edit".to_owned());
    }
    Some(parts)
}

/// Runs `edit` as an undo step of its own, whatever is under the pointer or the keys when the file comes.
fn step(app: &mut App, edit: ProjectEdit) -> bool {
    crate::gesture_steps::isolated(app, |app| {
        crate::edit_actions::run_edit(app, Command::Edit(edit))
    })
}

// ---- Saving -----------------------------------------------------------------------------------

/// Save as Preset in the menu of the clip's text. It is off while the text has an edit that isn't applied (`edited`),
/// so that what is saved is what shows, and for a clip with no script.
pub(crate) fn save_entry(clip: &Clip, edited: bool) -> Entry {
    let info = match (edited, clip.script.trim()) {
        (true, _) => Id::SaveScriptEdited,
        (false, "") => Id::SaveScriptNone,
        (false, _) => Id::SaveScript,
    };
    command(
        "Save as Preset",
        "",
        said(Action::Save(clip.id)),
        info,
        info == Id::SaveScript,
    )
}

/// Writes the script last applied to `clip` to a new file at the top of the section, off the UI thread as a scan is.
fn save(app: &mut App, clip: ClipId) -> Task<Message> {
    app.close_overlay();
    let Some((_, _, held)) = script_tab::clip_of(app.project(), clip) else {
        return Task::none();
    };
    let (name, text) = (held.name.trim().to_owned(), held.script.clone());
    let clip_called = script_tab::called(held).to_owned();
    let Some(root) = app.presets.root.clone() else {
        app.status.show_error(presets::NO_LIBRARY);
        return Task::none();
    };
    Task::perform(
        async move { library::scripts::save(&root, &name, &text).map_err(|error| error.to_string()) },
        move |path| {
            said(Action::Saved(Written {
                clip: clip_called.clone(),
                path,
            }))
        },
    )
}

fn saved(app: &mut App, written: Written) -> Task<Message> {
    let path = match written.path {
        Ok(path) => path,
        Err(why) => {
            let clip = written.clip;
            let said = format!("Can't save the script of {clip}: {why}");
            app.status.show_error(said);
            return Task::none();
        }
    };
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let said = format!("Saved {name} as a script preset");
    app.status.show(said, Severity::Notice);
    app.presets.scripts.saved = Some(Place(vec![name.into_owned()]));
    crate::sidebar::show(app, crate::sidebar::ColumnView::Browser);
    presets::rescan(app)
}

/// Chooses the script just saved, and scrolls the list to it. The keyboard stays where it was.
pub(super) fn show_saved(app: &mut App) -> Task<Message> {
    let Some(place) = app.presets.scripts.saved.take() else {
        return Task::none();
    };
    let item = Item::Script(place);
    if !app.presets.holds(&item) {
        return Task::none();
    }
    app.browser.selected = Some(item.clone());
    app.browser.last_press = None;
    super::reveal_row(app, &item)
}
