//! The frozen format 28 reader against sets the format-28 writer saved, and the rule that every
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
    fixtures_in("format-28", 9)
}

fn fixture(name: &str) -> String {
    let path = fixtures()
        .into_iter()
        .find(|path| path.ends_with(name))
        .unwrap();
    fs::read_to_string(path).unwrap()
}

fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("qtable-v28-{name}-{}.ron", std::process::id()))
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
    file::as_current(text, 28)
}

#[test]
fn format_28_fixtures_load_and_save_as_the_current_format() {
    for path in fixtures() {
        let shown = path.display();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("version: 28,"), "{shown} is not format 28");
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
    // project, a track, Main and a device. Each is refused with the field named, never loaded
    // with the field dropped.
    let text = fixture("widths.ron");
    assert!(load_text("unplanted", &text).is_ok());
    for (place, anchor) in [
        ("ProjectFile28", "version: 28,"),
        ("Project28", "lane_label_width: 300,"),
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

    let text = fixture("triggers.ron");
    let anchor = "name: \"Triggers\",";
    assert!(text.contains(anchor), "no {anchor} in triggers.ron");
    let planted = text.replacen(anchor, &format!("{anchor} zz_unknown: 0,"), 1);
    let error = load_text("planted-device", &planted)
        .expect_err("Device28")
        .to_string();
    assert!(error.contains("zz_unknown"), "Device28: {error}");
}

#[test]
fn every_frozen_reader_refuses_a_field_only_a_later_format_knows() {
    // Each older format's own `messages.ron`, as its writer saved it, with a field no format has
    // yet planted in the project and in a track: the stand-in for what the current format adds.
    // Every frozen reader refuses it with the field named.
    for (version, count) in [(24, 4), (25, 5), (26, 6), (27, 7), (28, 9)] {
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
fn every_frozen_reader_refuses_a_hits_chance_and_the_current_format_reads_it() {
    // Format 29 gave every hit a chance. Each older format's own `messages.ron` with one planted
    // on its hit is refused with the field named, never opened with the chance dropped.
    let anchor = "position: 0.0,";
    for (version, count) in [(24, 4), (25, 5), (26, 6), (27, 7), (28, 9)] {
        let format = format!("format-{version}");
        let path = fixtures_in(&format, count)
            .into_iter()
            .find(|path| path.ends_with("messages.ron"))
            .unwrap();
        let text = fs::read_to_string(path).unwrap();
        assert!(load_text("unplanted", &text).is_ok(), "{format}");
        assert_eq!(text.matches(anchor).count(), 1, "{format}: one hit");
        let planted = text.replacen(anchor, &format!("{anchor} chance: 50,"), 1);
        let error = load_text("chance", &planted)
            .expect_err(&format)
            .to_string();
        assert!(error.contains("chance"), "{format}: {error}");
        // Opened without one, every hit fires every time.
        let project = load_text("unplanted", &text).unwrap();
        let clip = project.tracks[0].slots[0].clip.as_ref().unwrap();
        assert!(clip.events.iter().all(|e| e.chance.is_always()), "{format}");
    }
    let planted = fixture("messages.ron").replacen(anchor, &format!("{anchor} chance: 50,"), 1);
    let project = load_text("current", &as_current(&planted)).unwrap();
    let clip = project.tracks[0].slots[0].clip.as_ref().unwrap();
    assert_eq!(clip.events[0].chance, Chance::new(50).unwrap());
}

#[test]
fn format_28_keeps_its_triggers_device_and_a_reference_typed_in_a_message() {
    // Format 28's own additions load through the frozen reader as the live reader loads them.
    let triggers = load_text("triggers", &fixture("triggers.ron")).unwrap();
    assert!(
        triggers
            .tracks
            .iter()
            .flat_map(|track| track.devices.iter())
            .any(|device| device.triggers().is_some())
    );
    assert!(load_text("references", &fixture("message-references.ron")).is_ok());
}

#[test]
fn a_row_reference_typed_by_hand_into_a_format_28_set_loads_as_one_the_current_format_reads() {
    // Format 28's writer saved none (it refused a row that read the Surface), and the current
    // format allows one, so the frozen reader's own row (`StoredTriggerRow28`) takes it through the
    // live expression parser: read against its track when the set opens, and counted when the
    // track has no such parameter.
    let text = fixture("triggers.ron");
    let typed = text.replacen(
        r#"path: Relative("/0/debug/id"),"#,
        r#"path: Relative("/0/debug/id"), arguments: [Expr("target.opacity")],"#,
        1,
    );
    assert_ne!(typed, text);
    let loaded = load_text("row-reference", &typed).unwrap();
    assert_eq!(loaded.dangling_messages(), 1);
    let text = |project: &Project| {
        project
            .tracks
            .iter()
            .flat_map(|track| track.devices.iter())
            .find_map(|device| device.triggers())
            .unwrap()
            .entries[0]
            .text()
    };
    assert_eq!(text(&loaded), "/0/debug/id {target.opacity}");
}

/// The devices of each track that holds any, by kind name, in chain order.
fn chains(project: &Project) -> Vec<Vec<&'static str>> {
    project
        .tracks
        .iter()
        .map(|track| {
            track
                .devices
                .iter()
                .map(|device| device.kind.default_name())
                .collect::<Vec<_>>()
        })
        .filter(|chain| !chain.is_empty())
        .collect()
}

fn live_fixture(name: &str) -> String {
    fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name),
    )
    .unwrap()
}

