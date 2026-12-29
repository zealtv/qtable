use super::*;
use crate::model::Track;
use crate::sender::OscSender;
use rosc::{OscBundle, OscMessage};
use std::net::UdpSocket;

const OUT: TrackId = TrackId(201);

fn message(address: &str, value: f32) -> OscPacket {
    OscPacket::Message(OscMessage {
        addr: address.into(),
        args: vec![OscType::Float(value)],
    })
}

fn bundle(content: Vec<OscPacket>) -> OscPacket {
    OscPacket::Bundle(OscBundle {
        timetag: (0, 1).into(),
        content,
    })
}

/// A sender to a local socket with a tap fitted, and the log that reads the tap.
struct Rig {
    sender: OscSender,
    output: Track,
    log: SentLog,
    _receiver: UdpSocket,
}

impl Rig {
    fn new(capacity: usize) -> Self {
        let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
        let output = Track::new_output(
            OUT,
            "Out",
            "127.0.0.1",
            receiver.local_addr().unwrap().port(),
        );
        let mut sender = OscSender::new().unwrap();
        sender.insert_resolved(&output, receiver.local_addr().unwrap());
        let (tap, log) = channel(capacity);
        sender.set_tap(tap);
        Self {
            sender,
            output,
            log,
            _receiver: receiver,
        }
    }

    fn on(&self, on: bool) {
        self.log.switch().set(on);
    }

    fn send(&mut self, packet: &OscPacket, tracks: &[Option<TrackId>]) {
        self.send_as(packet, MessageKind::Event, tracks);
    }

    fn send_as(&mut self, packet: &OscPacket, kind: MessageKind, tracks: &[Option<TrackId>]) {
        let mut named = |n: usize| {
            tracks
                .get(n)
                .copied()
                .flatten()
                .map(|track| crate::source::Source::clip(track, crate::model::ClipId(1), 0))
        };
        self.sender
            .send_from(&self.output, packet, kind, None, &mut named)
            .unwrap();
    }

    fn addresses(&self) -> Vec<String> {
        self.log
            .recent(&SentScope::All, usize::MAX)
            .into_iter()
            .rev()
            .map(|sent| sent.address)
            .collect()
    }
}

#[test]
fn the_tap_is_off_until_switched_on_and_a_send_then_leaves_a_copy() {
    let mut rig = Rig::new(QUEUE);
    rig.send(&message("/a", 1.0), &[]);
    assert!(
        rig.log.queue.try_recv().is_err(),
        "off by default: not even queued"
    );
    rig.log.drain();
    assert!(rig.addresses().is_empty());
    assert!(!rig.sender.tapped());

    rig.on(true);
    assert!(rig.sender.tapped());
    rig.send(&message("/b", 2.0), &[Some(TrackId(3))]);
    rig.log.drain();
    let [sent] = rig.log.recent(&SentScope::All, 10).try_into().unwrap();
    assert_eq!(sent.address, "/b");
    assert_eq!(sent.args, vec![OscType::Float(2.0)]);
    assert_eq!((sent.output, sent.track), (OUT, Some(TrackId(3))));
    assert!(sent.at <= Instant::now());
}

#[test]
fn a_bundle_is_unpacked_into_its_messages_in_order_with_each_track() {
    let mut rig = Rig::new(QUEUE);
    rig.on(true);
    let packet = bundle(vec![
        message("/one", 1.0),
        bundle(vec![message("/two", 2.0), message("/three", 3.0)]),
    ]);
    rig.send(&packet, &[Some(TrackId(1)), None, Some(TrackId(3))]);
    rig.log.drain();
    assert_eq!(rig.addresses(), ["/one", "/two", "/three"]);
    let tracks: Vec<_> = rig
        .log
        .recent(&SentScope::All, 10)
        .into_iter()
        .rev()
        .map(|sent| sent.track)
        .collect();
    assert_eq!(tracks, [Some(TrackId(1)), None, Some(TrackId(3))]);
}

#[test]
fn a_full_queue_drops_and_counts_without_blocking_the_send() {
    let mut rig = Rig::new(3);
    rig.on(true);
    // Nothing drains: a blocking send would hang on the fourth message.
    for n in 0..8 {
        rig.send(&message("/x", n as f32), &[]);
    }
    assert_eq!(rig.log.dropped(), 5);
    rig.log.drain();
    let kept: Vec<_> = rig
        .log
        .recent(&SentScope::All, 10)
        .into_iter()
        .rev()
        .map(|sent| sent.args[0].clone())
        .collect();
    assert_eq!(
        kept,
        [
            OscType::Float(0.0),
            OscType::Float(1.0),
            OscType::Float(2.0)
        ],
        "the queue keeps the oldest, drops the newest"
    );
    // Drained, it takes messages again.
    rig.send(&message("/x", 9.0), &[]);
    assert_eq!(rig.log.dropped(), 5);
}

