//! The GUI reads every event through the event seam, so a device that keeps its own events shows
//! in the clip editor as a Surface's do. The test-only Probe with `ping` on answers for one event,
//! Ping (`/probe/ping 1`, a fixed message whose hits hold nothing), beside the message line's
//! Surface set (track `/point` to output A `/all`, the Surface's Path `/one`): its lane row, its
//! hit, the hit row and Draw's defaults, the Info lines, the Message row, Go to Device and the
//! Monitor's name.
use crate::inspector::message_line::{self, ArgumentInk, Source, Value, tests::project};
use qtable_engine::model::*;

const TRACK: TrackId = TrackId(1);

fn beats(n: u64) -> BeatTime {
    BeatTime::from_beats(n).unwrap()
}

fn ping() -> EventRef {
    EventRef::probe_ping(TRACK)
}

/// The message line's set, with a Probe answering Ping after its Surface and one Ping hit (the
/// clip's last event, index 4).
fn with_probe() -> Project {
    let mut project = project();
    let track = &mut project.tracks[0];
    track.devices.push(Device::new(
        probe_id(TRACK),
        DeviceKind::Probe(ProbeDevice {
            ping: true,
            ..ProbeDevice::default()
        }),
    ));
    track.slots[0].clip.as_mut().unwrap().events.push(Event {
        position: beats(3),
        definition: ping().into(),
        arguments: Vec::new(),
        variables: Default::default(),
        chance: Default::default(),
    });
    project
}

const PING_HIT: usize = 4;

fn header() -> Source {
    Source {
        track: TRACK,
        slot: 0,
        lane: super::lanes::Identity::Event(ping()),
        items: Vec::new(),
    }
}

#[test]
fn the_probes_event_has_a_lane_row_named_by_its_device_with_its_hit() {
    let project = with_probe();
    let clip = project.clip(TRACK, 0).unwrap();
    let model = crate::inspector::lane_model::LaneModel::build(&project, TRACK, clip);
    let row = model
        .rows
        .iter()
        .find(|row| {
            matches!(&row.kind, crate::inspector::lane_model::RowKind::Event { reference, .. }
                if *reference == HitRef::Event(ping()))
        })
        .expect("the Probe's event has a row");
    assert_eq!(row.device, "Probe");
    assert_eq!(row.name, "Ping");
    // The row plays the clip's Ping hit: it is among the clip's lanes, which index the hits.
    let crate::inspector::lane_model::RowKind::Event { index, .. } = &row.kind else {
        unreachable!()
    };
    assert_eq!(*index, clip.lane_refs().iter().position(|r| *r == ping()));
    assert!(index.is_some());
}

#[test]
fn a_probe_hit_holds_no_arguments_and_draws_none_while_a_surface_hit_keeps_its_fields() {
    let project = with_probe();
    let clip = project.clip(TRACK, 0).unwrap();
    // The hit row names a Surface hit's arguments by its fields; a Ping hit has none to name.
    let surface_hit = &clip.events[0];
    assert_eq!(
        crate::inspector::event_strip::hit_fields(&project, TRACK, surface_hit)
            .iter()
            .map(|f| f.name.as_str())
            .collect::<Vec<_>>(),
        ["file"]
    );
    assert!(
        crate::inspector::event_strip::hit_fields(&project, TRACK, &clip.events[PING_HIT])
            .is_empty()
    );
    // Draw: a new Ping hit holds nothing, even with an earlier one on the lane.
    let ping_lane = HitRef::Event(ping());
    assert!(
        super::drawing::new_arguments(&project, TRACK, &clip.events, &ping_lane, beats(4))
            .is_empty()
    );
    assert!(
        super::drawing::new_arguments(&project, TRACK, &clip.events, &ping_lane, beats(0))
            .is_empty()
    );
    // A Surface lane with no earlier hit takes its fields' defaults, as before.
    let go = HitRef::Event(EventRef {
        device: DeviceId(1),
        key: EntryKey("go".into()),
    });
    let defaults: Vec<OscArgument> = project.tracks[0]
        .event_def(&project.definitions, go.event().unwrap())
        .unwrap()
        .1
        .fields
        .iter()
        .map(|f| f.default.clone())
        .collect();
    assert_eq!(
        super::drawing::new_arguments(&project, TRACK, &clip.events, &go, beats(2)),
        defaults
    );
}

#[test]
fn the_probes_line_reads_out_in_the_info_view() {
    let project = with_probe();
    assert_eq!(
        crate::info::line_lines(&project, &crate::info::Subject::Line(header())),
        Some(vec![
            "A: /all/point/probe/ping 1".to_owned(),
            "Output /all · Track /point · Event /probe/ping".to_owned(),
            "Sends i: 1".to_owned(),
        ])
    );
}

