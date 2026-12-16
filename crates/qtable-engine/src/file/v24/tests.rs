//! The frozen format 24 reader against sets the format-24 writer saved.
use crate::file::{self, FileError};
use crate::model::{Lane, Project};
use std::{fs, path::PathBuf};

fn fixtures() -> Vec<PathBuf> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/format-24");
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "ron"))
        .collect();
    paths.sort();
    assert_eq!(paths.len(), 4, "format-24 fixtures went missing: {paths:?}");
    paths
}

fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("qtable-v24-{name}-{}.ron", std::process::id()))
}

/// Load `text` as a set file, through the reader its header names.
fn load_text(name: &str, text: &str) -> Result<Project, FileError> {
    let path = scratch(name);
    fs::write(&path, text).unwrap();
    let loaded = file::load(&path);
    let _ = fs::remove_file(path);
    loaded
}

fn message_lane_count(project: &Project) -> usize {
    project
        .tracks
        .iter()
        .flat_map(|track| track.slots.iter())
        .filter_map(|slot| slot.clip.as_ref())
        .flat_map(|clip| clip.lanes.iter())
        .filter(|lane| matches!(lane, Lane::Message(_)))
        .count()
}

#[test]
fn format_24_fixtures_load_and_save_as_the_current_format() {
    let mut messages = 0;
    for path in fixtures() {
        let shown = path.display();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("version: 24,"), "{shown} is not format 24");
        let project = file::load(&path).unwrap_or_else(|e| panic!("{shown}: {e}"));
        messages += message_lane_count(&project);

        // The same text read as the live format gives the same project while the two shapes
        // agree. A later change to a stored shape updates the upgrade step, and this test with it.
        let live = load_text(
            "live",
            &text.replace(
                "version: 24,",
                &format!("version: {},", file::FORMAT_VERSION),
            ),
        )
        .unwrap_or_else(|e| panic!("{shown} as the current format: {e}"));
        assert_eq!(project, live, "{shown}");

        let saved = scratch("saved");
        file::save(&saved, &project).unwrap();
        let written = fs::read_to_string(&saved).unwrap();
        assert!(
            written.contains(&format!("version: {},", file::FORMAT_VERSION)),
            "{shown} is not saved as the current format"
        );
        assert_eq!(file::load(&saved).unwrap(), project, "{shown}");
        let _ = fs::remove_file(saved);
    }
    assert!(messages >= 4, "the fixtures hold {messages} message lanes");
}

#[test]
fn the_frozen_reader_refuses_a_field_format_25_adds_to_any_copied_type() {
    // Each plant stands in for a field a later change in format 25 adds to a live type: the reader
    // reads version 24 through its own copies, so the field is unknown to it and the set is
    // refused, never loaded with the field dropped.
    let path = fixtures()
        .into_iter()
        .find(|path| path.ends_with("messages.ron"))
        .unwrap();
    let text = fs::read_to_string(path).unwrap();
    let plants = [
        (
            "ProjectFile24",
            "version: 24,",
            "version: 24,\n    zz_unknown: 0,",
        ),
        ("Project24", "project: (", "project: (zz_unknown: 0,"),
        (
            "Track24",
            "name: \"Messages\",",
            "name: \"Messages\", zz_unknown: 0,",
        ),
        ("Slot24", "clip: (", "zz_unknown: 0, clip: ("),
        (
            "Clip24",
            "looping: false,",
            "looping: false, zz_unknown: 0,",
        ),
        (
            "MessageLane24",
            "key: (\"m1\"),",
            "key: (\"m1\"), zz_unknown: 0,",
        ),
    ];
    assert!(load_text("unplanted", &text).is_ok());
    for (copy, anchor, planted) in plants {
        assert!(text.contains(anchor), "{copy}: {anchor} not in the fixture");
        let error = load_text("planted", &text.replacen(anchor, planted, 1))
            .expect_err(copy)
            .to_string();
        assert!(
            error.contains("zz_unknown"),
            "{copy} did not name the unknown field: {error}"
        );
    }
}

#[test]
fn the_frozen_reader_refuses_an_expression_and_the_live_reader_takes_it() {
    // Format 24 holds no expression: one in a version-24 file is refused, as an argument
    // (an unknown variant to its copy) and in a path (read as literal text, whose brace
    // validation refuses). The same text as format 25 loads.
    let path = fixtures()
        .into_iter()
        .find(|path| path.ends_with("messages.ron"))
        .unwrap();
    let text = fs::read_to_string(path).unwrap();
    for (anchor, planted, refusal) in [
        ("Int(2000),", "Expr(\"rand(1, 8)\"),", "Expr"),
        (
            "Relative(\"/trig/gain\")",
            "Relative(\"/{pick(0..48)}/gain\")",
            "path part cannot contain '{'",
        ),
    ] {
        assert!(text.contains(anchor), "{anchor} not in the fixture");
        let planted = text.replacen(anchor, planted, 1);
        let error = load_text("expression", &planted)
            .expect_err(anchor)
            .to_string();
        assert!(error.contains(refusal), "{anchor}: {error}");
        let live = planted.replace(
            "version: 24,",
            &format!("version: {},", file::FORMAT_VERSION),
        );
        load_text("expression-live", &live)
            .unwrap_or_else(|e| panic!("{anchor} as the current format: {e}"));
    }
}
