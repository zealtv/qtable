//! Versioned RON project persistence.

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::model::Project;

mod header;
mod v24;
mod v25;
mod v26;
mod v27;
mod v28;
mod v29;
mod v30;
mod v31;
mod v32;
mod v33;
mod v34;

/// Format 17 moved Surface definitions into the project's registry (`Project.definitions`), and
/// format 18 added to those definitions descriptions, an event's trigger encoding (Bare, Nil or
/// Impulse), and what an imported entry records about its source, and format 19 the definition's
/// own source record (the mount a template's relative entries sit under), and format 20 the
/// snapshot an import keeps of what the receiver sent, and format 21 path variables: a Surface's
/// `variables`, braces in its Target Path, a hit's pinned `variables`, and each variable's control
/// `value` (stored now, so the build that makes the control live needs no bump), and format 22 a
/// scene's `tempo` and `time_signature`, and format 23 a variable's `values` as one ordered list of
/// parts, ranges and names mixed (`[Range(0, 49), Name("all")]`), where 21 and 22 had one `Range`
/// or one `Names`. Format 24 adds clip-owned message lanes and message hits, and shipped in release
/// 4.1.0. Format 25 added the Clip Activator and expressions in messages, and shipped in release
/// 4.2.0. Format 26 added the track and lane-name widths saved with the set, and shipped in release
/// 4.3.0. Format 27 adds no stored field: it lets an event's unranged Float or Int argument use the
/// Toggle or Enum control, which every earlier format refuses (decided 2026-12-19, so that a build
/// that reads format 26 says the set is newer rather than calling it invalid), and shipped in
/// release 4.4.0. Format 28 was the format that Triggers and target references stored into
/// (decided 2026-12-20: both ship on one format): it added the Triggers device kind, and shipped in
/// release 4.5.0. Format 29 stores the Control Surface's device kind as `Surface`, where formats
/// 24 to 28 wrote `Target` (renamed 2026-12-21), and their frozen readers rename a device or
/// definition still called "Target" by default to "Control Surface"; it added message lines and a
/// hit's chance, and shipped in release 4.6.0. Format 30 adds an argument's `variable` and a
/// Control Surface's `send_at_play` (decided 2026-12-23), and shipped in release 4.7.0. Format 31
/// adds an argument's `joint`, a control that takes its neighbours too, with the points, mappings and
/// colours that go with it (decided 2026-12-28), and shipped in release 4.10.0. Format 32 adds two
/// device kinds, Delivery and Remap (decided 2026-12-29), with every field their later steps store: a
/// value whose step hasn't shipped is refused by the device's `validate`, so those steps need no
/// format of their own. It shipped in release 4.12.0. Format 33 adds a Triggers row's `on_stop`, which
/// fires it when its track stops playing (decided 2026-12-30), and shipped in release 4.14.0. Format 34
/// adds a device kind, the LFO (decided 2026-12-31), with the random waves, Spread and Repeats that its
/// later steps store and its `validate` refuses until then, as format 32 did, and shipped in release
/// 4.15.0. Format 35 adds a parameter's Send Mode Off and a clip's `script` (both decided 2027-01-01). A
/// release carries a public format forward (decided 2026-12-15), so this build reads formats 24 to 34
/// through the frozen readers in `file/v24.rs` to `file/v34.rs`, each with the controls its format
/// allowed, and its own format. It refuses every
/// other by its header: formats 17 to 23 never
/// shipped, and the frozen readers for formats 1 to 15 went with format 16 (no migration, decided
/// 2026-12-06: there were no production sets to carry). A reader for format 19, which format 20
/// only adds one optional field to, was cut on 2026-12-08: no release wrote it, and only sets saved
/// by that week's development builds hold it.
pub const FORMAT_VERSION: u32 = 35;

#[derive(Debug)]
pub enum FileError {
    Io(std::io::Error),
    Ron(ron::error::SpannedError),
    Model(crate::model::ModelError),
    UnsupportedVersion(u32),
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "project file I/O error: {error}"),
            Self::Ron(error) => write!(f, "invalid project RON: {error}"),
            Self::Model(error) => write!(f, "invalid project: {error}"),
            Self::UnsupportedVersion(version) => write!(
                f,
                "unsupported project format version {version}; this build supports version {FORMAT_VERSION}"
            ),
        }
    }
}

