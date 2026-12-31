//! The presets under the Browser's device rows: the library's folders and `.qpreset` files, opened
//! in place, each preset dragged onto a track, double-clicked or loaded with Return like a blank
//! device.
//!
//! The tree is what the disk holds and nothing else (`qtable_engine::library::scan`): the user's
//! folder laid over the presets qtable ships. It is listed again when the Browser opens, when the
//! window comes forward and when qtable saves a preset, on a thread of its own, since a slow disk
//! or macOS asking to let qtable into Documents would otherwise hold the window. A scan reads names
//! only. A file is read, on a thread of its own too, when its row is first chosen or pointed at with
//! the Info View open (`read_wanted`); one that can't load, or that holds another device than its
//! folder's, reads dim from then on, and loads nothing. Nothing that draws or answers the pointer
//! asks the disk: it asks what is known, and until a file has been read nothing is wrong with it.
//!
//! A load reads the file afresh, so it places what the file holds then, a moment after the drop, as
//! an undo step of its own. It sends nothing (`ProjectEdit::LoadPreset`). The tree belongs to the machine, not to the set: it stays when
//! another set is opened.
//!
//! Save Preset, on a device's title bar, writes a new file at the top of its device's folder and
//! shows it here. That, or asking to see a folder that isn't there yet, is the only time qtable
//! makes the library's folders.
use super::tree_row::{self, TreeRow};
use super::{Action as BrowserAction, DropTarget, Item};
use crate::app::App;
use crate::context_menu::{Entry, MenuTarget, OpenMenu, command};
use crate::info::{Id, Subject};
use crate::messages::Message;
use crate::status::Severity;
use iced::{Element, Task};
use qtable_engine::edit::{Preset, ProjectEdit};
use qtable_engine::engine::Command;
use qtable_engine::library::{self, Library, PresetFile, PresetFolder, PresetSource};
use qtable_engine::model::{
    ChainGap, DeviceId, DeviceKind, NewDevice, OscAddress, Project, TrackId,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) mod capture;
#[cfg(test)]
mod tests;

/// A folder or a preset under a device: the folders it is in, then its own name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) kind: NewDevice,
    pub(crate) path: Vec<String>,
}

impl Place {
    fn top(kind: NewDevice) -> Self {
        Self {
            kind,
            path: Vec::new(),
        }
    }

    fn child(&self, name: &str) -> Self {
        let mut path = self.path.clone();
        path.push(name.to_owned());
        Self {
            kind: self.kind,
            path,
        }
    }

    pub(super) fn name(&self) -> &str {
        self.path.last().map_or(self.kind.name(), String::as_str)
    }

    /// What the drag and the status bar call it: `Resolume › Clip`.
    pub(super) fn label(&self) -> String {
        self.path.join(" › ")
    }

    fn is_under(&self, above: &Place) -> bool {
        self.kind == above.kind
            && self.path.len() > above.path.len()
            && self.path.starts_with(&above.path)
    }
}

/// What a file held when it was last read, and the file's date and size then.
#[derive(Clone, Debug)]
pub(crate) struct Read {
    source: PresetSource,
    stamp: Stamp,
    held: Result<Arc<Preset>, String>,
}

