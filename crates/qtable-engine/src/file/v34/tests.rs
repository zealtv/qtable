//! The frozen format 34 reader against sets the format-34 writer saved, and what format 35 adds, which
//! every frozen reader refuses.
use crate::file::{self, scratch};
use crate::model::*;
use std::{fs, path::PathBuf};

fn root() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn fixtures(version: u32) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(root().join(format!("format-{version}")))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    paths
}

fn read(name: &str) -> String {
    fs::read_to_string(root().join(name)).unwrap()
}

/// What the current writer saves for `project`.
fn saved(project: &Project) -> String {
    let path = scratch("v34-saved");
    file::save(&path, project).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let _ = fs::remove_file(path);
    text
}

#[test]
fn a_format_34_set_opens_and_saves_with_only_its_header_changed() {
    let paths = fixtures(34);
    assert_eq!(paths.len(), 18, "fixtures went missing: {paths:?}");
    for path in paths {
        let shown = path.display();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("version: 34,"), "{shown} is not format 34");
        let project = file::load(&path).unwrap_or_else(|e| panic!("{shown}: {e}"));
        let current = file::as_current(&text, 34);
        assert_eq!(project, file::parse(&current).unwrap(), "{shown}");
        assert!(saved(&project) == current, "{shown} saves differently");
    }
}

#[test]
fn the_frozen_reader_refuses_an_unknown_field_in_every_copied_type() {
    let widths = read("format-34/widths.ron");
    let lfo = read("format-34/lfo.ron");
    for (place, text, anchor) in [
        ("file", &widths, "version: 34,"),
        ("project", &widths, "lane_label_width: 300,"),
        ("track", &lfo, "tracks: [\n            ("),
        ("slot", &lfo, "slots: [\n                    ("),
        ("clip", &lfo, "clip: ("),
    ] {
        assert!(file::parse(text).is_ok(), "{place}");
        let planted = text.replacen(anchor, &format!("{anchor} zz_unknown: 0,"), 1);
        assert_ne!(&planted, text, "{place}: no {anchor}");
        let error = file::parse(&planted).expect_err(place).to_string();
        assert!(error.contains("zz_unknown"), "{place}: {error}");
    }
}

/// Such a file came from no writer; read, an older build would refuse it or send what it keeps quiet.
#[test]
fn every_older_format_refuses_send_mode_off() {
    const PARAMETERS: &str = "parameters: [";
    let wanted = "Send Mode Off needs format 35";
    for version in 24..=file::FORMAT_VERSION {
        // No set of formats 25 to 27 here has a parameter; each of them reads all that format 24 holds.
        let from = if (25..=27).contains(&version) {
            24
        } else {
            version
        };
        let texts: Vec<_> = if version == file::FORMAT_VERSION {
            vec![read("v34-lfo.ron")]
        } else {
            let [old, new] = [from, version].map(|v| format!("version: {v},"));
            let texts = fixtures(from).into_iter();
            texts
                .map(|path| fs::read_to_string(path).unwrap().replacen(&old, &new, 1))
                .collect()
        };
        let mut planted = 0;
        for text in texts.iter().filter(|text| text.contains(PARAMETERS)) {
            planted += 1;
            for mode in ["Stream", "Off"] {
                let parameter = format!(
                    "{PARAMETERS}(key: (\"zz\"), path: Relative(\"/zz\"), send_mode: {mode}, \
                     fields: [(key: (\"v\"), value_type: Float, control: Slider, range: (0.0, 1.0), default: Float(0.0))]),"
                );
                let found = file::parse(&text.replacen(PARAMETERS, &parameter, 1));
                if version < 35 && mode == "Off" {
                    let error = found.expect_err("Off").to_string();
                    assert!(error.contains(wanted), "format {version}: {error}");
                } else {
                    found.unwrap_or_else(|e| panic!("format {version}, {mode}: {e}"));
                }
            }
        }
        assert!(planted > 0, "format {version} has no set with a parameter");
    }
}