impl std::error::Error for FileError {}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFile {
    version: u32,
    project: Project,
}

/// Bump checklist, in order:
/// 1. Before reshaping or adding to a stored type, copy its present shape (and the types above it
///    that aren't copied yet) into the frozen reader `file/vN.rs` that still reads the format
///    (today `file/v24.rs` to `file/v34.rs`, which state the rule), and extend
///    that reader's upgrade step to the new model. Only a format that shipped needs a reader; a development-only format may be refused
///    instead, as formats 17 and 18 are.
/// 2. Bump `FORMAT_VERSION` for any new stored field or enum variant, defaulted or not, and for a
///    rule that lets a set hold what an older build refuses (format 27: the frozen readers then
///    keep the older rule, as `v26::refuse_unranged_choices` does).
/// 3. Rewrite or add the fixtures and goldens the new format needs.
/// 4. Give each new stored type `#[serde(deny_unknown_fields)]` and list it in `STORED_TYPES`
///    in `tests/strict_stored_fields.rs`.
/// 5. Note the format in CHANGELOG.md.
///
/// The policy for readers is in `docs/file-format.md`.
fn read(version: u32, source: &str, options: &ron::Options) -> Result<Project, FileError> {
    match version {
        FORMAT_VERSION => Ok(options
            .from_str::<ProjectFile>(source)
            .map_err(FileError::Ron)?
            .project),
        24..=26 => {
            let project = match version {
                24 => v24::read(source, options),
                25 => v25::read(source, options),
                _ => v26::read(source, options),
            }?;
            v26::refuse_unranged_choices(&project)?;
            Ok(project)
        }
        27 => v27::read(source, options),
        28 => v28::read(source, options),
        29 => v29::read(source, options),
        30 => v30::read(source, options),
        31 => v31::read(source, options),
        32 => v32::read(source, options),
        33 => v33::read(source, options),
        34 => v34::read(source, options),
        _ => Err(FileError::UnsupportedVersion(version)),
    }
    .map(|mut project| {
        if version <= 28 {
            name_surfaces(&mut project);
        }
        project
    })
    .and_then(|project| {
        if version < 31 {
            v30::refuse_colours(&project)?;
        }
        if version < 35 {
            v34::refuse_send_mode_off(&project)?;
        }
        Ok(project)
    })
}

/// Give an older set's Control Surfaces the name a new one has: formats up to 28 named a new
/// device, and the definition made with it, "Surface", the device's old name (renamed
/// 2026-12-21). Only that exact default changes; a name the user typed stays.
fn name_surfaces(project: &mut Project) {
    use crate::model::{OLD_SURFACE_NAME, SURFACE_NAME};
    let definitions = &project.definitions;
    let tracks = project
        .tracks
        .iter_mut()
        .chain(project.outputs.iter_mut())
        .chain([&mut project.main]);
    for track in tracks {
        // A track is shared until written to, so look before touching it.
        let named = |device: &crate::model::Device| {
            device.name == OLD_SURFACE_NAME && device.surface_view(definitions).is_some()
        };
        if !track.devices.iter().any(named) {
            continue;
        }
        for device in track.devices.iter_mut().filter(|device| named(device)) {
            device.name = SURFACE_NAME.to_owned();
        }
    }
    let old: Vec<_> = project
        .definitions
        .iter()
        .filter(|definition| definition.name == OLD_SURFACE_NAME)
        .map(|definition| definition.id)
        .collect();
    for id in old {
        if let Some(definition) = project.definitions.get_mut(id) {
            definition.name = SURFACE_NAME.to_owned();
        }
    }
}

/// Load a versioned RON project, retaining newly invalid address characters for repair.
pub fn load(path: impl AsRef<Path>) -> Result<Project, FileError> {
    parse(&fs::read_to_string(path).map_err(FileError::Io)?)
}