pub(crate) struct State {
    /// The user's library folder. None until `main` names it, so nothing a test builds can reach
    /// the real one.
    root: Option<PathBuf>,
    library: Library,
    /// The device rows and folders that are open.
    open: Vec<Place>,
    read: Vec<(Place, Read)>,
    /// The files being read, for the rows that asked.
    reading: Vec<Place>,
    /// The latest scan asked for: an earlier one's answer is dropped, and so is that of a file
    /// asked for before it.
    serial: u64,
    /// A preset just saved, to show once a scan has found it.
    saved: Option<Place>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            root: None,
            library: library::scan(None),
            open: Vec::new(),
            read: Vec::new(),
            reading: Vec::new(),
            serial: 0,
            saved: None,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Action {
    /// The triangle on a device's row or a folder.
    Toggle(Item),
    /// The window came forward: its files may have changed.
    Rescan,
    /// What it found, and the files read before it that have changed since.
    Scanned(u64, Library, Vec<(Place, Stamp)>),
    /// What a file held, for the row that asked.
    Read(Place, u64, Read),
    /// What a load's file held.
    Loaded(Load, Read),
    /// A right-click on a row: select it and open its menu at the pointer.
    Menu(Item),
    /// Show a row's file or folder in the file manager.
    Show(Item),
    /// Open the library's own folder.
    ShowLibrary,
    Shown(Result<(), String>),
    /// Save a device as a new preset: its title bar menu's item.
    Save(DeviceId),
    /// The device's name and kind, and the file written.
    Saved(String, NewDevice, Result<PathBuf, String>),
}

pub(crate) fn update(app: &mut App, action: Action) -> Task<Message> {
    match action {
        Action::Toggle(item) => expand(app, &item, None),
        Action::Rescan => {
            if crate::sidebar::open_on(app, crate::sidebar::ColumnView::Browser) {
                return rescan(app);
            }
        }
        Action::Scanned(serial, library, changed) if serial == app.presets.serial => {
            scanned(app, library, &changed);
            return show_saved(app);
        }
        Action::Scanned(..) => {}
        Action::Read(place, serial, held) => read(app, place, serial, held),
        Action::Loaded(load, read) => loaded(app, load, read),
        Action::Menu(item) => menu(app, item),
        Action::Show(item) => {
            app.close_overlay();
            if let Some(shown) = app.presets.shown_by(&item) {
                return shown.open();
            }
        }
        Action::ShowLibrary => {
            app.close_overlay();
            match app.presets.root.clone() {
                Some(root) => return Shown::folder(root).open(),
                None => app.status.show_error(NO_LIBRARY),
            }
        }
        Action::Shown(Ok(())) => {}
        Action::Shown(Err(why)) => app.status.show_error(why),
        Action::Save(device) => return save(app, device),
        Action::Saved(name, kind, written) => return saved(app, &name, kind, written),
    }
    Task::none()
}

const NO_LIBRARY: &str = "There is no library folder: no home folder is known";

impl State {
    /// Keep the library at `root` from now on.
    pub(crate) fn use_folder(&mut self, root: Option<PathBuf>) {
        self.root = root;
    }

    fn top(&self, kind: NewDevice) -> Option<&PresetFolder> {
        self.library
            .devices
            .iter()
            .find(|(known, _)| *known == kind)
            .map(|(_, folder)| folder)
    }

    fn folder(&self, place: &Place) -> Option<&PresetFolder> {
        place
            .path
            .iter()
            .try_fold(self.top(place.kind)?, |at, name| {
                at.folders.iter().find(|folder| folder.name == *name)
            })
    }

    fn preset(&self, place: &Place) -> Option<&PresetFile> {
        let (name, above) = place.path.split_last()?;
        let folder = self.folder(&Place {
            kind: place.kind,
            path: above.to_vec(),
        })?;
        folder.presets.iter().find(|preset| preset.name == *name)
    }

    /// Whether `item`, a device or something under one, is in the tree.
    pub(crate) fn holds(&self, item: &Item) -> bool {
        match item {
            Item::Device(kind) => self.top(*kind).is_some(),
            Item::Folder(place) => self.folder(place).is_some(),
            Item::Preset(place) => self.preset(place).is_some(),
            Item::Node(_) | Item::App(_) => false,
        }
    }

    /// The folder a row opens: a device's own, or the folder it is. None where there is nothing
    /// to open.
    fn opens(&self, item: &Item) -> Option<Place> {
        let place = match item {
            Item::Device(kind) => Place::top(*kind),
            Item::Folder(place) => place.clone(),
            Item::Preset(_) | Item::Node(_) | Item::App(_) => return None,
        };
        // A folder always has its ▶, so an empty one still reads as a folder.
        self.folder(&place)
            .is_some_and(|folder| !place.path.is_empty() || !folder.is_empty())
            .then_some(place)
    }

    fn is_open(&self, place: &Place) -> bool {
        self.open.contains(place)
    }

    /// The rows shown under a device, top to bottom: folders first, then presets.
    pub(super) fn rows(&self, kind: NewDevice) -> Vec<Item> {
        let mut rows = Vec::new();
        if let Some(folder) = self.top(kind) {
            self.rows_under(folder, &Place::top(kind), &mut rows);
        }
        rows
    }

    fn rows_under(&self, folder: &PresetFolder, at: &Place, rows: &mut Vec<Item>) {
        if !self.is_open(at) {
            return;
        }
        for folder in &folder.folders {
            let place = at.child(&folder.name);
            rows.push(Item::Folder(place.clone()));
            self.rows_under(folder, &place, rows);
        }
        for preset in &folder.presets {
            rows.push(Item::Preset(at.child(&preset.name)));
        }
    }

