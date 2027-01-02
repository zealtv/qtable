//! The library: device presets, in files outside any set (decided 2026-12-21), and script presets
//! ([`scripts`]).
//!
//! A preset file is an ordinary set, in the set's own format, under an extension of its own
//! (`.qpreset`): one track holding the one device, no clips, and the Outputs the track routes to.
//! So it opens as a set opens, an older one reads through the same frozen readers, and it needs no
//! second format. A file that holds more (someone opened it and added to it) still offers its first
//! track's first device, and the rest is ignored.
//!
//! On disk the presets are a folder tree, `Presets/<device>/…`, one file per preset, with any
//! folders inside. [`scan`] lists the user's tree laid over the one that ships in the binary. It
//! reads names only; [`PresetFile::read`] reads a file, when a client needs what is in it.
//!
//! Nothing here touches a set: `ProjectEdit::LoadPreset` places what a file held, and a set never
//! reads the library.
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::edit::{self, Preset, ProjectEdit};
use crate::file::{self, FileError};
use crate::model::{ModelError, NewDevice, Project, Route};

pub mod scripts;

/// A preset file's extension, without the dot.
pub const EXTENSION: &str = "qpreset";

/// The library's folder of presets, which holds one folder per device.
const PRESETS: &str = "Presets";

/// Read the preset in the file at `path`.
pub fn read(path: impl AsRef<Path>) -> Result<Preset, FileError> {
    preset_in(&file::load(path)?)
}

/// The preset a preset file's set holds: its first track's first device.
fn preset_in(project: &Project) -> Result<Preset, FileError> {
    let device = project
        .tracks
        .first()
        .and_then(|track| track.devices.first())
        .ok_or_else(|| ModelError("a preset's first track holds no device".into()));
    device
        .and_then(|device| Preset::of(project, device.id))
        .map_err(FileError::Model)
}

/// Write `preset` to `path`, replacing any file there, as `file::save` writes a set. The folder
/// must exist.
pub fn write(path: impl AsRef<Path>, preset: &Preset) -> Result<(), FileError> {
    file::save(path, &preset_set(preset).map_err(FileError::Model)?)
}

/// The longest name a new file takes, in bytes: room under the usual limit of 255 for a number, the
/// extension and the writer's temporary suffix.
const LONGEST: usize = 200;

/// Save `preset` as a new file in its device's folder of the library at `root`, making the folder
/// if it isn't there. The file is named after the device; a name already taken there, by a preset
/// that ships too, gets a number: `Seat`, `Seat 2`. So a save never replaces a preset. The path it
/// wrote.
pub fn save(root: &Path, preset: &Preset) -> Result<PathBuf, FileError> {
    save_beside(root, preset, SHIPPED)
}

fn save_beside(root: &Path, preset: &Preset, shipped: &[Shipped]) -> Result<PathBuf, FileError> {
    let holds = std::mem::discriminant(&preset.device.kind);
    let kind = NewDevice::ALL
        .iter()
        .copied()
        .find(|kind| std::mem::discriminant(&kind.kind()) == holds)
        .expect("every device kind can be made new");
    let name = name_for_file(&preset.device.name, kind.name());
    let path = new_file(&device_folder(root, kind), &name, EXTENSION, |name| {
        ships(shipped, &format!("{}/{name}", kind.name()))
    })
    .map_err(FileError::Io)?;
    if let Err(error) = write(&path, preset) {
        // Nothing was written, unless only the last step, syncing the folder, failed.
        if fs::metadata(&path).is_ok_and(|file| file.len() == 0) {
            let _ = fs::remove_file(&path);
        }
        return Err(error);
    }
    Ok(path)
}

/// Whether one of `shipped` is at `place`, whatever the case.
fn ships(shipped: &[Shipped], place: &str) -> bool {
    let place = place.to_lowercase();
    shipped
        .iter()
        .any(|shipped| shipped.path.to_lowercase() == place)
}

/// Make an empty file called `name` in `folder`, and the folder if it isn't there. A name that is there
/// already, or that `taken` says has gone, gets a number: `Seat`, `Seat 2`. The path it made.
fn new_file(
    folder: &Path,
    name: &str,
    extension: &str,
    taken: impl Fn(&str) -> bool,
) -> io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let paths = std::iter::once(name.to_owned())
        .chain((2u32..).map(|number| format!("{name} {number}")))
        .filter(|name| !taken(name))
        .map(|name| folder.join(format!("{name}.{extension}")));
    for path in paths {
        // Take the name before writing, since a write replaces whatever has it: another save
        // may be looking for one too. A broken link still has its name.
        let made = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path);
        match made {
            Ok(_) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    unreachable!("some number is free")
}

