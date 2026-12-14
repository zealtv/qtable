//! Output tracks on a set with four outputs (one broadcast with a path, one disabled, one soloed,
//! two with delay), a group routed to two of them, a member on `Route::Group` and a track routed to
//! three: routes, solo, delay plus latency per pair, and addresses. The set was first written by
//! the format-3 writer (2026-10-13); its file keeps that name.
use qtable_engine::{file, model::*, sender::resolve_address};
use std::path::Path;

fn fixture() -> Project {
    file::load(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v3-outputs.ron")).unwrap()
}

fn track_id(p: &Project, name: &str) -> TrackId {
    p.tracks.iter().find(|t| t.name == name).unwrap().id
}

fn names<'a>(outputs: impl Iterator<Item = &'a Track>) -> Vec<String> {
    outputs.map(|o| o.name.clone()).collect()
}

#[test]
fn a_member_on_route_group_takes_its_groups_outputs() {
    let p = fixture();
    let route = |t: &str| names(p.routed_outputs(track_id(&p, t)));
    assert_eq!(route("T1"), ["Lead", "Lights"]);
    assert_eq!(route("T2"), ["Pads"]);
    assert_eq!(route("T3"), ["Lights", "Visuals"]); // Route::Group, inherited
    assert_eq!(route("Group"), ["Lights", "Visuals"]);
    assert_eq!(route("T4"), ["Lead", "Pads", "Visuals"]);
    assert!(route("T5").is_empty());
}

#[test]
fn a_soloed_output_plays_only_its_tracks_and_a_disabled_one_drops_out() {
    let p = fixture();
    let sends = |t: &str| p.track_sends(track_id(&p, t));
    let sending = |t: &str| names(p.sending_outputs(track_id(&p, t)));
    let all = ["T1", "T2", "Group", "T3", "T4", "T5"].map(sends);
    assert_eq!(all, [true, false, true, true, false, false]);
    assert_eq!(sending("T1"), ["Lead", "Lights"]);
    assert_eq!(sending("T3"), ["Lights", "Visuals"]);
    assert!(sending("T4").is_empty());
}

#[test]
fn each_pair_waits_the_tracks_delay_plus_the_outputs() {
    let p = fixture();
    let pairs = |t: &str| -> Vec<(String, f64)> {
        let id = track_id(&p, t);
        p.routed_outputs(id)
            .map(|o| (o.name.clone(), p.effective_delay_ms(id) + o.delay_ms))
            .collect()
    };
    let pair = |n: &str, d: f64| (n.to_string(), d);
    assert_eq!(pairs("T1"), [pair("Lead", 9.0), pair("Lights", 6.0)]);
    assert_eq!(pairs("T2"), [pair("Pads", 2.0)]);
    assert_eq!(pairs("T3"), [pair("Lights", 8.0), pair("Visuals", 6.0)]);
    assert_eq!(
        pairs("T4"),
        [pair("Lead", 10.0), pair("Pads", 7.0), pair("Visuals", 5.0)]
    );
}

#[test]
fn a_relative_address_takes_each_outputs_path() {
    let p = fixture();
    let play = OscAddress::Relative("/play".into());
    let address = |name: &str| {
        let o = p.outputs.iter().find(|o| o.name == name).unwrap();
        resolve_address(o.path.as_str(), &play)
    };
    assert_eq!(
        ["Lead", "Pads", "Lights", "Visuals"].map(address),
        ["/lead/play", "/pads/play", "/play", "/play"]
    );
    let pads = p.outputs.iter().find(|o| o.name == "Pads").unwrap();
    assert_eq!(
        (
            pads.destination().unwrap().mode,
            pads.mixer.active,
            pads.path.as_str()
        ),
        (UdpMode::Broadcast, false, "/pads")
    );
}

#[test]
fn strip_order_is_tracks_in_live_order_without_outputs() {
    let p = fixture();
    let ids: Vec<_> = p.strips();
    let tracks: Vec<_> = p.tracks.iter().map(|t| t.id).collect();
    assert_eq!(ids, tracks);
    let order: Vec<_> = p.tracks.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(order, ["T1", "T2", "Group", "T3", "T4", "T5"]);
}

#[test]
fn a_new_output_takes_the_id_after_the_highest() {
    let mut p = fixture();
    assert_eq!(p.main.id, TrackId(11));
    qtable_engine::edit::apply(
        &mut p,
        qtable_engine::edit::ProjectEdit::AddOutput {
            name: "New".into(),
            host: "127.0.0.1".into(),
            port: 9100,
        },
    )
    .unwrap();
    assert_eq!(p.outputs.last().unwrap().id, TrackId(12));
}