    /// What the preset at `place` holds, or why it can't load; None until its file has been read
    /// (`read_wanted`).
    fn known(&self, place: &Place) -> Option<&Result<Arc<Preset>, String>> {
        let (_, read) = self.read.iter().find(|(known, _)| known == place)?;
        Some(&read.held)
    }

    /// Keep what a file held, asked for when the latest scan was `serial`, unless the tree has
    /// been listed again since or has another file there now.
    fn keep(&mut self, place: Place, serial: u64, read: Read) {
        let listed = self.preset(&place).map(|file| &file.source);
        if serial != self.serial || listed != Some(&read.source) {
            return;
        }
        self.read.retain(|(known, _)| *known != place);
        self.read.push((place, read));
    }

    /// The file or folder a row stands for on disk; None for one that only ships inside qtable.
    fn shown_by(&self, item: &Item) -> Option<Shown> {
        match item {
            Item::Device(kind) => {
                self.top(*kind)?;
                let root = self.root.as_ref()?;
                Some(Shown::folder(library::device_folder(root, *kind)))
            }
            Item::Folder(place) => self.folder(place)?.path.clone().map(Shown::item),
            Item::Preset(place) => match &self.preset(place)?.source {
                PresetSource::User(path) => Some(Shown::item(path.clone())),
                PresetSource::Shipped(_) => None,
            },
            Item::Node(_) | Item::App(_) => None,
        }
    }
}

type Stamp = Option<(SystemTime, u64)>;

/// A file's date and size. It asks the disk, so only a task may call it.
fn stamp(source: &PresetSource) -> Stamp {
    let PresetSource::User(path) = source else {
        return None;
    };
    let about = std::fs::metadata(path).ok()?;
    Some((about.modified().ok()?, about.len()))
}

impl Read {
    /// Read `file`, listed in the folder of `kind`. It asks the disk, so only a task may call it.
    fn of(kind: NewDevice, file: PresetFile) -> Self {
        // Before the text, so a file written meanwhile reads as changed at the next scan.
        let stamp = stamp(&file.source);
        let held = file.read().map_err(|error| error.to_string());
        let held = held.and_then(|preset| {
            let holds = preset.device.kind.default_name();
            if holds == kind.name() {
                return Ok(Arc::new(preset));
            }
            Err(format!(
                "it holds a {holds} device, so it belongs in the {holds} folder"
            ))
        });
        Self {
            source: file.source,
            stamp,
            held,
        }
    }
}

/// After every message: read, on a thread of its own, the file of the chosen row and of the one
/// the Info View tells of, where that isn't known or being read already. None when there is
/// nothing to read.
pub(crate) fn read_wanted(app: &mut App) -> Option<Task<Message>> {
    let chosen = match &app.browser.selected {
        Some(Item::Preset(place)) => Some(place),
        _ => None,
    };
    let told = match app.info.subject() {
        Some(Subject::Preset(place)) if app.chrome.info_open => Some(place),
        _ => None,
    };
    let mut wanted: Vec<Place> = Vec::new();
    for place in chosen.into_iter().chain(told) {
        let asked = app.presets.reading.contains(place) || wanted.contains(place);
        if !asked && app.presets.known(place).is_none() {
            wanted.push(place.clone());
        }
    }
    let serial = app.presets.serial;
    let mut reads = Vec::new();
    for place in wanted {
        let Some(file) = app.presets.preset(&place).cloned() else {
            continue;
        };
        app.presets.reading.push(place.clone());
        let kind = place.kind;
        reads.push(Task::perform(
            async move { Read::of(kind, file) },
            move |read| Message::Presets(Action::Read(place.clone(), serial, read)),
        ));
    }
    (!reads.is_empty()).then(|| Task::batch(reads))
}

/// Take a file's answer.
fn read(app: &mut App, place: Place, serial: u64, read: Read) {
    if serial == app.presets.serial {
        app.presets.reading.retain(|known| *known != place);
    }
    let held = (app.device_drag.as_ref()).is_some_and(|drag| match &drag.item {
        Item::Preset(dragged) => *dragged == place,
        _ => false,
    });
    app.presets.keep(place, serial, read);
    if held {
        // The drag says at once why it would be refused, without waiting for the pointer to move.
        super::cursor(app, app.cursor);
    }
}

/// Write `device` to a new file at the top of its kind's folder, off the UI thread as a scan is.
fn save(app: &mut App, device: DeviceId) -> Task<Message> {
    app.close_overlay();
    let Some((_, held)) = app.project().device(device) else {
        return Task::none();
    };
    let name = held.name.clone();
    let Some(kind) = (NewDevice::ALL.iter().copied())
        .find(|kind| kind.name() == held.kind.default_name())
        .filter(|_| held.kind.has_presets())
    else {
        return Task::none();
    };
    let Some(root) = app.presets.root.clone() else {
        app.status.show_error(NO_LIBRARY);
        return Task::none();
    };
    let preset = match Preset::of(app.project(), device) {
        Ok(preset) => preset,
        Err(error) => {
            app.status.show_error(format!("Can't save {name}: {error}"));
            return Task::none();
        }
    };
    Task::perform(
        async move { library::save(&root, &preset).map_err(|error| error.to_string()) },
        move |written| Message::Presets(Action::Saved(name.clone(), kind, written)),
    )
}

fn saved(
    app: &mut App,
    device: &str,
    kind: NewDevice,
    written: Result<PathBuf, String>,
) -> Task<Message> {
    let path = match written {
        Ok(path) => path,
        Err(why) => {
            app.status.show_error(format!("Can't save {device}: {why}"));
            return Task::none();
        }
    };
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    app.presets.saved = Some(Place::top(kind).child(&name));
    app.status.show(
        format!("Saved {name} as a {} preset", kind.name()),
        Severity::Notice,
    );
    crate::sidebar::show(app, crate::sidebar::ColumnView::Browser);
    rescan(app)
}

/// Choose the preset just saved, its device's row open and the list scrolled to it. The keyboard
/// stays where it was.
fn show_saved(app: &mut App) -> Task<Message> {
    let Some(place) = app.presets.saved.take() else {
        return Task::none();
    };
    let item = Item::Preset(place);
    if !app.presets.holds(&item) {
        return Task::none();
    }
    let Item::Preset(place) = &item else {
        unreachable!("made just above");
    };
    expand(app, &Item::Device(place.kind), Some(true));
    app.browser.selected = Some(item.clone());
    app.browser.last_press = None;
    super::reveal_row(app, &item)
}

/// List the library again, on a thread of its own, and see there which of the files read have
/// changed since. What was still being read is read again, in case it was before the change.
pub(crate) fn rescan(app: &mut App) -> Task<Message> {
    let state = &mut app.presets;
    let Some(root) = state.root.clone() else {
        return Task::none();
    };
    state.serial += 1;
    state.reading.clear();
    let serial = state.serial;
    let read: Vec<_> = (state.read.iter())
        .map(|(place, read)| (place.clone(), read.source.clone(), read.stamp))
        .collect();
    let scan = async move {
        let changed = read
            .into_iter()
            .filter(|(_, source, was)| stamp(source) != *was)
            .map(|(place, _, was)| (place, was))
            .collect();
        (library::scan(Some(&root)), changed)
    };
    Task::perform(scan, move |(library, changed)| {
        Message::Presets(Action::Scanned(serial, library, changed))
    })
}

/// Take a scan's answer: forget what a changed file held, and let go of anything that has gone.
fn scanned(app: &mut App, library: Library, changed: &[(Place, Stamp)]) {
    let state = &mut app.presets;
    let newly_unreadable = library
        .unreadable
        .iter()
        .find(|found| !state.library.unreadable.contains(found))
        .map(|(path, why)| format!("Can't read {}: {why}", path.display()));
    state.library = library;
    let mut read = std::mem::take(&mut state.read);
    read.retain(|(place, read)| {
        // A load may have read a changed file again since the scan looked at it.
        !(changed.iter()).any(|(changed, was)| changed == place && *was == read.stamp)
            && (state.preset(place)).is_some_and(|file| file.source == read.source)
    });
    state.read = read;
    let mut open = std::mem::take(&mut state.open);
    open.retain(|place| state.folder(place).is_some());
    state.open = open;
    if let Some(why) = newly_unreadable {
        app.status.show_error(why);
    }
    // A preset that has gone leaves its device's row chosen, and nothing in the hand.
    let gone = |item: &Item| match item {
        Item::Folder(place) | Item::Preset(place) if !app.presets.holds(item) => Some(place.kind),
        _ => None,
    };
    let selected = app.browser.selected.as_ref().and_then(gone);
    let dragged = app.device_drag.as_ref().and_then(|drag| gone(&drag.item));
    if let Some(kind) = selected {
        app.browser.selected = Some(Item::Device(kind));
    }
    if dragged.is_some() {
        super::cancel(app);
    }
}

/// Open or close a device's row or a folder (`open` None: whichever it isn't). Closing one over
/// the chosen row chooses the one that closed, so no key acts on a row nobody sees.
pub(super) fn expand(app: &mut App, item: &Item, open: Option<bool>) {
    let Some(place) = app.presets.opens(item) else {
        return;
    };
    let was = app.presets.is_open(&place);
    let open = open.unwrap_or(!was);
    if open && !was {
        app.presets.open.push(place);
    } else if !open {
        app.presets.open.retain(|known| *known != place);
        if let Some(Item::Folder(chosen) | Item::Preset(chosen)) = &app.browser.selected
            && chosen.is_under(&place)
        {
            app.browser.selected = Some(item.clone());
        }
    }
}

/// Why the preset at `place` can't load, as far as is known: a file not read yet has nothing
/// wrong with it.
pub(super) fn refusal(app: &App, place: &Place) -> Option<String> {
    match app.presets.known(place) {
        Some(Ok(_)) => None,
        Some(Err(why)) => Some(cannot_load(place, why)),
        None => (app.presets.preset(place).is_none()).then(|| cannot_load(place, UNLISTED)),
    }
}

const UNLISTED: &str = "it isn't in the library any more";

fn cannot_load(place: &Place, why: &str) -> String {
    format!("Can't load {}: {why}", place.label())
}

/// A load whose file is being read: what was dropped, where, and on which set.
#[derive(Clone, Debug)]
pub(crate) struct Load {
    place: Place,
    target: DropTarget,
    /// `App::project_generation` at the drop.
    set: u64,
    /// The latest scan asked for at the drop.
    serial: u64,
}

impl Load {
    fn new(app: &App, place: &Place, target: DropTarget) -> Self {
        Self {
            place: place.clone(),
            target,
            set: app.project_generation,
            serial: app.presets.serial,
        }
    }
}

/// Load the preset at `place` onto `target`: read what its file holds now, on a thread of its
/// own, and place that when it comes (`loaded`).
pub(super) fn load(app: &mut App, place: &Place, target: DropTarget) -> Task<Message> {
    if let Some(refused) = super::track_refusal(app, &Item::Preset(place.clone()), target) {
        app.status.show_error(refused);
        return Task::none();
    }
    let Some(file) = app.presets.preset(place).cloned() else {
        app.status.show_error(cannot_load(place, UNLISTED));
        return Task::none();
    };
    let load = Load::new(app, place, target);
    let kind = place.kind;
    Task::perform(async move { Read::of(kind, file) }, move |read| {
        Message::Presets(Action::Loaded(load.clone(), read))
    })
}

/// Place what a load's file held, as one edit: on the track and at the place it was dropped on, or
/// nowhere if that has gone or another set was opened since.
fn loaded(app: &mut App, load: Load, read: Read) {
    let Load {
        place,
        target,
        set,
        serial,
    } = load;
    let held = read.held.clone();
    app.presets.keep(place.clone(), serial, read);
    if set != app.project_generation {
        return;
    }
    let preset = match held {
        Ok(preset) => preset,
        Err(why) => {
            app.status.show_error(cannot_load(&place, &why));
            return;
        }
    };
    let (track, at) = match target {
        DropTarget::Column(track) => (track, None),
        DropTarget::Chain { track, before } => (track, Some(before)),
        DropTarget::Empty | DropTarget::Outputs => return,
    };
    let there = app.project().track(track).is_some_and(|track| {
        (at.flatten()).is_none_or(|before| track.devices.iter().any(|d| d.id == before))
    });
    if !there {
        let why = "the place it was dropped on has gone";
        app.status.show_error(cannot_load(&place, why));
        return;
    }
    let at = at.map(ChainGap::before);
    if let Ok(said) = put(app, &place.label(), &preset, Onto::Track { track, at }) {
        app.status.show(said, Severity::Notice);
    }
}

/// Where a preset goes.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Onto {
    /// The end of the track's chain, or a place in it.
    Track {
        track: TrackId,
        at: Option<ChainGap>,
    },
    /// A track of its own, added at the end.
    NewTrack,
}

