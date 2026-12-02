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
