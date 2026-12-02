use super::*;
use qtable_engine::meter::{MeterKind, StripMeter};
use qtable_engine::model::{Route, Track};
use std::time::Duration;

const T1: TrackId = TrackId(1);
const T2: TrackId = TrackId(2);
const GROUP: TrackId = TrackId(10);
const OUT: TrackId = TrackId(201);
const OTHER: TrackId = TrackId(202);

/// Two tracks in a group that routes to Output A, a third strip's worth of Output B, and a
/// Main with a host: every strip kind, all sending somewhere.
fn project() -> Project {
    let mut project = Project::default();
    let group = Track::new_group(GROUP, "Group", 0);
    let mut one = Track::new(T1, "One", 0);
    one.group = Some(GROUP);
    one.route = Route::Group;
    let mut two = Track::new(T2, "Two", 0);
    two.group = Some(GROUP);
    two.route = Route::Group;
    project.tracks = vec![group, one, two];
    project.tracks[0].route = Route::single(OUT);
    project.outputs = vec![
        Track::new_output(OUT, "A", "127.0.0.1", 9001),
        Track::new_output(OTHER, "B", "127.0.0.1", 9002),
    ];
    project.validate().unwrap();
    project
}

fn strips(project: &Project) -> [TrackId; 6] {
    [T1, T2, GROUP, OUT, OTHER, project.main.id]
}

/// `state`, from the three things most tests set: deferring Outputs, the drop counts and the
/// latch.
fn state(
    project: &Project,
    throughput: &[(TrackId, Throughput)],
    meters: &Meters,
    cleared: &Cleared,
    strip: TrackId,
) -> MeterState {
    super::state(
        project,
        &Reports {
            throughput,
            unresolved: &[],
            meters,
        },
        cleared,
        strip,
    )
}

fn ink(project: &Project, strip: TrackId) -> Ink {
    state(project, &[], &Meters::default(), &Cleared::default(), strip).ink
}

fn defers(outputs: &[TrackId]) -> Vec<(TrackId, Throughput)> {
    outputs
        .iter()
        .map(|id| {
            (
                *id,
                Throughput {
                    deferring: true,
                    ..Throughput::default()
                },
            )
        })
        .collect()
}

/// A moment `millis` after a fixed start, for readings with a time of last drop.
fn at(millis: u64) -> Instant {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *START.get_or_init(Instant::now) + Duration::from_millis(millis)
}

/// A strip's meter after `dropped` drops, the nth at `at(10 n)`.
fn meter(strip: TrackId, dropped: u64) -> StripMeter {
    meter_last_dropped(strip, dropped, (dropped > 0).then(|| at(dropped * 10)))
}

fn meter_last_dropped(strip: TrackId, dropped: u64, last_dropped: Option<Instant>) -> StripMeter {
    StripMeter {
        strip,
        events: 0,
        recent: 0,
        recent_events: 0,
        parameters: 0,
        last_send: None,
        dropped,
        last_dropped,
        bands: Vec::new(),
        other: None,
        marks: Vec::new(),
    }
}

fn meters(dropped: &[(TrackId, u64)]) -> Meters {
    Meters {
        kind: MeterKind::PeakFlow,
        strips: dropped.iter().map(|(id, n)| meter(*id, *n)).collect(),
    }
}

#[test]
fn a_strip_that_routes_to_a_host_sends_on_every_strip_kind() {
    let project = project();
    for strip in strips(&project) {
        let state = state(
            &project,
            &[],
            &Meters::default(),
            &Cleared::default(),
            strip,
        );
        assert_eq!(state, MeterState::default(), "{strip:?}");
    }
}

#[test]
fn an_output_with_no_host_sends_nowhere_and_so_does_everything_routed_only_to_it() {
    let mut project = project();
    project.outputs[0].output = None;
    // Output A, the group that routes to it and its members through the group.
    for strip in [OUT, GROUP, T1, T2] {
        assert_eq!(ink(&project, strip), Ink::Nowhere, "{strip:?}");
    }
    // B and Main still have hosts.
    for strip in [OTHER, project.main.id] {
        assert_eq!(ink(&project, strip), Ink::Sending, "{strip:?}");
    }
}

#[test]
fn a_track_with_one_route_that_takes_sends_is_not_nowhere() {
    let mut project = project();
    project.outputs[0].output = None;
    project.tracks[1].route = Route::Outputs(vec![OUT, OTHER]);
    assert_eq!(ink(&project, T1), Ink::Sending);
    assert_eq!(ink(&project, T2), Ink::Nowhere);
    // The group's meter sums its members: one that sends somewhere is enough.
    assert_eq!(ink(&project, GROUP), Ink::Sending);
}