/// Put `preset` on a track as one undo step, and select it. What the status bar should then say;
/// or why it was refused, which it says already, with nothing changed.
pub(crate) fn put(
    app: &mut App,
    label: &str,
    preset: &Preset,
    onto: Onto,
) -> Result<String, String> {
    let boxed = Box::new(preset.clone());
    let (onto, edit) = match onto {
        Onto::Track { track, at } => {
            let preset = boxed;
            (Some(track), ProjectEdit::LoadPreset { track, preset, at })
        }
        Onto::NewTrack => {
            let (name, preset) = (crate::edit_actions::next_track_name(app), boxed);
            (None, ProjectEdit::LoadPresetOnNewTrack { name, preset })
        }
    };
    let found = preset.outputs_in(app.project(), onto);
    let before = onto.map_or_else(Vec::new, |track| devices_of(app, track));
    let outputs = app.project().outputs.len();
    // A step of its own, whatever is under the pointer or the keys when the file comes.
    let placed = crate::gesture_steps::isolated(app, |app| {
        crate::edit_actions::run_edit(app, Command::Edit(edit))
    });
    if !placed {
        let mut why = app.status.message().unwrap_or_default().to_owned();
        if onto.is_none() {
            why = format!("Can't load {label}: {why}");
            app.status.show_error(why.clone());
        }
        return Err(why);
    }
    let track = onto.unwrap_or_else(|| last_track(app.project()));
    let project = app.project();
    // The Outputs it added come last, in the order the preset names them.
    let mut added = project.outputs[outputs..].iter().map(|output| output.id);
    let sending: Vec<String> = found
        .into_iter()
        .filter_map(|found| project.destination(found.or_else(|| added.next())?))
        .filter_map(|output| {
            let to = &output.output.as_ref()?.destination;
            Some(format!("{} ({}:{})", output.name, to.host, to.port))
        })
        .collect();
    let name = project
        .track(track)
        .map(|track| track.name.clone())
        .unwrap_or_default();
    let mut text = format!("Loaded {label} on {name}");
    if let Some(entries) = entries(preset) {
        text.push_str(&format!(": {entries}"));
    }
    if !sending.is_empty() {
        text.push_str(&format!(", sending to {}", sending.join(" and ")));
    }
    if let Some(device) = devices_of(app, track)
        .into_iter()
        .find(|device| !before.contains(device))
    {
        super::select_device(app, track, device);
    }
    Ok(text)
}