/// `load`, for the text of a file already read.
pub fn parse(source: &str) -> Result<Project, FileError> {
    let options = options();
    if let Some(version) = header::version(source, &options)
        && let Ok(project) = parse_after(version, source, &options)
    {
        return Ok(project);
    }
    // The file has a fault, or its version couldn't be read by itself: the reading of the whole
    // file says which error it is.
    let version = header::whole(source, &options).map_err(FileError::Ron)?;
    parse_after(version, source, &options)
}

fn options() -> ron::Options {
    ron::Options::default().with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
}

/// `parse`, once the file's `version` is known.
fn parse_after(version: u32, source: &str, options: &ron::Options) -> Result<Project, FileError> {
    let mut project = read(version, source, options)?;
    project.renumber_colliding_outputs();
    project.normalise_main();
    project.fill_unset_colours();
    project.seed_values();
    project.fit_modulation(None);
    project.validate_stored().map_err(FileError::Model)?;
    Ok(project)
}

/// Validate stored invariants and atomically save as pretty, hand-editable RON.
/// Newly invalid address characters are preserved, so an old set can be repaired gradually.
/// A symlinked project file is saved through the link, so the link survives.
/// A stale `<path>.tmp` is removed before writing, even if it is a user's file. On Unix, directory sync errors
/// are reported even though the replacement is already visible at that point.
pub fn save(path: impl AsRef<Path>, project: &Project) -> Result<(), FileError> {
    project.validate_stored().map_err(FileError::Model)?;
    let file = ProjectFile {
        version: FORMAT_VERSION,
        project: project.clone(),
    };
    let config =
        ron::ser::PrettyConfig::default().extensions(ron::extensions::Extensions::IMPLICIT_SOME);
    let source = ron::ser::to_string_pretty(&file, config)
        .expect("serializing the project model to RON cannot fail");
    // Renaming over a symlink would replace the link itself, so write to its target.
    // A missing path (a new project) cannot be resolved and is used as given.
    let path = path.as_ref();
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    replace_file(&target, |file| file.write_all(source.as_bytes())).map_err(FileError::Io)
}