/// `name` as a file can carry it. A `/`, `\\`, `:` or control character becomes `-`; a leading dot
/// would hide the file, so it goes; a name with nothing left is `otherwise`.
fn name_for_file(name: &str, otherwise: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let mut name = name.trim_start_matches(['.', ' ']);
    let end = name.floor_char_boundary(LONGEST);
    name = name[..end].trim_end();
    if name.is_empty() {
        return otherwise.to_owned();
    }
    name.to_owned()
}

/// A set holding `preset` and nothing else: what a load into an empty set makes. With no Output
/// named, its track sends to Main, as a new track does, so the file opens as any new set would;
/// a read never counts Main.
fn preset_set(preset: &Preset) -> Result<Project, ModelError> {
    let mut project = Project::default();
    edit::apply(
        &mut project,
        ProjectEdit::AddTrack {
            name: preset.device.name.clone(),
        },
    )?;
    let track = project.tracks[0].id;
    if !preset.outputs.is_empty() {
        project.tracks[0].route = Route::empty();
    }
    edit::apply(
        &mut project,
        ProjectEdit::LoadPreset {
            track,
            preset: Box::new(preset.clone()),
            at: None,
        },
    )?;
    Ok(project)
}

/// Where the user's library is: `QTABLE_LIBRARY_PATH`, else `qtable/User Library` in the
/// Documents folder, where it can be seen and sorted by hand. None when neither is known. It need
/// not exist.
pub fn user_folder() -> Option<PathBuf> {
    user_folder_from(
        std::env::var_os("QTABLE_LIBRARY_PATH").as_deref(),
        std::env::var_os("HOME").as_deref(),
    )
}

fn user_folder_from(chosen: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    let set = |value: Option<&OsStr>| value.filter(|value| !value.is_empty()).map(PathBuf::from);
    set(chosen).or_else(|| Some(set(home)?.join("Documents/qtable/User Library")))
}

/// The folder a kind's presets are in, inside the library at `root`: named as the Browser names
/// the device.
pub fn device_folder(root: &Path, kind: NewDevice) -> PathBuf {
    root.join(PRESETS).join(kind.name())
}

/// A preset built into the binary.
#[derive(Clone, Copy, Debug)]
struct Shipped {
    /// Its place under `Presets`, with `/` between the parts and no extension:
    /// `Control Surface/Some receiver/Song`.
    path: &'static str,
    text: &'static str,
}

/// One of [`SHIPPED`]: the file at its place under `crates/qtable-engine/library/Presets`.
macro_rules! shipped {
    ($path:literal) => {
        Shipped {
            path: $path,
            text: include_str!(concat!("../library/Presets/", $path, ".qpreset")),
        }
    };
}

/// The presets qtable ships, read-only. Each is a claim about someone else's software at one time,
/// so its definition's description says what it was checked against and when. An entry's key never
/// changes, nor an argument's, whatever becomes of its address: clips and mappings name the key.
const SHIPPED: &[Shipped] = &[
    shipped!("Control Surface/AbletonOSC/Clip"),
    shipped!("Control Surface/AbletonOSC/Song"),
    shipped!("Control Surface/AbletonOSC/Track"),
    shipped!("Control Surface/Resolume/Clip"),
    shipped!("Control Surface/Resolume/Composition"),
    shipped!("Control Surface/Resolume/Layer"),
];

/// Where a preset is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresetSource {
    /// A file in the user's library.
    User(PathBuf),
    /// Built into qtable: the file's text.
    Shipped(&'static str),
}

/// One preset in the tree: a name and where to read it. Listing it says nothing about whether it
/// reads, or whether it holds the device whose folder it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetFile {
    /// The file's name without its extension.
    pub name: String,
    pub source: PresetSource,
}

impl PresetFile {
    pub fn read(&self) -> Result<Preset, FileError> {
        match &self.source {
            PresetSource::User(path) => read(path),
            PresetSource::Shipped(text) => preset_in(&file::parse(text)?),
        }
    }
}

/// A folder of the tree. A folder of the user's and a shipped one with the same place and name are
/// one folder here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PresetFolder {
    pub name: String,
    /// Where it is in the user's library; None for one that only ships.
    pub path: Option<PathBuf>,
    /// By name, whatever the case, as `presets` are.
    pub folders: Vec<PresetFolder>,
    pub presets: Vec<PresetFile>,
}

