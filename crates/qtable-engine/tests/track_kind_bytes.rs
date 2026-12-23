//! Every set the repository keeps (the engine's fixtures, the GUI's, the examples and the device
//! presets that ship) is what the
//! writer saves for it: loading it and saving the project gives back the file's own bytes, less
//! any `//` comment lines at its head, and a second save repeats them. So the saved bytes of every
//! track kind stay as they were when `StoredKind` and `TrackKind` became one enum (2026-11-15), and
//! a format change that alters what the writer saves must rewrite the sets with it: run with
//! `QTABLE_BLESS=1` to write the saved bytes back under each file's comment lines.
use qtable_engine::file;
use std::{
    fs,
    path::{Path, PathBuf},
};

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Every `.ron`, `.qtable` and `.qpreset` file the repository keeps as a project.
fn sets() -> Vec<PathBuf> {
    let mut found = Vec::new();
    for root in [
        manifest().join("tests/fixtures"),
        manifest().join("../../examples"),
        manifest().join("../qtable-gui/tests/fixtures"),
    ] {
        for entry in fs::read_dir(&root).unwrap() {
            let path = entry.unwrap().path();
            if path
                .extension()
                .is_some_and(|e| e == "ron" || e == "qtable")
            {
                found.push(path);
            }
        }
    }
    presets(&manifest().join("library/Presets"), &mut found);
    found.sort();
    found
}

/// The presets that ship, in folders of any depth.
fn presets(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            presets(&path, found);
        } else if path.extension().is_some_and(|e| e == "qpreset") {
            found.push(path);
        }
    }
}

/// The file's leading `//` comment lines, and the rest.
fn split_comments(source: &str) -> (&str, &str) {
    let mut at = 0;
    for line in source.split_inclusive('\n') {
        if !line.starts_with("//") {
            break;
        }
        at += line.len();
    }
    source.split_at(at)
}

#[test]
fn every_kept_set_is_what_the_writer_saves_for_it() {
    let scratch = tempfile_dir();
    let bless = std::env::var_os("QTABLE_BLESS").is_some();
    let sets = sets();
    assert!(sets.len() >= 20, "sets went missing: {sets:?}");
    assert!(
        sets.iter()
            .any(|path| path.ends_with("examples/surfaces.qtable")),
        "the examples went missing: {sets:?}"
    );
    assert!(
        sets.iter()
            .any(|path| path.ends_with("AbletonOSC/Song.qpreset")),
        "the presets went missing: {sets:?}"
    );
    let mut kinds = [false; 3];
    for path in sets {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let source = fs::read_to_string(&path).unwrap();
        let (comments, body) = split_comments(&source);
        let project = file::load(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        // A set kept to show a load that retains invalid paths for repair is not valid.
        if !name.contains("invalid") {
            project.validate().unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        let saved_at = scratch.join(&name);
        file::save(&saved_at, &project).unwrap();
        let saved = fs::read_to_string(&saved_at).unwrap();
        file::save(&saved_at, &file::load(&saved_at).unwrap()).unwrap();
        assert_eq!(
            fs::read_to_string(&saved_at).unwrap(),
            saved,
            "{name}: a reload changed the saved bytes"
        );
        for (seen, kind) in kinds.iter_mut().zip(["Group", "Output", "Main"]) {
            *seen |= saved.contains(&format!("kind: {kind},"));
        }
        assert!(
            !saved.contains("kind: Track"),
            "{name}: a plain track must omit its kind"
        );
        if bless {
            fs::write(&path, format!("{comments}{saved}")).unwrap();
        } else {
            assert!(saved == body, "{name}: the writer saves other bytes");
        }
    }
    assert_eq!(
        kinds, [true; 3],
        "the sets must cover Group, Output and Main"
    );
    fs::remove_dir_all(&scratch).unwrap();
}

fn tempfile_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("qtable-kept-sets-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}
