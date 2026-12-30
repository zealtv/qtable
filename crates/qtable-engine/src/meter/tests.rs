use super::*;
use crate::model::ClipId;
use rosc::OscMessage;

const OUT: TrackId = TrackId(201);
const T1: TrackId = TrackId(1);
const T2: TrackId = TrackId(2);

/// A clip event's source on `track`: what these tests send from unless they say otherwise.
fn by(track: TrackId) -> Source {
    Source::clip(track, ClipId(1), 0)
}

fn ms(from: Instant, ms: u64) -> Instant {
    from + Duration::from_millis(ms)
}

/// A gather fed by hand at chosen times, and the instant its clock starts.
fn fed() -> (Gather, Instant) {
    let start = Instant::now();
    (Gather::new(start), start)
}

#[allow(clippy::too_many_arguments)]
fn send(
    gather: &mut Gather,
    meter: MeterKind,
    track: TrackId,
    kind: MessageKind,
    address: &str,
    value: f32,
    at: Instant,
) {
    gather.record(
        meter,
        OUT,
        Some(track),
        kind,
        by(track),
        address,
        &[OscType::Float(value)],
        at,
    );
}

fn of_track(gather: &Gather, track: TrackId, now: Instant) -> StripMeter {
    gather.read(track, now, &Moved::default(), |lane| {
        lane.track == Some(track)
    })
}

#[test]
fn peak_and_flow_counts_events_and_parameters_apart_and_keeps_no_tables() {
    let (mut gather, start) = fed();
    for i in 0..3 {
        send(
            &mut gather,
            MeterKind::PeakFlow,
            T1,
            MessageKind::Event,
            "/hit",
            1.0,
            ms(start, i),
        );
    }
    send(
        &mut gather,
        MeterKind::PeakFlow,
        T1,
        MessageKind::Parameter,
        "/level",
        0.5,
        ms(start, 5),
    );
    send(
        &mut gather,
        MeterKind::PeakFlow,
        T2,
        MessageKind::Event,
        "/hit",
        1.0,
        ms(start, 6),
    );
    let one = of_track(&gather, T1, ms(start, 10));
    assert_eq!((one.events, one.parameters), (3, 1));
    assert_eq!(one.last_send, Some(ms(start, 5)));
    assert!(one.bands.is_empty() && one.other.is_none() && one.marks.is_empty());
    let two = of_track(&gather, T2, ms(start, 10));
    assert_eq!((two.events, two.parameters), (1, 0));
    assert_eq!(of_track(&gather, TrackId(9), ms(start, 10)).last_send, None);
}

#[test]
fn bands_keep_a_rate_a_kind_and_the_last_send_per_address_sorted_by_address() {
    let (mut gather, start) = fed();
    let bands = MeterKind::AddressBands;
    for i in 0..5 {
        send(
            &mut gather,
            bands,
            T1,
            MessageKind::Parameter,
            "/b/level",
            i as f32,
            ms(start, i * 100),
        );
    }
    send(
        &mut gather,
        bands,
        T1,
        MessageKind::Event,
        "/a/cue",
        1.0,
        ms(start, 250),
    );
    let meter = of_track(&gather, T1, ms(start, 500));
    let [a, b] = meter.bands.as_slice() else {
        panic!("two bands: {:?}", meter.bands);
    };
    assert_eq!(&*a.address, "/a/cue");
    assert_eq!(
        (a.kind, a.count, a.last_send),
        (MessageKind::Event, 1, ms(start, 250))
    );
    assert_eq!(&*b.address, "/b/level");
    assert_eq!(
        (b.kind, b.count, b.last_value),
        (MessageKind::Parameter, 5, Some(4.0))
    );
    assert!(
        (b.rate - 5.0).abs() < 0.01,
        "five sends in the last second read 5/s"
    );
    assert!(meter.other.is_none());
    // Two seconds on, the rate has fallen to nothing but the band's foot remembers.
    let later = of_track(&gather, T1, ms(start, 2500));
    assert_eq!(later.bands[1].rate, 0.0);
    assert_eq!(later.bands[1].last_send, ms(start, 400));
}

#[test]
fn a_strip_tells_sixteen_addresses_apart_and_folds_the_rest_into_other() {
    let (mut gather, start) = fed();
    let bands = MeterKind::AddressBands;
    // 20 addresses, each sent twice.
    for round in 0..2 {
        for n in 0..20 {
            let at = ms(start, round * 100 + n);
            send(
                &mut gather,
                bands,
                T1,
                MessageKind::Event,
                &format!("/a/{n:02}"),
                0.0,
                at,
            );
        }
    }
    let meter = of_track(&gather, T1, ms(start, 300));
    assert_eq!(meter.bands.len(), MAX_ADDRESSES, "the bound");
    let names: Vec<_> = meter.bands.iter().map(|b| b.address.to_string()).collect();
    let expected: Vec<_> = (0..16).map(|n| format!("/a/{n:02}")).collect();
    assert_eq!(names, expected, "the first sixteen keep their places");
    let other = meter.other.expect("the other four fold");
    assert_eq!(other.count, 8, "4 addresses, twice each");
    assert_eq!(&*other.address, "");
    let total: u64 = meter.bands.iter().map(|b| b.count).sum::<u64>() + other.count;
    assert_eq!(total, 40, "nothing is lost in the fold");
    assert_eq!(meter.events, 40);
}

#[test]
fn a_band_keeps_the_latest_arguments_of_its_address_and_other_those_of_its_latest_fold() {
    let (mut gather, start) = fed();
    let bands = MeterKind::AddressBands;
    let mut send_args = |address: &str, args: &[OscType], at: u64| {
        gather.record(
            bands,
            OUT,
            Some(T1),
            MessageKind::Parameter,
            by(T1),
            address,
            args,
            ms(start, at),
        );
    };
    send_args("/a", &[OscType::Float(0.25), OscType::Int(7)], 0);
    send_args(
        "/a",
        &[OscType::Float(0.5), OscType::String("hi".into())],
        5,
    );
    // Sixteen more addresses: the 17th of the strip folds, and its latest message gives other
    // its arguments.
    for n in 0..16 {
        send_args(&format!("/b/{n:02}"), &[OscType::Bool(true)], 10 + n);
    }
    send_args("/folded/1", &[OscType::Int(1)], 100);
    send_args("/folded/2", &[OscType::Int(2), OscType::Int(3)], 110);
    let meter = of_track(&gather, T1, ms(start, 200));
    let a = meter
        .bands
        .iter()
        .find(|b| &*b.address == "/a")
        .expect("/a has a band");
    assert_eq!(a.last_args.total(), 2);
    assert_eq!(
        a.last_args.shown()[0],
        Arg::Float(0.5),
        "the latest, not the first"
    );
    assert!(matches!(a.last_args.shown()[1], Arg::Text(t) if t.as_str() == "hi"));
    let other = meter.other.expect("the last two fold");
    assert_eq!(other.last_args.total(), 2);
    assert_eq!(other.last_args.shown(), [Arg::Int(2), Arg::Int(3)]);
}

#[test]
fn a_colour_is_kept_as_its_four_parts_and_makes_no_argument_larger() {
    let colour = OscType::Color(rosc::OscColor {
        red: 1,
        green: 2,
        blue: 3,
        alpha: 4,
    });
    let kept = LastArgs::of(&[colour, OscType::Nil]);
    let parts = crate::model::Rgba([1, 2, 3, 4]);
    assert_eq!(kept.shown(), [Arg::Colour(parts), Arg::Other]);
    assert!(size_of::<Arg>() <= size_of::<ArgText>() + 1);
}

#[test]
fn a_sum_over_lanes_takes_the_arguments_of_the_latest_send_to_an_address() {
    let (mut gather, start) = fed();
    let bands = MeterKind::AddressBands;
    for (track, value, at) in [(T1, 1.0, 10), (T2, 2.0, 20), (T1, 3.0, 5)] {
        send(
            &mut gather,
            bands,
            track,
            MessageKind::Parameter,
            "/shared",
            value,
            ms(start, at),
        );
    }
    let sum = gather.read(OUT, ms(start, 100), &Moved::default(), |lane| {
        lane.output == OUT
    });
    let band = &sum.bands[0];
    assert_eq!(band.count, 3);
    assert_eq!(band.last_args.shown(), [Arg::Float(2.0)], "T2's, sent last");
}

#[test]
fn an_address_idle_for_ten_seconds_gives_its_place_to_a_new_one() {
    let (mut gather, start) = fed();
    let bands = MeterKind::AddressBands;
    for n in 0..16 {
        send(
            &mut gather,
            bands,
            T1,
            MessageKind::Event,
            &format!("/a/{n:02}"),
            0.0,
            ms(start, n),
        );
    }
    // Under ten seconds: no room, the newcomer folds.
    send(
        &mut gather,
        bands,
        T1,
        MessageKind::Event,
        "/new",
        0.0,
        ms(start, 9_000),
    );
    let meter = of_track(&gather, T1, ms(start, 9_001));
    assert!(meter.bands.iter().all(|b| &*b.address != "/new"));
    assert_eq!(meter.other.as_ref().map(|o| o.count), Some(1));
    // Past it, the longest-idle address makes room.
    send(
        &mut gather,
        bands,
        T1,
        MessageKind::Event,
        "/new",
        0.0,
        ms(start, 11_000),
    );
    let meter = of_track(&gather, T1, ms(start, 11_001));
    assert_eq!(meter.bands.len(), MAX_ADDRESSES);
    assert!(meter.bands.iter().any(|b| &*b.address == "/new"));
    assert!(meter.bands.iter().all(|b| &*b.address != "/a/00"));
}