#[test]
fn a_format_28_chain_opens_in_the_order_it_was_saved() {
    // Format 28 kept every chain in category order (Particles, then Targets, then Monitors),
    // which free order still allows, so a format-28 set opens and saves with each chain as it was.
    // The Particles set's chain shape is the same in formats 28 and 29.
    let text = file::as_format(&live_fixture("v16-particles.ron"), 28);
    let project = load_text("particles-28", &text).unwrap();
    assert_eq!(chains(&project), [["Particles", "Control Surface"]]);
    let saved = scratch("particles-saved");
    file::save(&saved, &project).unwrap();
    assert_eq!(file::load(&saved).unwrap(), project);
    let _ = fs::remove_file(saved);
}

#[test]
fn the_current_format_keeps_a_chain_in_any_order() {
    // Any order is valid from format 29 (decided 2026-12-21): a Monitor ahead of a Target, and
    // Particles after it, save and open as they stand.
    let mut project = load_text("particles-29", &live_fixture("v16-particles.ron")).unwrap();
    let track = project
        .tracks
        .iter()
        .position(|track| !track.devices.is_empty())
        .unwrap();
    let monitor = NewDevice::Monitor.build(project.next_device_id(), &mut project.definitions);
    let chain = &mut project.tracks[track].devices;
    chain.insert(0, monitor);
    chain.swap(1, 2);
    project.validate().unwrap();
    assert_eq!(
        chains(&project),
        [["Monitor", "Control Surface", "Particles"]]
    );
    let saved = scratch("any-order");
    file::save(&saved, &project).unwrap();
    let reopened = file::load(&saved).unwrap();
    let _ = fs::remove_file(saved);
    assert_eq!(
        chains(&reopened),
        [["Monitor", "Control Surface", "Particles"]]
    );
    assert_eq!(reopened, project);
}

#[test]
fn a_format_28_set_opens_with_its_targets_as_control_surfaces_and_saves_the_new_kind() {
    // Format 28 stored the device as `Target`, and named a new one and its definition "Target";
    // format 29 stores `Surface` and names a new one "Control Surface" (decided 2026-12-21).
    let text = fixture("unranged-choices.ron");
    assert!(text.contains("kind: Target(("), "a format-28 Target");
    assert_eq!(
        text.matches("name: \"Target\",").count(),
        2,
        "the device and its definition hold the old default name"
    );
    let project = load_text("names", &text).unwrap();
    let device = &project.tracks[0].devices[0];
    let surface = device.surface().expect("read as a Control Surface");
    assert_eq!(device.name, "Control Surface");
    assert_eq!(
        project.definitions.get(surface.definition).unwrap().name,
        "Control Surface"
    );

    let saved = scratch("surface");
    file::save(&saved, &project).unwrap();
    let written = fs::read_to_string(&saved).unwrap();
    let reopened = file::load(&saved).unwrap();
    let _ = fs::remove_file(saved);
    assert!(written.contains("kind: Surface(("), "{written}");
    assert!(!written.contains("Target(("), "{written}");
    assert!(!written.contains("name: \"Target\""), "{written}");
    assert_eq!(reopened, project);

    // Only the old default changes: a name the user typed stays, on the device and on the
    // definition alike, as does a receiver's name an import gave (bopos.ron).
    let typed = text.replace("name: \"Target\",", "name: \"Target 2\",");
    let project = load_text("typed", &typed).unwrap();
    let device = &project.tracks[0].devices[0];
    assert_eq!(device.name, "Target 2");
    let definition = device.surface().unwrap().definition;
    assert_eq!(
        project.definitions.get(definition).unwrap().name,
        "Target 2"
    );
    let bopos = load_text("bopos", &fixture("bopos.ron")).unwrap();
    let live = load_text("bopos-live", &as_current(&fixture("bopos.ron"))).unwrap();
    assert_eq!(bopos, live);
    assert!(
        bopos
            .tracks
            .iter()
            .flat_map(|track| &track.devices)
            .all(|device| device.name != "Control Surface"),
        "named after the receiver"
    );
}

#[test]
fn the_current_format_stores_the_kind_as_surface_and_refuses_target() {
    // Each format has one spelling: format 29 takes no alias for the old kind word.
    let current = as_current(&fixture("unranged-choices.ron"));
    assert!(current.contains("kind: Surface(("));
    assert!(load_text("surface", &current).is_ok());
    let error = load_text("target", &current.replace("Surface((", "Target(("))
        .expect_err("the old word under the new header");
    assert!(matches!(error, FileError::Ron(_)), "{error}");
    assert!(error.to_string().contains("Target"), "{error}");
}