#[test]
fn a_failed_send_leaves_no_copy() {
    let mut rig = Rig::new(QUEUE);
    rig.on(true);
    rig.sender = {
        let mut bare = OscSender::new().unwrap();
        let (tap, log) = channel(QUEUE);
        bare.set_tap(tap);
        log.switch().set(true);
        rig.log = log;
        bare
    };
    // No endpoint is cached for the output, so the send fails.
    assert!(
        rig.sender
            .send_from(
                &rig.output,
                &message("/lost", 0.0),
                MessageKind::Event,
                None,
                &mut |_| None,
            )
            .is_err()
    );
    rig.log.drain();
    assert!(rig.addresses().is_empty());
}

#[test]
fn switching_off_empties_the_log_so_a_later_watcher_starts_clean() {
    let mut rig = Rig::new(QUEUE);
    rig.on(true);
    rig.send(&message("/a", 1.0), &[]);
    rig.log.drain();
    assert_eq!(rig.addresses(), ["/a"]);
    rig.on(false);
    rig.send(&message("/b", 1.0), &[]);
    rig.log.drain();
    assert!(rig.addresses().is_empty());
    assert!(rig.log.table(&SentScope::All, Instant::now()).is_empty());
    rig.on(true);
    rig.send(&message("/c", 1.0), &[]);
    rig.log.drain();
    assert_eq!(rig.addresses(), ["/c"]);
}

#[test]
fn the_ring_keeps_the_latest_messages_while_the_table_keeps_counting() {
    let mut rig = Rig::new(RING + 10);
    rig.on(true);
    for n in 0..RING + 10 {
        rig.send(&message("/n", n as f32), &[]);
    }
    rig.log.drain();
    let recent = rig.log.recent(&SentScope::All, usize::MAX);
    assert_eq!(recent.len(), RING);
    assert_eq!(recent[0].args, vec![OscType::Float((RING + 9) as f32)]);
    assert_eq!(recent[RING - 1].args, vec![OscType::Float(10.0)]);
    assert_eq!(rig.log.recent(&SentScope::All, 3).len(), 3);
    let table = rig.log.table(&SentScope::All, Instant::now());
    assert_eq!(table[0].count, (RING + 10) as u64);
}

/// A log fed by hand, with chosen send times, for the table.
fn fed(messages: &[(u64, Option<u64>, &str, f32, u64)]) -> (SentLog, Instant) {
    let (tap, mut log) = channel(QUEUE);
    log.switch().set(true);
    let start = Instant::now();
    for &(output, track, address, value, ms) in messages {
        tap.queue
            .try_send(SentMessage {
                at: start + Duration::from_millis(ms),
                output: TrackId(output),
                track: track.map(TrackId),
                source: track.map_or(Source::Output(TrackId(output)), |track| {
                    Source::clip(TrackId(track), crate::model::ClipId(1), 0)
                }),
                kind: MessageKind::Event,
                address: address.into(),
                args: vec![OscType::Float(value)],
            })
            .unwrap();
    }
    log.drain();
    (log, start)
}

#[test]
fn the_table_has_a_row_per_address_with_last_arguments_count_and_last_seen() {
    let (log, start) = fed(&[
        (201, Some(1), "/b", 1.0, 0),
        (201, Some(1), "/a", 5.0, 10),
        (201, Some(1), "/b", 2.0, 20),
        (202, Some(1), "/b", 9.0, 30),
    ]);
    let rows = log.table(&SentScope::All, start + Duration::from_millis(40));
    let shape: Vec<_> = rows
        .iter()
        .map(|r| (r.output.0, r.address.as_str(), r.count, r.last_args.clone()))
        .collect();
    assert_eq!(
        shape,
        [
            (201, "/a", 1, vec![OscType::Float(5.0)]),
            (201, "/b", 2, vec![OscType::Float(2.0)]),
            (202, "/b", 1, vec![OscType::Float(9.0)]),
        ],
        "sorted by address, then output; one row per output and address"
    );
    assert_eq!(rows[1].last_seen, start + Duration::from_millis(20));
}