#[test]
fn a_group_or_output_sums_the_addresses_of_the_lanes_it_covers() {
    let (mut gather, start) = fed();
    let bands = MeterKind::AddressBands;
    send(
        &mut gather,
        bands,
        T1,
        MessageKind::Event,
        "/hit",
        1.0,
        ms(start, 10),
    );
    send(
        &mut gather,
        bands,
        T2,
        MessageKind::Event,
        "/hit",
        1.0,
        ms(start, 20),
    );
    send(
        &mut gather,
        bands,
        T2,
        MessageKind::Parameter,
        "/level",
        0.5,
        ms(start, 30),
    );
    let group = gather.read(TrackId(100), ms(start, 100), &Moved::default(), |lane| {
        lane.track == Some(T1) || lane.track == Some(T2)
    });
    assert_eq!((group.events, group.parameters), (2, 1));
    let counts: Vec<_> = group
        .bands
        .iter()
        .map(|b| (b.address.to_string(), b.count))
        .collect();
    assert_eq!(counts, [("/hit".to_owned(), 2), ("/level".to_owned(), 1)]);
    assert_eq!(group.last_send, Some(ms(start, 30)));
}

#[test]
fn summing_lanes_past_sixteen_addresses_folds_the_quietest_into_other() {
    let (mut gather, start) = fed();
    let bands = MeterKind::AddressBands;
    // Each track sends ten addresses of its own, so the pair has 20; /t1/0 is by far the busiest.
    for n in 0..10 {
        send(
            &mut gather,
            bands,
            T1,
            MessageKind::Event,
            &format!("/t1/{n}"),
            0.0,
            ms(start, n),
        );
        send(
            &mut gather,
            bands,
            T2,
            MessageKind::Event,
            &format!("/t2/{n}"),
            0.0,
            ms(start, n),
        );
    }
    for i in 0..30 {
        send(
            &mut gather,
            bands,
            T1,
            MessageKind::Event,
            "/t1/0",
            0.0,
            ms(start, 20 + i),
        );
    }
    let both = gather.read(TrackId(100), ms(start, 100), &Moved::default(), |lane| {
        lane.track.is_some()
    });
    assert_eq!(both.bands.len(), MAX_ADDRESSES);
    assert!(both.bands.iter().any(|b| &*b.address == "/t1/0"));
    let other = both.other.expect("four fold");
    assert_eq!(other.count, 4);
    assert_eq!(both.events, 50);
}

#[test]
fn raster_keeps_two_seconds_of_marks_with_their_row_kind_and_number() {
    let (mut gather, start) = fed();
    let raster = MeterKind::RasterScope;
    send(
        &mut gather,
        raster,
        T1,
        MessageKind::Event,
        "/old",
        9.0,
        ms(start, 0),
    );
    send(
        &mut gather,
        raster,
        T1,
        MessageKind::Parameter,
        "/level",
        0.25,
        ms(start, 1_500),
    );
    send(
        &mut gather,
        raster,
        T1,
        MessageKind::Event,
        "/cue",
        1.0,
        ms(start, 2_000),
    );
    let meter = of_track(&gather, T1, ms(start, 2_100));
    // /old is 2.1 s old: out of the window, though it still has its row.
    let rows: Vec<_> = meter.bands.iter().map(|b| b.address.to_string()).collect();
    assert_eq!(rows, ["/cue", "/level", "/old"]);
    let marks: Vec<_> = meter
        .marks
        .iter()
        .map(|m| (m.row, m.kind, m.numbers.as_slice().to_vec()))
        .collect();
    assert_eq!(
        marks,
        [
            (1, MessageKind::Parameter, vec![0.25]),
            (0, MessageKind::Event, vec![1.0]),
        ]
    );
}