/// The track an edit just added.
fn last_track(project: &Project) -> TrackId {
    project.tracks.last().expect("one was just added").id
}

fn devices_of(app: &App, track: TrackId) -> Vec<DeviceId> {
    app.project()
        .track(track)
        .map(|track| track.devices.iter().map(|device| device.id).collect())
        .unwrap_or_default()
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// How many entries a Control Surface has, or rows a Triggers.
fn entries(preset: &Preset) -> Option<String> {
    if let Some(surface) = preset.device.surface_view(&preset.definitions) {
        let entries = surface.events().len() + surface.parameters().len();
        return Some(plural(entries, "entry", "entries"));
    }
    match &preset.device.kind {
        DeviceKind::Triggers(triggers) => Some(plural(triggers.entries.len(), "row", "rows")),
        _ => None,
    }
}

// ---- The menu, and the file manager -----------------------------------------------------------

/// What a click that leaves qtable for its files is called.
pub(crate) const SHOW: &str = if cfg!(target_os = "macos") {
    "Show in Finder"
} else {
    "Show in File Manager"
};

fn menu(app: &mut App, item: Item) {
    app.focus = crate::focus::Focus::Browser;
    app.control_focus.clear();
    app.browser.selected = Some(item.clone());
    app.browser.last_press = None;
    app.open_overlay(crate::overlay::Overlay::Context(OpenMenu {
        at: app.cursor,
        target: MenuTarget::Preset(item),
    }));
}

pub(crate) fn menu_entries(app: &App, item: &Item) -> Vec<Entry> {
    let shown = app.presets.shown_by(item).is_some();
    let info = if shown {
        Id::ShowInFinder
    } else {
        Id::ShowInFinderShipped
    };
    vec![command(
        SHOW,
        "",
        Message::Presets(Action::Show(item.clone())),
        info,
        shown,
    )]
}

/// Save Preset in a device's title bar menu; None on a kind that has no presets.
pub(crate) fn save_entry(app: &App, device: DeviceId) -> Option<Entry> {
    let (_, held) = app.project().device(device)?;
    held.kind.has_presets().then(|| {
        command(
            "Save Preset",
            "",
            Message::Presets(Action::Save(device)),
            Id::SavePreset,
            true,
        )
    })
}

/// Something to show in the file manager.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shown {
    path: PathBuf,
    /// Open the folder itself, making it if it isn't there, rather than point it out in the
    /// folder it is in.
    inside: bool,
}

