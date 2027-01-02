//! The frozen format 33 reader against sets the format-33 writer saved, and the kind of device format 34
//! adds, which every older reader refuses.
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
    let path = scratch("v33-saved");
    file::save(&path, project).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let _ = fs::remove_file(path);
    text
}

#[test]
fn a_format_33_set_opens_and_saves_with_only_its_header_changed() {
    let paths = fixtures(33);
    assert_eq!(paths.len(), 17, "fixtures went missing: {paths:?}");
    for path in paths {
        let shown = path.display();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("version: 33,"), "{shown} is not format 33");
        let project = file::load(&path).unwrap_or_else(|e| panic!("{shown}: {e}"));
        let current = file::as_current(&text, 33);
        assert_eq!(project, file::parse(&current).unwrap(), "{shown}");
        assert!(saved(&project) == current, "{shown} saves differently");
        assert_eq!(project.modulators().count(), 0, "{shown}");
    }
}

#[test]
fn the_frozen_reader_refuses_an_unknown_field_in_every_copied_type() {
    let widths = read("format-33/widths.ron");
    let triggers = read("format-33/triggers.ron");
    for (place, text, anchor) in [
        ("file", &widths, "version: 33,"),
        ("project", &widths, "lane_label_width: 300,"),
        ("track", &triggers, "tracks: [\n            ("),
        ("device", &triggers, "devices: [\n                    ("),
    ] {
        assert!(file::parse(text).is_ok(), "{place}");
        let planted = text.replacen(anchor, &format!("{anchor} zz_unknown: 0,"), 1);
        assert_ne!(&planted, text, "{place}: no {anchor}");
        let error = file::parse(&planted).expect_err(place).to_string();
        assert!(error.contains("zz_unknown"), "{place}: {error}");
    }
}

/// Such a file came from no writer; read, it would lose the device at the next save by an older build.
#[test]
fn every_reader_before_format_34_refuses_an_lfo() {
    let devices = "devices: [\n                    (";
    let lfo = "devices: [(id: (900), name: \"LFO\", kind: Lfo(())), (";
    for version in [24, 25, 26, 27, 28, 29, 30, 31, 32, 33, file::FORMAT_VERSION] {
        let texts = if version == file::FORMAT_VERSION {
            vec![read("v33-stop-rows.ron")]
        } else {
            let paths = fixtures(version).into_iter();
            paths
                .map(|path| fs::read_to_string(path).unwrap())
                .collect()
        };
        let mut planted = 0;
        for text in texts.iter().filter(|text| text.contains(devices)) {
            planted += 1;
            let found = file::parse(&text.replacen(devices, lfo, 1));
            if version == file::FORMAT_VERSION {
                assert_eq!(found.unwrap().modulators().count(), 1);
            } else {
                let error = found.expect_err("an LFO").to_string();
                assert!(error.contains("Lfo"), "format {version}: {error}");
            }
        }
        assert!(planted > 0, "format {version} has no set with a device");
    }
}

#[test]
fn the_current_format_keeps_an_lfo_and_its_rows() {
    let text = read("v34-lfo.ron");
    let project = file::parse(&text).unwrap();
    assert!(saved(&project) == text, "the writer saves it as it is");
    let (track, device) = project.modulators().next().unwrap();
    let DeviceKind::Lfo(lfo) = &device.kind else {
        panic!()
    };
    assert_eq!((lfo.wave, lfo.sync), (LfoWave::Triangle, LfoSync::Set));
    assert_eq!(
        (lfo.rate, lfo.free_rate, lfo.phase),
        (LfoRate::Quarter, 2.5, 90.0)
    );
    let [first, second] = &lfo.rows[..] else {
        panic!("two rows")
    };
    assert_eq!(
        (first.id, first.depth, first.polarity),
        (1, 0.25, Polarity::Around)
    );
    assert_eq!(
        (second.id, second.depth, second.polarity),
        (3, -0.5, Polarity::OneWay)
    );
    assert_eq!((second.curve, second.on), (0.5, false));
    // Their controls are there, so a Depth goes as far as its control does; a lane plays the first.
    assert!(lfo.rows.iter().all(|row| row.range.most == 1.0));
    let clip = track.slots[0].clip.as_ref().unwrap();
    let laned = clip.lanes.iter().filter_map(Lane::envelope);
    assert_eq!(
        laned
            .filter(|lane| lane.target.parameter == first.depth_key())
            .count(),
        1
    );
}