#[test]
fn a_raster_mark_carries_up_to_four_numbers_through_a_publish_and_a_sum() {
    let (mut tap, reader) = channel();
    reader.set_kind(MeterKind::RasterScope);
    let chord = |track: TrackId, args: Vec<OscType>| {
        (
            by(track),
            OscPacket::Message(rosc::OscMessage {
                addr: "/chord".into(),
                args,
            }),
        )
    };
    let five: Vec<OscType> = (1..=5).map(|n| OscType::Float(n as f32)).collect();
    let colour = OscType::Color(rosc::OscColor {
        red: 200,
        green: 100,
        blue: 50,
        alpha: 255,
    });
    for (source, packet) in [chord(T1, five), chord(T2, vec![colour])] {
        tap.record(OUT, MessageKind::Parameter, &packet, &mut |_| Some(source));
    }
    tap.publish(Instant::now() + PUBLISH_EVERY, false);
    let gather = reader.shared.latest();
    // The Output's sum: two lanes, one address, each mark with what its own message carried.
    let marks = of_all(&gather, Instant::now()).marks;
    assert_eq!(marks.len(), 2);
    let mut numbers: Vec<_> = marks.iter().map(|m| m.numbers).collect();
    numbers.sort_by_key(Numbers::is_colour);
    assert_eq!(numbers[0].as_slice(), [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(numbers[1].as_slice(), [200.0, 100.0, 50.0, 255.0]);
    assert!(numbers[1].is_colour() && !numbers[0].is_colour());
}

#[test]
fn raster_marks_of_folded_addresses_land_on_the_other_row() {
    let (mut gather, start) = fed();
    let raster = MeterKind::RasterScope;
    for n in 0..18 {
        send(
            &mut gather,
            raster,
            T1,
            MessageKind::Event,
            &format!("/a/{n:02}"),
            n as f32,
            // A slice apart, so each draws its own mark.
            ms(start, n * 20),
        );
    }
    let meter = of_track(&gather, T1, ms(start, 400));
    assert_eq!(meter.bands.len(), MAX_ADDRESSES);
    assert_eq!(meter.marks.len(), 18);
    let other_row = meter.bands.len();
    assert_eq!(
        meter.marks.iter().filter(|m| m.row == other_row).count(),
        2,
        "the last two addresses draw on the other row"
    );
    assert_eq!(meter.other.map(|o| o.count), Some(2));
}

/// `rows` addresses of one track, each sent `hz` times a second from `from` to `to` ms.
fn controls(
    gather: &mut Gather,
    track: TrackId,
    rows: u64,
    hz: u64,
    start: Instant,
    span: [u64; 2],
) {
    for frame in span[0] * hz / 1000..span[1] * hz / 1000 {
        for row in 0..rows {
            send(
                gather,
                MeterKind::RasterScope,
                track,
                MessageKind::Parameter,
                &format!("/{}/{row:02}", track.0),
                frame as f32,
                start + Duration::from_micros(frame * 1_000_000 / hz),
            );
        }
    }
}

/// How long ago the oldest mark of each row of `meter` was made, and the longest stretch of a row
/// without one.
fn reach(meter: &StripMeter, now: Instant) -> Vec<(Duration, Duration)> {
    let rows = meter.bands.len() + usize::from(meter.other.is_some());
    let of = |row| meter.marks.iter().filter(move |m| m.row == row);
    let gap = |row| {
        let times: Vec<Instant> = of(row).map(|m| m.at).chain([now]).collect();
        times
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .max()
            .unwrap()
    };
    (0..rows)
        .map(|row| (now - of(row).next().expect("a row has marks").at, gap(row)))
        .collect()
}

#[test]
fn a_track_of_many_busy_controls_keeps_every_mark_of_the_window_and_so_does_its_output() {
    // Twelve controls at 30 a second beside a track of one, as Main sums them.
    let (mut gather, start) = fed();
    controls(&mut gather, T1, 12, 30, start, [0, 5_000]);
    controls(&mut gather, T2, 1, 30, start, [0, 5_000]);
    let now = ms(start, 5_000);
    for (name, meter) in [
        ("track", of_track(&gather, T1, now)),
        ("output", of_all(&gather, now)),
    ] {
        for (row, (oldest, gap)) in reach(&meter, now).into_iter().enumerate() {
            assert!(
                oldest > RASTER_WINDOW - Duration::from_millis(40),
                "{name}, row {row}: the oldest mark is {oldest:?} old"
            );
            assert!(gap < ms(start, 40) - start, "{name}, row {row}: {gap:?}");
        }
    }
}

#[test]
fn a_lane_too_full_for_its_ring_keeps_coarser_marks_of_the_whole_window() {
    let (mut gather, start) = fed();
    // Over twice as many as the ring holds, while it fills and long after.
    for second in 0..6 {
        let span = [second * 1_000, (second + 1) * 1_000];
        controls(&mut gather, T1, 17, 60, start, span);
        let now = ms(start, span[1]);
        assert!(gather.lanes[0].ring.len() <= RING_CAP);
        let meter = of_track(&gather, T1, now);
        let whole = RASTER_WINDOW.min(now - start);
        for (row, (oldest, gap)) in reach(&meter, now).into_iter().enumerate() {
            let short = whole - oldest;
            assert!(
                short < Duration::from_millis(80) && gap < Duration::from_millis(130),
                "second {second}, row {row}: {short:?} short, a gap of {gap:?}"
            );
        }
        assert_eq!(
            meter.parameters,
            17 * 60 * (second + 1),
            "the count keeps all"
        );
    }
    assert!(gather.lanes[0].step > 1);
    // Fewer controls, and the marks are as fine as ever a few seconds later.
    controls(&mut gather, T1, 2, 60, start, [6_000, 16_000]);
    assert_eq!(gather.lanes[0].step, 1);
    let now = ms(start, 16_000);
    let marks = of_track(&gather, T1, now).marks;
    let first: Vec<&Mark> = marks.iter().filter(|m| m.row == 0).collect();
    let coarsest = first.windows(2).map(|pair| pair[1].at - pair[0].at).max();
    assert!(coarsest < Some(Duration::from_millis(33)), "{coarsest:?}");
}

/// The raster of one dense stream: `points` messages to one address at each tick, `hz` ticks a
/// second, for two seconds, all on one lane.
fn dense_stream(points: u64, hz: u64) -> (Gather, Instant) {
    let (mut gather, start) = fed();
    for tick in 0..(2 * hz) {
        for point in 0..points {
            send(
                &mut gather,
                MeterKind::RasterScope,
                T1,
                MessageKind::Parameter,
                "/particles/update",
                point as f32,
                // The packet's messages share an instant, as `MeterTap::record` stamps them.
                ms(start, tick * 1000 / hz),
            );
        }
    }
    (gather, start)
}

#[test]
fn a_dense_lane_spans_the_whole_window_at_64_points_and_25_and_60_hz() {
    for hz in [25, 60] {
        let (gather, start) = dense_stream(64, hz);
        let now = ms(start, 2_000);
        let lane = &gather.lanes[0];
        assert!(
            lane.ring.len() <= RASTER_SLOTS as usize + 1,
            "{hz} Hz: {} marks held",
            lane.ring.len()
        );
        let meter = of_track(&gather, T1, now);
        let oldest = now - meter.marks[0].at;
        assert!(
            oldest > RASTER_WINDOW - Duration::from_millis(100),
            "{hz} Hz: the oldest mark is {oldest:?} old: the left of the window isn't empty"
        );
        let marks_in_first_half = meter
            .marks
            .iter()
            .filter(|m| m.at < ms(start, 1_000))
            .count();
        assert!(marks_in_first_half > 10, "{hz} Hz: {marks_in_first_half}");
        assert_eq!(
            meter.parameters,
            64 * 2 * hz,
            "the count keeps every message"
        );
    }
}

#[test]
fn a_coalesced_ring_reads_as_the_newest_of_each_row_kind_and_slice_of_every_send() {
    // A pseudo-random stream over three addresses (the first sends events, the others
    // parameters: under the lane's cap of marks), 3,000 sends in two seconds.
    let (mut gather, start) = fed();
    let addresses = ["/a", "/b", "/c"];
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut times: Vec<u64> = (0..3_000).map(|_| next() % 1_999_000).collect();
    times.sort_unstable();
    let mut newest: std::collections::HashMap<(usize, bool, u32), (Instant, f32)> =
        std::collections::HashMap::new();
    for (n, micros) in times.into_iter().enumerate() {
        let at = start + Duration::from_micros(micros);
        let address = (next() % 3) as usize;
        let event = address == 0;
        let kind = if event {
            MessageKind::Event
        } else {
            MessageKind::Parameter
        };
        send(
            &mut gather,
            MeterKind::RasterScope,
            T1,
            kind,
            addresses[address],
            n as f32,
            at,
        );
        newest.insert((address, event, slice_of(at, start)), (at, n as f32));
    }
    let now = ms(start, 2_000);
    let meter = of_track(&gather, T1, now);
    let from = now - RASTER_WINDOW;
    let expected: std::collections::HashMap<_, _> = newest
        .into_iter()
        .filter(|(_, (at, _))| *at > from)
        .collect();
    let got: std::collections::HashMap<_, _> = meter
        .marks
        .iter()
        .map(|m| {
            let address = addresses
                .iter()
                .position(|a| *a == &*meter.bands[m.row].address)
                .unwrap();
            (
                (address, m.kind == MessageKind::Event, slice_of(m.at, start)),
                (m.at, m.numbers.as_slice()[0]),
            )
        })
        .collect();
    assert_eq!(got, expected);
}

#[test]
fn a_lane_holds_no_mark_older_than_the_window() {
    let (mut gather, start) = fed();
    for i in 0..400u64 {
        send(
            &mut gather,
            MeterKind::RasterScope,
            T1,
            MessageKind::Parameter,
            "/p",
            i as f32,
            ms(start, i * 20),
        );
    }
    let newest = ms(start, 399 * 20);
    assert!(
        gather.lanes[0]
            .ring
            .iter()
            .all(|mark| mark.micros() + WINDOW_MICROS > micros(newest, start))
    );
}

/// A strip over every lane, as an Output or Main reads.
fn of_all(gather: &Gather, now: Instant) -> StripMeter {
    gather.read(OUT, now, &Moved::default(), |_| true)
}

/// Five tracks to one Output, each sending to "/p" every `every` ms from `start`, for two
/// seconds: each lane holds a mark a slice, and together they hold more than a strip may keep
/// without thinning.
fn busy_output(every: u64) -> (Gather, Instant) {
    let (mut gather, start) = fed();
    let mut at = 0;
    let mut n = 0.0;
    while at < 2_000 {
        for track in [T1, T2, TrackId(3), TrackId(4), TrackId(5)] {
            send(
                &mut gather,
                MeterKind::RasterScope,
                track,
                MessageKind::Parameter,
                "/p",
                n,
                ms(start, at),
            );
            n += 1.0;
        }
        at += every;
    }
    (gather, start)
}

#[test]
fn a_dense_strip_is_thinned_not_cut_so_it_still_spans_the_whole_window() {
    let (gather, start) = busy_output(5);
    let now = ms(start, 2_000);
    // 5 lanes of about 128 marks, under the per-lane cap, over the strip's cap together.
    assert!(gather.lanes.iter().all(|l| l.ring.len() < RING_CAP));
    let raw: usize = gather.lanes.iter().map(|l| l.ring.len()).sum();
    assert!(raw > RASTER_CAP, "{raw} marks to thin");
    let meter = of_all(&gather, now);
    assert!(
        meter.marks.len() <= RASTER_SLOTS as usize + 1,
        "{}",
        meter.marks.len()
    );
    assert!(
        meter.marks.len() > RASTER_SLOTS as usize / 2,
        "{}",
        meter.marks.len()
    );
    let oldest = now - meter.marks[0].at;
    assert!(
        oldest > RASTER_WINDOW - Duration::from_millis(40),
        "the oldest mark is {oldest:?} old: the left of the window isn't empty"
    );
    assert!(
        meter.marks.windows(2).all(|pair| pair[0].at <= pair[1].at),
        "oldest first"
    );
    // The newest send is kept, with its value.
    let newest = meter.marks.last().unwrap();
    assert_eq!(newest.at, ms(start, 1_995));
    assert_eq!(
        newest.numbers.as_slice(),
        [1999.0],
        "the last of the five lanes' sends"
    );
    assert_eq!(meter.parameters, 2000, "the count keeps them all");
}

#[test]
fn thinning_keeps_each_row_and_kind_apart_and_a_strip_under_the_cap_exactly_as_it_was() {
    let (mut gather, start) = fed();
    // Six lanes, each an event row and a parameter row sent every 16 ms for 1.9 s: 240 marks a
    // lane, 1,400 together, over the strip's cap.
    for round in 0..120u64 {
        for lane in 1..=6 {
            for (kind, address) in [(MessageKind::Event, "/e"), (MessageKind::Parameter, "/p")] {
                send(
                    &mut gather,
                    MeterKind::RasterScope,
                    TrackId(lane),
                    kind,
                    address,
                    round as f32,
                    ms(start, round * 16),
                );
            }
        }
    }
    let now = ms(start, 1_920);
    let meter = of_all(&gather, now);
    assert!(meter.marks.len() <= 2 * (RASTER_SLOTS as usize + 1));
    assert!(
        meter.marks.len() > RASTER_SLOTS as usize,
        "{}",
        meter.marks.len()
    );
    let mut seen = std::collections::HashSet::new();
    for mark in &meter.marks {
        assert_eq!(
            mark.row == 0,
            mark.kind == MessageKind::Event,
            "the event row holds events, the parameter row parameters"
        );
        let slice = slice_of(mark.at, gather.epoch);
        assert!(
            seen.insert((mark.row, mark.kind == MessageKind::Event, slice)),
            "one mark of a row and kind in a slice"
        );
    }
    // Under the cap, every mark stays, as sent.
    let (mut few, start) = fed();
    for i in 0..100u64 {
        send(
            &mut few,
            MeterKind::RasterScope,
            T1,
            MessageKind::Event,
            "/e",
            1.0,
            ms(start, i * 16),
        );
    }
    assert_eq!(of_all(&few, ms(start, 1_700)).marks.len(), 100);
}

#[test]
fn thinning_slices_time_from_the_start_so_a_surviving_mark_survives_the_next_read() {
    let (gather, start) = busy_output(5);
    let first = of_all(&gather, ms(start, 2_000)).marks;
    let later = of_all(&gather, ms(start, 2_100)).marks;
    // Everything the second read still has in view that the first had too is the same mark.
    let from = ms(start, 2_100) - RASTER_WINDOW;
    let kept = |marks: &[Mark]| -> Vec<Instant> {
        marks.iter().map(|m| m.at).filter(|at| *at > from).collect()
    };
    assert_eq!(kept(&first), kept(&later), "no shimmer as the window moves");
}

#[test]
fn a_sum_maps_each_lane_s_addresses_onto_the_strip_s_rows_by_address() {
    let (mut gather, start) = fed();
    // Lane T1 meets /b first, then /a; lane T2 only /a. The strip's rows are /a, /b.
    send(
        &mut gather,
        MeterKind::RasterScope,
        T1,
        MessageKind::Event,
        "/b",
        0.0,
        ms(start, 10),
    );
    send(
        &mut gather,
        MeterKind::RasterScope,
        T1,
        MessageKind::Event,
        "/a",
        0.0,
        ms(start, 20),
    );
    send(
        &mut gather,
        MeterKind::RasterScope,
        T2,
        MessageKind::Event,
        "/a",
        0.0,
        ms(start, 30),
    );
    let meter = of_all(&gather, ms(start, 100));
    let rows: Vec<_> = meter.bands.iter().map(|b| b.address.to_string()).collect();
    assert_eq!(rows, ["/a", "/b"]);
    let marked: Vec<usize> = meter.marks.iter().map(|m| m.row).collect();
    assert_eq!(marked, [1, 0, 0], "/b, /a, /a");
}

#[test]
fn only_the_kind_in_use_gathers_its_tables() {
    let (mut gather, start) = fed();
    send(
        &mut gather,
        MeterKind::PeakFlow,
        T1,
        MessageKind::Event,
        "/a",
        1.0,
        ms(start, 1),
    );
    assert!(gather.lanes[0].addresses.is_empty() && gather.lanes[0].ring.is_empty());
    send(
        &mut gather,
        MeterKind::AddressBands,
        T1,
        MessageKind::Event,
        "/a",
        1.0,
        ms(start, 2),
    );
    assert_eq!(gather.lanes[0].addresses.len(), 1);
    assert!(gather.lanes[0].ring.is_empty(), "bands keep no raster ring");
    send(
        &mut gather,
        MeterKind::RasterScope,
        T1,
        MessageKind::Event,
        "/a",
        1.0,
        ms(start, 3),
    );
    assert_eq!(gather.lanes[0].ring.len(), 1);
}

#[test]
fn changing_kind_starts_the_tables_afresh_but_keeps_the_counts() {
    let (mut gather, start) = fed();
    let bands = MeterKind::AddressBands;
    send(
        &mut gather,
        bands,
        T1,
        MessageKind::Event,
        "/a",
        1.0,
        ms(start, 1),
    );
    send(
        &mut gather,
        bands,
        T1,
        MessageKind::Event,
        "/a",
        1.0,
        ms(start, 2),
    );
    send(
        &mut gather,
        MeterKind::RasterScope,
        T1,
        MessageKind::Event,
        "/b",
        1.0,
        ms(start, 3),
    );
    let meter = of_track(&gather, T1, ms(start, 10));
    assert_eq!(meter.events, 3);
    let rows: Vec<_> = meter
        .bands
        .iter()
        .map(|b| (b.address.to_string(), b.count))
        .collect();
    assert_eq!(rows, [("/b".to_owned(), 1)], "/a belonged to the old kind");
}

/// Focus on a track: its lanes keep a table under Peak and flow, the others do not.
fn focus_on(tracks: &[TrackId]) -> Focus {
    Focus {
        output: None,
        tracks: tracks.to_vec(),
    }
}

#[test]
fn a_focused_strip_keeps_an_address_table_under_peak_and_flow_and_the_others_do_not() {
    let (mut gather, start) = fed();
    let flow = MeterKind::PeakFlow;
    gather.set_focus(&focus_on(&[T1]));
    for (track, address, at) in [(T1, "/b", 1), (T1, "/a", 2), (T2, "/c", 3), (T1, "/a", 4)] {
        send(
            &mut gather,
            flow,
            track,
            MessageKind::Parameter,
            address,
            0.5,
            ms(start, at),
        );
    }
    let one = of_track(&gather, T1, ms(start, 10));
    let names: Vec<_> = one
        .bands
        .iter()
        .map(|b| (b.address.to_string(), b.count))
        .collect();
    assert_eq!(
        names,
        [("/a".to_owned(), 2), ("/b".to_owned(), 1)],
        "sorted by address"
    );
    assert_eq!(one.parameters, 3, "the counts are as ever");
    let two = of_track(&gather, T2, ms(start, 10));
    assert!(
        two.bands.is_empty() && two.other.is_none(),
        "T2 is not the open popup's strip"
    );
    assert_eq!(two.parameters, 1);
    assert!(one.marks.is_empty(), "no ring: that is Raster's");
}

#[test]
fn a_focused_group_or_output_keeps_the_table_of_what_it_sums() {
    let (mut gather, start) = fed();
    let flow = MeterKind::PeakFlow;
    send(
        &mut gather,
        flow,
        T1,
        MessageKind::Event,
        "/x",
        0.0,
        ms(start, 1),
    );
    send(
        &mut gather,
        flow,
        T2,
        MessageKind::Event,
        "/x",
        0.0,
        ms(start, 2),
    );
    // A group over both tracks.
    gather.set_focus(&focus_on(&[T1, T2]));
    send(
        &mut gather,
        flow,
        T1,
        MessageKind::Event,
        "/x",
        0.0,
        ms(start, 3),
    );
    send(
        &mut gather,
        flow,
        T2,
        MessageKind::Event,
        "/y",
        0.0,
        ms(start, 4),
    );
    let group = of_all(&gather, ms(start, 10));
    let names: Vec<_> = group
        .bands
        .iter()
        .map(|b| (b.address.to_string(), b.count))
        .collect();
    assert_eq!(names, [("/x".to_owned(), 1), ("/y".to_owned(), 1)]);
    // An Output: every lane that sends to it, whichever track.
    gather.set_focus(&Focus {
        output: Some(OUT),
        tracks: Vec::new(),
    });
    send(
        &mut gather,
        flow,
        T2,
        MessageKind::Event,
        "/z",
        0.0,
        ms(start, 5),
    );
    let output = gather.read(OUT, ms(start, 10), &Moved::default(), |lane| {
        lane.output == OUT
    });
    assert_eq!(output.bands.len(), 1);
    assert_eq!(&*output.bands[0].address, "/z");
}

#[test]
fn setting_the_focus_starts_the_tables_afresh_and_clearing_it_stops_keeping_them() {
    let (mut gather, start) = fed();
    let flow = MeterKind::PeakFlow;
    gather.set_focus(&focus_on(&[T1]));
    send(
        &mut gather,
        flow,
        T1,
        MessageKind::Parameter,
        "/a",
        1.0,
        ms(start, 1),
    );
    assert_eq!(of_track(&gather, T1, ms(start, 5)).bands.len(), 1);
    // The same strip again (a popup reopened): what was kept is gone.
    gather.set_focus(&focus_on(&[T1]));
    assert!(of_track(&gather, T1, ms(start, 5)).bands.is_empty());
    send(
        &mut gather,
        flow,
        T1,
        MessageKind::Parameter,
        "/b",
        1.0,
        ms(start, 6),
    );
    assert_eq!(of_track(&gather, T1, ms(start, 7)).bands.len(), 1);
    // Closed: the table goes and nothing new is kept; the counts keep going.
    gather.set_focus(&Focus::default());
    send(
        &mut gather,
        flow,
        T1,
        MessageKind::Parameter,
        "/c",
        1.0,
        ms(start, 8),
    );
    let closed = of_track(&gather, T1, ms(start, 9));
    assert!(closed.bands.is_empty() && closed.other.is_none());
    assert_eq!(closed.parameters, 3);
}

#[test]
fn a_focused_strip_keeps_sixteen_addresses_and_folds_the_rest_as_the_bands_do() {
    let (mut gather, start) = fed();
    gather.set_focus(&focus_on(&[T1]));
    for n in 0..20 {
        send(
            &mut gather,
            MeterKind::PeakFlow,
            T1,
            MessageKind::Parameter,
            &format!("/a/{n:02}"),
            0.0,
            ms(start, n),
        );
    }
    let meter = of_track(&gather, T1, ms(start, 50));
    assert_eq!(meter.bands.len(), MAX_ADDRESSES);
    assert_eq!(meter.other.expect("four fold").count, 4);
}

#[test]
fn a_strip_says_how_many_of_its_recent_sends_were_events() {
    let (mut gather, start) = fed();
    for (kind, at) in [
        (MessageKind::Event, 1),
        (MessageKind::Parameter, 2),
        (MessageKind::Parameter, 3),
        (MessageKind::Event, 4),
        (MessageKind::Parameter, 5),
    ] {
        send(
            &mut gather,
            MeterKind::PeakFlow,
            T1,
            kind,
            "/a",
            0.0,
            ms(start, at),
        );
    }
    let meter = of_track(&gather, T1, ms(start, 10));
    assert_eq!((meter.recent, meter.recent_events), (5, 2));
    let old = of_track(&gather, T1, ms(start, 3_000));
    assert_eq!((old.recent, old.recent_events), (0, 0), "and it ages out");
}

#[test]
fn the_focus_of_a_strip_is_the_lanes_that_strip_sums() {
    use crate::model::{Route, Track};
    let mut project = Project::default();
    let group = Track::new_group(TrackId(10), "G", 0);
    let mut one = Track::new(T1, "One", 0);
    one.group = Some(TrackId(10));
    one.route = Route::Group;
    project.tracks = vec![group, one, Track::new(T2, "Two", 0)];
    project.outputs = vec![Track::new_output(OUT, "A", "127.0.0.1", 9001)];
    project.validate().unwrap();
    assert_eq!(Focus::of(&project, T2), focus_on(&[T2]));
    assert_eq!(Focus::of(&project, TrackId(10)), focus_on(&[T1]));
    assert_eq!(
        Focus::of(&project, OUT),
        Focus {
            output: Some(OUT),
            tracks: Vec::new()
        }
    );
    assert_eq!(Focus::of(&project, TrackId(999)), Focus::default());
}

#[test]
fn a_popup_under_a_kind_that_keeps_tables_leaves_every_strip_as_it_was() {
    for kind in [MeterKind::AddressBands, MeterKind::RasterScope] {
        let (mut gather, start) = fed();
        let hit = |gather: &mut Gather, track, address: &str, at| {
            let at = ms(start, at);
            send(gather, kind, track, MessageKind::Event, address, 0.5, at);
        };
        for n in 0..20 {
            // More than sixteen on T1, so that "other" is there to lose too.
            hit(&mut gather, T1, &format!("/one/{n:02}"), n);
            hit(&mut gather, T2, "/two", n * 20);
        }
        let strips = |gather: &Gather| [T1, T2].map(|t| of_track(gather, t, ms(start, 500)));
        let before = strips(&gather);
        assert!(before[0].other.is_some() && before[1].bands.len() == 1);
        assert_eq!(before[1].marks.is_empty(), kind == MeterKind::AddressBands);
        // Opened on T1, named again as an edit to the project does, moved to T2, and closed.
        for focus in [&[T1][..], &[T1], &[T2], &[]] {
            gather.set_focus(&focus_on(focus));
            assert_eq!(strips(&gather), before, "{kind:?}, {focus:?}");
        }
        // What comes next adds to it.
        gather.set_focus(&focus_on(&[T1]));
        hit(&mut gather, T2, "/two", 499);
        let after = strips(&gather);
        assert_eq!(after[0], before[0]);
        assert_eq!(after[1].bands[0].count, before[1].bands[0].count + 1);
        // Another kind starts afresh, popup or no popup.
        let at = ms(start, 499);
        let flow = MeterKind::PeakFlow;
        send(&mut gather, flow, T1, MessageKind::Event, "/new", 0.5, at);
        let [one, two] = strips(&gather);
        assert_eq!((one.bands.len(), one.bands[0].count), (1, 1), "the popup's");
        assert!(one.other.is_none() && one.marks.is_empty());
        assert!(two.bands.is_empty() && two.marks.is_empty());
        // And so does the way back.
        hit(&mut gather, T1, "/back", 499);
        let [one, _] = strips(&gather);
        assert_eq!((one.bands.len(), &*one.bands[0].address), (1, "/back"));
    }
}

#[test]
fn the_reader_names_a_focus_and_the_scheduler_takes_it_on_its_next_message() {
    let (mut tap, reader) = channel();
    let mut track_of = |_: usize| Some(by(T1));
    let strip = |reader: &MeterReader| {
        reader
            .shared
            .latest()
            .read(T1, Instant::now(), &Moved::default(), |lane| {
                lane.track == Some(T1)
            })
    };
    let packet = message("/a", 1.0);
    tap.record(OUT, MessageKind::Parameter, &packet, &mut track_of);
    reader.set_focus(focus_on(&[T1]));
    // Nothing is kept until the scheduler's next record picks the focus up.
    tap.record(OUT, MessageKind::Parameter, &packet, &mut track_of);
    tap.publish(tap.published + PUBLISH_EVERY * 2, false);
    let meter = strip(&reader);
    assert_eq!(meter.parameters, 2);
    assert_eq!(
        meter.bands.len(),
        1,
        "the table holds what came after the focus"
    );
    assert_eq!(meter.bands[0].count, 1);
    // Setting it again starts afresh, even for the same strip.
    reader.set_focus(focus_on(&[T1]));
    tap.record(
        OUT,
        MessageKind::Parameter,
        &message("/b", 1.0),
        &mut track_of,
    );
    tap.publish(tap.published + PUBLISH_EVERY * 2, false);
    let names: Vec<_> = strip(&reader)
        .bands
        .iter()
        .map(|b| b.address.to_string())
        .collect();
    assert_eq!(names, ["/b"]);
}

#[test]
fn lanes_are_bounded_and_the_quietest_makes_room() {
    let (mut gather, start) = fed();
    for n in 0..(LANE_CAP as u64 + 10) {
        send(
            &mut gather,
            MeterKind::PeakFlow,
            TrackId(n + 1),
            MessageKind::Event,
            "/a",
            0.0,
            ms(start, n),
        );
    }
    assert_eq!(gather.lanes.len(), LANE_CAP);
    // The newest are kept; track 1 sent first and went.
    assert!(gather.lanes.iter().all(|l| l.track != Some(TrackId(1))));
}

#[test]
fn rate_counts_the_last_second_by_bucket() {
    let mut rate = Rate::default();
    for id in [0, 1, 1, 5] {
        rate.record(id);
    }
    assert_eq!(rate.count(5), 4);
    assert_eq!(
        rate.count(9),
        4,
        "bucket 0 is still inside the second ending at 9"
    );
    assert_eq!(rate.count(10), 3, "bucket 0 has left");
    assert_eq!(rate.count(11), 1, "so have both sends in bucket 1");
    assert_eq!(rate.count(15), 0);
    // A long gap clears the old buckets rather than leaving them to alias.
    rate.record(1_000);
    assert_eq!(rate.count(1_000), 1);
    assert_eq!(rate.count(1_005), 1);
}

fn message(address: &str, value: f32) -> OscPacket {
    OscPacket::Message(OscMessage {
        addr: address.into(),
        args: vec![OscType::Float(value)],
    })
}

fn project() -> Project {
    Project {
        outputs: vec![crate::model::Track::new_output(
            OUT,
            "Out",
            "127.0.0.1",
            9000,
        )],
        ..Project::default()
    }
}

#[test]
fn the_tap_summarises_each_message_unpacked_with_its_track_and_kind() {
    let (mut tap, reader) = channel();
    let bundle = OscPacket::Bundle(rosc::OscBundle {
        timetag: (0, 1).into(),
        content: vec![message("/a", 1.0), message("/b", 2.0)],
    });
    let mut tracks = |n: usize| Some(by(TrackId(n as u64 + 1)));
    tap.record(OUT, MessageKind::Parameter, &bundle, &mut tracks);
    tap.record(OUT, MessageKind::Event, &message("/hit", 1.0), &mut |_| {
        Some(by(T1))
    });
    tap.publish(Instant::now() + PUBLISH_EVERY, false);
    let gather = reader.shared.latest();
    let lane = |track: u64| {
        gather
            .lanes
            .iter()
            .find(|l| l.track == Some(TrackId(track)))
            .map(|l| (l.events, l.parameters))
    };
    assert_eq!(
        lane(1),
        Some((1, 1)),
        "track 1: a parameter from the bundle, and the hit"
    );
    assert_eq!(lane(2), Some((0, 1)));
}

#[test]
fn publishing_waits_for_a_reader_and_loses_nothing() {
    let (mut tap, reader) = channel();
    let now = Instant::now() + PUBLISH_EVERY;
    tap.record(OUT, MessageKind::Event, &message("/a", 1.0), &mut |_| {
        Some(by(T1))
    });
    {
        let _reading = reader.shared.latest.lock().unwrap();
        tap.publish(now, false);
        assert!(tap.dirty, "the reader held the lock: try again later");
    }
    tap.record(OUT, MessageKind::Event, &message("/a", 2.0), &mut |_| {
        Some(by(T1))
    });
    assert!(
        reader.shared.latest().lanes.is_empty(),
        "nothing published yet"
    );
    tap.publish(now, false);
    let meters = reader.read(&project(), &Moved::default(), Instant::now());
    assert_eq!(
        meters.strip(T1).map(|m| m.events),
        None,
        "T1 is no track of this project"
    );
    assert_eq!(
        reader.shared.latest().lanes[0].events,
        2,
        "both sends arrived"
    );
}

#[test]
fn publishing_is_rate_limited_and_idle_publishes_nothing() {
    let (mut tap, reader) = channel();
    let first = tap.published;
    tap.publish(first + Duration::from_secs(1), false);
    assert!(
        reader.shared.latest().lanes.is_empty(),
        "idle: nothing to publish"
    );
    tap.record(OUT, MessageKind::Event, &message("/a", 1.0), &mut |_| {
        Some(by(T1))
    });
    tap.publish(first + PUBLISH_EVERY / 2, false);
    assert!(reader.shared.latest().lanes.is_empty(), "too soon");
    tap.publish(first + PUBLISH_EVERY, false);
    assert_eq!(reader.shared.latest().lanes.len(), 1);
}

#[test]
fn the_reader_names_a_kind_and_the_scheduler_follows_it() {
    let (mut tap, reader) = channel();
    assert_eq!(reader.kind(), MeterKind::PeakFlow, "the default");
    tap.record(OUT, MessageKind::Event, &message("/a", 1.0), &mut |_| {
        Some(by(T1))
    });
    assert!(tap.local.lanes[0].addresses.is_empty());
    reader.set_kind(MeterKind::AddressBands);
    tap.record(OUT, MessageKind::Event, &message("/a", 1.0), &mut |_| {
        Some(by(T1))
    });
    assert_eq!(tap.local.lanes[0].addresses.len(), 1);
}

#[test]
fn drops_are_counted_on_the_lane_that_would_have_sent_and_sum_into_groups_and_outputs() {
    let (mut gather, start) = fed();
    let other_out = TrackId(202);
    send(
        &mut gather,
        MeterKind::PeakFlow,
        T1,
        MessageKind::Event,
        "/a",
        1.0,
        ms(start, 1),
    );
    gather.record_dropped(OUT, Some(T1), 2, ms(start, 5));
    gather.record_dropped(OUT, Some(T1), 1, ms(start, 9));
    gather.record_dropped(other_out, Some(T2), 4, ms(start, 7));
    let now = ms(start, 20);
    let one = of_track(&gather, T1, now);
    assert_eq!((one.dropped, one.last_dropped), (3, Some(ms(start, 9))));
    assert_eq!(one.last_send, Some(ms(start, 1)), "drops are not sends");
    assert_eq!(one.events, 1);
    let two = of_track(&gather, T2, now);
    assert_eq!(two.dropped, 4);
    assert_eq!(two.last_send, None, "a lane that only dropped never sent");
    assert_eq!((two.events, two.parameters), (0, 0));
    let group = gather.read(TrackId(9), now, &Moved::default(), |l| {
        l.track == Some(T1) || l.track == Some(T2)
    });
    assert_eq!(group.dropped, 7);
    let output = gather.read(other_out, now, &Moved::default(), |l| l.output == other_out);
    assert_eq!(output.dropped, 4);
    let quiet = gather.read(TrackId(5), now, &Moved::default(), |l| {
        l.track == Some(TrackId(5))
    });
    assert_eq!((quiet.dropped, quiet.last_dropped), (0, None));
}

#[test]
fn the_reader_lists_a_strip_that_only_dropped_and_publishes_drops_without_a_send() {
    let (mut tap, reader) = channel();
    let mut project = project();
    project
        .tracks
        .push(crate::model::Track::new(T1, "Track", 0));
    assert!(
        reader
            .read(&project, &Moved::default(), Instant::now())
            .strips
            .is_empty()
    );
    tap.record_dropped(OUT, Some(T1), 3);
    tap.publish(Instant::now() + PUBLISH_EVERY, false);
    let meters = reader.read(&project, &Moved::default(), Instant::now());
    let strip = meters.strip(T1).expect("the track that dropped is listed");
    assert_eq!((strip.dropped, strip.last_send), (3, None));
    let output = meters
        .strip(OUT)
        .expect("so is the output they were bound for");
    assert_eq!(output.dropped, 3);
}

#[test]
fn a_publish_waits_while_a_send_is_about_to_fall_due_but_not_for_ever() {
    let (mut tap, reader) = channel();
    let first = tap.published;
    tap.record(OUT, MessageKind::Event, &message("/a", 1.0), &mut |_| {
        Some(by(T1))
    });
    tap.publish(first + PUBLISH_EVERY, true);
    assert!(tap.dirty, "a send is due: the copy waits");
    assert!(reader.shared.latest().lanes.is_empty());
    tap.publish(first + PUBLISH_EVERY * 4, true);
    assert!(tap.dirty, "still inside the bound");
    tap.publish(first + PUBLISH_AT_MOST_STALE, true);
    assert!(!tap.dirty, "a stream never quiet is published all the same");
    assert_eq!(reader.shared.latest().lanes.len(), 1);
    tap.record(OUT, MessageKind::Event, &message("/a", 1.0), &mut |_| {
        Some(by(T1))
    });
    tap.publish(first + PUBLISH_AT_MOST_STALE + PUBLISH_EVERY, false);
    assert_eq!(
        reader.shared.latest().lanes[0].events,
        2,
        "a quiet pass publishes at once"
    );
}

#[test]
fn a_publish_updates_the_copy_in_place_and_copies_only_the_lanes_that_changed() {
    let (mut tap, reader) = channel();
    reader.set_kind(MeterKind::RasterScope);
    let mut at = tap.published;
    let send = |tap: &mut MeterTap, track: TrackId, at: Instant| {
        tap.local.record(
            MeterKind::RasterScope,
            OUT,
            Some(track),
            MessageKind::Event,
            by(track),
            "/a",
            &[OscType::Float(1.0)],
            at,
        );
        tap.dirty = true;
    };
    at += PUBLISH_EVERY;
    for track in [T1, T2] {
        send(&mut tap, track, at);
    }
    tap.publish(at, false);
    let first = reader.shared.latest();
    let (copy, ring_of_t2) = (
        Arc::as_ptr(&first),
        first.lanes[1].ring.as_slices().0.as_ptr(),
    );
    drop(first);
    at += PUBLISH_EVERY;
    send(&mut tap, T1, at);
    tap.publish(at, false);
    let second = reader.shared.latest();
    assert_eq!(
        Arc::as_ptr(&second),
        copy,
        "no reader held it: updated in place"
    );
    assert_eq!(second.lanes[0].events, 2, "the busy lane is current");
    assert_eq!(
        second.lanes[1].ring.as_slices().0.as_ptr(),
        ring_of_t2,
        "the quiet lane was left alone"
    );
    assert_eq!(second.lanes[1].stamp, tap.local.lanes[1].stamp);
}

#[test]
fn a_reader_keeps_the_copy_it_took_and_the_next_publish_makes_another() {
    let (mut tap, reader) = channel();
    let mut at = tap.published + PUBLISH_EVERY;
    tap.record(OUT, MessageKind::Event, &message("/a", 1.0), &mut |_| {
        Some(by(T1))
    });
    tap.publish(at, false);
    let held = reader.shared.latest();
    tap.record(OUT, MessageKind::Event, &message("/a", 1.0), &mut |_| {
        Some(by(T1))
    });
    at += PUBLISH_EVERY;
    tap.publish(at, false);
    assert_eq!(held.lanes[0].events, 1, "what a reader holds never changes");
    let latest = reader.shared.latest();
    assert_eq!(latest.lanes[0].events, 2);
    assert!(!Arc::ptr_eq(&held, &latest));
}

/// What a reader sees after any run of sends, drops, kind changes and lane evictions equals what
/// the scheduler holds, whichever lanes the incremental copy skipped.
#[test]
fn the_incremental_copy_always_equals_the_working_copy() {
    let (mut tap, reader) = channel();
    let mut at = tap.published;
    let kinds = [
        MeterKind::RasterScope,
        MeterKind::AddressBands,
        MeterKind::PeakFlow,
    ];
    let mut seed = 7u64;
    let mut next = move |bound: u64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) % bound
    };
    for round in 0..400u64 {
        at += PUBLISH_EVERY;
        if round % 97 == 96 {
            reader.set_kind(kinds[next(3) as usize]);
        }
        for _ in 0..next(6) {
            // Mostly a few tracks; now and then a flood of new ones to evict lanes.
            let track = if round % 50 == 49 {
                TrackId(100 + next(400))
            } else {
                TrackId(1 + next(5))
            };
            if next(5) == 0 {
                tap.record_dropped(OUT, Some(track), 1);
            } else {
                tap.record(
                    OUT,
                    MessageKind::Parameter,
                    &message(&format!("/p/{}", next(20)), 0.5),
                    &mut |_| Some(by(track)),
                );
            }
        }
        tap.publish(at, false);
        let (shared, local) = (reader.shared.latest(), &tap.local);
        if tap.dirty {
            continue;
        }
        assert_eq!(shared.kind, local.kind);
        assert_eq!(shared.lanes.len(), local.lanes.len(), "round {round}");
        for (a, b) in shared.lanes.iter().zip(&local.lanes) {
            assert_eq!((a.output, a.track), (b.output, b.track), "round {round}");
            assert_eq!(
                (a.events, a.parameters, a.dropped),
                (b.events, b.parameters, b.dropped)
            );
            assert_eq!(a.last_send, b.last_send);
            assert_eq!(a.addresses.len(), b.addresses.len());
            assert_eq!(a.other.is_some(), b.other.is_some());
            assert_eq!(a.ring, b.ring);
        }
    }
}