impl Shown {
    fn folder(path: PathBuf) -> Self {
        Self { path, inside: true }
    }

    fn item(path: PathBuf) -> Self {
        Self {
            path,
            inside: false,
        }
    }

    fn open(self) -> Task<Message> {
        Task::perform(
            async move {
                let made = match self.inside {
                    true => std::fs::create_dir_all(&self.path),
                    false => Ok(()),
                };
                made.and_then(|()| file_manager(&self.path, self.inside))
                    .map_err(|error| format!("Can't show {}: {error}", self.path.display()))
            },
            |shown| Message::Presets(Action::Shown(shown)),
        )
    }
}

#[cfg(not(test))]
fn file_manager(path: &Path, inside: bool) -> std::io::Result<()> {
    use std::process::Command;
    let status = if cfg!(target_os = "macos") {
        let mut open = Command::new("open");
        if !inside {
            open.arg("-R");
        }
        open.arg(path).status()?
    } else {
        // No file manager's own way to point a file out is common to all of them.
        let folder = if inside {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        Command::new("xdg-open").arg(folder).status()?
    };
    if status.success() {
        return Ok(());
    }
    Err(std::io::Error::other("the file manager refused it"))
}

#[cfg(test)]
thread_local! {
    /// What a test would have shown, in place of a real window.
    static OPENED: std::cell::RefCell<Vec<(PathBuf, bool)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
fn file_manager(path: &Path, inside: bool) -> std::io::Result<()> {
    OPENED.with_borrow_mut(|opened| opened.push((path.to_owned(), inside)));
    Ok(())
}

// ---- The rows ---------------------------------------------------------------------------------

/// A device's row, then its open presets.
pub(super) fn view(app: &App, kind: NewDevice) -> Element<'_, Message> {
    let device = row(app, Item::Device(kind), 0);
    let under = app.presets.rows(kind).into_iter().map(|item| {
        let (Item::Folder(place) | Item::Preset(place)) = &item else {
            unreachable!("only folders and presets are under a device");
        };
        let depth = place.path.len();
        row(app, item, depth)
    });
    iced::widget::column(std::iter::once(device).chain(under)).into()
}

fn row(app: &App, item: Item, depth: usize) -> Element<'_, Message> {
    use crate::control::help::Help;
    let (name, about) = match &item {
        Item::Device(kind) => (format!("▣ {}", kind.name()), None),
        Item::Folder(place) => (
            place.name().to_owned(),
            Some((Id::PresetFolder, Subject::PresetFolder(place.clone()))),
        ),
        Item::Preset(place) => (
            place.name().to_owned(),
            Some((Id::Preset, Subject::Preset(place.clone()))),
        ),
        Item::Node(_) | Item::App(_) => unreachable!("a receiver's row is its section's"),
    };
    let dim = match &item {
        Item::Preset(place) => matches!(app.presets.known(place), Some(Err(_))),
        Item::Folder(place) => app.presets.unreadable(place).is_some(),
        _ => false,
    };
    let opens = app.presets.opens(&item).map(|place| {
        (
            app.presets.is_open(&place),
            Message::Presets(Action::Toggle(item.clone())),
        )
    });
    let drawn = tree_row::view(
        app,
        TreeRow {
            depth,
            opens,
            name,
            aside: None,
            chosen: app.browser.selected.as_ref() == Some(&item),
            dim,
            menu: app
                .presets
                .holds(&item)
                .then(|| Message::Presets(Action::Menu(item.clone()))),
            press: Message::Browser(BrowserAction::Press(item)),
        },
    );
    match about {
        Some((id, subject)) => drawn.info_about(id, subject, Message::Info),
        None => drawn,
    }
}

