//! The frozen format 27 reader against sets the format-27 writer saved, and the rule that every
//! frozen reader refuses what only a later format knows.
use crate::file::{self, FileError};
use crate::model::*;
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
    fixtures_in("format-27", 7)
}

fn fixture(name: &str) -> String {
    let path = fixtures()
        .into_iter()
        .find(|path| path.ends_with(name))
        .unwrap();
    fs::read_to_string(path).unwrap()
}

fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("qtable-v27-{name}-{}.ron", std::process::id()))
}

/// Load `text` as a set file, through the reader its header names.
fn load_text(name: &str, text: &str) -> Result<Project, FileError> {
    let path = scratch(name);
    fs::write(&path, text).unwrap();
    let loaded = file::load(&path);
    let _ = fs::remove_file(path);
    loaded
}

fn as_current(text: &str) -> String {
    text.replace(
        "version: 27,",
        &format!("version: {},", file::FORMAT_VERSION),
    )
}

#[test]
fn format_27_fixtures_load_and_save_as_the_current_format() {
    for path in fixtures() {
        let shown = path.display();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("version: 27,"), "{shown} is not format 27");
        let project = file::load(&path).unwrap_or_else(|e| panic!("{shown}: {e}"));

        // The same text read as the live format gives the same project while the two shapes
        // agree. A later change to a stored shape updates the upgrade step, and this test with it.
        let live = load_text("live", &as_current(&text))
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
}

#[test]
fn the_frozen_reader_refuses_an_unknown_field_in_any_copied_type() {
    // A plant stands in for a field a later format adds to each copied struct: the file, the
    // project, a track and Main. Each is refused with the field named, never loaded with the
    // field dropped.
    let text = fixture("widths.ron");
    assert!(load_text("unplanted", &text).is_ok());
    for (place, anchor) in [
        ("ProjectFile27", "version: 27,"),
        ("Project27", "lane_label_width: 300,"),
        ("track", "width: 208,"),
        ("Main", "width: 416,"),
    ] {
        assert!(
            text.contains(anchor),
            "{place}: {anchor} not in the fixture"
        );
        let planted = text.replacen(anchor, &format!("{anchor} zz_unknown: 0,"), 1);
        let error = load_text("planted", &planted).expect_err(place).to_string();
        assert!(error.contains("zz_unknown"), "{place}: {error}");
    }
}

#[test]
fn every_frozen_reader_refuses_a_field_only_a_later_format_knows() {
    // Each older format's own `messages.ron`, as its writer saved it, with a field no format has
    // yet planted in the project and in a track: the stand-in for what the current format adds.
    // Every frozen reader refuses it with the field named.
    for (version, count) in [(24, 4), (25, 5), (26, 6), (27, 7)] {
        let format = format!("format-{version}");
        let path = fixtures_in(&format, count)
            .into_iter()
            .find(|path| path.ends_with("messages.ron"))
            .unwrap();
        let text = fs::read_to_string(path).unwrap();
        assert!(text.contains(&format!("version: {version},")), "{format}");
        assert!(load_text("frozen", &text).is_ok(), "{format}");
        for (place, anchor) in [
            ("project", "next_colour_index: 1,"),
            ("track", "name: \"Messages\","),
        ] {
            assert!(text.contains(anchor), "{format} {place}: no {anchor}");
            let planted = text.replacen(anchor, &format!("{anchor} zz_unknown: 0,"), 1);
            let error = load_text("frozen-planted", &planted)
                .expect_err(place)
                .to_string();
            assert!(error.contains("zz_unknown"), "{format} {place}: {error}");
        }
    }
}

#[test]
fn the_frozen_reader_takes_an_unranged_toggle_or_enum_on_a_number() {
    // Format 27 first allowed them; the readers for formats 24 to 26 keep the older rule.
    let text = fixture("unranged-choices.ron");
    let project = load_text("choices", &text).unwrap();
    let definition = project.definitions.iter().next().unwrap();
    let fields = &definition.events[0].fields;
    assert_eq!(
        fields
            .iter()
            .map(|f| (f.value_type, f.control, f.range.is_some()))
            .collect::<Vec<_>>(),
        [
            (FieldType::Float, Control::Toggle, false),
            (FieldType::Float, Control::Enum, false),
        ]
    );
    let older = text.replacen("version: 27,", "version: 26,", 1);
    let error = load_text("choices-26", &older).expect_err("format 26 refused them");
    assert!(matches!(error, FileError::Model(_)), "{error}");
}

#[test]
fn every_frozen_reader_refuses_a_triggers_device() {
    // Format 28 adds the Triggers device kind. Planted on the track of each older format's own
    // `messages.ron`, it loads under the current header and is refused under the file's own.
    let device = "devices: [(id: (90), name: \"Triggers\", kind: Triggers((entries: [(key: \
                  (\"t1\"), path: Relative(\"/go\"))])))],";
    for (version, count) in [(24, 4), (25, 5), (26, 6), (27, 7)] {
        let format = format!("format-{version}");
        let path = fixtures_in(&format, count)
            .into_iter()
            .find(|path| path.ends_with("messages.ron"))
            .unwrap();
        let text = fs::read_to_string(path).unwrap();
        let anchor = "name: \"Messages\",";
        assert!(text.contains(anchor), "{format}: no {anchor}");
        let planted = text.replacen(anchor, &format!("{anchor} {device}"), 1);
        let current = planted.replacen(
            &format!("version: {version},"),
            &format!("version: {},", file::FORMAT_VERSION),
            1,
        );
        let loaded = load_text("triggers-current", &current)
            .unwrap_or_else(|e| panic!("{format} as the current format: {e}"));
        assert!(loaded.tracks[0].devices[0].triggers().is_some(), "{format}");
        let error = load_text("triggers-frozen", &planted)
            .expect_err(&format)
            .to_string();
        assert!(error.contains("Triggers"), "{format}: {error}");
    }
}

#[test]
fn readers_from_format_25_take_a_reference_typed_by_hand_and_format_24_refuses_one() {
    // A reference came with format 28 as text inside a stored expression, with no new field or
    // variant. The readers for formats 25 to 27 read expressions through the live types, so a
    // reference typed into such a file loads as the current reader loads it; format 24 holds no
    // expression, and its reader's own message lane refuses the variant.
    for (version, count) in [(24, 4), (25, 5), (26, 6), (27, 7)] {
        let format = format!("format-{version}");
        let path = fixtures_in(&format, count)
            .into_iter()
            .find(|path| path.ends_with("messages.ron"))
            .unwrap();
        let text = fs::read_to_string(path).unwrap();
        let typed = text.replacen("Int(2000),", "Expr(\"target.opacity\"),", 1);
        assert_ne!(typed, text, "{format} holds Int(2000)");
        let current = typed.replacen(
            &format!("version: {version},"),
            &format!("version: {},", file::FORMAT_VERSION),
            1,
        );
        let live = load_text("reference-current", &current)
            .unwrap_or_else(|e| panic!("{format} as the current format: {e}"));
        let frozen = load_text("reference-frozen", &typed);
        if version == 24 {
            let error = frozen.expect_err(&format).to_string();
            assert!(error.contains("Expr"), "{format}: {error}");
        } else {
            assert_eq!(frozen.unwrap(), live, "{format}");
        }
    }
}