#[test]
fn a_strip_says_how_many_of_its_sends_went_in_the_last_second_whatever_the_kind() {
    for kind in [
        MeterKind::PeakFlow,
        MeterKind::AddressBands,
        MeterKind::RasterScope,
    ] {
        let (mut gather, start) = fed();
        // Track 1 sent 100 long ago and 3 just now; track 2 sent 2 just now.
        for n in 0..100 {
            send(
                &mut gather,
                kind,
                T1,
                MessageKind::Event,
                "/a",
                1.0,
                ms(start, n),
            );
        }
        let now = ms(start, 20_000);
        for n in 0..3 {
            send(
                &mut gather,
                kind,
                T1,
                MessageKind::Event,
                "/a",
                1.0,
                ms(now, n),
            );
        }
        for n in 0..2 {
            send(
                &mut gather,
                kind,
                T2,
                MessageKind::Parameter,
                "/b",
                1.0,
                ms(now, n),
            );
        }
        let one = of_track(&gather, T1, ms(now, 50));
        assert_eq!(one.events, 103, "{kind:?}");
        assert_eq!(one.recent, 3, "{kind:?}: the 100 are history");
        assert_eq!(
            of_all(&gather, ms(now, 50)).recent,
            5,
            "{kind:?}: sums over lanes"
        );
        assert_eq!(
            of_track(&gather, T1, ms(now, 3_000)).recent,
            0,
            "{kind:?}: and ages out"
        );
    }
}

