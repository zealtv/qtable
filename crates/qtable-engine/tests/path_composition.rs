//! Path composition on a set with paths in all three places (an Output, a group and Main):
//! destination path, then group paths outer to inner, then the address. The set was first written
//! by the format-5 writer, with prefixes; its file keeps that name.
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
fn paths_in_an_output_a_group_and_main_compose_an_address() {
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
fn a_set_with_a_path_lacking_its_slash_is_refused_on_load() {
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