#[test]
fn the_rate_counts_the_last_second_only() {
    let (log, start) = fed(&[
        (201, None, "/r", 0.0, 0),
        (201, None, "/r", 0.0, 400),
        (201, None, "/r", 0.0, 800),
    ]);
    let rate =
        |after: u64| log.table(&SentScope::All, start + Duration::from_millis(after))[0].rate;
    assert_eq!(rate(900), 3.0);
    assert_eq!(
        rate(1000),
        2.0,
        "a message exactly a second old no longer counts"
    );
    assert_eq!(rate(1500), 1.0);
    assert_eq!(rate(1900), 0.0);
    let counted = log.table(&SentScope::All, start + Duration::from_secs(5))[0].count;
    assert_eq!(counted, 3, "the count never fades");
}

/// An address sending `per_second` messages evenly for one second, read at its end.
fn dense_rate(per_second: u64) -> f32 {
    let sends: Vec<_> = (0..per_second)
        .map(|n| (201, None, "/p", 0.0, n * 1000 / per_second))
        .collect();
    let (log, start) = fed(&sends);
    log.table(&SentScope::All, start + Duration::from_millis(1000))[0].rate
}

#[test]
fn a_dense_address_reads_at_its_true_rate_above_what_the_row_holds() {
    // 64 points at 25 and 60 Hz (the design size): the rate saturated at the 1,024
    // stamps a row holds before the span rule.
    for per_second in [1_600, 3_840] {
        let rate = dense_rate(per_second);
        let error = (rate - per_second as f32).abs() / per_second as f32;
        assert!(error < 0.03, "{per_second} a second read as {rate}");
    }
    // Below the row's size it is the window's count (the send a full second old falls out).
    assert!((dense_rate(500) - 500.0).abs() <= 1.0);
}

/// A stream of `points`-message packets at `hz`, for one second, each packet one stamp, read at
/// the end of the second: what a Particles stream in its per-point form sends.
fn packet_rate(points: u64, hz: u64) -> f32 {
    let sends: Vec<_> = (0..hz * points)
        .map(|n| (201, None, "/pt", 0.0, n / points * 1000 / hz))
        .collect();
    let (log, start) = fed(&sends);
    log.table(&SentScope::All, start + Duration::from_millis(1000))[0].rate
}

#[test]
fn packets_of_messages_sharing_a_stamp_read_at_the_true_rate() {
    // 64 points at 25 and 60 Hz: 1,600 and 3,840 a second. The oldest packet's messages are
    // outside the span the stamps cover, so they are not counted in it.
    for (hz, truth) in [(25, 1_600.0), (60, 3_840.0)] {
        let rate = packet_rate(64, hz);
        assert!(
            (rate - truth).abs() / truth < 0.02,
            "{hz} Hz: read {rate}, sent {truth}"
        );
    }
}

#[test]
fn a_burst_that_has_stopped_does_not_read_as_a_rate_it_no_longer_has() {
    // 1,500 messages in the first 10 ms, then quiet: nearly a second on, the window holds them
    // all and the rate is what the window says, not 150,000 a second.
    let sends: Vec<_> = (0..1_500u64)
        .map(|n| (201, None, "/b", 0.0, n / 150))
        .collect();
    let (log, start) = fed(&sends);
    let rate = log.table(&SentScope::All, start + Duration::from_millis(990))[0].rate;
    assert!(rate < 2_000.0, "{rate}");
}

#[test]
fn a_full_row_of_one_instant_does_not_read_as_infinite() {
    // A bundle's messages share one stamp.
    let sends: Vec<_> = (0..2_000).map(|_| (201, None, "/p", 0.0, 0)).collect();
    let (log, start) = fed(&sends);
    let rate = log.table(&SentScope::All, start + Duration::from_millis(1))[0].rate;
    assert!(rate.is_finite() && rate <= 1_024_000.0, "{rate}");
}