/// A probe, not a check: what one `publish` costs the scheduler thread under Raster with `lanes`
/// lanes each holding a full ring and 16 addresses, `busy` of them sending between publishes.
/// Run it in release, alone: `cargo test -p qtable-engine --release --lib meter::tests::probe --
/// --ignored --nocapture`. Prints the median, 99th percentile and worst of 2000 publishes.
#[test]
#[ignore = "a measurement, run by hand in release"]
fn probe_publish_cost_under_raster() {
    for (lanes, busy) in [(30usize, 30usize), (30, 5), (256, 256), (256, 10)] {
        let (mut tap, _reader) = channel();
        _reader.set_kind(MeterKind::RasterScope);
        let start = tap.published;
        let mut at = start;
        let addresses: Vec<String> = (0..16).map(|n| format!("/lane/{n:02}")).collect();
        let packets: Vec<OscPacket> = addresses.iter().map(|a| message(a, 0.5)).collect();
        let lane_of = |lane: usize| Some(TrackId(1000 + lane as u64));
        // Fill every ring: more than RING_CAP sends per lane, inside the window.
        for round in 0..RING_CAP + 16 {
            at = start + Duration::from_micros(round as u64 * 3);
            for lane in 0..lanes {
                let packet = &packets[round % packets.len()];
                tap.local.record(
                    MeterKind::RasterScope,
                    OUT,
                    lane_of(lane),
                    MessageKind::Parameter,
                    by(lane_of(lane).unwrap()),
                    match packet {
                        OscPacket::Message(m) => &m.addr,
                        _ => unreachable!(),
                    },
                    &[OscType::Float(0.5)],
                    at,
                );
            }
        }
        tap.dirty = true;
        let mut costs = Vec::with_capacity(2000);
        for round in 0..2000usize {
            at += PUBLISH_EVERY;
            for lane in 0..busy {
                tap.local.record(
                    MeterKind::RasterScope,
                    OUT,
                    lane_of(lane),
                    MessageKind::Parameter,
                    by(lane_of(lane).unwrap()),
                    &addresses[round % 16],
                    &[OscType::Float(0.5)],
                    at,
                );
            }
            tap.dirty = true;
            let before = Instant::now();
            tap.publish(at, false);
            costs.push(before.elapsed());
        }
        costs.sort();
        println!(
            "lanes {lanes:3} busy {busy:3}: median {:?}  p99 {:?}  worst {:?}",
            costs[costs.len() / 2],
            costs[costs.len() * 99 / 100],
            costs[costs.len() - 1],
        );
    }
}

