//! Flat and nested groups on a set with two flat groups, two outputs and paths: routes resolve
//! and delays add through a group, and a group nested in another builds and round-trips. The set
//! was first written by the format-10 writer (2026-11-06); its file keeps that name.
use qtable_engine::{file, model::*};
use std::path::PathBuf;

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v10-groups-mappings.ron")
}

fn t(id: u64) -> TrackId {
    TrackId(id)
}

#[test]
fn routes_resolve_and_delays_add_through_flat_groups() {
    let p = file::load(fixture_path()).unwrap();
    let (lights, sound) = (t(201), t(202));
    assert_eq!(p.resolved_route(t(1)), [lights]);
    assert_eq!(p.resolved_route(t(2)), [sound]);
    assert_eq!(p.resolved_route(t(3)), [lights, sound]);
    assert_eq!(p.resolved_route(t(4)), [sound]);
    // Track, group and Main delays add.
    let delay: Vec<_> = [1, 2, 3, 4].map(|id| p.effective_delay_ms(t(id))).to_vec();
    assert_eq!(delay, [10.5, 4.0, 3.0, 3.0]);
}

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("qtable-v10-{name}-{}.ron", std::process::id()))
}

/// The fixture with Pads (11) moved into Drums (10), as `Drums(Kick, Snare, Pads(Pad)), Solo`.
fn nested() -> Project {
    let mut project = file::load(fixture_path()).unwrap();
    let mut rest = project.tracks.split_off(3);
    let solo = rest.remove(0);
    project.tracks.extend(rest);
    project.tracks.push(solo);
    project[t(11)].group = Some(t(10));
    project
}

#[test]
fn a_group_nested_in_another_builds_and_round_trips() {
    let project = nested();
    let ids: Vec<_> = project.tracks.iter().map(|t| t.id.0).collect();
    assert_eq!(ids, [10, 1, 2, 11, 4, 3]);
    assert!(Topology::build(&project.tracks).is_ok());
    let path = temp("nested");
    file::save(&path, &project).unwrap();
    assert_eq!(file::load(&path).unwrap(), project);
    std::fs::remove_file(path).unwrap();
}