impl PresetFolder {
    fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ..Self::default()
        }
    }

    /// Whether it holds nothing, not even an empty folder.
    pub fn is_empty(&self) -> bool {
        self.folders.is_empty() && self.presets.is_empty()
    }

    fn folder(&mut self, name: &str) -> &mut PresetFolder {
        let index = self
            .folders
            .iter()
            .position(|folder| folder.name == name)
            .unwrap_or_else(|| {
                self.folders.push(Self::named(name));
                self.folders.len() - 1
            });
        &mut self.folders[index]
    }

    /// Add a preset, in place of one with its name.
    fn put(&mut self, preset: PresetFile) {
        match self.presets.iter_mut().find(|p| p.name == preset.name) {
            Some(same) => *same = preset,
            None => self.presets.push(preset),
        }
    }

    /// Add a shipped preset at `place`, the folders down to it and its name with `/` between them.
    fn put_at(&mut self, place: &str, text: &'static str) {
        let mut parts = place.split('/');
        let Some(name) = parts.next_back() else {
            return;
        };
        parts
            .fold(self, |folder, part| folder.folder(part))
            .put(PresetFile {
                name: name.to_owned(),
                source: PresetSource::Shipped(text),
            });
    }

    fn sort(&mut self) {
        let key = |name: &str| (name.to_lowercase(), name.to_owned());
        self.folders.sort_by_cached_key(|folder| key(&folder.name));
        self.presets.sort_by_cached_key(|preset| key(&preset.name));
        for folder in &mut self.folders {
            folder.sort();
        }
    }
}

/// What a scan found.
#[derive(Clone, Debug, PartialEq)]
pub struct Library {
    /// Every device that has presets, in the Browser's order, with its folder, which may be
    /// empty.
    pub devices: Vec<(NewDevice, PresetFolder)>,
    /// The script presets, whose folder may be empty.
    pub scripts: PresetFolder,
    /// Folders of the user's that couldn't be read, each with why. A missing one isn't listed.
    pub unreadable: Vec<(PathBuf, String)>,
}

impl Library {
    /// The folder of a device that has presets.
    pub fn device(&self, kind: NewDevice) -> Option<&PresetFolder> {
        let mut devices = self.devices.iter();
        devices.find_map(|(known, folder)| (*known == kind).then_some(folder))
    }
}

/// List the presets in the user's library at `user` laid over the shipped ones. A file of the
/// user's takes the place of a shipped preset with the same place and name, so a stale one can be
/// corrected. Only `.qpreset` files are presets, and `.qscript` ones in the scripts' folder; any other
/// file is ignored, and so is anything whose name starts with a dot.
pub fn scan(user: Option<&Path>) -> Library {
    scan_over(user, SHIPPED, scripts::SHIPPED)
}

fn scan_over(user: Option<&Path>, shipped: &[Shipped], shipped_scripts: &[Shipped]) -> Library {
    let mut unreadable = Vec::new();
    let mut lay = |folder: &mut PresetFolder, path: PathBuf, extension: &str| {
        read_folder(folder, path, extension, &mut Vec::new(), &mut unreadable);
        folder.sort();
    };
    let devices = NewDevice::ALL
        .iter()
        .filter(|kind| kind.kind().has_presets())
        .map(|&kind| {
            let mut folder = PresetFolder::named(kind.name());
            for preset in shipped {
                let below = preset.path.strip_prefix(kind.name());
                if let Some(place) = below.and_then(|path| path.strip_prefix('/')) {
                    folder.put_at(place, preset.text);
                }
            }
            match user {
                Some(user) => lay(&mut folder, device_folder(user, kind), EXTENSION),
                None => folder.sort(),
            }
            (kind, folder)
        })
        .collect();
    let mut scripts = scripts::shipped_folder(shipped_scripts);
    match user {
        Some(user) => lay(&mut scripts, scripts::folder(user), scripts::EXTENSION),
        None => scripts.sort(),
    }
    Library {
        devices,
        scripts,
        unreadable,
    }
}

/// Add what the user's folder at `path` holds to `folder`: its folders, and its files with `extension`. `above` holds the real path of every
/// folder this one is inside, so a link back to one of them isn't followed round for ever.
fn read_folder(
    folder: &mut PresetFolder,
    path: PathBuf,
    extension: &str,
    above: &mut Vec<PathBuf>,
    unreadable: &mut Vec<(PathBuf, String)>,
) {
    let listing = fs::canonicalize(&path).and_then(|real| Ok((fs::read_dir(&path)?, real)));
    let (entries, real) = match listing {
        Ok(listing) => listing,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            unreadable.push((path.clone(), error.to_string()));
            folder.path = Some(path);
            return;
        }
    };
    folder.path = Some(path);
    if above.contains(&real) {
        return;
    }
    above.push(real);
    for entry in entries.flatten() {
        let (name, place) = (entry.file_name(), entry.path());
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        // Follows a link, so a linked folder is a folder.
        if place.is_dir() {
            read_folder(folder.folder(&name), place, extension, above, unreadable);
        } else if place
            .extension()
            .is_some_and(|held| held.eq_ignore_ascii_case(extension))
            && let Some(stem) = place.file_stem()
        {
            folder.put(PresetFile {
                name: stem.to_string_lossy().into_owned(),
                source: PresetSource::User(place),
            });
        }
    }
    above.pop();
}

#[cfg(test)]
mod tests;