/// A probe, not a check: what a popup's focus costs under Peak and flow. Per message recorded
/// (30 lanes sending 16 addresses each, no focus, a focus on one sending lane, a focus on
/// none that sends) and per publish with 30 busy lanes. Run in release, alone:
/// `cargo test -p qtable-engine --release --lib meter::tests::probe_focus -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, run by hand in release"]
fn probe_focus_cost_under_peak_and_flow() {
    let addresses: Vec<String> = (0..16).map(|n| format!("/lane/{n:02}")).collect();
    let args = [OscType::Float(0.5), OscType::Int(3)];
    for (label, focus) in [
        ("no focus", Focus::default()),
        ("focus on one sending lane", focus_on(&[TrackId(1000)])),
        ("focus on a lane that never sends", focus_on(&[TrackId(5)])),
    ] {
        let (mut tap, _reader) = channel();
        tap.local.set_focus(&focus);
        let start = tap.published;
        let mut at = start;
        let rounds = 20_000usize;
        let lanes = 30usize;
        // Warm: every lane has its addresses.
        for round in 0..64 {
            for lane in 0..lanes {
                tap.local.record(
                    MeterKind::PeakFlow,
                    OUT,
                    Some(TrackId(1000 + lane as u64)),
                    MessageKind::Parameter,
                    by(TrackId(1000 + lane as u64)),
                    &addresses[round % 16],
                    &args,
                    at,
                );
            }
        }
        let before = Instant::now();
        for round in 0..rounds {
            at += Duration::from_micros(10);
            for lane in 0..lanes {
                tap.local.record(
                    MeterKind::PeakFlow,
                    OUT,
                    Some(TrackId(1000 + lane as u64)),
                    MessageKind::Parameter,
                    by(TrackId(1000 + lane as u64)),
                    &addresses[round % 16],
                    &args,
                    at,
                );
            }
        }
        let per_message = before.elapsed().as_nanos() as f64 / (rounds * lanes) as f64;
        let mut costs = Vec::with_capacity(2000);
        for round in 0..2000usize {
            at += PUBLISH_EVERY;
            for lane in 0..lanes {
                tap.local.record(
                    MeterKind::PeakFlow,
                    OUT,
                    Some(TrackId(1000 + lane as u64)),
                    MessageKind::Parameter,
                    by(TrackId(1000 + lane as u64)),
                    &addresses[round % 16],
                    &args,
                    at,
                );
            }
            tap.dirty = true;
            let before = Instant::now();
            tap.publish(at, false);
            costs.push(before.elapsed());
        }
        costs.sort();
        println!(
            "{label:34}: {per_message:6.1} ns a message; publish median {:?} p99 {:?} worst {:?}",
            costs[costs.len() / 2],
            costs[costs.len() * 99 / 100],
            costs[costs.len() - 1],
        );
    }
}

