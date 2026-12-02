use super::*;
use qtable_engine::meter::{Band, MAX_ADDRESSES};
use std::time::Duration;

const A: TrackId = TrackId(1);
const B: TrackId = TrackId(2);

fn ago(now: Instant, seconds: f32) -> Instant {
    now - Duration::from_secs_f32(seconds)
}

fn band(address: &str, now: Instant) -> Band {
    Band {
        address: address.into(),
        kind: MessageKind::Event,
        count: 1,
        rate: 0.0,
        last_send: now,
        last_value: None,
        last_args: Default::default(),
        source: qtable_engine::source::Source::Output(qtable_engine::model::TrackId(0)),
    }
}

fn mark(now: Instant, seconds: f32, row: usize, kind: MessageKind, value: Option<f32>) -> Mark {
    Mark {
        at: ago(now, seconds),
        row,
        kind,
        value,
    }
}

fn strip(
    id: TrackId,
    addresses: &[&str],
    other: bool,
    marks: Vec<Mark>,
    now: Instant,
) -> StripMeter {
    StripMeter {
        strip: id,
        events: 1,
        parameters: 1,
        recent: 0,
        recent_events: 0,
        last_send: Some(now),
        dropped: 0,
        last_dropped: None,
        bands: addresses.iter().map(|a| band(a, now)).collect(),
        other: other.then(|| band("", now)),
        marks,
    }
}

fn meters(strips: Vec<StripMeter>) -> Meters {
    Meters {
        strips,
        ..Meters::default()
    }
}

fn positions(rasters: &Rasters, strip: TrackId, row: usize) -> Vec<f32> {
    rasters
        .raster(strip)
        .marks
        .iter()
        .filter(|m| m.row == row)
        .map(|m| match m.look {
            MarkLook::Trace(position) => position,
            MarkLook::Tick => f32::NAN,
        })
        .collect()
}

#[test]
fn a_mark_s_age_is_the_time_since_it_was_sent_as_of_the_tick_that_read_it() {
    let now = Instant::now();
    let m = meters(vec![strip(
        A,
        &["/a"],
        false,
        vec![
            mark(now, 1.5, 0, MessageKind::Event, None),
            mark(now, 0.5, 0, MessageKind::Event, None),
        ],
        now,
    )]);
    let mut rasters = Rasters::default();
    rasters.update(&m, now);
    let ages: Vec<f32> = rasters.raster(A).marks.iter().map(|m| m.age).collect();
    assert!(
        (ages[0] - 1.5).abs() < 1e-3 && (ages[1] - 0.5).abs() < 1e-3,
        "{ages:?}"
    );
    // A later tick sees the same marks older: that is how the box scrolls.
    rasters.update(&m, now + Duration::from_millis(300));
    let later: Vec<f32> = rasters.raster(A).marks.iter().map(|m| m.age).collect();
    assert!(
        (later[0] - 1.8).abs() < 1e-3 && (later[1] - 0.8).abs() < 1e-3,
        "{later:?}"
    );
}

#[test]
fn a_mark_that_has_slid_well_past_the_window_is_gone_but_a_little_past_is_kept_to_slide_off() {
    let now = Instant::now();
    let m = meters(vec![strip(
        A,
        &["/a"],
        false,
        vec![
            mark(now, 2.0 + SLACK + 0.1, 0, MessageKind::Event, None),
            mark(now, 2.1, 0, MessageKind::Event, None),
            mark(now, 0.0, 0, MessageKind::Event, None),
        ],
        now,
    )]);
    let mut rasters = Rasters::default();
    rasters.update(&m, now);
    assert_eq!(rasters.raster(A).marks.len(), 2);
}

#[test]
fn events_and_parameters_without_a_number_draw_ticks_and_parameters_with_one_draw_traces() {
    let now = Instant::now();
    let m = meters(vec![strip(
        A,
        &["/a", "/b", "/c"],
        false,
        vec![
            mark(now, 1.0, 0, MessageKind::Event, Some(0.9)),
            mark(now, 0.9, 1, MessageKind::Parameter, None),
            mark(now, 0.8, 2, MessageKind::Parameter, Some(3.0)),
            mark(now, 0.7, 2, MessageKind::Parameter, Some(f32::NAN)),
        ],
        now,
    )]);
    let mut rasters = Rasters::default();
    rasters.update(&m, now);
    let looks: Vec<MarkLook> = rasters.raster(A).marks.iter().map(|m| m.look).collect();
    assert_eq!(looks[0], MarkLook::Tick, "an event's number is not drawn");
    assert_eq!(looks[1], MarkLook::Tick, "a parameter with no number");
    assert!(matches!(looks[2], MarkLook::Trace(_)));
    assert_eq!(looks[3], MarkLook::Tick, "a number that is not a number");
}

