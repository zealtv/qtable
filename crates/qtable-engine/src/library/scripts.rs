//! Script presets: the texts of clips' scripts, in files outside any set (decided 2027-01-01).
//!
//! A file is the text and nothing else: UTF-8, with no header, so any editor opens it. Its name is the
//! preset's. They are a folder tree of their own, `Scripts` beside `Presets`, with any folders inside, and
//! [`scan`](super::scan) lists both. Nothing here reads what a text says: one with a mistake, or in a
//! language no build plays yet, is a preset like another.
use std::fs;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use super::{PresetFile, PresetFolder, PresetSource, Shipped, name_for_file, new_file, ships};

/// A script preset's extension, without the dot.
pub const EXTENSION: &str = "qscript";

/// The library's folder of script presets.
const SCRIPTS: &str = "Scripts";

/// The longest text that is read, in bytes: far past any script a person writes, so that a file which is
/// no script isn't read whole.
pub const LONGEST: usize = 1 << 20;

/// One of [`SHIPPED`]: the file at its place under `crates/qtable-engine/library/Scripts`.
macro_rules! shipped {
    ($path:literal) => {
        Shipped {
            path: $path,
            text: include_str!(concat!("../../library/Scripts/", $path, ".qscript")),
        }
    };
}

/// The script presets qtable ships, read-only, each at its place under `library/Scripts`.
pub(super) const SHIPPED: &[Shipped] = &[
    shipped!("Examples/Beat with a Fill"),
    shipped!("Examples/Build-up"),
    shipped!("Examples/Busy Hats"),
    shipped!("Examples/Chords and Bass"),
    shipped!("Examples/Filter Sweep"),
    shipped!("Examples/Five Against Seven"),
    shipped!("Examples/Melody"),
    shipped!("Examples/Moving Chords"),
];

/// The folder the script presets are in, inside the library at `root`.
pub fn folder(root: &Path) -> PathBuf {
    root.join(SCRIPTS)
}

/// The script presets' folder, holding the shipped ones, for the user's to be laid over.
pub(super) fn shipped_folder(shipped: &[Shipped]) -> PresetFolder {
    let mut folder = PresetFolder::named(SCRIPTS);
    for preset in shipped {
        folder.put_at(preset.path, preset.text);
    }
    folder
}

/// The text a script preset holds, word for word but for a byte order mark, which some editors put first.
/// Or why it can't be a clip's script.
pub fn read(file: &PresetFile) -> Result<String, String> {
    let bytes = match &file.source {
        PresetSource::Shipped(text) => return Ok((*text).to_owned()),
        PresetSource::User(path) => bytes(path).map_err(|error| error.to_string())?,
    };
    let Some(bytes) = bytes else {
        return Err(format!(
            "it is longer than {} KB, the most a script preset may be",
            LONGEST / 1024
        ));
    };
    let text = String::from_utf8(bytes).map_err(|_| "it isn't UTF-8 text".to_owned())?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if text.trim().is_empty() {
        return Err("it holds no text".to_owned());
    }
    let most = crate::script::MAX_LINES;
    if text.lines().nth(most).is_some() {
        return Err(format!("a script takes at most {most} lines"));
    }
    Ok(text.to_owned())
}

/// What the file at `path` holds; None for one that is too long, which is not read to its end.
fn bytes(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    let most = LONGEST as u64 + 1;
    fs::File::open(path)?.take(most).read_to_end(&mut bytes)?;
    Ok((bytes.len() <= LONGEST).then_some(bytes))
}

/// Save `text` as a new file at the top of the script presets in the library at `root`, making the folder
/// if it isn't there. The file is named after the clip, `name`, or `Script` for one with no name; a name
/// already taken there gets a number, so a save never replaces a preset. The path it wrote.
pub fn save(root: &Path, name: &str, text: &str) -> io::Result<PathBuf> {
    save_beside(root, name, text, SHIPPED)
}

pub(super) fn save_beside(
    root: &Path,
    name: &str,
    text: &str,
    shipped: &[Shipped],
) -> io::Result<PathBuf> {
    let name = name_for_file(name, "Script");
    let path = new_file(&folder(root), &name, EXTENSION, |name| ships(shipped, name))?;
    if let Err(error) = fs::write(&path, text) {
        // The file is this save's own, whatever part of the text it holds.
        let _ = fs::remove_file(&path);
        return Err(error);
    }
    Ok(path)
}