/// Feed `address` from `source` on `track`, as a clip event, at `at` ms.
fn send_from(
    gather: &mut Gather,
    track: TrackId,
    source: Source,
    address: &str,
    start: Instant,
    at: u64,
) {
    gather.record(
        MeterKind::AddressBands,
        OUT,
        Some(track),
        MessageKind::Event,
        source,
        address,
        &[OscType::Float(1.0)],
        ms(start, at),
    );
}

#[test]
fn a_band_names_the_source_of_its_latest_message() {
    let (mut gather, start) = fed();
    let (first, second) = (
        Source::clip(T1, ClipId(1), 0),
        Source::clip(T1, ClipId(2), 3),
    );
    send_from(&mut gather, T1, first, "/a", start, 0);
    let band = |gather: &Gather| {
        of_track(gather, T1, ms(start, 100))
            .bands
            .into_iter()
            .next()
            .unwrap()
    };
    assert_eq!(band(&gather).source, first);
    send_from(&mut gather, T1, second, "/a", start, 5);
    assert_eq!(
        band(&gather).source,
        second,
        "two sources on one address: the latest shows"
    );
    send_from(&mut gather, T1, first, "/a", start, 9);
    assert_eq!(band(&gather).source, first, "and it follows them back");
}

#[test]
fn a_sum_over_lanes_shows_the_source_of_the_latest_send_whichever_lane_is_read_first() {
    for later_is_second_lane in [true, false] {
        let (mut gather, start) = fed();
        let (one, two) = (by(T1), by(T2));
        let (first, second) = if later_is_second_lane {
            ((T1, one, 0), (T2, two, 5))
        } else {
            ((T2, two, 0), (T1, one, 5))
        };
        for (track, source, at) in [first, second] {
            send_from(&mut gather, track, source, "/shared", start, at);
        }
        let strip = gather.read(TrackId(100), ms(start, 100), &Moved::default(), |_| true);
        assert_eq!(strip.bands.len(), 1);
        assert_eq!(strip.bands[0].count, 2);
        assert_eq!(
            strip.bands[0].source, second.1,
            "the later send's source, not the first lane's"
        );
    }
}

