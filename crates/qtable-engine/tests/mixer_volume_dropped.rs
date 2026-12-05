//! Format 15 removed the Mixer device: Mixer Volume, its stored output, its envelope lanes and
//! its remote mappings. Every older set that held any of it still loads, without it, and the
//! writer never produces it again.
use qtable_engine::{file, model::*};
use std::{fs, path::PathBuf};

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Every set the repository keeps: the frozen fixtures, the GUI's and the examples.
fn sets() -> Vec<PathBuf> {
    let mut found = Vec::new();
    for root in [
        manifest().join("tests/fixtures"),
        manifest().join("../qtable-gui/tests/fixtures"),
        manifest().join("../../examples"),
    ] {
        for entry in fs::read_dir(root).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "ron") {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// The spellings the Mixer device left in a saved set: its field on a track, the device named in
/// a lane's or a mapping's reference, and Volume's key.
const GONE: [&str; 4] = [
    "mixer_device",
    "device: Mixer",
    "\"volume\"",
    "volume_output",
];

fn holds_mixer(text: &str) -> bool {
    GONE.iter().any(|spelling| text.contains(spelling))
}

#[test]
fn every_set_that_held_a_mixer_loads_without_it_and_saves_without_it() {
    let scratch = std::env::temp_dir().join(format!("qtable-no-mixer-{}", std::process::id()));
    fs::create_dir_all(&scratch).unwrap();
    let mut had_mixer = 0;
    for path in sets() {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let source = fs::read_to_string(&path).unwrap();
        had_mixer += usize::from(holds_mixer(&source));
        let project = file::load(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        // A set kept to show a load that retains invalid paths for repair is not valid.
        if !name.contains("invalid") {
            project.validate().unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        let saved_at = scratch.join(&name);
        file::save(&saved_at, &project).unwrap();
        let saved = fs::read_to_string(&saved_at).unwrap();
        assert!(!holds_mixer(&saved), "{name} still saves a Mixer:\n{saved}");
        assert_eq!(file::load(&saved_at).unwrap(), project, "{name}");
    }
    // The check means something only while the repository still holds older sets that had one.
    assert!(had_mixer >= 8, "only {had_mixer} older sets held a Mixer");
    fs::remove_dir_all(&scratch).unwrap();
}

fn load_text(name: &str, text: &str) -> Result<Project, file::FileError> {
    let path = std::env::temp_dir().join(format!("qtable-{name}-{}.ron", std::process::id()));
    fs::write(&path, text).unwrap();
    let loaded = file::load(&path);
    let _ = fs::remove_file(&path);
    loaded
}

/// The current format has no Mixer to read: a set that still holds one is refused, not dropped,
/// so a newer file never loses a field silently.
#[test]
fn a_current_format_set_that_names_the_mixer_is_refused() {
    let current = |track_field: &str| {
        format!(
            "(version: 16, project: (main: (id: (0), kind: Main, name: \"Main\", \
             route: Outputs([]), slots: [], {track_field} \
             output: (destination: (host: \"127.0.0.1\", port: 9000)))))"
        )
    };
    assert!(load_text("current-clean", &current("")).is_ok());
    let with_device = current("mixer_device: (volume: 0.5),");
    assert!(load_text("current-mixer", &with_device).is_err());
}

/// Older formats read the field and drop it: the track keeps everything else.
#[test]
fn an_older_set_drops_a_stored_volume_and_keeps_the_track() {
    let older = |version: u32| {
        format!(
            "(version: {version}, project: (main: (id: (0), kind: Main, name: \"Main\", \
             route: Outputs([]), slots: [], mixer_device: (volume: 0.5), delay_ms: 7.5, \
             output: (destination: (host: \"127.0.0.1\", port: 9000)))))"
        )
    };
    for version in [6, 7, 8, 9, 10, 11, 12, 13, 14] {
        let project = load_text(&format!("older-{version}"), &older(version))
            .unwrap_or_else(|e| panic!("format {version}: {e}"));
        assert!(project.main.devices.is_empty(), "format {version}");
        assert_eq!(project.main.delay_ms, 7.5, "format {version}");
        assert_eq!(
            project.main.output.as_ref().unwrap().destination.port,
            9000,
            "format {version}"
        );
    }
}