#[test]
fn a_scope_picks_messages_by_track_or_output() {
    let (log, start) = fed(&[
        (201, Some(1), "/p", 1.0, 0),
        (201, Some(2), "/p", 2.0, 10),
        (201, Some(2), "/q", 3.0, 20),
        (202, Some(1), "/p", 4.0, 30),
        (202, None, "/loose", 5.0, 40),
    ]);
    let now = start + Duration::from_millis(50);
    let rows = |scope: &SentScope| -> Vec<(u64, String, u64)> {
        log.table(scope, now)
            .into_iter()
            .map(|r| (r.output.0, r.address, r.count))
            .collect()
    };
    assert_eq!(
        rows(&SentScope::All).len(),
        4 /* (201,/p) (201,/q) (202,/p) (202,/loose) */
    );
    assert_eq!(
        rows(&SentScope::Output(TrackId(202))),
        [(202, "/loose".into(), 1), (202, "/p".into(), 1)]
    );
    // Tracks 1 and 2 both played /p on output 201: their rows merge.
    assert_eq!(
        rows(&SentScope::Tracks(vec![TrackId(1), TrackId(2)])),
        [
            (201, "/p".into(), 2),
            (202, "/p".into(), 1),
            (201, "/q".into(), 1)
        ]
    );
    let merged = &log.table(&SentScope::Tracks(vec![TrackId(1), TrackId(2)]), now)[0];
    assert_eq!(
        merged.last_args,
        vec![OscType::Float(2.0)],
        "the latest message's"
    );
    assert_eq!(
        merged.source,
        Source::clip(TrackId(2), crate::model::ClipId(1), 0),
        "and so is the source: the later of the two tracks'"
    );
    assert_eq!(
        rows(&SentScope::Tracks(vec![TrackId(2)])),
        [(201, "/p".into(), 1), (201, "/q".into(), 1)]
    );
    let log_lines = log.recent(&SentScope::Tracks(vec![TrackId(1)]), 10);
    assert_eq!(
        log_lines
            .iter()
            .map(|s| s.args[0].clone())
            .collect::<Vec<_>>(),
        [OscType::Float(4.0), OscType::Float(1.0)],
        "newest first"
    );
    assert!(
        log.recent(&SentScope::Tracks(vec![TrackId(99)]), 10)
            .is_empty(),
        "a message of unknown track shows on no track"
    );
}

#[test]
fn a_devices_scope_admits_only_what_the_named_devices_of_its_track_sent() {
    let (tap, mut log) = channel(QUEUE);
    log.switch().set(true);
    let hit = |track, device: Option<u64>| {
        let device = device.map(DeviceId);
        Source::hit(TrackId(track), crate::model::ClipId(1), 0, device)
    };
    let stream = Source::Generator {
        track: TrackId(1),
        device: DeviceId(8),
        key: crate::source::KeyId::of("point"),
    };
    for (address, source) in [
        ("/clip", hit(1, None)),
        ("/seven", hit(1, Some(7))),
        ("/eight", stream),
        ("/nine", hit(1, Some(9))),
        ("/other-track", hit(2, Some(7))),
        ("/output", Source::Output(OUT)),
    ] {
        let sent = SentMessage {
            at: Instant::now(),
            output: OUT,
            track: source.track(),
            source,
            kind: MessageKind::Event,
            address: address.into(),
            args: vec![],
        };
        tap.queue.try_send(sent).unwrap();
    }
    log.drain();
    let shown = |devices: &[u64]| -> (Vec<String>, Vec<String>) {
        let scope = SentScope::Devices {
            track: TrackId(1),
            devices: devices.iter().copied().map(DeviceId).collect(),
        };
        let mut lines: Vec<_> = log.recent(&scope, 10);
        lines.reverse();
        let rows = log.table(&scope, Instant::now());
        (
            lines.into_iter().map(|sent| sent.address).collect(),
            rows.into_iter().map(|row| row.address).collect(),
        )
    };
    let same = |addresses: &[&str]| {
        let mut sorted: Vec<String> = addresses.iter().map(|a| a.to_string()).collect();
        let sent = sorted.clone();
        sorted.sort();
        (sent, sorted)
    };
    assert_eq!(shown(&[7]), same(&["/seven"]));
    assert_eq!(shown(&[7, 8]), same(&["/seven", "/eight"]));
    assert_eq!(shown(&[]), same(&[]));
}

