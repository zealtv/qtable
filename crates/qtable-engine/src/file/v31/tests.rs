//! The frozen format 31 reader against sets the format-31 writer saved, and the device kinds format
//! 32 adds, which every frozen reader refuses.
use crate::file::{self, scratch};
use crate::model::*;
use std::{fs, path::PathBuf};

fn fixtures() -> Vec<PathBuf> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/format-31");
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    assert_eq!(paths.len(), 13, "fixtures went missing: {paths:?}");
    paths
}

fn read(name: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    fs::read_to_string(root.join(name)).unwrap()
}

/// What the current writer saves for `project`.
fn saved(project: &Project) -> String {
    let path = scratch("v31-saved");
    file::save(&path, project).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let _ = fs::remove_file(path);
    text
}

#[test]
fn a_format_31_set_opens_and_saves_with_only_its_header_changed() {
    for path in fixtures() {
        let shown = path.display();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("version: 31,"), "{shown} is not format 31");
        let project = file::load(&path).unwrap_or_else(|e| panic!("{shown}: {e}"));
        let current = file::as_current(&text, 31);
        assert_eq!(project, file::parse(&current).unwrap(), "{shown}");
        assert!(saved(&project) == current, "{shown} saves differently");
    }
}

/// Format 31 is the first that holds colours, so the check older sets get doesn't run on it.
#[test]
fn a_format_31_set_keeps_its_colours() {
    let project = file::parse(&read("format-31/whole-colour.ron")).unwrap();
    let definition = project.definitions.iter().next().unwrap();
    let field = &definition.events[0].fields[0];
    assert_eq!(field.default, OscArgument::Colour(Rgba([255; 4])));
}

#[test]
fn the_frozen_reader_refuses_an_unknown_field_in_every_copied_type() {
    let widths = read("format-31/widths.ron");
    let monitors = read("format-31/monitors.ron");
    let mapped = read("format-31/handle-mappings.ron");
    for (place, text, anchor) in [
        ("file", &widths, "version: 31,"),
        ("project", &widths, "lane_label_width: 300,"),
        ("track", &monitors, "tracks: [\n            ("),
        ("device", &monitors, "devices: [\n                    ("),
        ("mapping", &mapped, "mappings: [\n            ("),
        ("what it drives", &mapped, "control: Handle("),
    ] {
        assert!(file::parse(text).is_ok(), "{place}");
        let planted = text.replacen(anchor, &format!("{anchor} zz_unknown: 0,"), 1);
        assert_ne!(&planted, text, "{place}: no {anchor}");
        let error = file::parse(&planted).expect_err(place).to_string();
        assert!(error.contains("zz_unknown"), "{place}: {error}");
    }
}

#[test]
fn every_frozen_reader_refuses_a_delivery_and_a_remap() {
    let current = read("v13-monitors.ron");
    assert!(file::parse(&current).is_ok());
    let monitor = "kind: Monitor(()),";
    for version in 24..=31 {
        let older = file::as_format(&current, version);
        assert!(file::parse(&older).is_ok(), "format {version}");
        for kind in ["Delivery", "Remap"] {
            let planted = older.replacen(monitor, &format!("kind: {kind}(()),"), 1);
            assert_ne!(planted, older, "no {monitor}");
            let error = file::parse(&planted).expect_err(kind).to_string();
            assert!(error.contains(kind), "format {version}: {error}");
        }
    }
}

#[test]
fn every_frozen_reader_refuses_a_mapping_to_send_all() {
    let mut project = Project::default();
    let source = Source::Midi(MidiSource {
        channel: 1,
        message: MidiMessage::Note(60),
    });
    let play = ControlRef::Transport(TransportControl::Play);
    let mapping = RemoteMapping::new(MappingId(1), source, play, 0.0, 1.0);
    project.mappings.push(mapping);
    let current = saved(&project);
    for version in 24..=31 {
        let older = file::as_format(&current, version);
        assert!(file::parse(&older).is_ok(), "format {version}");
        let planted = older.replace("Transport(Play)", "SendAll(track: (1), device: (1))");
        assert_ne!(planted, older);
        let error = file::parse(&planted).expect_err("Send All").to_string();
        assert!(error.contains("SendAll"), "format {version}: {error}");
    }
}

#[test]
fn the_current_format_keeps_a_delivery_and_a_remap() {
    let text = read("v32-processors.ron");
    let project = file::parse(&text).unwrap();
    assert_eq!(saved(&project), text, "the writer saves it as it is");
    let devices = &project.track(TrackId(1)).unwrap().devices;
    let DeviceKind::Remap(remap) = &devices[0].kind else {
        panic!("no Remap: {devices:?}");
    };
    assert_eq!(remap.messages, "/pad/xy");
    assert_eq!(remap.outside, RemapOutside::Extend);
    assert_eq!(remap.rows[0].input, [0.0, 1.0]);
    assert_eq!(remap.rows[0].output, [0.0, 1920.0]);
    assert_eq!(remap.rows[1].as_type, RemapType::Float);
    assert_eq!(remap.rows[1].output, [1080.0, 240.0]);
    assert_eq!(remap.rows[1].reach, Some([1080.0, 0.0]));
    assert_eq!(remap.rows[1].address, "/y");
    // One that says nothing of being open is set, as every row was that a build before 2026-12-30 saved.
    assert_eq!(remap.rows[2], RemapRow::new(4));
    assert!(remap.rows[..3].iter().all(|row| !row.open));
    let mut open = RemapRow::new(5);
    open.begin(None, Some(440.0));
    assert_eq!(remap.rows[3], open);
    let DeviceKind::Delivery(delivery) = &devices[1].kind else {
        panic!("no Delivery: {devices:?}");
    };
    let expected = DeliveryDevice {
        messages: "/p/*/pos".into(),
        hits: DeliveryHits::Filter,
        changes_only: false,
        key_arguments: 1,
        pass_again_on: false,
        pass_again: 2.5,
        resend: true,
        sent: 4,
        gap_ms: 10.0,
    };
    assert_eq!(*delivery, expected);
    let send_all = ControlRef::SendAll {
        track: TrackId(1),
        device: devices[1].id,
    };
    assert_eq!(project.mappings[0].control, send_all);
    // One that names no Delivery is refused, as one to a missing argument is.
    let other = format!(
        "device: ({}),\n                ),\n                min",
        devices[0].id.0
    );
    let own = other.replace(&devices[0].id.0.to_string(), &devices[1].id.0.to_string());
    assert!(file::parse(&text.replace(&own, &other)).is_err());
}

/// What a later build stores into this format, this one refuses by saying so.
#[test]
fn a_set_that_asks_for_a_later_step_is_refused() {
    let text = read("v32-processors.ron");
    let changed = text.replacen("hits: Filter,", "hits: FilterAndResend,", 1);
    assert_ne!(changed, text);
    let error = file::parse(&changed).unwrap_err().to_string();
    assert!(error.contains("needs a newer build"), "{error}");
}