// ---- The Info View ----------------------------------------------------------------------------

impl State {
    /// Why the user's folder at `place` couldn't be read.
    fn unreadable(&self, place: &Place) -> Option<&str> {
        let path = self.folder(place)?.path.as_ref()?;
        self.library
            .unreadable
            .iter()
            .find(|(known, _)| known == path)
            .map(|(_, why)| why.as_str())
    }

    /// Where a path of the user's is, from the library's own folder down.
    fn in_library(&self, path: &Path) -> String {
        let below = self
            .root
            .as_ref()
            .and_then(|root| path.strip_prefix(root).ok());
        format!("In your library: {}", below.unwrap_or(path).display())
    }
}

const SHIPPED: &str = "Shipped with qtable";

/// What the Info View adds for a folder or a preset, line by line, each with whether it reads dim.
pub(crate) fn info_lines(state: &State, subject: &Subject) -> Vec<(String, bool)> {
    match subject {
        Subject::PresetFolder(place) => {
            let Some(folder) = state.folder(place) else {
                return Vec::new();
            };
            let holds = format!(
                "{}, {}",
                plural(folder.folders.len(), "folder", "folders"),
                plural(folder.presets.len(), "preset", "presets"),
            );
            let whose = match &folder.path {
                Some(path) => state.in_library(path),
                None => SHIPPED.to_owned(),
            };
            match state.unreadable(place) {
                Some(why) => vec![(format!("Can't read it: {why}"), false), (whose, true)],
                None => vec![(holds, false), (whose, true)],
            }
        }
        Subject::Preset(place) => {
            let Some(file) = state.preset(place) else {
                return Vec::new();
            };
            let mut lines = match state.known(place) {
                Some(Ok(preset)) => about(preset),
                Some(Err(why)) => vec![(format!("Can't load it: {why}"), false)],
                None => Vec::new(),
            };
            lines.push((
                match &file.source {
                    PresetSource::User(path) => state.in_library(path),
                    PresetSource::Shipped(_) => SHIPPED.to_owned(),
                },
                true,
            ));
            lines
        }
        _ => Vec::new(),
    }
}