#[test]
fn each_row_scales_to_the_range_its_address_has_shown() {
    let now = Instant::now();
    // /a runs 0 to 1 and /b runs 0 to 127: both fill their rows, neither flattens the other.
    let marks = vec![
        mark(now, 1.8, 0, MessageKind::Parameter, Some(0.0)),
        mark(now, 1.8, 1, MessageKind::Parameter, Some(0.0)),
        mark(now, 1.2, 0, MessageKind::Parameter, Some(0.25)),
        mark(now, 1.2, 1, MessageKind::Parameter, Some(31.75)),
        mark(now, 0.6, 0, MessageKind::Parameter, Some(0.5)),
        mark(now, 0.6, 1, MessageKind::Parameter, Some(63.5)),
        mark(now, 0.0, 0, MessageKind::Parameter, Some(1.0)),
        mark(now, 0.0, 1, MessageKind::Parameter, Some(127.0)),
    ];
    let m = meters(vec![strip(A, &["/a", "/b"], false, marks, now)]);
    let mut rasters = Rasters::default();
    rasters.update(&m, now);
    let expected = [0.0, 0.25, 0.5, 1.0];
    for row in [0, 1] {
        let got = positions(&rasters, A, row);
        assert_eq!(got.len(), 4);
        for (got, want) in got.iter().zip(expected) {
            assert!((got - want).abs() < 1e-4, "row {row}: {got} vs {want}");
        }
    }
}

#[test]
fn a_value_that_never_changes_stands_mid_row() {
    let now = Instant::now();
    let marks = (0..5)
        .map(|n| mark(now, n as f32 * 0.3, 0, MessageKind::Parameter, Some(64.0)))
        .collect();
    let mut rasters = Rasters::default();
    rasters.update(&meters(vec![strip(A, &["/a"], false, marks, now)]), now);
    assert!(positions(&rasters, A, 0).iter().all(|p| *p == 0.5));
}

#[test]
fn the_range_holds_as_the_window_scrolls_so_a_trace_keeps_its_place() {
    let now = Instant::now();
    let sends = |at: Instant| {
        meters(vec![strip(
            A,
            &["/a"],
            false,
            vec![
                mark(at, 1.9, 0, MessageKind::Parameter, Some(0.0)),
                mark(at, 1.0, 0, MessageKind::Parameter, Some(100.0)),
                mark(at, 0.1, 0, MessageKind::Parameter, Some(50.0)),
            ],
            at,
        )])
    };
    let mut rasters = Rasters::default();
    rasters.update(&sends(now), now);
    assert_eq!(positions(&rasters, A, 0), [0.0, 1.0, 0.5]);
    // The 0 slides out of the window; the 100 and 50 still read against the range seen.
    let later = now + Duration::from_millis(400);
    let mut m = sends(now);
    m.strips[0].marks.remove(0);
    rasters.update(&m, later);
    assert_eq!(
        positions(&rasters, A, 0),
        [1.0, 0.5],
        "same places as before"
    );
}

#[test]
fn a_row_that_went_quiet_for_the_whole_window_starts_its_range_again() {
    let now = Instant::now();
    let mut rasters = Rasters::default();
    rasters.update(
        &meters(vec![strip(
            A,
            &["/a"],
            false,
            vec![
                mark(now, 1.0, 0, MessageKind::Parameter, Some(0.0)),
                mark(now, 0.0, 0, MessageKind::Parameter, Some(1000.0)),
            ],
            now,
        )]),
        now,
    );
    // Quiet: nothing in the window, so the range is forgotten.
    let quiet = now + Duration::from_secs(3);
    rasters.update(
        &meters(vec![strip(A, &["/a"], false, Vec::new(), quiet)]),
        quiet,
    );
    assert!(!rasters.animating());
    // It sends again, small numbers: not squashed against the old 1000.
    rasters.update(
        &meters(vec![strip(
            A,
            &["/a"],
            false,
            vec![
                mark(quiet, 0.5, 0, MessageKind::Parameter, Some(1.0)),
                mark(quiet, 0.0, 0, MessageKind::Parameter, Some(2.0)),
            ],
            quiet,
        )]),
        quiet,
    );
    assert_eq!(positions(&rasters, A, 0), [0.0, 1.0]);
}

#[test]
fn a_row_scales_to_its_own_address_and_strips_do_not_share_ranges() {
    let now = Instant::now();
    let both = |id| {
        strip(
            id,
            &["/a"],
            false,
            vec![
                mark(
                    now,
                    0.5,
                    0,
                    MessageKind::Parameter,
                    Some(if id == A { 0.0 } else { 100.0 }),
                ),
                mark(
                    now,
                    0.0,
                    0,
                    MessageKind::Parameter,
                    Some(if id == A { 1.0 } else { 200.0 }),
                ),
            ],
            now,
        )
    };
    let mut rasters = Rasters::default();
    rasters.update(&meters(vec![both(A), both(B)]), now);
    assert_eq!(positions(&rasters, A, 0), [0.0, 1.0]);
    assert_eq!(positions(&rasters, B, 0), [0.0, 1.0]);
}