#[test]
fn what_passes_a_device_is_a_line_per_address_the_newest_first() {
    let (_tap, mut log) = channel(16);
    let places = log.places(16);
    let from = Instant::now();
    let other_out = TrackId(202);
    let device = DeviceId(7);
    for (output, track, address, value, ms) in [
        (OUT, 1, "/a", 1, 0),
        (OUT, 1, "/b", 2, 10),
        // The same address from another track, to another Output.
        (other_out, 2, "/a", 3, 20),
        (OUT, 1, "/c", 4, 5),
        (OUT, 1, "/d", 5, 5),
    ] {
        let source = Source::clip(TrackId(track), crate::model::ClipId(1), 0);
        places.record(
            device,
            SentMessage {
                at: from + Duration::from_millis(ms),
                output,
                track: source.track(),
                source,
                kind: MessageKind::Event,
                address: address.into(),
                args: vec![OscType::Int(value)],
            },
            1,
        );
    }
    log.drain();
    let passing: Vec<_> = log
        .passing(device)
        .into_iter()
        .map(|passing| (passing.address, passing.args))
        .collect();
    let line = |address: &str, value| (address.to_owned(), vec![OscType::Int(value)]);
    assert_eq!(
        passing,
        [line("/a", 3), line("/b", 2), line("/c", 4), line("/d", 5)]
    );
    assert_eq!(log.passing(DeviceId(8)), []);
}

#[test]
fn a_devices_flow_is_what_it_met_and_let_go_on_in_the_last_second() {
    let (_tap, mut log) = channel(64);
    let places = log.places(64);
    let device = DeviceId(7);
    let from = Instant::now();
    let at = |ms| from + Duration::from_millis(ms);
    assert_eq!(log.flow(device, from), None, "nothing has reached it");
    // Two of one pass, one of them dropped; one made into three; one dropped.
    for (ms, came_out) in [(0, 1), (0, 0), (600, 3), (900, 0)] {
        let sent = SentMessage {
            at: at(ms),
            output: OUT,
            track: None,
            source: Source::Output(OUT),
            kind: MessageKind::Parameter,
            address: "/a".into(),
            args: vec![],
        };
        places.record(device, sent, came_out);
    }
    // Said again on its own: it went out and never came in.
    places.said(device, at(900));
    log.drain();
    let flow = |ms| {
        let flow = log.flow(device, at(ms)).unwrap();
        (flow.came_in, flow.went_out)
    };
    assert_eq!(flow(900), (4, 5));
    assert_eq!(flow(1500), (2, 4), "the first pass is over a second ago");
    assert_eq!(
        flow(3000),
        (0, 0),
        "it has met something, though not lately"
    );
}

#[test]
fn a_watch_counts_while_it_lives() {
    let watchers = Arc::new(AtomicUsize::new(0));
    let first = SentWatch::new(&watchers);
    let second = SentWatch::new(&watchers);
    assert_eq!(watchers.load(Ordering::Relaxed), 2);
    drop(first);
    assert_eq!(watchers.load(Ordering::Relaxed), 1);
    drop(second);
    assert_eq!(watchers.load(Ordering::Relaxed), 0);
}

#[test]
fn wall_time_follows_the_instant() {
    let (log, start) = fed(&[]);
    let one = log.wall_time(start + Duration::from_secs(2));
    let two = log.wall_time(start + Duration::from_secs(3));
    assert_eq!(two.duration_since(one).unwrap(), Duration::from_secs(1));
}

#[test]
fn each_copy_carries_the_kind_its_send_site_gave() {
    let mut rig = Rig::new(QUEUE);
    rig.on(true);
    rig.send_as(&message("/hit", 1.0), MessageKind::Event, &[]);
    rig.send_as(&message("/level", 0.5), MessageKind::Parameter, &[]);
    // A bundle's messages share the kind of the packet that carried them.
    rig.send_as(
        &bundle(vec![message("/a", 1.0), message("/b", 2.0)]),
        MessageKind::Parameter,
        &[],
    );
    rig.log.drain();
    let kinds: Vec<_> = rig
        .log
        .recent(&SentScope::All, 10)
        .into_iter()
        .rev()
        .map(|sent| (sent.address, sent.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("/hit".to_owned(), MessageKind::Event),
            ("/level".to_owned(), MessageKind::Parameter),
            ("/a".to_owned(), MessageKind::Parameter),
            ("/b".to_owned(), MessageKind::Parameter),
        ]
    );
}