#[test]
fn a_new_group_defaults_to_main_and_shows_grey_while_main_has_no_host() {
    // As observed on a 2026-11-07 hand trial: a group made on a set whose Main had no host sent nothing, and
    // its meter gave no hint why. The group routes to Main (the edit's default), its track
    // follows it.
    let mut project = Project::default();
    let main = project.main.id;
    let mut group = Track::new_group(GROUP, "Group", 0);
    group.route = Route::single(main);
    let mut member = Track::new(T1, "Pulse", 0);
    member.group = Some(GROUP);
    member.route = Route::Group;
    project.tracks = vec![group, member];
    project.validate().unwrap();
    for strip in [GROUP, T1, main] {
        assert_eq!(ink(&project, strip), Ink::Sending, "{strip:?} with a host");
    }
    project.main.output = None;
    for strip in [GROUP, T1, main] {
        assert_eq!(ink(&project, strip), Ink::Nowhere, "{strip:?} with no host");
    }
}

#[test]
fn a_group_with_no_members_follows_its_own_route() {
    let mut project = project();
    // The model refuses to store an empty group (`validate`), so this is the safety net for a
    // set mid-edit.
    project.tracks.truncate(1);
    assert_eq!(ink(&project, GROUP), Ink::Sending);
    project.tracks[0].route = Route::empty();
    assert_eq!(ink(&project, GROUP), Ink::Nowhere);
    project.tracks[0].mixer.active = false;
    assert_eq!(ink(&project, GROUP), Ink::Off);
}

#[test]
fn an_activator_that_is_off_darkens_the_strip_whatever_its_route() {
    let mut project = project();
    project.tracks[1].mixer.active = false;
    assert_eq!(ink(&project, T1), Ink::Off);
    assert_eq!(ink(&project, T2), Ink::Sending, "its neighbour still sends");
    assert_eq!(
        ink(&project, GROUP),
        Ink::Sending,
        "the group has one member left"
    );
    project.tracks[2].mixer.active = false;
    assert_eq!(
        ink(&project, GROUP),
        Ink::Off,
        "a group of silent members is off"
    );
    // Off wins over sends-nowhere: a muted track routed to nothing is off, not unplugged.
    project.outputs[0].output = None;
    assert_eq!(ink(&project, T1), Ink::Off);
    // A group's own Activator silences its members.
    let mut project = self::project();
    project.tracks[0].mixer.active = false;
    for strip in [GROUP, T1, T2] {
        assert_eq!(ink(&project, strip), Ink::Off, "{strip:?}");
    }
    // An Output's own Activator darkens it, and a track that sends only there sends nowhere.
    let mut project = self::project();
    project.outputs[0].mixer.active = false;
    assert_eq!(ink(&project, OUT), Ink::Off);
    assert_eq!(ink(&project, T1), Ink::Nowhere);
    assert_eq!(ink(&project, OTHER), Ink::Sending);
}

#[test]
fn a_strip_soloed_out_is_off_like_one_muted() {
    let mut project = project();
    project.tracks[1].mixer.solo = true;
    assert_eq!(ink(&project, T1), Ink::Sending);
    assert_eq!(
        ink(&project, T2),
        Ink::Off,
        "Solo on its neighbour silences it"
    );
    assert_eq!(
        ink(&project, GROUP),
        Ink::Sending,
        "the group still plays its soloed member"
    );
    project.tracks[1].mixer.solo = false;
    assert_eq!(ink(&project, T2), Ink::Sending);
}

#[test]
fn over_budget_marks_an_output_and_the_strips_that_send_to_it_but_not_the_others() {
    let project = project();
    let deferring = defers(&[OUT]);
    let faults = |strip| {
        state(
            &project,
            &deferring,
            &Meters::default(),
            &Cleared::default(),
            strip,
        )
        .faults
        .deferring
    };
    for strip in [OUT, GROUP, T1, T2] {
        assert!(faults(strip), "{strip:?} sends to Output A");
    }
    for strip in [OTHER, project.main.id] {
        assert!(!faults(strip), "{strip:?} doesn't");
    }
    // Only while deferring now: the throughput row says so, not an old reading.
    assert!(
        !state(&project, &[], &Meters::default(), &Cleared::default(), OUT)
            .faults
            .deferring
    );
}

#[test]
fn over_budget_needs_an_output_that_takes_sends() {
    let mut project = project();
    let deferring = defers(&[OUT]);
    project.outputs[0].mixer.active = false;
    for strip in [OUT, GROUP, T1] {
        let state = state(
            &project,
            &deferring,
            &Meters::default(),
            &Cleared::default(),
            strip,
        );
        assert!(!state.faults.deferring, "{strip:?}");
    }
    // A silenced track sends nothing to the Output that defers.
    let mut project = self::project();
    project.tracks[1].mixer.active = false;
    let state = state(
        &project,
        &deferring,
        &Meters::default(),
        &Cleared::default(),
        T1,
    );
    assert!(!state.faults.deferring);
}