#[test]
fn the_rows_are_the_engine_s_addresses_in_order_and_the_other_row_comes_last() {
    let now = Instant::now();
    let names: Vec<String> = (0..MAX_ADDRESSES).map(|n| format!("/a/{n:02}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let marks = vec![
        mark(now, 1.0, 0, MessageKind::Event, None),
        mark(now, 0.5, MAX_ADDRESSES - 1, MessageKind::Event, None),
        mark(now, 0.2, MAX_ADDRESSES, MessageKind::Parameter, Some(4.0)),
    ];
    let mut rasters = Rasters::default();
    rasters.update(&meters(vec![strip(A, &refs, true, marks, now)]), now);
    let raster = rasters.raster(A);
    assert_eq!(raster.rows, MAX_ADDRESSES + 1, "sixteen and other");
    assert!(raster.other);
    let rows: Vec<usize> = raster.marks.iter().map(|m| m.row).collect();
    assert_eq!(rows, [0, MAX_ADDRESSES - 1, MAX_ADDRESSES]);
    // Without a folded row there is no "other".
    let mut plain = Rasters::default();
    plain.update(
        &meters(vec![strip(
            A,
            &["/a", "/b"],
            false,
            vec![mark(now, 0.1, 1, MessageKind::Event, None)],
            now,
        )]),
        now,
    );
    assert_eq!((plain.raster(A).rows, plain.raster(A).other), (2, false));
}

#[test]
fn the_other_row_scales_all_its_numbers_together() {
    let now = Instant::now();
    let marks = vec![
        mark(now, 1.0, 1, MessageKind::Parameter, Some(10.0)),
        mark(now, 0.5, 1, MessageKind::Parameter, Some(30.0)),
        mark(now, 0.0, 1, MessageKind::Parameter, Some(20.0)),
    ];
    let mut rasters = Rasters::default();
    rasters.update(&meters(vec![strip(A, &["/a"], true, marks, now)]), now);
    assert_eq!(positions(&rasters, A, 1), [0.0, 1.0, 0.5]);
}

#[test]
fn a_mark_naming_a_row_past_the_end_falls_on_the_last_row() {
    let now = Instant::now();
    let mut rasters = Rasters::default();
    rasters.update(
        &meters(vec![strip(
            A,
            &["/a", "/b"],
            false,
            vec![mark(now, 0.1, 9, MessageKind::Event, None)],
            now,
        )]),
        now,
    );
    assert_eq!(rasters.raster(A).marks[0].row, 1);
}

#[test]
fn it_animates_only_while_something_is_in_the_window() {
    let now = Instant::now();
    let mut rasters = Rasters::default();
    assert!(!rasters.animating(), "nothing yet");
    let sent = meters(vec![strip(
        A,
        &["/a"],
        false,
        vec![mark(now, 0.5, 0, MessageKind::Event, None)],
        now,
    )]);
    rasters.update(&sent, now);
    assert!(rasters.animating());
    // The engine stops listing marks once they are past the window: a still set costs nothing.
    let quiet = meters(vec![strip(A, &["/a"], false, Vec::new(), now)]);
    rasters.update(&quiet, now + Duration::from_secs(3));
    assert!(!rasters.animating());
    assert!(rasters.raster(A).marks.is_empty());
    // Marks that the tick finds all past the window and its slack are not drawn, nor animate.
    rasters.update(&sent, now + Duration::from_secs(3));
    assert!(!rasters.animating());
}

#[test]
fn a_strip_with_no_marks_has_an_empty_raster_and_a_new_project_clears_everything() {
    let now = Instant::now();
    let mut rasters = Rasters::default();
    assert_eq!(rasters.raster(A), Raster::new(0, false, Vec::new()));
    rasters.update(
        &meters(vec![strip(
            A,
            &["/a"],
            false,
            vec![mark(now, 0.5, 0, MessageKind::Event, None)],
            now,
        )]),
        now,
    );
    assert!(rasters.animating());
    rasters.reset();
    assert!(!rasters.animating());
    assert!(rasters.raster(A).marks.is_empty());
}

#[test]
fn a_range_has_no_width_until_it_has_two_values_and_never_leaves_zero_to_one() {
    let mut range = Range::of(5.0);
    assert_eq!(range.position(5.0), 0.5);
    range.widen(7.0);
    assert_eq!(range.position(5.0), 0.0);
    assert_eq!(range.position(7.0), 1.0);
    assert_eq!(range.position(6.0), 0.5);
    assert_eq!(range.position(100.0), 1.0, "clamped");
    // A span lost in the size of the numbers is no span.
    let huge = Range {
        low: 1.0e9,
        high: 1.0e9 + 1.0,
    };
    assert_eq!(huge.position(1.0e9), 0.5);
}

#[test]
fn a_strip_held_by_a_capture_draws_what_it_was_given() {
    let mut rasters = Rasters::default();
    let held = Raster::new(
        2,
        false,
        vec![RasterMark {
            age: 0.5,
            row: 1,
            look: MarkLook::Tick,
        }],
    );
    rasters.hold(A, held.clone());
    assert_eq!(rasters.raster(A), held);
    assert!(rasters.animating());
}
