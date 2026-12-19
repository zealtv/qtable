//! The frozen format 25 reader against sets the format-25 writer saved.
use crate::file::{self, FileError};
use crate::model::{Clip, Lane, Project};
use std::{fs, path::PathBuf};

fn fixtures_in(format: &str, count: usize) -> Vec<PathBuf> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format);
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "ron"))
        .collect();
    paths.sort();
    assert_eq!(
        paths.len(),
        count,
        "{format} fixtures went missing: {paths:?}"
    );
    paths
}

fn fixtures() -> Vec<PathBuf> {
    fixtures_in("format-25", 5)
}

fn fixture(name: &str) -> String {
    let path = fixtures()
        .into_iter()
        .find(|path| path.ends_with(name))
        .unwrap();
    fs::read_to_string(path).unwrap()
}

fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("qtable-v25-{name}-{}.ron", std::process::id()))
}

/// Load `text` as a set file, through the reader its header names.
fn load_text(name: &str, text: &str) -> Result<Project, FileError> {
    let path = scratch(name);
    fs::write(&path, text).unwrap();
    let loaded = file::load(&path);
    let _ = fs::remove_file(path);
    loaded
}

fn clips(project: &Project) -> impl Iterator<Item = &Clip> {
    project
        .tracks
        .iter()
        .flat_map(|track| track.slots.iter())
        .filter_map(|slot| slot.clip.as_ref())
}