fn about(preset: &Preset) -> Vec<(String, bool)> {
    let mut lines = Vec::new();
    let mut say = |line: String| lines.push((line, false));
    if let Some(surface) = preset.device.surface_view(&preset.definitions) {
        let (events, parameters) = (surface.events(), surface.parameters());
        if !surface.definition.description.is_empty() {
            say(surface.definition.description.clone());
        }
        say(format!(
            "{}: {}, {}",
            plural(events.len() + parameters.len(), "entry", "entries"),
            plural(events.len(), "event", "events"),
            plural(parameters.len(), "parameter", "parameters"),
        ));
        if !surface.path().is_empty() {
            say(format!("Target Path: {}", surface.path().as_str()));
        }
        let mut paths = (events.iter().map(|event| &event.path))
            .chain(parameters.iter().map(|parameter| &parameter.path))
            .peekable();
        if paths.peek().is_some() && paths.all(|path| matches!(path, OscAddress::Absolute(_))) {
            say(
                "Its entries hold whole addresses, so its Target Path doesn't move them."
                    .to_owned(),
            );
        }
    }
    match &preset.device.kind {
        DeviceKind::Particles(particles) => {
            let settings = &particles.settings;
            let bounds = &settings.bounds;
            say(format!(
                "{}, x {} to {}, y {} to {} {}",
                settings.form.label(),
                bounds.x_min,
                bounds.x_max,
                bounds.y_min,
                bounds.y_max,
                settings.units
            ));
            say(format!("Update: {}", settings.update.address.text()));
            say(format!(
                "Seed {}, id offset {}: two loads make the same points under the same ids, until \
                 you change one.",
                settings.seed, settings.id_offset
            ));
        }
        DeviceKind::Remap(remap) => {
            let messages = match remap.messages.as_str() {
                "" => "everything",
                path => path,
            };
            let numbers = plural(remap.rows.len(), "number", "numbers");
            say(format!("Messages: {messages}, {numbers}"));
            if !remap.send_as.is_empty() {
                say(format!("Send As: {}", remap.send_as));
            }
        }
        DeviceKind::Triggers(triggers) => {
            say(plural(triggers.entries.len(), "row", "rows"));
            if !triggers.path.is_empty() {
                say(format!("Path: {}", triggers.path.as_str()));
            }
        }
        _ => {}
    }
    for output in &preset.outputs {
        let to = &output.output.destination;
        say(format!(
            "Sends to {} ({}:{})",
            output.name, to.host, to.port
        ));
    }
    lines
}
