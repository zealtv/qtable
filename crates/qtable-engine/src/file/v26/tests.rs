//! The frozen format 26 reader against sets the format-26 writer saved, and the controls format 27
//! first allows.
use crate::edit::{self, DefinitionEdit, ProjectEdit};
use crate::file::{self, FileError};
use crate::model::*;
use std::{fs, path::PathBuf};

fn fixtures() -> Vec<PathBuf> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/format-26");
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "ron"))
        .collect();
    paths.sort();
    assert_eq!(paths.len(), 6, "format-26 fixtures went missing: {paths:?}");
    paths
}

fn fixture(name: &str) -> String {
    let path = fixtures()
        .into_iter()
        .find(|path| path.ends_with(name))
        .unwrap();
    fs::read_to_string(path).unwrap()
}

fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("qtable-v26-{name}-{}.ron", std::process::id()))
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
        "version: 26,",
        &format!("version: {},", file::FORMAT_VERSION),
    )
}

#[test]
fn format_26_fixtures_load_and_save_as_the_current_format() {
    let mut widths = 0;
    for path in fixtures() {
        let shown = path.display();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("version: 26,"), "{shown} is not format 26");
        let project = file::load(&path).unwrap_or_else(|e| panic!("{shown}: {e}"));
        widths += usize::from(project.lane_label_width.is_some())
            + project
                .tracks
                .iter()
                .chain([&project.main])
                .filter(|track| track.width.is_some())
                .count();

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
    assert_eq!(
        widths, 3,
        "widths.ron holds a track's, Main's and the lane-name width"
    );
}

#[test]
fn the_frozen_reader_refuses_an_unknown_field_in_any_copied_type() {
    // Format 27 adds no stored field, so a plant stands in for the next one in each copied
    // struct: the file, the project, a track and Main. Each is refused with the field named,
    // never loaded with the field dropped.
    let text = fixture("widths.ron");
    assert!(load_text("unplanted", &text).is_ok());
    for (place, anchor) in [
        ("ProjectFile26", "version: 26,"),
        ("Project26", "lane_label_width: 300,"),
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

/// A set at the current format whose Target has an event with two unranged Float arguments,
/// the first on Toggle and the second on Enum, or with `ranged` both given a range first.
fn unranged_choices(ranged: bool) -> Project {
    let mut p = Project::default();
    edit::apply(&mut p, ProjectEdit::AddTrack { name: "T".into() }).unwrap();
    let track = p.tracks[0].id;
    edit::apply(
        &mut p,
        ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Target,
            before: None,
        },
    )
    .unwrap();
    let device = p.tracks[0].devices[0].id;
    let change = |p: &mut Project, edit| {
        let edit = ProjectEdit::edit_definition_of(p, device, edit).unwrap();
        edit::apply(p, edit).unwrap();
    };
    change(
        &mut p,
        DefinitionEdit::AddEvent {
            path: OscAddress::Relative("/cue".into()),
            name: "Cue".into(),
        },
    );
    let entry = p.definition_of(device).unwrap().events[0].key.clone();
    for control in [Control::Toggle, Control::Enum] {
        change(
            &mut p,
            DefinitionEdit::AddField {
                entry: entry.clone(),
                value_type: FieldType::Float,
            },
        );
        let field = p.definition_of(device).unwrap().events[0]
            .fields
            .last()
            .unwrap()
            .key
            .clone();
        if ranged {
            change(
                &mut p,
                DefinitionEdit::SetFieldRange {
                    entry: entry.clone(),
                    field: field.clone(),
                    range: Some([0.0, 1.0]),
                },
            );
        }
        change(
            &mut p,
            DefinitionEdit::SetFieldControl {
                entry: entry.clone(),
                field,
                control,
            },
        );
    }
    let fields = &p.definition_of(device).unwrap().events[0].fields;
    assert_eq!(
        fields
            .iter()
            .map(|f| (f.control, f.range.is_some()))
            .collect::<Vec<_>>(),
        [(Control::Toggle, ranged), (Control::Enum, ranged)]
    );
    p
}

#[test]
fn an_unranged_toggle_or_enum_on_a_number_needs_format_27() {
    let current = format!("version: {},", file::FORMAT_VERSION);
    for ranged in [false, true] {
        let project = unranged_choices(ranged);
        let saved = scratch("choices");
        file::save(&saved, &project).unwrap();
        let text = fs::read_to_string(&saved).unwrap();
        let _ = fs::remove_file(saved);
        assert!(text.contains(&current), "saved as the current format");
        // It round-trips at the current format.
        assert_eq!(load_text("choices-live", &text).unwrap(), project);
        for version in [24, 25, 26] {
            let older = text.replacen(&current, &format!("version: {version},"), 1);
            let loaded = load_text("choices-older", &older);
            if ranged {
                // A ranged Toggle or Enum was always allowed.
                assert_eq!(loaded.unwrap(), project, "ranged, format {version}");
            } else {
                // Each frozen reader keeps the rule its release had, so the set is refused,
                // as releases 4.1.0 to 4.3.0 refused it.
                let error = loaded.expect_err("unranged under an older header");
                assert!(matches!(error, FileError::Model(_)), "format {version}");
                let error = error.to_string();
                assert!(
                    error.contains("control is not allowed for this argument type and range")
                        && error.contains("format 27"),
                    "format {version}: {error}"
                );
            }
        }
    }
}