#[test]
fn format_25_fixtures_load_and_save_as_the_current_format() {
    let (mut messages, mut inactive) = (0, 0);
    for path in fixtures() {
        let shown = path.display();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("version: 25,"), "{shown} is not format 25");
        let project = file::load(&path).unwrap_or_else(|e| panic!("{shown}: {e}"));
        messages += clips(&project)
            .flat_map(|clip| clip.lanes.iter())
            .filter(|lane| matches!(lane, Lane::Message(_)))
            .count();
        inactive += clips(&project).filter(|clip| !clip.active).count();

        // The same text read as the live format gives the same project while the two shapes
        // agree. A later change to a stored shape updates the upgrade step, and this test with it.
        let live = load_text(
            "live",
            &text.replace(
                "version: 25,",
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
    assert!(inactive >= 1, "the fixtures hold {inactive} inactive clips");
}

/// The format 26 fields, each planted where it lives: a track's and Main's width, and the set's
/// lane-name column width on the project. The last item is the field's name.
const WIDTH_PLANTS: [(&str, &str, &str, &str); 3] = [
    (
        "track",
        "name: \"Messages\",",
        "name: \"Messages\", width: 208,",
        "width",
    ),
    (
        "Main",
        "name: \"Main\",",
        "name: \"Main\", width: 416,",
        "width",
    ),
    (
        "project",
        "project: (",
        "project: (lane_label_width: 300,",
        "lane_label_width",
    ),
];

/// Whether the live reader kept a planted format 26 field.
fn holds_a_format_26_field(project: &Project) -> bool {
    project.lane_label_width.is_some()
        || project
            .tracks
            .iter()
            .chain([&project.main])
            .any(|track| track.width.is_some())
}

/// `text` read under a version-26 header: what format 26, which added the widths, makes of the
/// same body.
fn load_as_26(text: &str, version: u32) -> Result<Project, FileError> {
    let header = format!("version: {version},");
    assert!(text.contains(&header), "no {header}");
    load_text("live", &text.replacen(&header, "version: 26,", 1))
}

#[test]
fn the_frozen_reader_refuses_a_field_format_26_adds_to_any_copied_type() {
    // Format 26 adds a track's `width` and the project's `lane_label_width`, which the live types
    // take: the reader reads version 25 through its own copies of the track and the project, so
    // each field is unknown to it and the set is refused, never loaded with the field dropped.
    // Read through the live types, it would load.
    let text = fixture("messages.ron");
    assert!(load_text("unplanted", &text).is_ok());
    for (place, anchor, planted, field) in WIDTH_PLANTS {
        assert!(
            text.contains(anchor),
            "{place}: {anchor} not in the fixture"
        );
        let text = text.replacen(anchor, planted, 1);
        let live = load_as_26(&text, 25).expect(place);
        assert!(
            holds_a_format_26_field(&live),
            "{place}: the live reader dropped the {field}"
        );
        let error = load_text("planted", &text).expect_err(place).to_string();
        assert!(
            error.contains(field),
            "{place}: the copy did not name the field: {error}"
        );
    }
    // The file's own copy holds no format 26 field yet; a plant stands in for one.
    let (anchor, planted) = ("version: 25,", "version: 25,\n    zz_unknown: 0,");
    assert!(
        text.contains(anchor),
        "ProjectFile25: {anchor} not in the fixture"
    );
    let error = load_text("planted", &text.replacen(anchor, planted, 1))
        .expect_err("ProjectFile25")
        .to_string();
    assert!(
        error.contains("zz_unknown"),
        "ProjectFile25 did not name the unknown field: {error}"
    );
}

#[test]
fn both_frozen_readers_refuse_a_field_only_format_26_knows() {
    // A format 26 width on a track or on Main, or the set's lane-name width, under a version-24 or
    // version-25 header: the live reader takes it, and each frozen reader refuses it with the field
    // named.
    for (version, format, name) in [
        (24, "format-24", "messages.ron"),
        (25, "format-25", "messages.ron"),
    ] {
        let path = fixtures_in(format, if version == 24 { 4 } else { 5 })
            .into_iter()
            .find(|path| path.ends_with(name))
            .unwrap();
        let text = fs::read_to_string(path).unwrap();
        assert!(load_text("frozen", &text).is_ok(), "{format}");
        for (place, anchor, planted, field) in WIDTH_PLANTS {
            assert!(text.contains(anchor), "{format} {place}: no {anchor}");
            let text = text.replacen(anchor, planted, 1);
            let live = load_as_26(&text, version).expect(place);
            assert!(holds_a_format_26_field(&live), "{format} {place} live");
            let error = load_text("frozen-planted", &text)
                .expect_err(place)
                .to_string();
            assert!(error.contains(field), "{format} {place}: {error}");
        }
    }
}

#[test]
fn the_frozen_reader_takes_the_expression_text_the_live_reader_takes() {
    // This reader reads a message lane through the live types, so it holds no stricter rule about
    // expression text than the live reader: the same text loads under both headers, and both give
    // the same project.
    let text = fixture("message-expressions.ron");
    let frozen = load_text("expressions", &text).unwrap();
    let live = load_text(
        "expressions-live",
        &text.replace(
            "version: 25,",
            &format!("version: {},", file::FORMAT_VERSION),
        ),
    )
    .unwrap();
    assert_eq!(frozen, live);
}

#[test]
fn the_frozen_reader_takes_a_backwards_range_typed_by_hand() {
    // A format-25 writer never saved one (both parsers refused it then), but this reader reads
    // through the live types, so a range typed high to low into a version-25 file loads, and
    // gives the project the live reader gives.
    for (name, from, to) in [
        ("message-expressions.ron", "pick(0..48)", "pick(48..0)"),
        (
            "message-expressions.ron",
            "rand(0.2, 0.8)",
            "rand(0.8, 0.2)",
        ),
        ("path-variables.ron", "Range(0, 3)", "Range(3, 0)"),
    ] {
        let original = fixture(name);
        assert!(original.contains(from), "{name} holds no {from}");
        let text = original.replace(from, to);
        let frozen = load_text("backwards", &text).unwrap();
        let live = load_text(
            "backwards-live",
            &text.replace(
                "version: 25,",
                &format!("version: {},", file::FORMAT_VERSION),
            ),
        )
        .unwrap();
        assert_eq!(frozen, live, "{to}");
    }
}

#[test]
fn the_frozen_reader_takes_a_step_typed_by_hand() {
    // `step` came after format 25 (decided 2026-12-16) as text inside a stored String, with no
    // new field or variant; this reader reads expressions through the live types, so a `step`
    // typed into a version-25 file loads and gives the project the live reader gives.
    let text = fixture("message-expressions.ron");
    let typed = text.replacen("pick(0..48)", "step(0..3, 2..1)", 1);
    assert_ne!(typed, text, "the fixture holds pick(0..48)");
    let frozen = load_text("step", &typed).unwrap();
    let live = load_text(
        "step-live",
        &typed.replace(
            "version: 25,",
            &format!("version: {},", file::FORMAT_VERSION),
        ),
    )
    .unwrap();
    assert_eq!(frozen, live);
}