#[test]
fn the_message_row_reads_the_probes_message_for_its_header_and_its_hit() {
    let project = with_probe();
    for items in [Vec::new(), vec![PING_HIT]] {
        let line = message_line::of_source(
            &project,
            &Source {
                items: items.clone(),
                ..header()
            },
        )
        .expect("the Probe's lane has a line");
        assert_eq!(line.text(), "/all/point/probe/ping 1", "items {items:?}");
        assert!(!line.editable);
        assert_eq!(line.trigger, None);
        assert_eq!(line.piece.as_ref().unwrap().label, "Event");
        // The owner holds the message: its value, not a header's dim name.
        assert_eq!(line.arguments.len(), 1);
        assert_eq!(line.arguments[0].value, Value::Sent(OscArgument::Int(1)));
        assert_eq!(line.arguments[0].ink, ArgumentInk::Text);
        // The device's own Path (empty for the Probe) is the parent piece, named for its kind.
        assert_eq!(
            line.destinations[0]
                .prefix
                .iter()
                .map(|s| (s.label, s.path.as_str()))
                .collect::<Vec<_>>(),
            [("Output", "/all"), ("Track", "/point"), ("Probe", "")]
        );
    }
}

#[test]
fn go_to_device_and_the_monitor_name_find_the_probes_event() {
    let mut project = with_probe();
    project.tracks[0].devices[1].expanded = false;
    // The Monitor names a hand-fired Ping as it names a Surface's Bang.
    let source = qtable_engine::source::Source::control(TRACK, &ping());
    let namer = crate::source_name::Namer::for_strip(&project, TRACK);
    assert!(namer.exists(source));
    assert_eq!(namer.name(source), "Bang Ping");
    // Go to Device on the Ping lane opens the Track tab with the Probe expanded.
    let engine = qtable_engine::engine::Engine::new(project).unwrap();
    let mut app = crate::app::App::new(engine, "120".into(), None);
    app.selection.inspector_tab = crate::inspector_panel::Tab::Clip;
    crate::device_chain::go_to_event(&mut app, TRACK, ping());
    assert_eq!(
        app.selection.inspector_tab,
        crate::inspector_panel::Tab::Track
    );
    assert!(app.project().device(probe_id(TRACK)).unwrap().1.expanded);
    // A Probe has no entries to select.
    assert!(!app.device_chain.entry.contains_key(&probe_id(TRACK)));
}

#[test]
fn an_own_device_path_reads_out_in_info_view_as_the_send_resolves_it() {
    // The Probe given the Path `/dev` and two events of its own: `cue`, relative `/cue 2`, and
    // `abs`, absolute `/abs/cue`. Info View's address is the one the planner sends to.
    let mut project = with_probe();
    let DeviceKind::Probe(probe) = &mut project.tracks[0].devices[1].kind else {
        unreachable!()
    };
    probe.path = Path::new("/dev").unwrap();
    probe.events = vec![
        ProbeEvent::new(
            "cue",
            OscAddress::Relative("/cue".into()),
            vec![OscArgument::Int(2)],
        ),
        ProbeEvent::new("abs", OscAddress::Absolute("/abs/cue".into()), vec![]),
    ];
    project.validate().unwrap();
    let output = project.path_destinations(TRACK)[0].id;
    for (key, line, sends) in [
        ("cue", "A: /all/point/dev/cue 2", "Sends i: 2"),
        ("abs", "/abs/cue", "Sends no values"),
        (PROBE_PING, "A: /all/point/dev/probe/ping 1", "Sends i: 1"),
    ] {
        let reference = EventRef {
            device: probe_id(TRACK),
            key: EntryKey(key.into()),
        };
        let piece = project.tracks[0]
            .event_message(
                &project.definitions,
                &reference,
                &PathValues::default(),
                Draw::default,
                &qtable_engine::model::no_references,
            )
            .unwrap()
            .piece;
        let planned = project
            .resolve_event_address(TRACK, output, &piece)
            .unwrap();
        let lines = crate::info::line_lines(
            &project,
            &crate::info::Subject::Line(Source {
                lane: super::lanes::Identity::Event(reference),
                ..header()
            }),
        )
        .unwrap();
        // An absolute address reads the same at every output, so its line names none.
        assert_eq!(lines[0], line, "{key}: {lines:?}");
        assert!(
            lines[0].trim_start_matches("A: ").starts_with(&planned),
            "{key}: {planned}"
        );
        assert_eq!(lines.last().unwrap(), sends, "{key}: {lines:?}");
    }
}