#[test]
fn the_folded_other_band_names_the_source_of_its_latest_fold() {
    let (mut gather, start) = fed();
    for n in 0..MAX_ADDRESSES as u64 {
        send_from(&mut gather, T1, by(T1), &format!("/kept/{n:02}"), start, n);
    }
    let (early, late) = (
        Source::clip(T1, ClipId(8), 1),
        Source::clip(T1, ClipId(9), 2),
    );
    send_from(&mut gather, T1, early, "/over/a", start, 40);
    send_from(&mut gather, T1, late, "/over/b", start, 41);
    let meter = of_track(&gather, T1, ms(start, 100));
    let other = meter.other.expect("past sixteen the rest folds");
    assert_eq!(other.count, 2);
    assert_eq!(other.source, late);
    assert!(meter.bands.iter().all(|band| band.source == by(T1)));
}

#[test]
fn the_tap_files_a_message_with_no_source_under_the_outputs_own() {
    let (mut tap, reader) = channel();
    reader.set_kind(MeterKind::AddressBands);
    tap.record(OUT, MessageKind::Event, &message("/lone", 1.0), &mut |_| {
        None
    });
    tap.publish(Instant::now() + PUBLISH_EVERY * 2, false);
    let gather = reader.shared.latest();
    let lane = gather
        .lanes
        .iter()
        .find(|l| l.track.is_none())
        .expect("a lane for sends of no track");
    assert_eq!(lane.output, OUT);
    assert_eq!(lane.addresses.len(), 1);
    assert!(
        lane.addresses
            .iter()
            .all(|slot| slot.source == Source::Output(OUT)),
        "no site named a source: the Output's own"
    );
}

/// A probe, not a check: what recording a send costs the scheduler thread under Raster and scope,
/// with the lane's ring as it was (push, pop the oldest past the cap) and as it is (replace the
/// newest mark of the same row, kind and slice; trim by age). Run by hand in release:
/// `cargo test -p qtable-engine --release --lib probe_raster_record_cost -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, run by hand in release"]
fn probe_raster_record_cost() {
    fn old_mark(ring: &mut VecDeque<RawMark>, mark: RawMark) {
        if ring.len() >= RING_CAP {
            ring.pop_front();
        }
        ring.push_back(mark);
    }
    for (name, points, hz) in [
        ("sparse: one send every 20 ms", 1u64, 50u64),
        ("64 points at 25 Hz", 64, 25),
        ("64 points at 60 Hz", 64, 60),
    ] {
        let start = Instant::now();
        let template = |at: Instant| {
            let numbers = Numbers::from_values(&[0.5]);
            RawMark::new(micros(at, start), 0, MessageKind::Parameter, numbers)
        };
        let sends: Vec<Instant> = (0..4 * hz)
            .flat_map(|tick| {
                let at = start + Duration::from_micros(tick * 1_000_000 / hz);
                std::iter::repeat_n(at, points as usize)
            })
            .collect();
        let mut lane = Lane::new(OUT, Some(T1), start);
        let mut ring = VecDeque::new();
        // Time whole passes, not single calls: a clock read costs about as much as a mark.
        let marks: Vec<RawMark> = (0..20u64)
            .flat_map(|round| {
                sends
                    .iter()
                    .map(move |at| *at + Duration::from_secs(4 * round))
            })
            .map(template)
            .collect();
        let before = Instant::now();
        for mark in &marks {
            lane.mark(*mark);
        }
        let new_ns = before.elapsed().as_nanos();
        let before = Instant::now();
        for mark in &marks {
            old_mark(&mut ring, *mark);
        }
        let old_ns = before.elapsed().as_nanos();
        let n = marks.len() as u128;
        println!(
            "{name}: as it is {} ns a send (ring {} marks); as it was {} ns (ring {} marks)",
            new_ns / n,
            lane.ring.len(),
            old_ns / n,
            ring.len()
        );
    }
}

/// A probe, not a check: what a whole `record` costs the scheduler thread under Raster and scope,
/// for messages of one number, of four, and of text, at a rate the ring keeps every one of and at
/// one it thins. Run by hand in release, alone:
/// `cargo test -p qtable-engine --release --lib probe_whole_record_cost -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, run by hand in release"]
fn probe_whole_record_cost_under_raster() {
    let addresses: Vec<String> = (0..16).map(|n| format!("/lane/{n:02}")).collect();
    let four: Vec<OscType> = (0..4).map(|n| OscType::Float(n as f32 * 0.25)).collect();
    for (shape, args) in [
        ("one number", vec![OscType::Float(0.5)]),
        ("four numbers", four),
        ("text", vec![OscType::String("go".into())]),
    ] {
        for (rate, gap) in [("kept", 4_000u64), ("thinned", 100)] {
            let start = Instant::now();
            let mut gather = Gather::new(start);
            let rounds = 400_000u64;
            let before = Instant::now();
            for round in 0..rounds {
                gather.record(
                    MeterKind::RasterScope,
                    OUT,
                    Some(T1),
                    MessageKind::Parameter,
                    by(T1),
                    &addresses[round as usize % 16],
                    &args,
                    start + Duration::from_micros(round * gap),
                );
            }
            let ns = before.elapsed().as_nanos() as f64 / rounds as f64;
            println!("{shape}, {rate}: {ns:.1} ns a message");
        }
    }
    println!(
        "a ring's mark {} bytes; a strip's mark {} bytes",
        std::mem::size_of::<RawMark>(),
        std::mem::size_of::<Mark>()
    );
}

/// A probe, not a check: what crowded lanes cost under Raster and scope, ten of them to one Output,
/// each address sending at a control's rate. Per message recorded, per publish (the scheduler's
/// thread), and per read of all eleven strips (the reader's). Run by hand in release, alone:
/// `cargo test -p qtable-engine --release --lib probe_crowded_lanes_cost -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, run by hand in release"]
fn probe_crowded_lanes_cost() {
    const LANES: u64 = 10;
    for (addresses, hz) in [(4u64, 30u64), (8, 30), (12, 30), (17, 30), (17, 60)] {
        let names: Vec<String> = (0..addresses).map(|n| format!("/lane/{n:02}")).collect();
        let packets: Vec<OscPacket> = names.iter().map(|a| message(a, 0.5)).collect();
        let (mut tap, reader) = channel();
        reader.set_kind(MeterKind::RasterScope);
        let start = tap.published;
        let (mut records, mut publishes, mut reads) = (Vec::new(), Vec::new(), Vec::new());
        for frame in 0..10 * hz {
            let at = start + Duration::from_micros(frame * 1_000_000 / hz);
            let before = Instant::now();
            for track in 1..=LANES {
                for packet in &packets {
                    let OscPacket::Message(m) = packet else {
                        unreachable!()
                    };
                    let (track, kind) = (TrackId(track), MessageKind::Parameter);
                    let (meter, source) = (MeterKind::RasterScope, by(track));
                    let tap = &mut tap.local;
                    tap.record(meter, OUT, Some(track), kind, source, &m.addr, &m.args, at);
                }
            }
            let record = before.elapsed() / (LANES * addresses) as u32;
            tap.dirty = true;
            let before = Instant::now();
            tap.publish(at + PUBLISH_EVERY, false);
            let publish = before.elapsed();
            let latest = reader.shared.latest();
            let before = Instant::now();
            for track in 1..=LANES {
                std::hint::black_box(of_track(&latest, TrackId(track), at));
            }
            std::hint::black_box(of_all(&latest, at));
            let read = before.elapsed();
            // Once every lane holds the whole window.
            if frame > 3 * hz {
                records.push(record);
                publishes.push(publish);
                reads.push(read);
            }
        }
        let median = |costs: &mut Vec<Duration>| {
            costs.sort();
            (costs[costs.len() / 2], costs[costs.len() * 99 / 100])
        };
        println!(
            "{addresses:2} addresses at {hz}: ring {:4}; record {:?}; publish {:?}; read {:?}",
            tap.local.lanes[0].ring.len(),
            median(&mut records),
            median(&mut publishes),
            median(&mut reads),
        );
        // What the one send pays that finds its ring full.
        let mut coarsens: Vec<Duration> = (0..200)
            .map(|_| {
                let mut lane = tap.local.lanes[0].clone();
                let before = Instant::now();
                lane.coarsen(0);
                before.elapsed()
            })
            .collect();
        println!("   coarsening that ring once: {:?}", median(&mut coarsens));
    }
}
