//! The frozen format 29 reader against sets the format-29 writer saved, and what format 30 adds to
//! a Control Surface and an argument, which every frozen reader refuses.
use crate::file::{self, FileError, scratch};
use crate::model::*;
use std::{fs, path::PathBuf};

fn fixtures() -> Vec<PathBuf> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/format-29");
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    assert_eq!(paths.len(), 11, "fixtures went missing: {paths:?}");
    paths
}

fn read(name: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    fs::read_to_string(root.join(name)).unwrap()
}

/// Load `text` as a set file, through the reader its header names.
fn load_text(text: &str) -> Result<Project, FileError> {
    file::parse(text)
}

/// What the current writer saves for `project`.
fn saved(project: &Project) -> String {
    let path = scratch("v29-saved");
    file::save(&path, project).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let _ = fs::remove_file(path);
    text
}

/// `text` with `after` put directly behind the first `anchor`.
fn plant(text: &str, anchor: &str, after: &str) -> String {
    assert!(text.contains(anchor), "no {anchor} in the set");
    text.replacen(anchor, &format!("{anchor}{after}"), 1)
}

#[test]
fn a_format_29_set_opens_and_saves_with_only_its_header_changed() {
    for path in fixtures() {
        let shown = path.display();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("version: 29,"), "{shown} is not format 29");
        let project = file::load(&path).unwrap_or_else(|e| panic!("{shown}: {e}"));
        let current = file::as_current(&text, 29);
        assert_eq!(project, load_text(&current).unwrap(), "{shown}");
        // The shipped preset was laid out by hand; the writer saved every other set.
        if !path.ends_with("abletonosc-track.ron") {
            assert!(saved(&project) == current, "{shown} saves differently");
        }
        for track in project.tracks.iter() {
            for surface in track.surfaces(&project.definitions) {
                assert!(surface.instance.send_at_play, "{shown}");
                let mut fields = surface.definition.entries().flat_map(|(_, fields)| fields);
                assert!(fields.all(|field| field.variable.is_none()), "{shown}");
            }
        }
    }
}

#[test]
fn a_name_format_29_saved_stays_even_where_it_is_the_old_default() {
    // The rename of 2026-12-21 is for sets saved before it. In format 29 "Target" was typed.
    let project = load_text(&read("format-29/shared-variables.ron")).unwrap();
    let names: Vec<_> = project.tracks[0].devices.iter().map(|d| &d.name).collect();
    assert_eq!(names, ["Boxes", "Target"]);
}

#[test]
fn the_frozen_reader_refuses_an_unknown_field_in_every_copied_type() {
    let widths = read("format-29/widths.ron");
    let preset = read("format-29/abletonosc-track.ron");
    let shared = read("format-29/shared-variables.ron");
    for (place, text, anchor) in [
        ("file", &widths, "version: 29,"),
        ("project", &widths, "lane_label_width: 300,"),
        ("track", &widths, "width: 208,"),
        ("Main", &widths, "width: 416,"),
        ("device", &shared, "expanded: true,"),
        ("Surface", &shared, "path: \"/{box}\","),
        (
            "definition",
            &shared,
            "id: (1),\n                name: \"Boxes\",",
        ),
        (
            "event",
            &shared,
            "path: Relative(\"/debug/id\"),\n                    ),\n                ],",
        ),
        (
            "parameter",
            &preset,
            "path: Absolute(\"/live/track/set/volume\"),",
        ),
        ("argument", &preset, "value_type: Int,"),
    ] {
        assert!(load_text(text).is_ok(), "{place}");
        let planted = if place == "event" {
            // The anchor runs past the event's end, to pass over the message lane of the same path.
            text.replacen(anchor, &anchor.replacen(',', ", zz_unknown: 0,", 1), 1)
        } else {
            plant(text, anchor, " zz_unknown: 0,")
        };
        assert_ne!(&planted, text, "{place}: no {anchor}");
        let error = load_text(&planted).expect_err(place).to_string();
        assert!(error.contains("zz_unknown"), "{place}: {error}");
    }
}

#[test]
fn every_frozen_reader_refuses_an_arguments_variable_and_send_at_play() {
    // Without the message lane that reads a variable, which format 24 refuses for its own reason.
    let current = read("v30-argument-variables.ron")
        .replace("Expr(\"path.box\")", "Int(0)")
        .replace("/{path.box}/debug/id", "/debug/id");
    assert!(load_text(&current).is_ok());
    let variable = "\n                                variable: \"track\",";
    let send = "\n                            send_at_play: false,";
    assert_eq!(current.matches(variable).count(), 2);
    assert_eq!(current.matches(send).count(), 1);
    let without_send = current.replace(send, "");
    let without_variable = current.replace(variable, "");
    for version in 24..=29 {
        for (place, text) in [
            ("variable", &without_send),
            ("send_at_play", &without_variable),
        ] {
            let older = file::as_format(text, version);
            let error = load_text(&older).expect_err(place).to_string();
            assert!(
                error.contains(&format!("`{place}`")),
                "format {version}: {error}"
            );
        }
    }
}

#[test]
fn the_current_format_keeps_both_and_writes_neither_where_it_is_unset() {
    let text = read("v30-argument-variables.ron");
    let project = load_text(&text).unwrap();
    assert!(
        saved(&project) == text,
        "the current writer saves it as it is"
    );
    let surfaces: Vec<_> = project.tracks[0].surfaces(&project.definitions).collect();
    assert_eq!(
        surfaces
            .iter()
            .map(|s| s.instance.send_at_play)
            .collect::<Vec<_>>(),
        [true, false]
    );
    // One shared definition, a variable of that name on each, and each its own value.
    let values = surfaces.iter().map(|s| {
        let variable = s.variables().iter().find(|v| v.name == "track").unwrap();
        (variable.key.0.as_str(), variable.current())
    });
    assert_eq!(
        values.collect::<Vec<_>>(),
        [("var", PathValue::Int(0)), ("track", PathValue::Int(3))]
    );
}

#[test]
fn a_set_whose_argument_takes_a_variable_a_surface_lacks_is_refused() {
    let text = read("v30-argument-variables.ron");
    let refused = |from: &str, to: &str| {
        assert!(text.contains(from), "no {from}");
        let error = load_text(&text.replacen(from, to, 1)).expect_err(to);
        assert!(matches!(error, FileError::Model(_)), "{error}");
        error.to_string()
    };
    // The second Surface alone lacks it: each instance is held to the shared definition.
    let error = refused(
        "key: (\"track\"),\n                                    name: \"track\"",
        "key: (\"track\"), name: \"other\"",
    );
    assert!(
        error.contains("argument \"Track\" of \"debug id\" takes the variable track")
            && error.contains("declares none"),
        "{error}"
    );
    let error = refused("Range(0, 999),", "Range(0, 9), Name(\"all\"),");
    assert!(error.contains("whole numbers"), "{error}");
    let error = refused("Range(0, 999),", "Range(0, 2147483648),");
    assert!(error.contains("largest Int"), "{error}");
    let error = refused("variable: \"track\"", "variable: \"Track\"");
    assert!(error.contains("lower-case"), "{error}");
}