/// A probe, not a check: what the tap costs the scheduler thread per message once a Monitor is
/// on (it copies each message's address and arguments into the queue after its packet left).
/// Run by hand in release: `cargo test -p qtable-engine --release --lib probe_tap_cost --
/// --ignored --nocapture`. A 64-point stream's tick is one bundle of 64 messages, each carrying
/// a point's id and position (the per-point form), or one message of 64 points (the frame form).
#[test]
#[ignore = "a measurement, run by hand in release"]
fn probe_tap_cost_per_message() {
    let point = |n: i32| {
        OscPacket::Message(OscMessage {
            addr: "/particles/update".into(),
            args: vec![
                OscType::Int(n),
                OscType::Float(0.25),
                OscType::Float(0.75),
                OscType::Float(0.5),
            ],
        })
    };
    let frame = OscPacket::Message(OscMessage {
        addr: "/particles/frame".into(),
        args: (0..64 * 4).map(|n| OscType::Float(n as f32)).collect(),
    });
    let per_point = bundle((0..64).map(point).collect());
    let source = Source::Output(OUT);
    for (name, packet, messages) in [
        ("64 points as one bundle of messages", &per_point, 64usize),
        ("64 points as one frame message", &frame, 1),
        ("one hit", &message("/hit", 1.0), 1),
    ] {
        let (tap, mut log) = channel(QUEUE);
        log.switch().set(true);
        let mut costs = Vec::with_capacity(2000);
        for round in 0..2000 {
            let before = Instant::now();
            tap.record(OUT, MessageKind::Parameter, packet, &mut |_| Some(source));
            costs.push(before.elapsed());
            // The engine drains between ticks; drain here so the queue never fills.
            if round % 8 == 7 {
                log.drain();
            }
        }
        costs.sort();
        let at = |p: usize| costs[costs.len() * p / 100];
        println!(
            "{name}: per packet median {:?}  p99 {:?}  worst {:?}; per message median {:?}",
            at(50),
            at(99),
            costs[costs.len() - 1],
            at(50) / messages as u32,
        );
    }
}

// ---- What a Track Monitor sees from its place (decided 2026-12-21). ----

mod upstream {
    use super::*;
    use crate::model::{ClipId, DeviceId, DeviceRef, EventRef, ParameterKey, ParameterRef};

    const TRACK: TrackId = TrackId(1);
    const TRIGGERS: DeviceId = DeviceId(1);
    const PARTICLES: DeviceId = DeviceId(2);
    const MONITOR: DeviceId = DeviceId(3);
    const TARGET: DeviceId = DeviceId(4);

    fn own() -> Source {
        Source::clip(TRACK, ClipId(1), 0)
    }

    fn hit(device: DeviceId) -> Source {
        Source::hit(TRACK, ClipId(1), 0, Some(device))
    }

    fn parameter(device: DeviceId) -> Source {
        ParameterRef {
            track: TRACK,
            device: DeviceRef::Chain(device),
            key: ParameterKey("level".into()),
        }
        .source()
    }

    fn control(device: DeviceId) -> Source {
        Source::control(
            TRACK,
            &EventRef {
                device,
                key: crate::model::EntryKey("bang".into()),
            },
        )
    }

    /// A log fed `messages` (source, address, milliseconds after the start), all to `OUT`.
    fn log(messages: &[(Source, &str, u64)]) -> (SentLog, Instant) {
        let (tap, mut log) = channel(QUEUE);
        log.switch().set(true);
        let start = Instant::now();
        for &(source, address, ms) in messages {
            tap.queue
                .try_send(SentMessage {
                    at: start + Duration::from_millis(ms),
                    output: OUT,
                    track: source.track(),
                    source,
                    kind: MessageKind::Event,
                    address: address.into(),
                    args: vec![OscType::Float(ms as f32)],
                })
                .unwrap();
        }
        log.drain();
        (log, start)
    }

    /// A Monitor at `MONITOR`'s place in the chain Triggers, Particles, Monitor, Surface.
    fn between() -> SentScope {
        SentScope::Upstream {
            track: TRACK,
            leave_out: vec![MONITOR, TARGET],
        }
    }

    fn recent(log: &SentLog, scope: &SentScope) -> Vec<String> {
        let mut seen: Vec<_> = log
            .recent(scope, usize::MAX)
            .into_iter()
            .map(|sent| sent.address)
            .collect();
        seen.sort();
        seen
    }

    fn table(log: &SentLog, scope: &SentScope, now: Instant) -> Vec<(String, u64)> {
        log.table(scope, now)
            .into_iter()
            .map(|row| (row.address, row.count))
            .collect()
    }

