//! What the trees of the library's files share, the devices' presets and the scripts' alike: where a name
//! leads, the rows that are open, and what is known of files read on a thread of their own.
//!
//! `P` is a row's place in its own tree, and `H` what its file holds.
use qtable_engine::library::{PresetFile, PresetFolder, PresetSource};
use std::time::SystemTime;

/// The folder `path` leads to from `top`: `top` itself for none.
pub(super) fn folder<'a>(top: &'a PresetFolder, path: &[String]) -> Option<&'a PresetFolder> {
    path.iter().try_fold(top, |at, name| {
        at.folders.iter().find(|folder| folder.name == *name)
    })
}

/// The file `path` leads to from `top`.
pub(super) fn file<'a>(top: &'a PresetFolder, path: &[String]) -> Option<&'a PresetFile> {
    let (name, above) = path.split_last()?;
    let files = &folder(top, above)?.presets;
    files.iter().find(|file| file.name == *name)
}

/// Gives `row` everything that shows under `folder`, which is at `at`, top to bottom: its path, and whether it is a
/// folder. Folders come first, each with what is under it if it is `open`.
pub(super) fn walk(
    folder: &PresetFolder,
    at: &[String],
    open: &dyn Fn(&[String]) -> bool,
    row: &mut dyn FnMut(Vec<String>, bool),
) {
    if !open(at) {
        return;
    }
    let below = |name: &String| [at, std::slice::from_ref(name)].concat();
    for folder in &folder.folders {
        let path = below(&folder.name);
        row(path.clone(), true);
        walk(folder, &path, open, row);
    }
    for file in &folder.presets {
        row(below(&file.name), false);
    }
}

/// A file's date and size when it was read.
pub(super) type Stamp = Option<(SystemTime, u64)>;

/// It asks the disk, so only a task may call it.
fn stamp(source: &PresetSource) -> Stamp {
    let PresetSource::User(path) = source else {
        return None;
    };
    let about = std::fs::metadata(path).ok()?;
    Some((about.modified().ok()?, about.len()))
}

/// What a file held when it was last read, and the file's date and size then.
#[derive(Clone, Debug)]
pub(crate) struct Read<H> {
    source: PresetSource,
    pub(super) stamp: Stamp,
    pub(super) held: Result<H, String>,
}

impl<H> Read<H> {
    /// What `read` makes of `file`. It asks the disk, so only a task may call it.
    pub(super) fn of(
        file: PresetFile,
        read: impl FnOnce(&PresetFile) -> Result<H, String>,
    ) -> Self {
        // Before the text, so a file written meanwhile reads as changed at the next scan.
        let stamp = stamp(&file.source);
        let held = read(&file);
        Self {
            source: file.source,
            stamp,
            held,
        }
    }
}

/// The files read so far, and those being read.
pub(super) struct Files<P, H> {
    pub(super) read: Vec<(P, Read<H>)>,
    /// For the rows that asked.
    reading: Vec<P>,
}

impl<P, H> Default for Files<P, H> {
    fn default() -> Self {
        Self {
            read: Vec::new(),
            reading: Vec::new(),
        }
    }
}

impl<P: PartialEq + Clone, H> Files<P, H> {
    /// What the file at `place` holds, or why it can't load; None until it has been read.
    pub(super) fn known(&self, place: &P) -> Option<&Result<H, String>> {
        let (_, read) = self.read.iter().find(|(known, _)| known == place)?;
        Some(&read.held)
    }

    /// Whether the file at `place` is to be read: not known, and not being read already. It counts as being read
    /// from then on.
    pub(super) fn wants(&mut self, place: &P) -> bool {
        let wanted = self.known(place).is_none() && !self.reading.contains(place);
        if wanted {
            self.reading.push(place.clone());
        }
        wanted
    }

    pub(super) fn answered(&mut self, place: &P) {
        self.reading.retain(|known| known != place);
    }

    /// Keeps what a file held, unless the tree has another file at its place now, or none: `listed`.
    pub(super) fn keep(&mut self, place: P, read: Read<H>, listed: Option<&PresetFile>) {
        if listed.is_some_and(|file| file.source == read.source) {
            self.read.retain(|(known, _)| *known != place);
            self.read.push((place, read));
        }
    }

    /// The files read, for `changed` to look at. What is still being read is read again, in case it was before the
    /// change.
    pub(super) fn look_again(&mut self) -> Vec<(P, PresetSource, Stamp)> {
        self.reading.clear();
        (self.read.iter())
            .map(|(place, read)| (place.clone(), read.source.clone(), read.stamp))
            .collect()
    }

    /// Forgets what a changed file held, and one that `listed` no longer has.
    pub(super) fn forget<'a>(
        &mut self,
        changed: &[(P, Stamp)],
        listed: impl Fn(&P) -> Option<&'a PresetFile>,
    ) {
        self.read.retain(|(place, read)| {
            // A load may have read a changed file again since the scan looked at it.
            !(changed.iter()).any(|(changed, was)| changed == place && *was == read.stamp)
                && listed(place).is_some_and(|file| file.source == read.source)
        });
    }
}

/// Which of the files read have changed since. It asks the disk, so only a task may call it.
pub(super) fn changed<P>(read: Vec<(P, PresetSource, Stamp)>) -> Vec<(P, Stamp)> {
    (read.into_iter())
        .filter(|(_, source, was)| stamp(source) != *was)
        .map(|(place, _, was)| (place, was))
        .collect()
}