/// Keep the destination intact until the complete replacement is synced.
/// The writer callback also permits deterministic partial-write failure tests.
fn replace_file(
    path: &Path,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    let mut temporary = path.as_os_str().to_os_string();
    temporary.push(".tmp");
    let temporary = std::path::PathBuf::from(temporary);
    // qtable has one writer per project, so an existing temporary file is stale.
    // Unlink it rather than opening it, so symlinks are never followed.
    match fs::remove_file(&temporary) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let result = (|| {
        // Replacement should retain an existing project's access permissions.
        match fs::metadata(path) {
            Ok(metadata) => file.set_permissions(metadata.permissions())?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        write(&mut file)?;
        file.sync_all()
    })();
    // Close before renaming or cleaning up, including on platforms that forbid
    // renaming an open file.
    drop(file);
    let result = result.and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result?;
    #[cfg(unix)]
    {
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        // File sync does not make the rename durable. Report directory sync
        // failures so callers know durability could not be confirmed.
        fs::File::open(parent)?.sync_all()?;
    }
    Ok(())
}

/// `text`, a set saved as format `from`, as the current format would hold it: the header, the
/// Control Surface's kind and the default names reading renames. For the frozen readers' tests,
/// which compare a fixture read through its reader with the same set read as the live format.
#[cfg(test)]
pub(crate) fn as_current(text: &str, from: u32) -> String {
    let text = text.replace(
        &format!("version: {from},"),
        &format!("version: {FORMAT_VERSION},"),
    );
    // Format 29 renamed the kind and its default names; a set it saved holds only the new ones.
    if from > 28 {
        return text;
    }
    text.replace("Target((", "Surface((").replace(
        &format!("name: \"{}\",", crate::model::OLD_SURFACE_NAME),
        &format!("name: \"{}\",", crate::model::SURFACE_NAME),
    )
}

/// `text`, a set saved as the current format, as format `to` would hold it: the header and the
/// Control Surface's kind. Only for sets that hold nothing else `to` lacks.
#[cfg(test)]
pub(crate) fn as_format(text: &str, to: u32) -> String {
    let text = text.replace(
        &format!("version: {FORMAT_VERSION},"),
        &format!("version: {to},"),
    );
    if to > 28 {
        return text;
    }
    text.replace("Surface((", "Target((")
}

/// A path for a test's scratch set file, different at every call: tests run side by side as
/// threads of one process under plain `cargo test`, where a name two of them share is one file.
#[cfg(test)]
fn scratch(name: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static CALLS: AtomicU32 = AtomicU32::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("qtable-{name}-{}-{call}.ron", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("qtable-{name}-{}.ron", std::process::id()))
    }

    fn sample() -> Project {
        let mut project = Project::default();
        project
            .outputs
            .push(Track::new_output(TrackId(201), "main", "127.0.0.1", 9000).with_path("/main"));
        project.scenes = (0..3)
            .map(|id| Scene {
                id: SceneId(id),
                name: format!("scene {id}"),
                follow_actions: SceneFollowActions::default(),
                tempo: None,
                time_signature: None,
            })
            .collect();
        let mut track = Track::new(TrackId(1), "track", 3);
        let mut clip = Clip::new(
            ClipId(1),
            "cue",
            BeatTime::from_beats(4).unwrap(),
            crate::model::LIVE_CLIP_PALETTE[0],
        )
        .unwrap();
        let cue = OscAddress::Relative("/cue".into());
        clip.events.push(track.hit(
            &mut project.definitions,
            BeatTime::ZERO,
            cue,
            vec![OscArgument::Bool(true)],
            || DeviceId(1),
        ));
        track.slots[0].clip = Some(clip);
        track.slots[1].has_stop_button = false;
        project.tracks.push(track);
        project
    }

    #[test]
    fn round_trip_preserves_model_and_empty_slot_structure() {
        let file = path("round-trip");
        let project = sample();
        save(&file, &project).unwrap();
        let loaded = load(&file).unwrap();
        save(&file, &loaded).unwrap();
        assert_eq!(load(&file).unwrap(), project);
        assert_eq!(loaded.tracks[0].slots.len(), 3);
        assert!(loaded.tracks[0].slots[1].clip.is_none());
        assert!(!loaded.tracks[0].slots[1].has_stop_button);
        let _ = fs::remove_file(file);
    }

    #[test]
    fn event_lanes_round_trip_and_clips_without_lanes_save_as_before() {
        let file = path("lanes");
        let mut project = sample();
        save(&file, &project).unwrap();
        assert!(!fs::read_to_string(&file).unwrap().contains("lanes"));
        let empty = OscAddress::Relative("/empty".into());
        let definition = project.ensure_event(TrackId(1), empty, &[]).unwrap();
        project.tracks[0].slots[0].clip.as_mut().unwrap().lanes =
            vec![crate::model::Lane::Events(EventLane { definition })];
        save(&file, &project).unwrap();
        assert_eq!(load(&file).unwrap(), project);
        let _ = fs::remove_file(file);
    }

    #[test]
    fn partial_write_failure_keeps_old_project_and_cleans_up_temporary() {
        let file = path("partial-write");
        let original = sample();
        save(&file, &original).unwrap();
        let before = fs::read(&file).unwrap();

        let error = replace_file(&file, |temporary| {
            temporary.write_all(b"incomplete replacement")?;
            Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "injected write failure",
            ))
        })
        .unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::WriteZero);
        assert_eq!(fs::read(&file).unwrap(), before);
        assert_eq!(load(&file).unwrap(), original);
        assert!(!file.with_extension("ron.tmp").exists());
        // Cleanup permits the next save to succeed.
        let replacement = Project::default();
        save(&file, &replacement).unwrap();
        assert_eq!(load(&file).unwrap(), replacement);
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn stale_temporary_file_is_replaced_and_save_succeeds() {
        let file = path("stale-temporary");
        let temporary = file.with_extension("ron.tmp");
        let original = sample();
        save(&file, &original).unwrap();
        fs::write(&temporary, b"incomplete save left by a crash").unwrap();

        let replacement = Project::default();
        save(&file, &replacement).unwrap();
        assert_eq!(load(&file).unwrap(), replacement);
        assert!(!temporary.exists());
        fs::remove_file(file).unwrap();
    }

    #[cfg(unix)]
    #[cfg(unix)]
    #[test]
    fn saving_through_a_symlink_keeps_the_link_and_updates_its_target() {
        let target = path("link-target");
        let link = path("link");
        let _ = fs::remove_file(&link);
        save(&target, &sample()).unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let mut changed = sample();
        changed.tempo = Tempo::new(97.0).unwrap();
        save(&link, &changed).unwrap();
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(load(&target).unwrap(), changed);
        fs::remove_file(&link).unwrap();
        fs::remove_file(&target).unwrap();
    }

    #[test]
    fn stale_temporary_symlink_is_removed_without_changing_its_target() {
        let file = path("stale-symlink");
        let temporary = file.with_extension("ron.tmp");
        let target = path("symlink-target");
        fs::write(&target, b"keep this file").unwrap();
        std::os::unix::fs::symlink(&target, &temporary).unwrap();

        let project = sample();
        save(&file, &project).unwrap();

        assert_eq!(load(&file).unwrap(), project);
        assert_eq!(fs::read(&target).unwrap(), b"keep this file");
        assert!(fs::symlink_metadata(temporary).is_err());
        fs::remove_file(target).unwrap();
        fs::remove_file(file).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn save_relative_filename_syncs_current_directory() {
        let file =
            std::path::PathBuf::from(format!(".qtable-relative-save-{}.ron", std::process::id()));
        let project = sample();
        let saved = save(&file, &project);
        let loaded = load(&file);
        let leftover = file.with_extension("ron.tmp").exists();
        let _ = fs::remove_file(&file);
        saved.unwrap();
        assert_eq!(loaded.unwrap(), project);
        assert!(!leftover);
    }

    #[test]
    fn failed_rename_cleans_up_temporary_and_keeps_destination() {
        let directory = path("rename-failure");
        fs::create_dir(&directory).unwrap();
        let sentinel = directory.join("keep.ron");
        fs::write(&sentinel, b"existing directory contents").unwrap();

        assert!(matches!(
            save(&directory, &Project::default()),
            Err(FileError::Io(_))
        ));
        assert_eq!(fs::read(&sentinel).unwrap(), b"existing directory contents");
        assert!(!directory.with_extension("ron.tmp").exists());
        fs::remove_file(sentinel).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn replacing_project_preserves_access_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let file = path("permissions");
        save(&file, &sample()).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();

        save(&file, &Project::default()).unwrap();

        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(load(&file).unwrap(), Project::default());
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn the_lane_name_width_saves_with_the_set_and_the_default_writes_nothing() {
        let file = path("lane-name-width");
        let mut project = sample();
        save(&file, &project).unwrap();
        let unset = fs::read_to_string(&file).unwrap();
        project.lane_label_width = Some(300);
        save(&file, &project).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        let loaded = load(&file);
        fs::remove_file(&file).unwrap();
        assert!(!unset.contains("lane_label_width"), "{unset}");
        assert_eq!(text.matches("lane_label_width: 300").count(), 1, "{text}");
        assert_eq!(loaded.unwrap(), project);
    }

    #[test]
    fn widths_save_with_the_set_and_a_default_width_writes_nothing() {
        let file = path("widths");
        let mut project = sample();
        project.tracks[0].width = Some(24);
        project.main.width = Some(936);
        save(&file, &project).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        let loaded = load(&file);
        fs::remove_file(&file).unwrap();
        assert_eq!(text.matches("width:").count(), 2, "{text}");
        let loaded = loaded.unwrap();
        assert_eq!(loaded, project);
        assert_eq!(loaded.tracks[0].width, Some(24));
        assert_eq!(loaded.main.width, Some(936));
        assert!(loaded.tracks[1..].iter().all(|track| track.width.is_none()));
    }

    #[test]
    fn examples_load_and_validate() {
        for file in [
            "../../examples/generic-receiver.qtable",
            "../../examples/bopos.qtable",
            "../../examples/follow-demo.qtable",
            "../../examples/grid-demo.qtable",
            "../../examples/particles-small-groups.qtable",
            "../../examples/particles-large-groups.qtable",
            "../../examples/modulators.qtable",
            "../../examples/processors.qtable",
            "../../examples/scripts.qtable",
            "../../examples/surfaces.qtable",
            "../../examples/xy-colour-span.qtable",
        ] {
            let project =
                load(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap();
            project.validate().unwrap();
        }
    }

    #[test]
    fn examples_are_current_format_with_named_devices_and_entries() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let mut seen = 0;
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "qtable") {
                continue;
            }
            seen += 1;
            let text = fs::read_to_string(&path).unwrap();
            let shown = path.display();
            assert!(
                text.contains(&format!("version: {FORMAT_VERSION},")),
                "{shown} is not saved as format {FORMAT_VERSION}"
            );
            let project = load(&path).unwrap();
            for track in project.tracks.iter() {
                for device in &track.devices {
                    assert_ne!(device.name, "Target", "{shown}: track {:?}", track.name);
                    let Some(surface) = device.surface_view(&project.definitions) else {
                        continue;
                    };
                    for event in surface.events() {
                        assert!(
                            !event.name.is_empty(),
                            "{shown}: unnamed event {:?} on {:?}",
                            event.key,
                            track.name
                        );
                    }
                }
            }
        }
        assert_eq!(seen, 17);
    }

    #[test]
    fn rejects_unknown_format_version() {
        let file = path("wrong-version");
        let unsupported = ProjectFile {
            version: FORMAT_VERSION + 1,
            project: Project::default(),
        };
        fs::write(&file, ron::ser::to_string(&unsupported).unwrap()).unwrap();
        assert!(matches!(
            load(&file),
            Err(FileError::UnsupportedVersion(version)) if version == FORMAT_VERSION + 1
        ));
        let _ = fs::remove_file(file);
    }

    #[test]
    fn unsupported_versions_are_refused_by_header_before_the_body_is_read() {
        // A reader older than a format sees only the version, even when the body holds
        // shapes it could not validate (nested groups under format 11, for a 10 reader).
        let file = path("header-first");
        let future = FORMAT_VERSION + 1;
        fs::write(
            &file,
            format!(
                "(version: {future}, project: (tracks: [Track(group: Nested(Unknown))], future: true))"
            ),
        )
        .unwrap();
        let error = load(&file).unwrap_err();
        assert!(matches!(error, FileError::UnsupportedVersion(version) if version == future));
        assert_eq!(
            error.to_string(),
            format!(
                "unsupported project format version {future}; this build supports version {FORMAT_VERSION}"
            )
        );
        let _ = fs::remove_file(file);
    }

    #[test]
    fn a_format_16_set_is_refused_with_the_version_error() {
        // Format 17 moved Surface entries into the definition registry with no migration
        // (decided 2026-12-06: no production sets to carry), so a format-16 set, and every
        // older one, is refused by its header with the version error, whatever its body holds.
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/refused/format-16-particles.ron");
        assert!(
            fs::read_to_string(&fixture)
                .unwrap()
                .contains("version: 16,")
        );
        let error = load(&fixture).unwrap_err();
        assert!(
            matches!(error, FileError::UnsupportedVersion(16)),
            "{error}"
        );
        assert_eq!(
            error.to_string(),
            "unsupported project format version 16; this build supports version 35"
        );
        // Formats 17 and 18 never shipped and have no reader either: each only adds to the shapes
        // before it, but a reader would have to say so in the version error, and no set in use
        // needs one.
        for version in [1, 2, 10, 15, 17, 18, 20, 21, 22, 23] {
            let file = path(&format!("format-{version}"));
            fs::write(&file, format!("(version: {version}, project: ())")).unwrap();
            assert!(
                matches!(load(&file), Err(FileError::UnsupportedVersion(v)) if v == version),
                "format {version}"
            );
            let _ = fs::remove_file(file);
        }
    }
}