    #[test]
    fn a_track_monitor_shows_the_clip_and_its_left_and_none_of_a_surface_to_its_right() {
        // Every cause of a Surface's sends (a clip's hit, a bang by hand, a parameter value) is
        // left out alike; the clip's own message, Triggers' rows and Particles' stream show.
        let (log, start) = log(&[
            (own(), "/own", 0),
            (hit(TRIGGERS), "/row", 1),
            (control(TRIGGERS), "/row/by-hand", 1),
            (Source::generator(TRACK, PARTICLES, "update"), "/points", 2),
            (hit(TARGET), "/target/hit", 3),
            (control(TARGET), "/target/bang", 4),
            (parameter(TARGET), "/target/level", 5),
        ]);
        assert_eq!(
            recent(&log, &between()),
            ["/own", "/points", "/row", "/row/by-hand"]
        );
        assert_eq!(
            table(&log, &between(), start),
            [
                ("/own".to_owned(), 1),
                ("/points".to_owned(), 1),
                ("/row".to_owned(), 1),
                ("/row/by-hand".to_owned(), 1)
            ]
        );
        // At the far right it leaves out only itself: the whole track, as before.
        let last = SentScope::Upstream {
            track: TRACK,
            leave_out: vec![MONITOR],
        };
        assert_eq!(recent(&log, &last).len(), 7);
        assert_eq!(table(&log, &last, start).len(), 7);
        // At the far left, every device is at or after it: the clip's own messages only.
        let first = SentScope::Upstream {
            track: TRACK,
            leave_out: vec![MONITOR, TRIGGERS, PARTICLES, TARGET],
        };
        assert_eq!(recent(&log, &first), ["/own"]);
        assert_eq!(table(&log, &first, start), [("/own".to_owned(), 1)]);
    }

    #[test]
    fn two_devices_on_one_address_keep_a_row_each_and_a_monitor_adds_up_those_it_sees() {
        let (log, start) = log(&[
            (hit(TRIGGERS), "/x", 0),
            (hit(TRIGGERS), "/x", 1),
            (hit(TARGET), "/x", 2),
            (own(), "/x", 3),
        ]);
        let [row] = log.table(&between(), start).try_into().unwrap();
        assert_eq!(row.count, 3, "Triggers twice and the clip, not the Target");
        // The latest message it sees, not the Surface's later one.
        assert_eq!(
            (row.source, row.last_args.clone()),
            (own(), vec![OscType::Float(3.0)])
        );
        let [all] = log.table(&SentScope::All, start).try_into().unwrap();
        assert_eq!(all.count, 4);
        let (log, start) =
            super::upstream::log(&[(hit(TRIGGERS), "/x", 0), (hit(TARGET), "/x", 9)]);
        let [row] = log.table(&between(), start).try_into().unwrap();
        assert_eq!(
            (row.count, row.source, row.last_args),
            (1, hit(TRIGGERS), vec![OscType::Float(0.0)])
        );
    }

    #[test]
    fn what_a_device_since_deleted_sent_still_shows_and_other_tracks_never_do() {
        // A Particles device deleted while playing sends each point's End as it goes: it no
        // longer sits to anyone's right, so it isn't left out.
        let gone = DeviceId(99);
        let other = Source::hit(TrackId(2), ClipId(2), 0, Some(TRIGGERS));
        let (log, _) = log(&[
            (Source::generator(TRACK, gone, "end"), "/end", 0),
            (other, "/other", 1),
            (Source::Output(OUT), "/output", 2),
        ]);
        assert_eq!(recent(&log, &between()), ["/end"]);
        assert!(
            between().admits(OUT, Some(TRACK), None),
            "a clip's own message"
        );
        assert!(!between().admits(OUT, Some(TRACK), Some(TARGET)));
        assert!(!between().admits(OUT, Some(TrackId(2)), None));
        assert!(!between().admits(OUT, None, None), "an Output's own send");
    }

    #[test]
    fn a_device_moved_across_the_monitor_takes_its_rows_and_its_earlier_messages_at_once() {
        // The filter applies when the view is read, so a move changes what shows straight away,
        // earlier messages included.
        let (log, start) = log(&[(hit(TARGET), "/target", 0), (own(), "/own", 1)]);
        assert_eq!(recent(&log, &between()), ["/own"]);
        let moved_left = SentScope::Upstream {
            track: TRACK,
            leave_out: vec![MONITOR],
        };
        assert_eq!(recent(&log, &moved_left), ["/own", "/target"]);
        assert_eq!(table(&log, &moved_left, start).len(), 2);
        assert_eq!(table(&log, &between(), start).len(), 1);
    }
}
