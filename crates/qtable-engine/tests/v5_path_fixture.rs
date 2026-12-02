//! A version 5 file with prefixes in all three old places loads as version 6 paths and
//! composes the same addresses.
use qtable_engine::{file, model::*};
use std::fs;

fn load() -> Project {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/v5-prefixes.ron"
    );
    file::load(fixture).unwrap()
}

#[test]
fn v5_prefixes_become_paths_and_addresses_stay_the_same() {
    let p = load();
    assert_eq!(p[TrackId(201)].path.as_str(), "/bop");
    assert_eq!(p[TrackId(10)].path.as_str(), "/kites");
    assert_eq!(p.main.path.as_str(), "/show");
    assert!(p[TrackId(202)].path.is_empty() && p[TrackId(1)].path.is_empty());
    let play = OscAddress::Relative("/play".into());
    let resolve = |source, destination| {
        p.resolve_event_address(TrackId(source), TrackId(destination), &play)
            .unwrap()
    };
    // The v5 rule: destination prefix, outer-to-inner group prefixes, then the address.
    assert_eq!(resolve(1, 201), "/bop/kites/play");
    assert_eq!(resolve(2, 100), "/show/play");
    assert_eq!(resolve(2, 202), "/play");
    let own = OscAddress::Relative("/vol".into());
    assert_eq!(
        p.resolve_event_address(TrackId(201), TrackId(201), &own)
            .unwrap(),
        "/bop/vol"
    );
}

#[test]
fn a_tracks_own_path_enters_the_address_it_sends_from_itself() {
    let p = load();
    let resolve = |source, destination, address: &str| {
        p.resolve_event_address(
            TrackId(source),
            TrackId(destination),
            &OscAddress::Relative(address.into()),
        )
        .unwrap()
    };
    // Main sending to itself: its path enters once, as the destination.
    assert_eq!(resolve(100, 100, "/mainvol"), "/show/mainvol");
    // A group's own path enters the address it sends (decided 2026-10-14).
    assert_eq!(resolve(10, 201, "/volume"), "/bop/kites/volume");
}

#[test]
fn the_volume_controllers_a_v5_file_stored_load_dropped() {
    let p = load();
    for track in p.tracks.iter().chain(&p.outputs).chain([&p.main]) {
        assert!(track.devices.is_empty(), "{}", track.name);
    }
    let file_path =
        std::env::temp_dir().join(format!("qtable-v5-no-volume-{}.ron", std::process::id()));
    file::save(&file_path, &p).unwrap();
    let saved = fs::read_to_string(&file_path).unwrap();
    for gone in ["mixer_device", "volume", "/vol", "/mainvol"] {
        assert!(!saved.contains(gone), "{gone} still written:\n{saved}");
    }
    fs::remove_file(file_path).unwrap();
}

#[test]
fn a_v5_file_saves_as_v6_with_paths_and_no_old_fields() {
    let p = load();
    let file_path =
        std::env::temp_dir().join(format!("qtable-v5-paths-{}.ron", std::process::id()));
    file::save(&file_path, &p).unwrap();
    let saved = fs::read_to_string(&file_path).unwrap();
    assert!(saved.contains("version: 15"));
    for old in ["prefix", "group_prefix", "default_for_new_tracks"] {
        assert!(!saved.contains(old), "{old} still written:\n{saved}");
    }
    for path in ["path: \"/bop\"", "path: \"/kites\"", "path: \"/show\""] {
        assert!(saved.contains(path), "{path} missing:\n{saved}");
    }
    assert_eq!(file::load(&file_path).unwrap(), p);
    fs::remove_file(file_path).unwrap();
}

#[test]
fn a_v6_file_with_a_bad_path_fails_on_load() {
    let p = load();
    let file_path = std::env::temp_dir().join(format!("qtable-v6-bad-{}.ron", std::process::id()));
    file::save(&file_path, &p).unwrap();
    let text = fs::read_to_string(&file_path)
        .unwrap()
        .replace("path: \"/kites\"", "path: \"kites\"");
    fs::write(&file_path, text).unwrap();
    let error = file::load(&file_path).unwrap_err().to_string();
    assert!(error.contains("path must start with a slash"), "{error}");
    fs::remove_file(file_path).unwrap();
}
