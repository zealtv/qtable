//! The frozen format 32 reader against sets the format-32 writer saved, and the field format 33
//! gives a Triggers row, which every frozen reader refuses.
use crate::file::{self, scratch};
use crate::library;
use crate::model::*;
use std::{fs, path::PathBuf};

fn root() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn fixtures() -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(root().join("format-32"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    assert_eq!(paths.len(), 16, "fixtures went missing: {paths:?}");
    paths
}

fn read(name: &str) -> String {
    fs::read_to_string(root().join(name)).unwrap()
}

/// What the current writer saves for `project`.
fn saved(project: &Project) -> String {
    let path = scratch("v32-saved");
    file::save(&path, project).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let _ = fs::remove_file(path);
    text
}

/// Every row of the set's Triggers devices.
fn rows(project: &Project) -> Vec<&TriggerRow> {
    project
        .tracks
        .iter()
        .flat_map(|track| &track.devices)
        .filter_map(Device::triggers)
        .flat_map(|triggers| &triggers.entries)
        .collect()
}

#[test]
fn a_format_32_set_opens_and_saves_with_only_its_header_changed() {
    let mut seen = 0;
    for path in fixtures() {
        let shown = path.display();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("version: 32,"), "{shown} is not format 32");
        let project = file::load(&path).unwrap_or_else(|e| panic!("{shown}: {e}"));
        let current = file::as_current(&text, 32);
        assert_eq!(project, file::parse(&current).unwrap(), "{shown}");
        assert!(saved(&project) == current, "{shown} saves differently");
        seen += rows(&project).len();
        assert!(rows(&project).iter().all(|row| !row.on_stop), "{shown}");
    }
    assert!(seen > 0, "no fixture holds a Triggers row");
}

#[test]
fn the_frozen_reader_refuses_an_unknown_field_in_every_copied_type() {
    let widths = read("format-32/widths.ron");
    let triggers = read("format-32/triggers.ron");
    for (place, text, anchor) in [
        ("file", &widths, "version: 32,"),
        ("project", &widths, "lane_label_width: 300,"),
        ("track", &triggers, "tracks: [\n            ("),
        ("device", &triggers, "devices: [\n                    ("),
        ("Triggers", &triggers, "kind: Triggers(("),
        ("row", &triggers, "key: (\"t1\"),"),
    ] {
        assert!(file::parse(text).is_ok(), "{place}");
        let planted = text.replacen(anchor, &format!("{anchor} zz_unknown: 0,"), 1);
        assert_ne!(&planted, text, "{place}: no {anchor}");
        let error = file::parse(&planted).expect_err(place).to_string();
        assert!(error.contains("zz_unknown"), "{place}: {error}");
    }
}

/// Format 28 is the first with a Triggers device, so no older set holds a row at all.
#[test]
fn every_frozen_reader_refuses_a_row_that_fires_on_a_stop() {
    let current = read("v33-stop-rows.ron");
    let marked = "on_stop: true,";
    assert!(current.contains(marked));
    for version in 28..=32 {
        let text = read(&format!("format-{version}/triggers.ron"));
        assert!(file::parse(&text).is_ok(), "format {version}");
        let row = "key: (\"t1\"),";
        let planted = text.replacen(row, &format!("{row} {marked}"), 1);
        assert_ne!(planted, text, "format {version}: no {row}");
        let error = file::parse(&planted).expect_err(marked).to_string();
        assert!(error.contains("on_stop"), "format {version}: {error}");
    }
}

/// A preset is a set, read by the same readers.
#[test]
fn a_triggers_preset_of_every_older_format_reads_as_it_did() {
    let of = |text: &str| {
        let path = scratch("v32-preset");
        fs::write(&path, text).unwrap();
        let preset = library::read(&path).unwrap();
        let _ = fs::remove_file(path);
        preset
    };
    for version in 28..=32 {
        let text = read(&format!("format-{version}/triggers.ron"));
        let preset = of(&text);
        assert_eq!(preset, of(&file::as_current(&text, version)), "{version}");
        let list = preset.device.triggers().unwrap();
        assert!(!list.entries.is_empty(), "{version}");
        assert!(list.entries.iter().all(|row| !row.on_stop), "{version}");
    }
}

#[test]
fn the_current_format_keeps_which_rows_fire_on_a_stop() {
    let text = read("v33-stop-rows.ron");
    let project = file::parse(&text).unwrap();
    assert_eq!(saved(&project), text, "the writer saves it as it is");
    let marked: Vec<_> = rows(&project)
        .iter()
        .map(|row| (row.key.0.as_str(), row.name.as_str(), row.on_stop))
        .collect();
    assert_eq!(
        marked,
        [
            ("t1", "Id", false),
            ("t2", "Blackout", true),
            ("t3", "", true)
        ]
    );
    assert_eq!(text.matches("on_stop").count(), 2, "left out when off");
}