#[test]
fn the_current_format_keeps_a_parameter_on_off() {
    let text = read("v35-send-mode-off.ron");
    let project = file::parse(&text).unwrap();
    assert!(saved(&project) == text, "the writer saves it as it is");
    let definition = project.definitions.iter().next().unwrap();
    let modes = definition.parameters.iter().map(|p| p.send_mode);
    assert_eq!(modes.filter(|mode| *mode == SendMode::Off).count(), 1);
}

/// Such a file came from no writer; read, it would lose its script at the next save by an older build.
#[test]
fn every_older_format_refuses_a_clips_script() {
    const CLIP: &str = "clip: (";
    for version in 24..=file::FORMAT_VERSION {
        let texts: Vec<_> = if version == file::FORMAT_VERSION {
            vec![read("v34-lfo.ron")]
        } else {
            let paths = fixtures(version).into_iter();
            paths.map(|p| fs::read_to_string(p).unwrap()).collect()
        };
        let mut planted = 0;
        for text in texts.iter().filter(|text| text.contains(CLIP)) {
            planted += 1;
            let script = format!("{CLIP}script: \"x /a\",");
            let found = file::parse(&text.replacen(CLIP, &script, 1));
            if version < 35 {
                let error = found.expect_err("a script").to_string();
                assert!(error.contains("script"), "format {version}: {error}");
            } else {
                found.unwrap();
            }
        }
        assert!(planted > 0, "format {version} has no set with a clip");
    }
}

/// A script is kept word for word, one that is Lua, in a language this build lacks or full of mistakes
/// as much as one that plays.
#[test]
fn the_current_format_keeps_any_script_word_for_word() {
    let text = read("v35-clip-script.ron");
    let mut project = file::parse(&text).unwrap();
    assert!(saved(&project) == text, "the writer saves it as it is");
    let script = |project: &Project| {
        let mut clips = project.tracks.iter().flat_map(|t| &t.slots);
        clips.find_map(|slot| slot.clip.clone()).unwrap().script
    };
    let first = "-- hats \"open\" \\ caf\u{e9}\n\n\tx.x. /hat {surface.place}\r\nx... /kick 1";
    assert_eq!(script(&project), first);
    for kept in [
        "lua\nfunction play(t)\n\treturn \"x\"\nend\n",
        "python\nprint('no')",
        "qq \"# (\0\u{7f}\u{2028}\u{1f941} ) {",
        " \n",
    ] {
        let clip = (project.tracks.iter_mut().flat_map(|t| &mut t.slots))
            .find_map(|slot| slot.clip.as_mut());
        clip.unwrap().script = kept.into();
        let again = file::parse(&saved(&project)).unwrap();
        assert_eq!(script(&again), kept);
        assert_eq!(again, project);
    }
}

/// A set without scripts saves no key for them, so nothing of it changes but its header.
#[test]
fn a_clip_with_no_script_saves_no_key_for_it() {
    let text = read("v35-clip-script.ron");
    let mut project = file::parse(&text).unwrap();
    for track in &mut project.tracks {
        for clip in track.slots.iter_mut().filter_map(|s| s.clip.as_mut()) {
            clip.script.clear();
        }
    }
    let bare = saved(&project);
    assert!(!bare.contains("script"));
    assert_eq!(bare, read("v34-lfo.ron"));
}

/// What an older build says of a set this one saved: its own number, and no reading of the rest.
#[test]
fn a_newer_format_is_refused_by_its_header() {
    let text = read("v35-send-mode-off.ron");
    let next = file::FORMAT_VERSION + 1;
    let newer = text.replacen("version: 35,", &format!("version: {next},"), 1);
    let error = file::parse(&newer).unwrap_err();
    assert!(matches!(error, file::FileError::UnsupportedVersion(v) if v == next));
}
