//! Per-machine preferences; never part of a project or its dirty revision.
//!
//! The file reads `(version: 1, midi: (remote: { "Port name": true }))`. Each kind of setting gets
//! its own section, so OSC input and theming can join without renaming anything. A build reads
//! its own version and refuses a newer one, never overwriting what it could not read.
//!
//! The `display` section (the meter kind, from the Settings pane's Display tab) is the first
//! addition, and builds before it reject a section they do not know. So the file says version 2
//! only while the section holds something other than its defaults, and version 1, with no
//! `display`, otherwise: a build from before the section keeps reading a file whose Display
//! settings were never changed, and refuses (rather than misreads or overwrites) one that was.
//! A later section does the same: the file names the lowest version that can hold it.
//!
//! Version 3 adds the Display section's `show_other_envelopes` (the Envelopes tab's *Show other
//! envelopes*, decided 2026-12-16 to default to on). The field is written only while it is off,
//! and only then does the file say version 3, so a version-2 build refuses that file rather than
//! drop the field, and keeps reading every file whose choice was never changed.
//!
//! Version 4 adds the Display section's `zoom`, a whole percent (decided 2026-12-27), by the same rule:
//! written only while it isn't 100, and only then does the file say version 4. The section's `theme`
//! joined version 4 before any release wrote one: a name, written only while it isn't Dark.
//!
//! Version 5 adds the `launch` section, whose `select_on_launch` is on by default (decided 2027-01-01), by
//! the same rule: the section is written only while that is off, and only then does the file say version 5.
//! The Display section's `highlight_script` (the Script tab's Highlight, on by default) joined version 5
//! before any release wrote one: written only while it is off.
//!
//! The first builds stored an unversioned `(remote: {...})` in `settings.ron`. Newer builds
//! read that shape once, when `config.ron` does not exist yet, and write only `config.ron`. They
//! never touch `settings.ron`, so a build from before the version keeps working beside them.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::meter_setting::MeterChoice;
use crate::theme_setting::ThemeChoice;

/// The newest settings format this build reads. It writes the lowest that holds the settings
/// (`Settings::version`).
const VERSION: u32 = 5;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Settings {
    pub midi: Midi,
    pub display: Display,
    pub launch: Launch,
}

impl Settings {
    /// The lowest format that holds these settings, so a build that does not know a section
    /// still reads a file that never needed it.
    fn version(&self) -> u32 {
        if !self.launch.is_default() || !self.display.highlight_script {
            5
        } else if self.display.zoom != FULL_SIZE || !is_dark(&self.display.theme) {
            4
        } else if !self.display.show_other_envelopes {
            3
        } else if self.display.is_default() {
            1
        } else {
            2
        }
    }
}

/// How qtable looks on this machine, whichever project is open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Display {
    /// The meter kind every strip's meter shows.
    #[serde(default)]
    pub meter: MeterChoice,
    /// Whether the Envelopes tab draws the clip's other envelopes faintly behind the chosen one.
    /// On by default; version 3 only, and written only while off.
    #[serde(default = "shown", skip_serializing_if = "is_shown")]
    pub show_other_envelopes: bool,
    /// How large everything is drawn, in percent; version 4 only, and written only while not 100.
    /// It is kept as the file has it, offered or not (`State::zoom` reads it), so saving another
    /// setting never changes it.
    #[serde(default = "full_size", skip_serializing_if = "is_full_size")]
    pub zoom: u32,
    /// The theme's name (`ThemeChoice::name`); version 4 only, and written only while not Dark. Kept as
    /// the file has it, as the zoom is.
    #[serde(default = "dark", skip_serializing_if = "is_dark")]
    pub theme: String,
    /// Whether a clip's script is lit as it plays. On by default; version 5 only, and written only while off.
    #[serde(default = "shown", skip_serializing_if = "is_shown")]
    pub highlight_script: bool,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            meter: MeterChoice::default(),
            show_other_envelopes: true,
            zoom: FULL_SIZE,
            theme: dark(),
            highlight_script: true,
        }
    }
}

/// The zoom of a file that names none.
const FULL_SIZE: u32 = 100;

fn full_size() -> u32 {
    FULL_SIZE
}

