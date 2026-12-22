//! Stream housekeeping's place in the worker's `publish`, on a real worker: forced once overdue,
//! it still waits out `STREAM_CLEARANCE` before a clip event.
use std::sync::mpsc;

use super::*;
use crate::model::*;

/// One track holding a Pulse, routed to one output: one live stream from the worker's start.
fn project() -> Project {
    let mut track = Track::new(TrackId(1), "T0", 1);
    track.route = Route::Outputs(vec![TrackId(100)]);
    track.devices.push(Device {
        id: DeviceId(10),
        name: "Pulse".into(),
        active: true,
        expanded: false,
        kind: DeviceKind::Pulse(PulseDevice::default()),
    });
    Project {
        tracks: vec![track],
        outputs: vec![Track::new_output(TrackId(100), "Out", "127.0.0.1", 9)],
        scenes: vec![Scene {
            id: SceneId(1),
            name: "Scene".into(),
            follow_actions: Default::default(),
            tempo: None,
            time_signature: None,
        }],
        ..Project::default()
    }
}

/// With a stream and housekeeping overdue (it never ran), `publish` leaves it for later while a
/// clip send is due within `STREAM_CLEARANCE` (100 µs away), and runs it when the send is
/// further off (400 µs: due within a millisecond, so not a quiet pass, but clear).
#[test]
fn publish_holds_overdue_stream_housekeeping_back_from_a_clip_send_within_the_clearance() {
    let (results, outcome) = mpsc::channel();
    let handle = spawn_running(
        project(),
        Duration::from_millis(12),
        measurements::Diagnostics::packets(false),
        |_, _| None,
        move |mut worker| {
            let mut after = |gap: Duration| {
                let now = Instant::now();
                worker.pending.clear();
                worker.pending.push_back(DueEvent {
                    at: now + gap,
                    action: PlannedAction::Send {
                        output: TrackId(100),
                        packet: None,
                        follows: None,
                        refers: None,
                        rehearsed: false,
                        switch: None,
                    },
                    voice: 0,
                    cursor: 0,
                });
                let overdue = worker.streams.housekeeping_overdue(now);
                worker.publish(now);
                (overdue, worker.streams.housekeeping_overdue(now))
            };
            let near = after(Duration::from_micros(100));
            let clear = after(Duration::from_micros(400));
            let _ = results.send((near, clear));
        },
    )
    .unwrap();
    let (near, clear) = outcome.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(handle);
    assert_eq!(near, (true, true), "overdue, and still overdue: held back");
    assert_eq!(clear, (true, false), "overdue, then run");
}