#[test]
fn a_drop_latches_until_that_meter_is_clicked_and_a_new_one_latches_again() {
    let project = project();
    let mut cleared = Cleared::default();
    let one = meters(&[(T1, 2), (GROUP, 2)]);
    let latched = |cleared: &Cleared, meters: &Meters, strip| {
        state(&project, &[], meters, cleared, strip).faults.dropped
    };
    assert!(
        !latched(&cleared, &Meters::default(), T1),
        "nothing dropped yet"
    );
    assert!(latched(&cleared, &one, T1));
    assert!(latched(&cleared, &one, GROUP));
    assert!(!latched(&cleared, &one, T2), "a strip that never dropped");
    // Hovering clears nothing; the same readings stay latched however often they are read.
    assert!(latched(&cleared, &one, T1));
    // A click clears that strip only.
    cleared.clear(T1, at(25));
    assert!(!latched(&cleared, &one, T1));
    assert!(
        latched(&cleared, &one, GROUP),
        "the group keeps its own mark"
    );
    // Another drop sets it again.
    let more = meters(&[(T1, 3), (GROUP, 2)]);
    assert!(latched(&cleared, &more, T1));
    cleared.clear(T1, at(35));
    assert!(!latched(&cleared, &more, T1));
    // A fresh project forgets what the old one dropped.
    cleared.clear_all(at(40));
    assert!(!latched(&cleared, &more, GROUP));
    assert!(!latched(&cleared, &more, T1));
}

#[test]
fn a_drop_after_a_click_latches_though_the_count_fell_below_what_was_cleared() {
    let project = project();
    let mut cleared = Cleared::default();
    let latched = |cleared: &Cleared, meters: &Meters| {
        state(&project, &[], meters, cleared, GROUP).faults.dropped
    };
    // The group has dropped 3, the last at 30 ms; the user clicks it clear at 35.
    let before = Meters {
        strips: vec![meter_last_dropped(GROUP, 3, Some(at(30)))],
        ..Meters::default()
    };
    assert!(latched(&cleared, &before));
    cleared.clear(GROUP, at(35));
    assert!(!latched(&cleared, &before));
    // A track that had dropped twice moves out of the group: its count falls to 1 (last drop
    // at 10 ms). Then the group drops again at 50 ms: 2 in all, fewer than the 3 cleared.
    let after = Meters {
        strips: vec![meter_last_dropped(GROUP, 2, Some(at(50)))],
        ..Meters::default()
    };
    assert!(latched(&cleared, &after), "a new drop is a new mark");
}

#[test]
fn drops_that_happened_elsewhere_do_not_latch_when_a_track_joins() {
    let project = project();
    let cleared = {
        let mut cleared = Cleared::default();
        cleared.clear(GROUP, at(35));
        cleared
    };
    // A track with 5 old drops (the last at 20 ms) moves into the group: its count rises, its
    // time of last drop is before the click.
    let joined = Meters {
        strips: vec![meter_last_dropped(GROUP, 5, Some(at(20)))],
        ..Meters::default()
    };
    assert!(
        !state(&project, &[], &joined, &cleared, GROUP)
            .faults
            .dropped,
        "the group has dropped nothing since the click"
    );
}

#[test]
fn faults_do_not_depend_on_ink_except_that_off_hides_them() {
    let mut project = project();
    project.outputs[0].output = None;
    let dropped = meters(&[(T1, 1)]);
    let one = state(&project, &[], &dropped, &Cleared::default(), T1);
    assert_eq!(one.ink, Ink::Nowhere);
    assert!(one.faults.dropped, "grey ink can carry a dropped mark");
    assert!(one.fault_cell().dropped);
    project.tracks[1].mixer.active = false;
    let off = state(&project, &[], &dropped, &Cleared::default(), T1);
    assert_eq!(off.ink, Ink::Off);
    assert!(off.faults.dropped, "the latch itself survives");
    assert_eq!(
        off.fault_cell(),
        Faults::default(),
        "but a dark well shows no cell"
    );
}

#[test]
fn main_and_an_output_on_a_set_with_no_such_strip_have_a_state_too() {
    let project = project();
    // A strip the project has dropped (a stale id) reads as off rather than as a panic.
    assert_eq!(ink(&project, TrackId(999)), Ink::Off);
}

#[test]
fn an_output_whose_address_does_not_resolve_sends_nowhere_and_so_do_its_tracks() {
    let project = project();
    let unresolved = [UnresolvedOutput {
        id: OUT,
        reason: "no such host".into(),
    }];
    let read = |strip| {
        super::state(
            &project,
            &Reports {
                throughput: &[],
                unresolved: &unresolved,
                meters: &Meters::default(),
            },
            &Cleared::default(),
            strip,
        )
        .ink
    };
    for strip in [OUT, GROUP, T1, T2] {
        assert_eq!(read(strip), Ink::Nowhere, "{strip:?}");
    }
    for strip in [OTHER, project.main.id] {
        assert_eq!(read(strip), Ink::Sending, "{strip:?}");
    }
    // The same Output once it resolves.
    assert_eq!(ink(&project, OUT), Ink::Sending);
}