/// serde's `skip_serializing_if` passes a reference.
fn is_full_size(percent: &u32) -> bool {
    *percent == FULL_SIZE
}

/// The theme of a file that names none.
fn dark() -> String {
    ThemeChoice::Dark.name().into()
}

fn is_dark(name: &str) -> bool {
    name == ThemeChoice::Dark.name()
}

fn shown() -> bool {
    true
}

/// serde's `skip_serializing_if` passes a reference.
fn is_shown(show: &bool) -> bool {
    *show
}

impl Display {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// What a launch does besides launching, whichever project is open. Version 5 only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Launch {
    /// Whether launching a clip, a group's slot or a scene also selects it.
    #[serde(default = "selects")]
    pub select_on_launch: bool,
}

impl Default for Launch {
    fn default() -> Self {
        Self {
            select_on_launch: selects(),
        }
    }
}

fn selects() -> bool {
    true
}

impl Launch {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Midi {
    /// A MIDI input port's name to its Remote switch.
    #[serde(default)]
    pub remote: BTreeMap<String, bool>,
}

/// The file as stored: the version beside one section per kind of input.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u32,
    #[serde(default)]
    midi: Midi,
    /// Version 2 and later; left out while it holds the defaults.
    #[serde(default, skip_serializing_if = "Display::is_default")]
    display: Display,
    /// Version 5 and later; left out while it holds the defaults.
    #[serde(default, skip_serializing_if = "Launch::is_default")]
    launch: Launch,
}

/// Only the version, read first so a newer file's unknown sections cannot hide it.
#[derive(Deserialize)]
struct Header {
    version: u32,
}

/// The unversioned shape of the first builds.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Unversioned {
    remote: BTreeMap<String, bool>,
}

/// Where settings are read and written.
pub(super) struct Location {
    pub current: PathBuf,
    /// The unversioned file, read once while `current` does not exist.
    pub legacy: Option<PathBuf>,
}

pub(super) fn location() -> Result<Location, String> {
    // A separate path lets unattended MIDI captures leave real preferences alone.
    if let Some(path) = std::env::var_os("QTABLE_SETTINGS_PATH") {
        return Ok(Location {
            current: path.into(),
            legacy: None,
        });
    }
    let root = if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
    };
    let directory = root
        .map(|root| root.join("qtable"))
        .ok_or("Settings location unavailable")?;
    Ok(Location {
        current: directory.join("config.ron"),
        legacy: Some(directory.join("settings.ron")),
    })
}

fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Could not read settings: {error}")),
    }
}

fn unreadable(error: impl std::fmt::Display) -> String {
    format!("Could not read settings: {error}")
}

fn parse(text: &str) -> Result<Settings, String> {
    let header: Header = ron::from_str(text).map_err(unreadable)?;
    match header.version {
        version if version > VERSION => Err(
            "Settings were written by a newer qtable; changes apply for this session only".into(),
        ),
        1..=VERSION => {
            let stored: Stored = ron::from_str(text).map_err(unreadable)?;
            Ok(Settings {
                midi: stored.midi,
                display: stored.display,
                launch: stored.launch,
            })
        }
        _ => Err(unreadable("unknown settings version")),
    }
}

pub(super) fn load(location: &Location) -> Result<Settings, String> {
    if let Some(text) = read(&location.current)? {
        return parse(&text);
    }
    let Some(text) = location.legacy.as_deref().map(read).transpose()?.flatten() else {
        return Ok(Settings::default());
    };
    let old: Unversioned = ron::from_str(&text).map_err(unreadable)?;
    Ok(Settings {
        midi: Midi { remote: old.remote },
        ..Settings::default()
    })
}

pub(super) fn save(path: &Path, settings: &Settings) -> Result<(), String> {
    let save = || -> Result<(), Box<dyn std::error::Error>> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let stored = Stored {
            version: settings.version(),
            midi: settings.midi.clone(),
            display: settings.display.clone(),
            launch: settings.launch.clone(),
        };
        let text = ron::ser::to_string_pretty(&stored, ron::ser::PrettyConfig::default())?;
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let result = (|| -> io::Result<()> {
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            fs::rename(&temporary, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result?;
        Ok(())
    };
    save().map_err(|error| format!("Could not save settings: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh directory holding the two files, removed on drop.
    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "qtable-settings-{name}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn location(&self) -> Location {
            Location {
                current: self.0.join("config.ron"),
                legacy: Some(self.0.join("settings.ron")),
            }
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn with_port(name: &str, on: bool) -> Settings {
        let mut settings = Settings::default();
        settings.midi.remote.insert(name.into(), on);
        settings
    }

    #[test]
    fn preferences_survive_restart_and_missing_ports() {
        let dir = Dir::new("round-trip");
        let location = dir.location();
        let mut settings = load(&location).unwrap();
        assert!(settings.midi.remote.is_empty());
        settings
            .midi
            .remote
            .insert("Disconnected Controller".into(), true);
        save(&location.current, &settings).unwrap();
        assert_eq!(load(&location).unwrap(), settings);
        settings
            .midi
            .remote
            .insert("Disconnected Controller".into(), false);
        save(&location.current, &settings).unwrap();
        assert_eq!(load(&location).unwrap(), settings);
    }

    fn with_meter(choice: MeterChoice) -> Settings {
        let mut settings = with_port("Pad", true);
        settings.display.meter = choice;
        settings
    }

    #[test]
    fn the_meter_choice_survives_a_restart() {
        let dir = Dir::new("meter-round-trip");
        let location = dir.location();
        let settings = with_meter(MeterChoice::AddressBands);
        save(&location.current, &settings).unwrap();
        assert_eq!(load(&location).unwrap(), settings);
        assert_eq!(
            load(&location).unwrap().display.meter,
            MeterChoice::AddressBands
        );
    }

    #[test]
    fn a_file_without_the_display_section_reads_the_default_meter() {
        let dir = Dir::new("meter-old-file");
        let location = dir.location();
        // What every build before the section wrote.
        fs::write(
            &location.current,
            "(version: 1, midi: (remote: {\"Pad\": true}))",
        )
        .unwrap();
        let settings = load(&location).unwrap();
        assert_eq!(settings.display.meter, MeterChoice::PeakFlow);
        assert_eq!(settings.midi.remote.get("Pad"), Some(&true));
        // The unversioned file of the first builds has no section either.
        let _ = fs::remove_file(&location.current);
        fs::write(location.legacy.as_ref().unwrap(), "(remote: {})").unwrap();
        assert_eq!(load(&location).unwrap().display, Display::default());
    }

    #[test]
    fn default_display_settings_leave_the_file_readable_by_a_build_before_the_section() {
        let dir = Dir::new("meter-default");
        let location = dir.location();
        save(&location.current, &with_meter(MeterChoice::PeakFlow)).unwrap();
        let text = fs::read_to_string(&location.current).unwrap();
        assert!(text.contains("version: 1"), "{text}");
        assert!(!text.contains("display"), "{text}");
        // A build before the section rejects unknown sections, so this file must have none.
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        #[allow(dead_code)]
        struct Before {
            version: u32,
            midi: Midi,
        }
        let before: Before = ron::from_str(&text).unwrap();
        assert_eq!(before.version, 1);
    }

    #[test]
    fn a_chosen_meter_writes_version_2_with_its_section_and_default_returns_to_version_1() {
        let dir = Dir::new("meter-chosen");
        let location = dir.location();
        save(&location.current, &with_meter(MeterChoice::RasterScope)).unwrap();
        let text = fs::read_to_string(&location.current).unwrap();
        assert!(text.contains("version: 2"), "{text}");
        assert!(text.contains("display: ("), "{text}");
        assert!(text.contains("meter: RasterScope"), "{text}");
        // Going back to the default returns the file to what every build reads.
        save(&location.current, &with_meter(MeterChoice::PeakFlow)).unwrap();
        let text = fs::read_to_string(&location.current).unwrap();
        assert!(
            text.contains("version: 1") && !text.contains("display"),
            "{text}"
        );
    }

    /// The Display section as a version-2 build reads it: the meter alone.
    #[derive(Default, Deserialize)]
    #[serde(deny_unknown_fields)]
    #[allow(dead_code)]
    struct DisplayV2 {
        #[serde(default)]
        meter: MeterChoice,
    }

    /// The whole file as a version-2 build reads it, after its header check.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    #[allow(dead_code)]
    struct StoredV2 {
        version: u32,
        #[serde(default)]
        midi: Midi,
        #[serde(default)]
        display: DisplayV2,
    }

    fn hiding_others(meter: MeterChoice) -> Settings {
        let mut settings = with_meter(meter);
        settings.display.show_other_envelopes = false;
        settings
    }

    #[test]
    fn other_envelopes_show_by_default_and_in_every_older_file() {
        assert!(Settings::default().display.show_other_envelopes);
        let dir = Dir::new("others-old-file");
        let location = dir.location();
        for old in [
            "(version: 1, midi: (remote: {\"Pad\": true}))",
            "(version: 2, midi: (remote: {}), display: (meter: RasterScope))",
        ] {
            fs::write(&location.current, old).unwrap();
            assert!(
                load(&location).unwrap().display.show_other_envelopes,
                "{old}"
            );
        }
    }

    #[test]
    fn hiding_other_envelopes_survives_a_restart_as_version_3() {
        let dir = Dir::new("others-hidden");
        let location = dir.location();
        let settings = hiding_others(MeterChoice::PeakFlow);
        save(&location.current, &settings).unwrap();
        let text = fs::read_to_string(&location.current).unwrap();
        assert!(text.contains("version: 3"), "{text}");
        assert!(text.contains("show_other_envelopes: false"), "{text}");
        assert_eq!(load(&location).unwrap(), settings);
        assert!(!load(&location).unwrap().display.show_other_envelopes);
    }

    #[test]
    fn a_version_2_build_refuses_a_file_hiding_other_envelopes_and_reads_one_showing_them() {
        let dir = Dir::new("others-frozen");
        let location = dir.location();
        // Hidden: the header says 3, which a version-2 build refuses before reading further;
        // and its Display shape could not hold the field anyway.
        save(&location.current, &hiding_others(MeterChoice::AddressBands)).unwrap();
        let text = fs::read_to_string(&location.current).unwrap();
        let header: Header = ron::from_str(&text).unwrap();
        assert!(header.version > 2, "{text}");
        assert!(ron::from_str::<StoredV2>(&text).is_err(), "{text}");
        // Shown again (the default): the file goes back to what a version-2 build writes.
        save(&location.current, &with_meter(MeterChoice::AddressBands)).unwrap();
        let text = fs::read_to_string(&location.current).unwrap();
        assert!(text.contains("version: 2"), "{text}");
        assert!(!text.contains("show_other_envelopes"), "{text}");
        let before: StoredV2 = ron::from_str(&text).unwrap();
        assert_eq!(before.version, 2);
        save(&location.current, &with_port("Pad", true)).unwrap();
        let text = fs::read_to_string(&location.current).unwrap();
        assert!(
            text.contains("version: 1") && !text.contains("display"),
            "{text}"
        );
    }

    /// The Display section as a version-3 build reads it.
    #[derive(Default, Deserialize)]
    #[serde(deny_unknown_fields)]
    #[allow(dead_code)]
    struct DisplayV3 {
        #[serde(default)]
        meter: MeterChoice,
        #[serde(default)]
        show_other_envelopes: bool,
    }

    /// The whole file as a version-3 build reads it, after its header check.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    #[allow(dead_code)]
    struct StoredV3 {
        version: u32,
        #[serde(default)]
        midi: Midi,
        #[serde(default)]
        display: DisplayV3,
    }

    #[test]
    fn a_zoom_is_version_4_and_at_100_the_file_stays_what_a_version_3_build_reads() {
        let dir = Dir::new("zoom");
        let location = dir.location();
        let mut settings = hiding_others(MeterChoice::RasterScope);
        settings.display.zoom = 125;
        save(&location.current, &settings).unwrap();
        let text = fs::read_to_string(&location.current).unwrap();
        assert!(text.contains("version: 4"), "{text}");
        assert!(text.contains("zoom: 125"), "{text}");
        assert!(ron::from_str::<StoredV3>(&text).is_err(), "{text}");
        assert_eq!(load(&location).unwrap(), settings);

        settings.display.zoom = 100;
        save(&location.current, &settings).unwrap();
        let text = fs::read_to_string(&location.current).unwrap();
        assert!(!text.contains("zoom"), "{text}");
        let before: StoredV3 = ron::from_str(&text).unwrap();
        assert_eq!(before.version, 3);
    }

    #[test]
    fn every_older_file_opens_at_full_size_and_dark() {
        let dir = Dir::new("zoom-old-file");
        let location = dir.location();
        for old in [
            "(version: 1, midi: (remote: {\"Pad\": true}))",
            "(version: 2, display: (meter: RasterScope))",
            "(version: 3, display: (show_other_envelopes: false))",
            "(version: 4, display: ())",
        ] {
            fs::write(&location.current, old).unwrap();
            let display = load(&location).unwrap().display;
            assert_eq!(display.zoom, 100, "{old}");
            assert_eq!(display.theme, "Dark", "{old}");
        }
    }

    #[test]
    fn a_theme_is_version_4_and_in_dark_the_file_stays_what_a_version_3_build_reads() {
        let dir = Dir::new("theme");
        let location = dir.location();
        let mut settings = hiding_others(MeterChoice::RasterScope);
        settings.display.theme = "Light".into();
        save(&location.current, &settings).unwrap();
        let text = fs::read_to_string(&location.current).unwrap();
        assert!(text.contains("version: 4"), "{text}");
        assert!(text.contains("theme: \"Light\""), "{text}");
        assert!(!text.contains("zoom"), "{text}");
        assert!(ron::from_str::<StoredV3>(&text).is_err(), "{text}");
        assert_eq!(load(&location).unwrap(), settings);

        settings.display.theme = "Dark".into();
        save(&location.current, &settings).unwrap();
        let text = fs::read_to_string(&location.current).unwrap();
        assert!(!text.contains("theme"), "{text}");
        let before: StoredV3 = ron::from_str(&text).unwrap();
        assert_eq!(before.version, 3);
    }

    /// The whole file as a version-4 build reads it, after its header check.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    #[allow(dead_code)]
    struct StoredV4 {
        version: u32,
        #[serde(default)]
        midi: Midi,
        #[serde(default)]
        display: Display,
    }

    #[test]
    fn select_on_launch_is_on_in_every_older_file() {
        assert!(Settings::default().launch.select_on_launch);
        let dir = Dir::new("launch-old-file");
        let location = dir.location();
        for old in [
            "(version: 1, midi: (remote: {\"Pad\": true}))",
            "(version: 2, display: (meter: RasterScope))",
            "(version: 3, display: (show_other_envelopes: false))",
            "(version: 4, display: (zoom: 125, theme: \"Light\"))",
            "(version: 5, launch: ())",
        ] {
            fs::write(&location.current, old).unwrap();
            let settings = load(&location).unwrap();
            assert!(settings.launch.select_on_launch, "{old}");
        }
        let _ = fs::remove_file(&location.current);
        fs::write(location.legacy.as_ref().unwrap(), "(remote: {})").unwrap();
        assert!(load(&location).unwrap().launch.select_on_launch);
    }

    #[test]
    fn select_on_launch_off_is_version_5_and_on_the_file_stays_what_a_version_4_build_reads() {
        let dir = Dir::new("launch");
        let location = dir.location();
        let mut settings = with_port("Pad", true);
        settings.display.zoom = 125;
        settings.launch.select_on_launch = false;
        save(&location.current, &settings).unwrap();
        let text = fs::read_to_string(&location.current).unwrap();
        assert!(text.contains("version: 5"), "{text}");
        assert!(text.contains("select_on_launch: false"), "{text}");
        assert!(ron::from_str::<StoredV4>(&text).is_err(), "{text}");
        assert_eq!(load(&location).unwrap(), settings);

        settings.launch.select_on_launch = true;
        save(&location.current, &settings).unwrap();
        let text = fs::read_to_string(&location.current).unwrap();
        assert!(!text.contains("launch"), "{text}");
        let before: StoredV4 = ron::from_str(&text).unwrap();
        assert_eq!(before.version, 4);
    }

    #[test]
    fn highlight_off_is_version_5_and_on_the_file_stays_what_a_version_4_build_reads() {
        let dir = Dir::new("highlight");
        let location = dir.location();
        let mut settings = with_port("Pad", true);
        assert!(settings.display.highlight_script);
        settings.display.zoom = 125;
        settings.display.highlight_script = false;
        save(&location.current, &settings).unwrap();
        let text = fs::read_to_string(&location.current).unwrap();
        assert!(text.contains("version: 5"), "{text}");
        assert!(text.contains("highlight_script: false"), "{text}");
        assert_eq!(load(&location).unwrap(), settings);

        settings.display.highlight_script = true;
        save(&location.current, &settings).unwrap();
        let text = fs::read_to_string(&location.current).unwrap();
        assert!(text.contains("version: 4"), "{text}");
        assert!(!text.contains("highlight"), "{text}");
    }

    #[test]
    fn saved_file_names_its_version_and_a_midi_section() {
        let dir = Dir::new("shape");
        let location = dir.location();
        save(&location.current, &with_port("Pad", true)).unwrap();
        let text = fs::read_to_string(&location.current).unwrap();
        assert!(text.contains("version: 1"), "{text}");
        assert!(text.contains("midi: ("), "{text}");
        assert!(text.contains("remote: {"), "{text}");
    }

    #[test]
    fn the_unversioned_shape_migrates_and_its_file_stays_for_older_builds() {
        let dir = Dir::new("migrate");
        let location = dir.location();
        let old = "(remote: {\"Pad\": true, \"Keys\": false})";
        fs::write(location.legacy.as_ref().unwrap(), old).unwrap();
        let mut settings = load(&location).unwrap();
        assert_eq!(settings.midi.remote.get("Pad"), Some(&true));
        assert_eq!(settings.midi.remote.get("Keys"), Some(&false));
        // Reading writes nothing; a change writes the new file and leaves the old one alone.
        assert!(!location.current.exists());
        settings.midi.remote.insert("Keys".into(), true);
        save(&location.current, &settings).unwrap();
        assert_eq!(
            fs::read_to_string(location.legacy.as_ref().unwrap()).unwrap(),
            old
        );
        assert_eq!(load(&location).unwrap(), settings);
    }

    #[test]
    fn the_new_file_wins_once_it_exists() {
        let dir = Dir::new("precedence");
        let location = dir.location();
        fs::write(
            location.legacy.as_ref().unwrap(),
            "(remote: {\"Pad\": true})",
        )
        .unwrap();
        save(&location.current, &with_port("Pad", false)).unwrap();
        assert_eq!(load(&location).unwrap(), with_port("Pad", false));
    }

    #[test]
    fn a_newer_version_is_refused_and_left_intact() {
        let dir = Dir::new("newer");
        let location = dir.location();
        // A newer build may add sections this one does not know.
        let newer = "(version: 6, midi: (remote: {\"Pad\": true}), osc: (port: 9000))";
        fs::write(&location.current, newer).unwrap();
        let error = load(&location).unwrap_err();
        assert!(error.contains("written by a newer qtable"), "{error}");
        assert_eq!(fs::read_to_string(&location.current).unwrap(), newer);
    }

    #[test]
    fn unreadable_settings_are_reported_and_left_intact() {
        let dir = Dir::new("invalid");
        let location = dir.location();
        for (file, text) in [
            (&location.current, "(unknown: true)"),
            (&location.current, "(version: 1, midi: (typo: {}))"),
            (&location.current, "(version: 2, display: (typo: 1))"),
            (
                &location.current,
                "(version: 2, display: (meter: NoSuchKind))",
            ),
            (
                &location.current,
                "(version: 3, display: (show_other_envelopes: maybe))",
            ),
            (&location.current, "(remote: {\"Pad\": true})"),
            (&location.current, "(version: 0)"),
            (location.legacy.as_ref().unwrap(), "(unknown: true)"),
        ] {
            let _ = fs::remove_file(&location.current);
            fs::write(file, text).unwrap();
            assert!(
                load(&location)
                    .unwrap_err()
                    .starts_with("Could not read settings:"),
                "{text}"
            );
            assert_eq!(fs::read_to_string(file).unwrap(), text);
        }
    }

    #[test]
    fn settings_that_could_not_be_read_are_not_saved_over() {
        use super::super::State;
        let mut state = State::default();
        // `start` leaves the path unset when loading fails, so nothing is written.
        assert!(state.set_remote("Pad".into(), true).is_err());
    }
}
